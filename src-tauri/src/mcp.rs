use crate::commands;
use crate::db;
use crate::http;
use crate::mcp_relations;
use rmcp::{
    handler::server::tool::ToolRouter, handler::server::wrapper::Parameters, model::*, tool,
    tool_handler, tool_router, ErrorData as McpError, ServerHandler,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;
use tauri::Emitter;
use tokio::sync::Mutex as TokioMutex;

static APP_HANDLE: OnceLock<tauri::AppHandle> = OnceLock::new();

// One worker per project. Coalesce new changes while waiting or rebuilding,
// but never abort a rebuild in the middle of a database transaction.
type RebuildQueue = TokioMutex<HashMap<String, tokio::sync::mpsc::Sender<()>>>;
static REBUILD_DEBOUNCE: OnceLock<RebuildQueue> = OnceLock::new();

fn schedule_rebuild(pid: String) {
    tokio::spawn(async move {
        let queue = REBUILD_DEBOUNCE.get_or_init(|| TokioMutex::new(HashMap::new()));
        let mut map = queue.lock().await;
        if let Some(sender) = map.get(&pid) {
            if !sender.is_closed() {
                // A full channel already represents a pending rebuild.
                let _ = sender.try_send(());
                return;
            }
        }
        let (sender, mut pending) = tokio::sync::mpsc::channel(1);
        map.insert(pid.clone(), sender);
        drop(map);

        loop {
            let delay = std::time::Duration::from_millis(500);
            while let Ok(Some(())) = tokio::time::timeout(delay, pending.recv()).await {}
            if let Err(e) = db::rebuild_project_descriptions(&pid).await {
                log::warn!("Failed to rebuild descriptions for {}: {}", pid, e);
            }
            if let Err(e) = db::rebuild_search_index(&pid).await {
                log::warn!("Failed to rebuild search index for {}: {}", pid, e);
            }
            if let Err(e) = db::rebuild_entity_relations(&pid).await {
                log::warn!("Failed to rebuild relations for {}: {}", pid, e);
            }
            // Serialize the last check with enqueue so no update is lost.
            let mut map = queue.lock().await;
            if pending.try_recv().is_err() {
                map.remove(&pid);
                break;
            }
        }
    });
}

pub fn set_app_handle(handle: tauri::AppHandle) {
    if APP_HANDLE.set(handle).is_err() {
        log::debug!(
            "AppHandle already set — ignoring re-registration (expected on server restart)"
        );
    }
}

// ============ Parameter Structs ============

#[derive(Deserialize, JsonSchema)]
struct ProjectIdParam {
    #[schemars(description = "The project's unique ID")]
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct CreateProjectParam {
    #[schemars(description = "Project name")]
    name: String,
    #[schemars(description = "Optional project description")]
    description: Option<String>,
    #[schemars(
        description = "Git repository URL this project was imported from (e.g. 'https://github.com/org/repo')"
    )]
    source_repo_url: Option<String>,
    #[schemars(description = "Git commit SHA at the time of import (for tracking sync state)")]
    source_commit_id: Option<String>,
    #[schemars(description = "Backend framework type (e.g. 'express', 'fastapi', 'gin', 'axum')")]
    backend_type: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateProjectParam {
    #[schemars(description = "The project's unique ID")]
    project_id: String,
    #[schemars(description = "New project name")]
    name: Option<String>,
    #[schemars(description = "New project description (null to clear)")]
    description: Option<Option<String>>,
    #[schemars(description = "New sort order")]
    sort_order: Option<i64>,
    #[schemars(description = "Git repository URL (null to clear)")]
    source_repo_url: Option<Option<String>>,
    #[schemars(description = "Git commit SHA (null to clear)")]
    source_commit_id: Option<Option<String>>,
    #[schemars(description = "Backend framework type (null to clear)")]
    backend_type: Option<Option<String>>,
}

#[derive(Deserialize, JsonSchema)]
struct CollectionIdParam {
    #[schemars(description = "The collection's unique ID")]
    collection_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct CreateCollectionParam {
    #[schemars(description = "Project ID this collection belongs to")]
    project_id: String,
    #[schemars(description = "Collection name")]
    name: String,
    #[schemars(description = "Parent collection ID for nesting")]
    parent_id: Option<String>,
    #[schemars(
        description = "URL path prefix prepended to all child request URLs (e.g. '/v1/users')"
    )]
    path_prefix: Option<String>,
    #[schemars(description = "Collection description")]
    description: Option<String>,
    #[schemars(description = "Git commit SHA at the time of import")]
    source_commit_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateCollectionParam {
    #[schemars(description = "The collection's unique ID")]
    collection_id: String,
    #[schemars(description = "New collection name")]
    name: Option<String>,
    #[schemars(description = "New parent collection ID (null to make root-level)")]
    parent_id: Option<Option<String>>,
    #[schemars(description = "New sort order")]
    sort_order: Option<i64>,
    #[schemars(description = "URL path prefix (e.g. '/v1')")]
    path_prefix: Option<Option<String>>,
    #[schemars(description = "Collection description")]
    description: Option<Option<String>>,
    #[schemars(
        description = "Shared headers as JSON array: [{\"key\":\"X-Api\",\"value\":\"v2\",\"enabled\":true}]"
    )]
    shared_headers: Option<String>,
    #[schemars(description = "Git commit SHA (null to clear)")]
    source_commit_id: Option<Option<String>>,
}

#[derive(Deserialize, JsonSchema)]
struct RequestIdParam {
    #[schemars(description = "The API request's unique ID")]
    request_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct CreateRequestParam {
    #[schemars(description = "Collection ID this request belongs to")]
    collection_id: String,
    #[schemars(description = "Request name")]
    name: String,
    #[schemars(
        description = "Request config as JSON string: {\"method\":\"GET\",\"url\":\"/path\",\"headers\":[],\"params\":[],\"body\":{\"type\":\"json\",\"content\":\"\"},\"auth\":{\"type\":\"none\"},\"description\":\"\"}"
    )]
    config: Option<String>,
    #[schemars(description = "Git commit SHA at the time of import")]
    source_commit_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateRequestParam {
    #[schemars(description = "The API request's unique ID")]
    request_id: String,
    #[schemars(
        description = "Version read before editing. Reject the update if the request changed."
    )]
    expected_version: Option<i64>,
    #[schemars(description = "New request name")]
    name: Option<String>,
    #[schemars(description = "New request config as JSON string")]
    config: Option<String>,
    #[schemars(description = "Move to a different collection")]
    collection_id: Option<String>,
    #[schemars(description = "New sort order")]
    sort_order: Option<i64>,
    #[schemars(description = "Git commit SHA (null to clear)")]
    #[serde(
        default,
        deserialize_with = "crate::commands::collection_commands::deserialize_optional_nullable"
    )]
    source_commit_id: Option<Option<String>>,
}

#[derive(Deserialize, JsonSchema)]
struct EnvironmentIdParam {
    #[schemars(description = "The environment's unique ID")]
    environment_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct CreateEnvironmentParam {
    #[schemars(description = "Project ID this environment belongs to")]
    project_id: String,
    #[schemars(description = "Environment name (e.g. 'Development', 'Production')")]
    name: String,
    #[schemars(description = "Base host URL (e.g. 'https://api.example.com')")]
    host: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateEnvironmentParam {
    #[schemars(description = "The environment's unique ID")]
    environment_id: String,
    #[schemars(description = "New environment name")]
    name: Option<String>,
    #[schemars(description = "New base host URL (null to clear)")]
    host: Option<Option<String>>,
}

#[derive(Deserialize, JsonSchema)]
struct SetActiveEnvParam {
    #[schemars(description = "Environment ID to activate")]
    environment_id: String,
    #[schemars(description = "Project ID the environment belongs to")]
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct EnvVarInput {
    #[schemars(description = "Variable name")]
    key: String,
    #[schemars(description = "Variable value")]
    value: String,
    #[schemars(description = "Whether this variable is enabled")]
    enabled: bool,
    #[schemars(
        description = "JSON array of path globs this variable applies to, e.g. [\"*\"] for all"
    )]
    #[serde(default = "env_var_default_match_paths")]
    match_paths: String,
    #[schemars(
        description = "Where to inject: header, url-param, body, url-path, auth-bearer, etc."
    )]
    #[serde(default = "env_var_default_target_location")]
    target_location: String,
    #[schemars(description = "Expiration as epoch ms, null = never expires")]
    expires_at: Option<i64>,
    #[schemars(description = "Priority — higher wins in conflicts (default 0)")]
    #[serde(default)]
    priority: i64,
}

fn env_var_default_match_paths() -> String {
    r#"["*"]"#.to_string()
}

fn env_var_default_target_location() -> String {
    "url-path".to_string()
}

#[derive(Deserialize, JsonSchema)]
struct SetEnvVarsParam {
    #[schemars(description = "The environment's unique ID")]
    environment_id: String,
    #[schemars(description = "List of variables to set (replaces all existing)")]
    variables: Vec<EnvVarInput>,
}

#[derive(Deserialize, JsonSchema)]
struct SearchEntitiesParam {
    #[schemars(
        description = "Search query (keywords). Searches across names, descriptions, URLs, field names, and config content."
    )]
    query: String,
    #[schemars(
        description = "Filter by entity type: project, collection, request, model, or environment"
    )]
    entity_type: Option<String>,
    #[schemars(description = "Filter by project ID")]
    project_id: Option<String>,
    #[schemars(description = "Maximum results to return (default 20)")]
    limit: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
struct FindRelatedParam {
    #[schemars(description = "Entity type: project, collection, request, model, or environment")]
    entity_type: String,
    #[schemars(description = "Entity ID")]
    entity_id: String,
    #[schemars(description = "Maximum traversal depth (default 2, max 5)")]
    max_depth: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
struct EntityDetailParam {
    #[schemars(description = "Entity type: project, collection, request, model, or environment")]
    entity_type: String,
    #[schemars(description = "Entity ID")]
    entity_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct ChangelogParam {
    #[schemars(description = "Filter by entity type: project, collection, request, environment")]
    entity_type: Option<String>,
    #[schemars(description = "Filter by entity ID")]
    entity_id: Option<String>,
    #[schemars(description = "Maximum entries to return (default 50)")]
    limit: Option<i64>,
    #[schemars(description = "Number of entries to skip (default 0)")]
    offset: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
struct SyncStatusParam {
    #[schemars(description = "The project's unique ID")]
    project_id: String,
    /// Optional caller-verified Git ancestry relative to the recorded checkpoint.
    ancestry: Option<CommitAncestry>,
}

#[derive(Deserialize, JsonSchema)]
struct CommitAncestry {
    checkpoint: String,
    /// Map entity commit IDs to their relation to the checkpoint, verified with git merge-base.
    relations: HashMap<String, CommitRelation>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum CommitRelation {
    Behind,
    Ahead,
}

// Commit IDs are opaque. Without a Git graph, inequality cannot establish direction.
fn sync_status(
    checkpoint: Option<&str>,
    stamp: Option<&str>,
    ancestry: Option<&CommitAncestry>,
) -> &'static str {
    let Some(checkpoint) = checkpoint.filter(|id| !id.trim().is_empty()) else {
        return "untracked";
    };
    let Some(stamp) = stamp.filter(|id| !id.trim().is_empty()) else {
        return "missing";
    };
    if stamp == checkpoint {
        return "current";
    }
    match ancestry
        .filter(|graph| graph.checkpoint == checkpoint)
        .and_then(|graph| graph.relations.get(stamp))
    {
        Some(CommitRelation::Behind) => "behind",
        Some(CommitRelation::Ahead) => "ahead",
        None => "different",
    }
}

#[derive(Deserialize, JsonSchema)]
struct ModelIdParam {
    #[schemars(description = "The data model's unique ID")]
    model_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct CreateModelParam {
    #[schemars(description = "Project ID this model belongs to")]
    project_id: String,
    #[schemars(description = "Model name (e.g. 'User', 'OrderResponse')")]
    name: String,
    #[schemars(description = "Model description")]
    description: Option<String>,
    #[schemars(
        description = "Fields as JSON array: [{\"name\":\"id\",\"field_type\":\"string\",\"description\":\"User ID\",\"required\":true,\"example\":\"usr_123\",\"ref_model_id\":null}]"
    )]
    fields: Option<String>,
    #[schemars(
        description = "Parent model ID for single inheritance (model must exist in same project)"
    )]
    parent_model_id: Option<String>,
    #[schemars(
        description = "Mixin model IDs as JSON array of strings (e.g. '[\"model-id-1\",\"model-id-2\"]'). Models must exist in same project."
    )]
    mixin_model_ids: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateModelParam {
    #[schemars(description = "The data model's unique ID")]
    model_id: String,
    #[schemars(description = "New model name")]
    name: Option<String>,
    #[schemars(description = "New model description (null to clear)")]
    description: Option<Option<String>>,
    #[schemars(description = "Updated fields as JSON array")]
    fields: Option<String>,
    #[schemars(description = "New sort order")]
    sort_order: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
struct ValidateResponseParam {
    #[schemars(description = "The data model's unique ID to validate against")]
    model_id: String,
    #[schemars(description = "The JSON response body to validate")]
    response_body: String,
}

#[derive(Deserialize, JsonSchema)]
struct GetModelDiagramParam {
    #[schemars(description = "The project's unique ID")]
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct LinkModelParam {
    #[schemars(description = "The API request's unique ID")]
    request_id: String,
    #[schemars(description = "Which model link to set: 'request' or 'response'")]
    model_type: String,
    #[schemars(description = "The data model's unique ID to link")]
    model_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct UnlinkModelParam {
    #[schemars(description = "The API request's unique ID")]
    request_id: String,
    #[schemars(description = "Which model link to remove: 'request' or 'response'")]
    model_type: String,
}

#[derive(Deserialize, JsonSchema)]
struct BatchCreateModelsParam {
    #[schemars(description = "Project ID the models belong to")]
    project_id: String,
    #[schemars(
        description = "JSON array of models to create: [{\"name\":\"User\",\"description\":\"...\",\"fields\":\"[...]\",\"parent_model_id\":\"...\",\"mixin_model_ids\":\"[...]\"}]. Optional scan_key. Fields may omit description and use ref_model_key. References resolve by project ID, scan key, or earlier batch name."
    )]
    models: String,
}

#[derive(Deserialize, JsonSchema)]
struct BatchLinkModelsParam {
    #[schemars(
        description = "JSON array of links: [{\"request_id\":\"...\",\"model_type\":\"request\",\"model_id\":\"...\"}]"
    )]
    links: String,
    #[serde(default)]
    #[schemars(description = "Replace existing links. Defaults to false.")]
    overwrite: bool,
}

fn batch_link_config(
    json: &str,
    key: &str,
    model_id: &str,
    overwrite: bool,
) -> serde_json::Result<Option<String>> {
    let mut config: serde_json::Map<String, serde_json::Value> = serde_json::from_str(json)?;
    if let Some(old) = config.get(key) {
        if old == model_id || (!overwrite && !old.is_null() && old != "") {
            return Ok(None);
        }
    }
    config.insert(key.into(), model_id.into());
    serde_json::to_string(&config).map(Some)
}

#[cfg(test)]
mod batch_link_tests {
    use super::*;

    #[test]
    fn protects_existing_links_and_rejects_invalid_configs() {
        let default: BatchLinkModelsParam = serde_json::from_str(r#"{"links":"[]"}"#).unwrap();
        let json = r#"{"requestModelId":"old","responseModelId":null}"#;
        let apply = |key, overwrite| batch_link_config(json, key, "new", overwrite).unwrap();
        assert_eq!(apply("requestModelId", default.overwrite), None);
        let changed = apply("requestModelId", true).unwrap();
        assert!(batch_link_config(&changed, "requestModelId", "new", true)
            .unwrap()
            .is_none());
        let filled: serde_json::Value =
            serde_json::from_str(&apply("responseModelId", false).unwrap()).unwrap();
        assert_eq!(filled["requestModelId"], "old");
        assert_eq!(filled["responseModelId"], "new");
        assert!(batch_link_config("[]", "requestModelId", "new", true).is_err());
    }
}

#[derive(Deserialize, JsonSchema)]
struct CreateHookParam {
    #[schemars(
        description = "Environment ID this hook belongs to. The hook, source request, and target variables must all belong to the same project as this environment."
    )]
    environment_id: String,
    #[schemars(
        description = "Request ID whose response triggers this hook. When this request is executed, the hook extracts a value from the response and writes it to the target variables."
    )]
    source_request_id: String,
    #[schemars(
        description = "Where to extract from: 'body' (JSONPath on response body) or 'header' (header name)"
    )]
    response_location: String,
    #[schemars(
        description = "Extraction selector. For body: a dot-path like 'data.token' or 'data.items[0].id'. For header: the header name like 'Authorization'."
    )]
    selector: String,
    #[schemars(
        description = "Template applied to the extracted value. Use {{value}} as placeholder. Default: '{{value}}'. Example: 'Bearer {{value}}'."
    )]
    #[serde(default = "hook_default_value_template")]
    value_template: String,
    #[schemars(
        description = "How long the extracted value is valid, in milliseconds. After this period, the variable is marked expired. Null = never expires."
    )]
    expires_in: Option<i64>,
    #[schemars(
        description = "Strategy when selector matches an array: 'pick' (manual selection — default), 'first' (take first element), 'last' (take last element). Use first or last for automatic capture. Pick is skipped with a warning during automatic runs."
    )]
    #[serde(default = "hook_default_array_strategy")]
    array_strategy: String,
    #[schemars(
        description = "List of variable IDs to write the extracted value into. All variables must belong to the same project as the environment."
    )]
    target_variable_ids: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct HookIdParam {
    #[schemars(description = "The hook's unique ID")]
    hook_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateHookParam {
    #[schemars(description = "The hook's unique ID")]
    hook_id: String,
    #[schemars(description = "New source request ID")]
    source_request_id: Option<String>,
    #[schemars(description = "New response location: 'body' or 'header'")]
    response_location: Option<String>,
    #[schemars(description = "New extraction selector")]
    selector: Option<String>,
    #[schemars(description = "New value template")]
    value_template: Option<String>,
    #[schemars(description = "New expiration in milliseconds (null to clear)")]
    expires_in: Option<Option<i64>>,
    #[schemars(description = "New array strategy: 'pick', 'first', or 'last'")]
    array_strategy: Option<String>,
    #[schemars(description = "Enable or disable the hook")]
    enabled: Option<bool>,
    #[schemars(description = "Replace target variable IDs (all must belong to same project)")]
    target_variable_ids: Option<Vec<String>>,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateVariableParam {
    #[schemars(description = "The variable's unique ID")]
    variable_id: String,
    #[schemars(description = "New variable value")]
    value: Option<String>,
    #[schemars(
        description = "New match_paths as JSON array string, e.g. '[\"users/*\", \"auth/*\"]'"
    )]
    match_paths: Option<String>,
    #[schemars(
        description = "New target location: 'header', 'url-param', 'body', 'url-path', 'auth-bearer', etc."
    )]
    target_location: Option<String>,
    #[schemars(description = "New expiration as epoch ms (null to clear)")]
    expires_at: Option<Option<i64>>,
    #[schemars(description = "New priority (higher wins in conflicts)")]
    priority: Option<i64>,
    #[schemars(description = "Enable or disable the variable")]
    enabled: Option<bool>,
}

fn hook_default_value_template() -> String {
    "{{value}}".to_string()
}

fn hook_default_array_strategy() -> String {
    "pick".to_string()
}

// ============ Helper Functions ============

fn mcp_err(msg: impl std::fmt::Display) -> McpError {
    McpError::internal_error(msg.to_string(), None)
}

fn text_result(value: &impl Serialize) -> Result<CallToolResult, McpError> {
    let json = serde_json::to_string_pretty(value).map_err(mcp_err)?;
    Ok(CallToolResult::success(vec![Content::text(json)]))
}

fn parse_config(config_str: &str) -> serde_json::Value {
    serde_json::from_str(config_str).unwrap_or_else(|_| serde_json::json!({}))
}

fn effective_headers(
    mut config: http::types::RequestConfig,
    shared: Vec<http::types::KeyValuePair>,
    variables: &[db::EnvVariable],
    api_path: &str,
) -> Vec<serde_json::Value> {
    let shared_count = http::orchestrator::merge_shared_headers(&mut config, shared);
    http::resolver::resolve_and_inject(&mut config, variables, api_path);
    let auth_name = config.auth.header().map(|(name, _)| name);
    let mut headers = Vec::new();
    for (i, h) in config.headers.iter().enumerate() {
        if !h.enabled || h.key.is_empty() {
            continue;
        }
        let injected = variables.iter().any(|v| {
            v.enabled
                && v.target_location == "header"
                && v.key.eq_ignore_ascii_case(&h.key)
                && http::glob_match::matches_path(&v.match_paths, api_path)
        });
        let source = if injected {
            "environment"
        } else if i < shared_count {
            "collection"
        } else {
            "request"
        };
        let sensitive = injected
            || auth_name.is_some_and(|name| h.key.eq_ignore_ascii_case(name))
            || matches!(
                h.key.to_ascii_lowercase().as_str(),
                "authorization" | "proxy-authorization" | "cookie" | "x-api-key" | "api-key"
            );
        let value = if sensitive { "***" } else { &h.value };
        headers.push(serde_json::json!({
            "key": h.key, "value": value, "source": source, "enabled": true
        }));
    }
    if let Some(name) = auth_name {
        headers.push(serde_json::json!({
            "key": name, "value": "***", "source": "auth", "enabled": true
        }));
    }
    headers
}

fn enrich_request(req: &db::ApiRequest) -> serde_json::Value {
    let config = parse_config(&req.config);
    serde_json::json!({
        "id": req.id,
        "collection_id": req.collection_id,
        "name": req.name,
        "sort_order": req.sort_order,
        "method": config.get("method").and_then(|v| v.as_str()).unwrap_or("GET"),
        "url": config.get("url").and_then(|v| v.as_str()).unwrap_or(""),
        "headers": config.get("headers"),
        "params": config.get("params"),
        "body": config.get("body"),
        "auth": config.get("auth"),
        "description": config.get("description"),
        "requestModelId": config.get("requestModelId"),
        "responseModelId": config.get("responseModelId"),
        "source_commit_id": req.source_commit_id,
        "version": req.version,
        "created_at": req.created_at,
        "updated_at": req.updated_at,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct DataChangedEvent {
    pub entity_type: String,
    pub action: String,
    pub entity_id: Option<String>,
    pub project_id: Option<String>,
}

fn emit_data_changed(
    entity_type: &str,
    action: &str,
    entity_id: Option<&str>,
    project_id: Option<&str>,
) {
    match APP_HANDLE.get() {
        Some(handle) => {
            if let Err(e) = handle.emit(
                "data-changed",
                DataChangedEvent {
                    entity_type: entity_type.to_string(),
                    action: action.to_string(),
                    entity_id: entity_id.map(|s| s.to_string()),
                    project_id: project_id.map(|s| s.to_string()),
                },
            ) {
                log::warn!("Failed to emit data-changed event: {e}");
            }
        }
        None => {
            log::warn!("Cannot emit data-changed: AppHandle not initialized");
        }
    }

    // Schedule debounced rebuild if we have a project_id
    if let Some(pid) = project_id {
        schedule_rebuild(pid.to_string());
    }
}

// ============ PiuMcp Service ============

#[derive(Clone)]
pub struct PiuMcp {
    tool_router: ToolRouter<Self>,
}

impl Default for PiuMcp {
    fn default() -> Self {
        Self::new()
    }
}

#[tool_router]
impl PiuMcp {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }

    // ---- Projects ----

    #[tool(
        description = "List all projects with their collection counts, request counts, and environment counts. Use this first to discover available projects and their IDs. Returns full project metadata including source repository URL, sync commit, and backend framework type."
    )]
    async fn list_projects(&self) -> Result<CallToolResult, McpError> {
        let projects = db::list_projects().await.map_err(mcp_err)?;
        let mut result = Vec::new();
        for p in &projects {
            let collections = db::list_collections(Some(&p.id)).await.unwrap_or_default();
            let envs = db::list_environments(Some(&p.id)).await.unwrap_or_default();
            let mut request_count = 0usize;
            for c in &collections {
                request_count += db::list_requests(&c.id).await.unwrap_or_default().len();
            }
            result.push(serde_json::json!({
                "id": p.id,
                "name": p.name,
                "description": p.description,
                "sort_order": p.sort_order,
                "version": p.version,
                "source_repo_url": p.source_repo_url,
                "source_commit_id": p.source_commit_id,
                "backend_type": p.backend_type,
                "created_at": p.created_at,
                "updated_at": p.updated_at,
                "collection_count": collections.len(),
                "request_count": request_count,
                "environment_count": envs.len(),
            }));
        }
        text_result(&serde_json::json!({ "projects": result, "total": result.len() }))
    }

    #[tool(
        description = "Get detailed project info including all collections (with request counts), all environments (with variable counts), and the active environment."
    )]
    async fn get_project(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let projects = db::list_projects().await.map_err(mcp_err)?;
        let project = projects
            .iter()
            .find(|proj| proj.id == p.project_id)
            .ok_or_else(|| mcp_err(format!("Project {} not found", p.project_id)))?;

        let collections = db::list_collections(Some(&p.project_id))
            .await
            .unwrap_or_default();
        let mut col_details = Vec::new();
        for c in &collections {
            let reqs = db::list_requests(&c.id).await.unwrap_or_default();
            col_details.push(serde_json::json!({
                "id": c.id,
                "name": c.name,
                "parent_id": c.parent_id,
                "path_prefix": c.path_prefix,
                "description": c.description,
                "shared_headers": parse_config(&c.shared_headers),
                "request_count": reqs.len(),
                "version": c.version,
                "source_commit_id": c.source_commit_id,
            }));
        }

        let envs = db::list_environments(Some(&p.project_id))
            .await
            .unwrap_or_default();
        let mut env_details = Vec::new();
        for e in &envs {
            let vars = db::list_env_variables(&e.id).await.unwrap_or_default();
            env_details.push(serde_json::json!({
                "id": e.id,
                "name": e.name,
                "host": e.host,
                "is_active": e.is_active,
                "variable_count": vars.len(),
                "version": e.version,
            }));
        }

        let active_env = db::get_active_environment(&p.project_id)
            .await
            .unwrap_or(None);
        let active_env_detail = if let Some(ref env) = active_env {
            let vars = db::list_env_variables(&env.id).await.unwrap_or_default();
            Some(serde_json::json!({
                "id": env.id,
                "name": env.name,
                "host": env.host,
                "variables": vars,
            }))
        } else {
            None
        };

        text_result(&serde_json::json!({
            "project": project,
            "collections": col_details,
            "environments": env_details,
            "active_environment": active_env_detail,
        }))
    }

    #[tool(
        description = "Get a complete tree view of a project: all collections (nested hierarchy) with every request (fully parsed configs showing method, URL, headers, params, body, auth), all environments with their variables, method statistics, source sync metadata, and the active environment. This is the most comprehensive tool for understanding a project's full API surface. Use this after import to verify all routes were captured."
    )]
    async fn get_project_overview(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let projects = db::list_projects().await.map_err(mcp_err)?;
        let project = projects
            .iter()
            .find(|proj| proj.id == p.project_id)
            .ok_or_else(|| mcp_err(format!("Project {} not found", p.project_id)))?;

        let collections = db::list_collections(Some(&p.project_id))
            .await
            .map_err(mcp_err)?;

        // Fetch all requests grouped by collection
        let mut requests_by_col: HashMap<String, Vec<serde_json::Value>> = HashMap::new();
        let mut total_requests = 0usize;
        let mut methods: HashMap<String, usize> = HashMap::new();

        for c in &collections {
            let reqs = db::list_requests(&c.id).await.map_err(mcp_err)?;
            let enriched: Vec<serde_json::Value> = reqs.iter().map(enrich_request).collect();
            for req in &enriched {
                let m = req
                    .get("method")
                    .and_then(|v| v.as_str())
                    .unwrap_or("GET")
                    .to_string();
                *methods.entry(m).or_insert(0) += 1;
            }
            total_requests += enriched.len();
            requests_by_col.insert(c.id.clone(), enriched);
        }

        let root_requests: Vec<_> = db::list_root_requests(&p.project_id)
            .await
            .map_err(mcp_err)?
            .iter()
            .map(enrich_request)
            .collect();
        total_requests += root_requests.len();
        for request in &root_requests {
            *methods
                .entry(request["method"].as_str().unwrap_or("GET").to_owned())
                .or_insert(0) += 1;
        }

        // Build nested tree
        fn build_tree(
            parent_id: Option<&str>,
            collections: &[db::Collection],
            requests_by_col: &HashMap<String, Vec<serde_json::Value>>,
        ) -> Vec<serde_json::Value> {
            collections
                .iter()
                .filter(|c| c.parent_id.as_deref() == parent_id)
                .map(|c| {
                    serde_json::json!({
                        "id": c.id,
                        "name": c.name,
                        "path_prefix": c.path_prefix,
                        "description": c.description,
                        "shared_headers": serde_json::from_str::<serde_json::Value>(&c.shared_headers).unwrap_or_default(),
                        "source_commit_id": c.source_commit_id,
                        "requests": requests_by_col.get(&c.id).unwrap_or(&Vec::new()),
                        "children": build_tree(Some(&c.id), collections, requests_by_col),
                    })
                })
                .collect()
        }

        let tree = build_tree(None, &collections, &requests_by_col);

        // Environments
        let envs = db::list_environments(Some(&p.project_id))
            .await
            .unwrap_or_default();
        let mut env_details = Vec::new();
        for e in &envs {
            let vars = db::list_env_variables(&e.id).await.unwrap_or_default();
            env_details.push(serde_json::json!({
                "id": e.id,
                "name": e.name,
                "host": e.host,
                "is_active": e.is_active,
                "variables": vars,
            }));
        }

        let active_env = db::get_active_environment(&p.project_id)
            .await
            .unwrap_or(None);
        let active_env_detail = if let Some(ref env) = active_env {
            let vars = db::list_env_variables(&env.id).await.unwrap_or_default();
            Some(serde_json::json!({
                "id": env.id,
                "name": env.name,
                "host": env.host,
                "variables": vars,
            }))
        } else {
            None
        };

        text_result(&serde_json::json!({
            "project": project,
            "active_environment": active_env_detail,
            "environments": env_details,
            "collection_tree": tree,
            "root_requests": root_requests,
            "stats": {
                "total_collections": collections.len(),
                "total_requests": total_requests,
                "total_environments": envs.len(),
                "methods": methods,
            },
        }))
    }

    #[tool(
        description = "Create a new project. Use as first step when importing a backend — the returned project_id is needed for all subsequent operations. Set source_repo_url and backend_type when importing from a code repository."
    )]
    async fn create_project(
        &self,
        Parameters(p): Parameters<CreateProjectParam>,
    ) -> Result<CallToolResult, McpError> {
        let id = uuid::Uuid::new_v4().to_string();
        let project = db::create_project(
            &id,
            &p.name,
            p.description.as_deref(),
            p.source_repo_url.as_deref(),
            p.source_commit_id.as_deref(),
            p.backend_type.as_deref(),
        )
        .await
        .map_err(mcp_err)?;
        emit_data_changed("project", "created", Some(&id), Some(&id));
        text_result(&project)
    }

    #[tool(
        description = "Update a project's name, description, or sort order. Only provided fields are changed."
    )]
    async fn update_project(
        &self,
        Parameters(p): Parameters<UpdateProjectParam>,
    ) -> Result<CallToolResult, McpError> {
        let desc = p.description.as_ref().map(|d| d.as_deref());
        let source_repo_url = p.source_repo_url.as_ref().map(|o| o.as_deref());
        let source_commit_id_ref = p.source_commit_id.as_ref().map(|o| o.as_deref());
        let backend_type = p.backend_type.as_ref().map(|o| o.as_deref());
        let project = db::update_project(
            &p.project_id,
            p.name.as_deref(),
            desc,
            p.sort_order,
            source_repo_url,
            source_commit_id_ref,
            backend_type,
        )
        .await
        .map_err(mcp_err)?;
        emit_data_changed(
            "project",
            "updated",
            Some(&p.project_id),
            Some(&p.project_id),
        );
        text_result(&project)
    }

    #[tool(
        description = "Delete a project and all its collections, requests, environments, and variables (cascading delete)."
    )]
    async fn delete_project(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        // Reconcile active_project_id if deleting the active project
        if let Ok(Some(active_id)) = db::get_app_state("active_project_id").await {
            if active_id == p.project_id {
                let projects = db::list_projects().await.unwrap_or_default();
                let fallback = projects.iter().find(|proj| proj.id != p.project_id);
                if let Some(fb) = fallback {
                    let _ = db::set_app_state("active_project_id", &fb.id).await;
                } else {
                    // Last project being deleted — clear active_project_id
                    let _ = db::set_app_state("active_project_id", "").await;
                }
            }
        }
        db::delete_project(&p.project_id).await.map_err(mcp_err)?;
        emit_data_changed(
            "project",
            "deleted",
            Some(&p.project_id),
            Some(&p.project_id),
        );
        text_result(&serde_json::json!({ "deleted": p.project_id }))
    }

    // ---- Collections ----

    #[tool(
        description = "List all collections for a project with request counts, parsed shared headers, path prefix, parent info, and version metadata."
    )]
    async fn list_collections(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let collections = db::list_collections(Some(&p.project_id))
            .await
            .map_err(mcp_err)?;
        let mut result = Vec::new();
        for c in &collections {
            let reqs = db::list_requests(&c.id).await.unwrap_or_default();
            result.push(serde_json::json!({
                "id": c.id,
                "name": c.name,
                "parent_id": c.parent_id,
                "path_prefix": c.path_prefix,
                "description": c.description,
                "shared_headers": serde_json::from_str::<serde_json::Value>(&c.shared_headers).unwrap_or_default(),
                "project_id": c.project_id,
                "request_count": reqs.len(),
                "source_commit_id": c.source_commit_id,
                "version": c.version,
                "sort_order": c.sort_order,
                "created_at": c.created_at,
                "updated_at": c.updated_at,
            }));
        }
        text_result(&serde_json::json!({ "collections": result, "total": result.len() }))
    }

    #[tool(
        description = "Get detailed info about a collection including all its API requests (with fully parsed configs: method, URL, headers, params, body, auth), shared headers, path prefix, and the parent chain from root to this collection."
    )]
    async fn get_collection(
        &self,
        Parameters(p): Parameters<CollectionIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let col = db::collections::get_collection(&p.collection_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Collection {} not found", p.collection_id)))?;

        let reqs = db::list_requests(&col.id).await.unwrap_or_default();
        let enriched_reqs: Vec<serde_json::Value> = reqs.iter().map(enrich_request).collect();

        // Build parent chain
        let mut chain = Vec::new();
        let mut current_parent = col.parent_id.clone();
        while let Some(pid) = current_parent {
            if let Ok(Some(parent)) = db::collections::get_collection(&pid).await {
                chain.push(serde_json::json!({
                    "id": parent.id,
                    "name": parent.name,
                    "path_prefix": parent.path_prefix,
                }));
                current_parent = parent.parent_id;
            } else {
                break;
            }
        }
        chain.reverse();

        text_result(&serde_json::json!({
            "id": col.id,
            "name": col.name,
            "parent_id": col.parent_id,
            "path_prefix": col.path_prefix,
            "description": col.description,
            "shared_headers": serde_json::from_str::<serde_json::Value>(&col.shared_headers).unwrap_or_default(),
            "project_id": col.project_id,
            "source_commit_id": col.source_commit_id,
            "version": col.version,
            "sort_order": col.sort_order,
            "created_at": col.created_at,
            "updated_at": col.updated_at,
            "requests": enriched_reqs,
            "parent_chain": chain,
        }))
    }

    #[tool(
        description = "Create a new collection in a project, optionally nested under a parent. Maps to route groups/middleware. Set path_prefix to match Express routers (e.g. '/api/users'), FastAPI APIRouter prefixes, Go router groups, etc."
    )]
    async fn create_collection(
        &self,
        Parameters(p): Parameters<CreateCollectionParam>,
    ) -> Result<CallToolResult, McpError> {
        let id = uuid::Uuid::new_v4().to_string();
        let col = db::create_collection(
            &id,
            &p.name,
            p.parent_id.as_deref(),
            Some(&p.project_id),
            p.path_prefix.as_deref(),
            p.description.as_deref(),
            p.source_commit_id.as_deref(),
        )
        .await
        .map_err(mcp_err)?;
        emit_data_changed("collection", "created", Some(&id), Some(&p.project_id));
        text_result(&col)
    }

    #[tool(
        description = "Update a collection's name, parent, path prefix, description, shared headers, or sort order."
    )]
    async fn update_collection(
        &self,
        Parameters(p): Parameters<UpdateCollectionParam>,
    ) -> Result<CallToolResult, McpError> {
        let parent_id = p.parent_id.as_ref().map(|o| o.as_deref());
        let path_prefix = p.path_prefix.as_ref().map(|o| o.as_deref());
        let description = p.description.as_ref().map(|o| o.as_deref());
        let source_commit_id = p.source_commit_id.as_ref().map(|o| o.as_deref());

        let col = db::update_collection(
            &p.collection_id,
            p.name.as_deref(),
            parent_id,
            p.sort_order,
            path_prefix,
            description,
            p.shared_headers.as_deref(),
            source_commit_id,
        )
        .await
        .map_err(mcp_err)?;
        emit_data_changed(
            "collection",
            "updated",
            Some(&p.collection_id),
            col.project_id.as_deref(),
        );
        text_result(&col)
    }

    #[tool(
        description = "Delete a collection and all its child collections and requests (cascading delete)."
    )]
    async fn delete_collection(
        &self,
        Parameters(p): Parameters<CollectionIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let col_info = db::get_collection(&p.collection_id).await.ok().flatten();
        let proj_id = col_info.as_ref().and_then(|c| c.project_id.as_deref());
        db::delete_collection(&p.collection_id)
            .await
            .map_err(mcp_err)?;
        emit_data_changed("collection", "deleted", Some(&p.collection_id), proj_id);
        text_result(&serde_json::json!({ "deleted": p.collection_id }))
    }

    // ---- API Requests ----

    #[tool(
        description = "List all API requests in a collection with fully parsed config summaries: method, URL, header count, param count, body type, auth type, and description."
    )]
    async fn list_requests(
        &self,
        Parameters(p): Parameters<CollectionIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let reqs = db::list_requests(&p.collection_id).await.map_err(mcp_err)?;
        let enriched: Vec<serde_json::Value> = reqs.iter().map(enrich_request).collect();
        text_result(&serde_json::json!({ "requests": enriched, "total": enriched.len() }))
    }

    #[tool(
        description = "Get complete details of an API request: fully parsed config (method, URL, all headers, all params, body, auth details, description), collection context (path prefix, shared headers), project info, environment context (resolved host, active variables), the fully resolved URL, effective headers (shared + request + environment + masked auth, editable config may contain secrets), and which {{variables}} are used."
    )]
    async fn get_request(
        &self,
        Parameters(p): Parameters<RequestIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let req = db::get_request(&p.request_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Request {} not found", p.request_id)))?;

        let config: http::types::RequestConfig =
            serde_json::from_str(&req.config).unwrap_or_else(|_| http::types::RequestConfig {
                method: "GET".to_string(),
                url: String::new(),
                headers: Vec::new(),
                params: Vec::new(),
                body: Default::default(),
                auth: Default::default(),
                description: None,
            });

        // Collection context
        let col = if let Some(cid) = req.collection_id.as_deref() {
            db::collections::get_collection(cid).await.unwrap_or(None)
        } else {
            None
        };

        let col_info = col.as_ref().map(|c| {
            serde_json::json!({
                "id": c.id,
                "name": c.name,
                "path_prefix": c.path_prefix,
                "shared_headers": serde_json::from_str::<serde_json::Value>(&c.shared_headers).unwrap_or_default(),
            })
        });

        // Project context
        let project_id = col
            .as_ref()
            .and_then(|c| c.project_id.as_deref())
            .or(req.project_id.as_deref());
        let project_info = if let Some(pid) = project_id {
            let projects = db::list_projects().await.unwrap_or_default();
            projects
                .iter()
                .find(|pr| pr.id == pid)
                .map(|pr| serde_json::json!({ "id": pr.id, "name": pr.name }))
        } else {
            None
        };

        // Resolve URL and variables
        let mut resolved_url = config.url.clone();
        let mut variables_used: Vec<String> = Vec::new();
        let mut variables_resolved: HashMap<String, String> = HashMap::new();

        // Apply collection path prefix
        if let Some(ref c) = col {
            if let Some(ref prefix) = c.path_prefix {
                let prefix = prefix.trim_end_matches('/');
                if !prefix.is_empty() {
                    let path = if resolved_url.starts_with('/') {
                        resolved_url.clone()
                    } else if resolved_url.is_empty() {
                        "/".to_string()
                    } else {
                        format!("/{}", resolved_url)
                    };
                    resolved_url = format!("{}{}", prefix, path);
                }
            }
        }

        let api_path = resolved_url.trim_start_matches('/').to_owned();
        let mut variables = Vec::new();
        // Apply environment host and load variables
        if let Some(pid) = project_id {
            if let Ok(Some(env)) = db::get_active_environment(pid).await {
                if let Some(ref host) = env.host {
                    let host = host.trim_end_matches('/');
                    if !host.is_empty() {
                        let path = if resolved_url.starts_with('/') {
                            resolved_url.clone()
                        } else if resolved_url.is_empty() {
                            String::new()
                        } else {
                            format!("/{}", resolved_url)
                        };
                        resolved_url = format!("{}{}", host, path);
                    }
                }
                variables = db::list_env_variables(&env.id).await.map_err(mcp_err)?;
                for v in variables.iter().filter(|v| v.enabled) {
                    let value = if v.target_location.starts_with("auth-")
                        || v.target_location == "header"
                    {
                        "***".to_owned()
                    } else {
                        v.value.clone()
                    };
                    variables_resolved.insert(v.key.clone(), value);
                }
            }
        }

        // Find {{variable}} references in all config fields
        let auth_header = [
            config.auth.header_name.as_deref().unwrap_or(""),
            config.auth.header_value.as_deref().unwrap_or(""),
        ]
        .concat();
        let all_text = format!(
            "{} {} {} {} {} {} {} {}",
            config.url,
            config
                .headers
                .iter()
                .map(|h| format!("{}{}", h.key, h.value))
                .collect::<Vec<_>>()
                .join(""),
            config
                .params
                .iter()
                .map(|p| format!("{}{}", p.key, p.value))
                .collect::<Vec<_>>()
                .join(""),
            config.body.content,
            config.auth.token.as_deref().unwrap_or(""),
            config.auth.username.as_deref().unwrap_or(""),
            config.auth.password.as_deref().unwrap_or(""),
            auth_header,
        );
        let mut i = 0;
        let bytes = all_text.as_bytes();
        while i < bytes.len().saturating_sub(3) {
            if bytes[i] == b'{' && bytes.get(i + 1) == Some(&b'{') {
                if let Some(end) = all_text[i + 2..].find("}}") {
                    let var_name = &all_text[i + 2..i + 2 + end];
                    if !var_name.is_empty() && !variables_used.contains(&var_name.to_string()) {
                        variables_used.push(var_name.to_string());
                    }
                    i += end + 4;
                    continue;
                }
            }
            i += 1;
        }

        // Build effective headers (shared + request + auth)
        let shared_headers: Vec<http::types::KeyValuePair> = col
            .as_ref()
            .map(|c| serde_json::from_str(&c.shared_headers).unwrap_or_default())
            .unwrap_or_default();

        let effective_headers =
            effective_headers(config.clone(), shared_headers, &variables, &api_path);

        // Parse raw config for model ID fields not in the typed struct
        let raw_config = parse_config(&req.config);

        // Find hooks associated with the variables used by this request
        let mut hooks_associated: Vec<serde_json::Value> = Vec::new();
        for var in &variables {
            if variables_used.contains(&var.key) {
                if let Ok(Some(hook)) = db::find_hook_for_variable(&var.id).await {
                    // Avoid duplicate hook entries
                    if !hooks_associated
                        .iter()
                        .any(|h| h.get("hook_id").and_then(|v| v.as_str()) == Some(&hook.id))
                    {
                        // Look up source request name
                        let source_req = db::get_request(&hook.source_request_id)
                            .await
                            .ok()
                            .flatten();
                        hooks_associated.push(serde_json::json!({
                            "hook_id": hook.id,
                            "source_request_id": hook.source_request_id,
                            "source_request_name": source_req.as_ref().map(|r| r.name.as_str()),
                            "source_request_method": source_req.as_ref().map(|r| {
                                let c = parse_config(&r.config);
                                c.get("method").and_then(|v| v.as_str()).unwrap_or("GET").to_string()
                            }),
                            "selector": hook.selector,
                            "response_location": hook.response_location,
                        }));
                    }
                }
            }
        }

        text_result(&serde_json::json!({
            "id": req.id,
            "name": req.name,
            "collection": col_info,
            "project": project_info,
            "config": {
                "method": config.method,
                "url": config.url,
                "headers": config.headers,
                "params": config.params,
                "body": config.body,
                "auth": config.auth,
                "description": config.description,
                "requestModelId": raw_config.get("requestModelId"),
                "responseModelId": raw_config.get("responseModelId"),
            },
            "resolved": {
                "full_url": resolved_url,
                "effective_headers": effective_headers,
                "variables_used": variables_used,
                "variables_resolved": variables_resolved,
            },
            "hooks_associated": hooks_associated,
            "source_commit_id": req.source_commit_id,
            "version": req.version,
            "sort_order": req.sort_order,
            "created_at": req.created_at,
            "updated_at": req.updated_at,
        }))
    }

    #[tool(
        description = "Create a new API request in a collection. Config.url is the path only (not the host) — host comes from the environment. Use {{param}} for path parameters (e.g. '/users/{{userId}}'). The description field is critical for LLM consumers to understand the endpoint's purpose. Config defaults to GET with empty URL if omitted."
    )]
    async fn create_request(
        &self,
        Parameters(p): Parameters<CreateRequestParam>,
    ) -> Result<CallToolResult, McpError> {
        let id = uuid::Uuid::new_v4().to_string();
        // Resolve project_id from collection
        let col = db::collections::get_collection(&p.collection_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Collection {} not found", p.collection_id)))?;
        let project_id = col
            .project_id
            .as_deref()
            .ok_or_else(|| mcp_err("Collection has no project_id".to_string()))?;
        let req = db::create_request(
            &id,
            Some(&p.collection_id),
            project_id,
            &p.name,
            p.config.as_deref(),
            p.source_commit_id.as_deref(),
        )
        .await
        .map_err(mcp_err)?;
        emit_data_changed("request", "created", Some(&id), Some(project_id));
        text_result(&enrich_request(&req))
    }

    #[tool(
        description = "Update an API request's name, config (as JSON string), collection, or sort order. Only provided fields are changed."
    )]
    async fn update_request(
        &self,
        Parameters(p): Parameters<UpdateRequestParam>,
    ) -> Result<CallToolResult, McpError> {
        // Capture old project_id before update for cross-project move detection
        let old_project_id = if p.collection_id.is_some() {
            db::get_request(&p.request_id)
                .await
                .ok()
                .flatten()
                .and_then(|r| r.project_id)
        } else {
            None
        };

        let source_commit_id = p.source_commit_id.as_ref().map(|o| o.as_deref());
        let req = db::update_request(
            &p.request_id,
            db::UpdateRequestParams {
                name: p.name.as_deref(),
                config: p.config.as_deref(),
                collection_id: p.collection_id.as_deref(),
                sort_order: p.sort_order,
                source_commit_id,
                expected_version: p.expected_version,
                ..Default::default()
            },
        )
        .await
        .map_err(mcp_err)?;

        // Emit for the new project
        emit_data_changed(
            "request",
            "updated",
            Some(&p.request_id),
            req.project_id.as_deref(),
        );

        // If the request moved to a different project, also emit for the old project
        if let Some(ref old_pid) = old_project_id {
            if req.project_id.as_deref() != Some(old_pid.as_str()) {
                emit_data_changed("request", "deleted", Some(&p.request_id), Some(old_pid));
            }
        }

        text_result(&enrich_request(&req))
    }

    #[tool(description = "Delete an API request.")]
    async fn delete_request(
        &self,
        Parameters(p): Parameters<RequestIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let req_info = db::get_request(&p.request_id).await.ok().flatten();
        let proj_id = req_info.as_ref().and_then(|r| r.project_id.as_deref());
        db::delete_request(&p.request_id).await.map_err(mcp_err)?;
        emit_data_changed("request", "deleted", Some(&p.request_id), proj_id);
        text_result(&serde_json::json!({ "deleted": p.request_id }))
    }

    #[tool(
        description = "Duplicate an existing API request within the same collection. The copy gets ' (copy)' appended to its name."
    )]
    async fn duplicate_request(
        &self,
        Parameters(p): Parameters<RequestIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let new_id = uuid::Uuid::new_v4().to_string();
        let req = db::duplicate_request(&p.request_id, &new_id)
            .await
            .map_err(mcp_err)?;
        emit_data_changed(
            "request",
            "created",
            Some(&new_id),
            req.project_id.as_deref(),
        );
        text_result(&enrich_request(&req))
    }

    // ---- Environments ----

    #[tool(
        description = "List all environments for a project with host URL, active status, variable counts, and version metadata."
    )]
    async fn list_environments(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let envs = db::list_environments(Some(&p.project_id))
            .await
            .map_err(mcp_err)?;
        let mut result = Vec::new();
        for e in &envs {
            let vars = db::list_env_variables(&e.id).await.unwrap_or_default();
            let enabled_count = vars.iter().filter(|v| v.enabled).count();
            result.push(serde_json::json!({
                "id": e.id,
                "name": e.name,
                "host": e.host,
                "is_active": e.is_active,
                "sort_order": e.sort_order,
                "variable_count": vars.len(),
                "enabled_variable_count": enabled_count,
                "version": e.version,
                "created_at": e.created_at,
                "updated_at": e.updated_at,
            }));
        }
        text_result(&serde_json::json!({ "environments": result, "total": result.len() }))
    }

    #[tool(
        description = "Get detailed information about an environment including all its variables (keys, values, enabled status)."
    )]
    async fn get_environment(
        &self,
        Parameters(p): Parameters<EnvironmentIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let envs = db::list_environments(None).await.map_err(mcp_err)?;
        let env = envs
            .iter()
            .find(|e| e.id == p.environment_id)
            .ok_or_else(|| mcp_err(format!("Environment {} not found", p.environment_id)))?;

        let vars = db::list_env_variables(&env.id).await.map_err(mcp_err)?;

        text_result(&serde_json::json!({
            "id": env.id,
            "name": env.name,
            "host": env.host,
            "is_active": env.is_active,
            "project_id": env.project_id,
            "sort_order": env.sort_order,
            "version": env.version,
            "created_at": env.created_at,
            "updated_at": env.updated_at,
            "variables": vars,
        }))
    }

    #[tool(description = "Create a new environment in a project with an optional base host URL.")]
    async fn create_environment(
        &self,
        Parameters(p): Parameters<CreateEnvironmentParam>,
    ) -> Result<CallToolResult, McpError> {
        let id = uuid::Uuid::new_v4().to_string();
        let env = db::create_environment(&id, &p.name, Some(&p.project_id), p.host.as_deref())
            .await
            .map_err(mcp_err)?;
        emit_data_changed("environment", "created", Some(&id), Some(&p.project_id));
        text_result(&env)
    }

    #[tool(description = "Update an environment's name or host URL.")]
    async fn update_environment(
        &self,
        Parameters(p): Parameters<UpdateEnvironmentParam>,
    ) -> Result<CallToolResult, McpError> {
        let host = p.host.as_ref().map(|o| o.as_deref());
        let env = db::update_environment(&p.environment_id, p.name.as_deref(), host)
            .await
            .map_err(mcp_err)?;
        emit_data_changed(
            "environment",
            "updated",
            Some(&p.environment_id),
            env.project_id.as_deref(),
        );
        text_result(&env)
    }

    #[tool(description = "Delete an environment and all its variables.")]
    async fn delete_environment(
        &self,
        Parameters(p): Parameters<EnvironmentIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let envs = db::list_environments(None).await.unwrap_or_default();
        let env_proj_id = envs
            .iter()
            .find(|e| e.id == p.environment_id)
            .and_then(|e| e.project_id.as_deref())
            .map(|s| s.to_string());
        db::delete_environment(&p.environment_id)
            .await
            .map_err(mcp_err)?;
        emit_data_changed(
            "environment",
            "deleted",
            Some(&p.environment_id),
            env_proj_id.as_deref(),
        );
        text_result(&serde_json::json!({ "deleted": p.environment_id }))
    }

    #[tool(
        description = "Set an environment as the active environment for its project. Only one environment can be active per project; all others are deactivated."
    )]
    async fn set_active_environment(
        &self,
        Parameters(p): Parameters<SetActiveEnvParam>,
    ) -> Result<CallToolResult, McpError> {
        db::set_active_environment(&p.environment_id, &p.project_id)
            .await
            .map_err(mcp_err)?;
        emit_data_changed(
            "environment",
            "updated",
            Some(&p.environment_id),
            Some(&p.project_id),
        );
        text_result(&serde_json::json!({
            "activated": p.environment_id,
            "project_id": p.project_id,
        }))
    }

    // ---- Environment Variables ----

    #[tool(
        description = "List all variables for an environment with their keys, values, and enabled status."
    )]
    async fn list_env_variables(
        &self,
        Parameters(p): Parameters<EnvironmentIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let vars = db::list_env_variables(&p.environment_id)
            .await
            .map_err(mcp_err)?;
        text_result(&serde_json::json!({ "variables": vars, "total": vars.len() }))
    }

    #[tool(
        description = "Set variables for an environment using upsert-by-key. Variables with matching keys are updated (preserving their IDs and hook target associations). New keys are inserted. Existing keys not in the input are deleted. Returns the full variable records with their stable IDs."
    )]
    async fn set_env_variables(
        &self,
        Parameters(p): Parameters<SetEnvVarsParam>,
    ) -> Result<CallToolResult, McpError> {
        let envs = db::list_environments(None).await.unwrap_or_default();
        let env_proj_id = envs
            .iter()
            .find(|e| e.id == p.environment_id)
            .and_then(|e| e.project_id.as_deref())
            .map(|s| s.to_string());
        let variables: Vec<db::EnvVariableTuple> = p
            .variables
            .iter()
            .map(|v| {
                (
                    uuid::Uuid::new_v4().to_string(),
                    v.key.clone(),
                    v.value.clone(),
                    v.enabled,
                    v.match_paths.clone(),
                    v.target_location.clone(),
                    v.expires_at,
                    v.priority,
                )
            })
            .collect();
        let count = variables.len();
        db::set_env_variables(&p.environment_id, variables)
            .await
            .map_err(mcp_err)?;

        // Return full variable records with their stable IDs
        let full_vars = db::list_env_variables(&p.environment_id)
            .await
            .map_err(mcp_err)?;

        emit_data_changed(
            "environment",
            "updated",
            Some(&p.environment_id),
            env_proj_id.as_deref(),
        );
        text_result(&serde_json::json!({
            "environment_id": p.environment_id,
            "variables_set": count,
            "variables": full_vars,
        }))
    }

    // ---- Environment Variable Updates ----

    #[tool(
        description = "Update a single environment variable's value, match_paths, target_location, expires_at, priority, or enabled status. Only provided fields are changed. Use this for surgical updates to individual variables — especially useful for hooks that need to update a variable's value and expiration without replacing the entire variable set."
    )]
    async fn update_variable(
        &self,
        Parameters(p): Parameters<UpdateVariableParam>,
    ) -> Result<CallToolResult, McpError> {
        let expires_at = p.expires_at.as_ref().map(|o| *o);
        let var = db::update_env_variable(
            &p.variable_id,
            p.value.as_deref(),
            p.match_paths.as_deref(),
            p.target_location.as_deref(),
            expires_at,
            p.priority,
            p.enabled,
        )
        .await
        .map_err(mcp_err)?;

        // Emit data-changed for the environment
        let envs = db::list_environments(None).await.unwrap_or_default();
        let env_proj_id = envs
            .iter()
            .find(|e| e.id == var.environment_id)
            .and_then(|e| e.project_id.as_deref())
            .map(|s| s.to_string());
        emit_data_changed(
            "environment",
            "updated",
            Some(&var.environment_id),
            env_proj_id.as_deref(),
        );

        text_result(&var)
    }

    // ---- Hooks (Auto-Extraction) ----

    #[tool(
        description = "Create a hook that auto-extracts values from HTTP responses into environment variables. When the source request is executed, the hook reads a value from the response (body via JSONPath or header by name), applies a template, and writes it to one or more target variables. This enables auth token chains (e.g., login response → Bearer token variable) and data pipelines (e.g., create resource → capture ID). The environment_id, source_request_id, and all target_variable_ids must belong to the same project."
    )]
    async fn create_hook(
        &self,
        Parameters(p): Parameters<CreateHookParam>,
    ) -> Result<CallToolResult, McpError> {
        // Ownership validation: verify all entities belong to the same project
        let envs = db::list_environments(None).await.map_err(mcp_err)?;
        let env = envs
            .iter()
            .find(|e| e.id == p.environment_id)
            .ok_or_else(|| mcp_err(format!("Environment {} not found", p.environment_id)))?;
        let env_project_id = env
            .project_id
            .as_deref()
            .ok_or_else(|| mcp_err("Environment has no project_id"))?;

        // Validate source request belongs to same project
        let source_req = db::get_request(&p.source_request_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Source request {} not found", p.source_request_id)))?;
        if source_req.project_id.as_deref() != Some(env_project_id) {
            return Err(mcp_err(format!(
                "Source request {} belongs to a different project than environment {}",
                p.source_request_id, p.environment_id
            )));
        }

        // Validate all target variables belong to this environment
        let env_vars = db::list_env_variables(&p.environment_id)
            .await
            .map_err(mcp_err)?;
        let env_var_ids: std::collections::HashSet<&str> =
            env_vars.iter().map(|v| v.id.as_str()).collect();
        for var_id in &p.target_variable_ids {
            if !env_var_ids.contains(var_id.as_str()) {
                return Err(mcp_err(format!(
                    "Target variable {} does not belong to environment {}",
                    var_id, p.environment_id
                )));
            }
        }

        // Validate response_location
        if p.response_location != "body" && p.response_location != "header" {
            return Err(mcp_err("response_location must be 'body' or 'header'"));
        }

        let id = uuid::Uuid::new_v4().to_string();
        let hook = db::create_hook(
            &id,
            &p.environment_id,
            &p.source_request_id,
            &p.response_location,
            &p.selector,
            &p.value_template,
            p.expires_in,
            &p.array_strategy,
            &p.target_variable_ids,
        )
        .await
        .map_err(mcp_err)?;

        // Build enriched response with target variable keys
        let target_details: Vec<serde_json::Value> = p
            .target_variable_ids
            .iter()
            .filter_map(|vid| env_vars.iter().find(|v| v.id == *vid))
            .map(|v| serde_json::json!({"variable_id": v.id, "key": v.key}))
            .collect();

        emit_data_changed(
            "environment",
            "updated",
            Some(&p.environment_id),
            Some(env_project_id),
        );

        text_result(&serde_json::json!({
            "hook": hook,
            "target_variables": target_details,
            "source_request_name": source_req.name,
        }))
    }

    #[tool(
        description = "List all hooks for an environment, enriched with target variable IDs/keys and source request name/method. Use this to understand the full hook topology for an environment."
    )]
    async fn list_hooks(
        &self,
        Parameters(p): Parameters<EnvironmentIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let hooks = db::list_hooks(&p.environment_id).await.map_err(mcp_err)?;

        // Batch-load all targets for these hooks
        let mut all_targets: HashMap<String, Vec<db::EnvHookTarget>> = HashMap::new();
        for hook in &hooks {
            let targets = db::list_hook_targets(&hook.id).await.unwrap_or_default();
            all_targets.insert(hook.id.clone(), targets);
        }

        // Batch-load variable keys for all target variable IDs
        let env_vars = db::list_env_variables(&p.environment_id)
            .await
            .unwrap_or_default();
        let var_key_map: HashMap<&str, &str> = env_vars
            .iter()
            .map(|v| (v.id.as_str(), v.key.as_str()))
            .collect();

        let mut result = Vec::new();
        for hook in &hooks {
            let targets = all_targets.get(&hook.id).cloned().unwrap_or_default();
            let target_details: Vec<serde_json::Value> = targets
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "variable_id": t.variable_id,
                        "key": var_key_map.get(t.variable_id.as_str()).unwrap_or(&""),
                    })
                })
                .collect();

            // Look up source request info
            let source_req = db::get_request(&hook.source_request_id)
                .await
                .ok()
                .flatten();
            let source_method = source_req.as_ref().map(|r| {
                let c = parse_config(&r.config);
                c.get("method")
                    .and_then(|v| v.as_str())
                    .unwrap_or("GET")
                    .to_string()
            });

            result.push(serde_json::json!({
                "id": hook.id,
                "environment_id": hook.environment_id,
                "source_request_id": hook.source_request_id,
                "source_request_name": source_req.as_ref().map(|r| r.name.as_str()),
                "source_request_method": source_method,
                "response_location": hook.response_location,
                "selector": hook.selector,
                "value_template": hook.value_template,
                "expires_in": hook.expires_in,
                "array_strategy": hook.array_strategy,
                "enabled": hook.enabled,
                "last_executed_at": hook.last_executed_at,
                "target_variables": target_details,
                "created_at": hook.created_at,
                "updated_at": hook.updated_at,
            }));
        }

        text_result(&serde_json::json!({ "hooks": result, "total": result.len() }))
    }

    #[tool(
        description = "Get detailed info about a single hook by its ID, enriched with target variable keys and source request details."
    )]
    async fn get_hook(
        &self,
        Parameters(p): Parameters<HookIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let hook = db::get_hook_by_id(&p.hook_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Hook {} not found", p.hook_id)))?;

        let targets = db::list_hook_targets(&hook.id).await.map_err(mcp_err)?;

        // Load variable keys
        let env_vars = db::list_env_variables(&hook.environment_id)
            .await
            .unwrap_or_default();
        let var_key_map: HashMap<&str, &str> = env_vars
            .iter()
            .map(|v| (v.id.as_str(), v.key.as_str()))
            .collect();

        let target_details: Vec<serde_json::Value> = targets
            .iter()
            .map(|t| {
                serde_json::json!({
                    "variable_id": t.variable_id,
                    "key": var_key_map.get(t.variable_id.as_str()).unwrap_or(&""),
                })
            })
            .collect();

        // Source request info
        let source_req = db::get_request(&hook.source_request_id)
            .await
            .ok()
            .flatten();
        let source_method = source_req.as_ref().map(|r| {
            let c = parse_config(&r.config);
            c.get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET")
                .to_string()
        });

        text_result(&serde_json::json!({
            "id": hook.id,
            "environment_id": hook.environment_id,
            "source_request_id": hook.source_request_id,
            "source_request_name": source_req.as_ref().map(|r| r.name.as_str()),
            "source_request_method": source_method,
            "response_location": hook.response_location,
            "selector": hook.selector,
            "value_template": hook.value_template,
            "expires_in": hook.expires_in,
            "array_strategy": hook.array_strategy,
            "enabled": hook.enabled,
            "last_executed_at": hook.last_executed_at,
            "target_variables": target_details,
            "created_at": hook.created_at,
            "updated_at": hook.updated_at,
        }))
    }

    #[tool(
        description = "Update a hook's source request, selector, template, expiration, array strategy, enabled status, or target variables. Only provided fields are changed. Target variable IDs, if provided, replace all existing targets (must belong to the same project)."
    )]
    async fn update_hook(
        &self,
        Parameters(p): Parameters<UpdateHookParam>,
    ) -> Result<CallToolResult, McpError> {
        // Load existing hook to get environment_id for validation
        let existing = db::get_hook_by_id(&p.hook_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Hook {} not found", p.hook_id)))?;

        let envs = db::list_environments(None).await.map_err(mcp_err)?;
        let env = envs
            .iter()
            .find(|e| e.id == existing.environment_id)
            .ok_or_else(|| mcp_err(format!("Environment {} not found", existing.environment_id)))?;
        let env_project_id = env
            .project_id
            .as_deref()
            .ok_or_else(|| mcp_err("Environment has no project_id"))?;

        // Validate new source_request_id if provided
        if let Some(ref new_src_id) = p.source_request_id {
            let src_req = db::get_request(new_src_id)
                .await
                .map_err(mcp_err)?
                .ok_or_else(|| mcp_err(format!("Source request {} not found", new_src_id)))?;
            if src_req.project_id.as_deref() != Some(env_project_id) {
                return Err(mcp_err(format!(
                    "Source request {} belongs to a different project",
                    new_src_id
                )));
            }
        }

        // Validate new target_variable_ids if provided
        if let Some(ref new_var_ids) = p.target_variable_ids {
            let env_vars = db::list_env_variables(&existing.environment_id)
                .await
                .map_err(mcp_err)?;
            let env_var_ids: std::collections::HashSet<&str> =
                env_vars.iter().map(|v| v.id.as_str()).collect();
            for var_id in new_var_ids {
                if !env_var_ids.contains(var_id.as_str()) {
                    return Err(mcp_err(format!(
                        "Target variable {} does not belong to environment {}",
                        var_id, existing.environment_id
                    )));
                }
            }
        }

        // Validate response_location if provided
        if let Some(ref loc) = p.response_location {
            if loc != "body" && loc != "header" {
                return Err(mcp_err("response_location must be 'body' or 'header'"));
            }
        }

        let target_ids_ref = p.target_variable_ids.as_deref();

        let hook = db::update_hook(
            &p.hook_id,
            p.source_request_id.as_deref(),
            p.response_location.as_deref(),
            p.selector.as_deref(),
            p.value_template.as_deref(),
            p.expires_in,
            p.array_strategy.as_deref(),
            p.enabled,
            target_ids_ref,
        )
        .await
        .map_err(mcp_err)?;

        emit_data_changed(
            "environment",
            "updated",
            Some(&existing.environment_id),
            Some(env_project_id),
        );

        // Return enriched hook
        let targets = db::list_hook_targets(&hook.id).await.unwrap_or_default();
        let env_vars = db::list_env_variables(&existing.environment_id)
            .await
            .unwrap_or_default();
        let var_key_map: HashMap<&str, &str> = env_vars
            .iter()
            .map(|v| (v.id.as_str(), v.key.as_str()))
            .collect();
        let target_details: Vec<serde_json::Value> = targets
            .iter()
            .map(|t| {
                serde_json::json!({
                    "variable_id": t.variable_id,
                    "key": var_key_map.get(t.variable_id.as_str()).unwrap_or(&""),
                })
            })
            .collect();

        text_result(&serde_json::json!({
            "hook": hook,
            "target_variables": target_details,
        }))
    }

    #[tool(
        description = "Delete a hook by its ID. This removes the hook and all its target associations (via CASCADE). The target variables themselves are not deleted."
    )]
    async fn delete_hook(
        &self,
        Parameters(p): Parameters<HookIdParam>,
    ) -> Result<CallToolResult, McpError> {
        // Load hook info before deletion for the response
        let hook = db::get_hook_by_id(&p.hook_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Hook {} not found", p.hook_id)))?;

        let envs = db::list_environments(None).await.unwrap_or_default();
        let env_proj_id = envs
            .iter()
            .find(|e| e.id == hook.environment_id)
            .and_then(|e| e.project_id.as_deref())
            .map(|s| s.to_string());

        db::delete_hook(&p.hook_id).await.map_err(mcp_err)?;

        emit_data_changed(
            "environment",
            "updated",
            Some(&hook.environment_id),
            env_proj_id.as_deref(),
        );

        text_result(&serde_json::json!({
            "deleted": p.hook_id,
            "environment_id": hook.environment_id,
            "source_request_id": hook.source_request_id,
            "selector": hook.selector,
        }))
    }

    // ---- Data Models ----

    #[tool(description = "List all data models for a project with field counts and descriptions.")]
    async fn list_models(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let models = db::models::list_models(&p.project_id)
            .await
            .map_err(mcp_err)?;
        let result: Vec<serde_json::Value> = models
            .iter()
            .map(|m| {
                let fields: Vec<serde_json::Value> =
                    serde_json::from_str(&m.fields).unwrap_or_default();
                serde_json::json!({
                    "id": m.id,
                    "project_id": m.project_id,
                    "name": m.name,
                    "description": m.description,
                    "field_count": fields.len(),
                    "sort_order": m.sort_order,
                    "version": m.version,
                    "created_at": m.created_at,
                    "updated_at": m.updated_at,
                })
            })
            .collect();
        text_result(&serde_json::json!({ "models": result, "total": result.len() }))
    }

    #[tool(
        description = "Get detailed info about a data model including all parsed fields with their types, descriptions, required status, examples, and model references."
    )]
    async fn get_model(
        &self,
        Parameters(p): Parameters<ModelIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let model = db::models::get_model(&p.model_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Model {} not found", p.model_id)))?;

        let fields: Vec<serde_json::Value> =
            serde_json::from_str(&model.fields).unwrap_or_default();

        text_result(&serde_json::json!({
            "id": model.id,
            "project_id": model.project_id,
            "name": model.name,
            "description": model.description,
            "fields": fields,
            "field_count": fields.len(),
            "sort_order": model.sort_order,
            "version": model.version,
            "created_at": model.created_at,
            "updated_at": model.updated_at,
        }))
    }

    #[tool(
        description = "Create a new data model in a project with a name, optional description, and optional field definitions."
    )]
    async fn create_model(
        &self,
        Parameters(p): Parameters<CreateModelParam>,
    ) -> Result<CallToolResult, McpError> {
        if let Some(ref fields_json) = p.fields {
            db::models::validate_model_refs(&p.project_id, fields_json)
                .await
                .map_err(mcp_err)?;
        }

        // Validate parent/mixin references exist in same project
        if let Some(ref parent_id) = p.parent_model_id {
            let parent_exists = db::models::get_model(parent_id)
                .await
                .map_err(mcp_err)?
                .map(|m| m.project_id == p.project_id)
                .unwrap_or(false);
            if !parent_exists {
                return Err(mcp_err(format!(
                    "parent_model_id '{}' does not exist in project '{}'",
                    parent_id, p.project_id
                )));
            }
        }
        if let Some(ref mixin_json) = p.mixin_model_ids {
            let mixin_ids: Vec<String> = serde_json::from_str(mixin_json)
                .map_err(|e| mcp_err(format!("Invalid mixin_model_ids JSON: {}", e)))?;
            for mixin_id in &mixin_ids {
                let mixin_exists = db::models::get_model(mixin_id)
                    .await
                    .map_err(mcp_err)?
                    .map(|m| m.project_id == p.project_id)
                    .unwrap_or(false);
                if !mixin_exists {
                    return Err(mcp_err(format!(
                        "mixin_model_id '{}' does not exist in project '{}'",
                        mixin_id, p.project_id
                    )));
                }
            }
        }

        let id = uuid::Uuid::new_v4().to_string();
        let model = db::models::create_model(
            &id,
            &p.project_id,
            &p.name,
            p.description.as_deref(),
            p.fields.as_deref(),
            p.parent_model_id.as_deref(),
            p.mixin_model_ids.as_deref(),
            None,
            None,
        )
        .await
        .map_err(mcp_err)?;

        emit_data_changed("model", "created", Some(&id), Some(&p.project_id));

        let fields: Vec<serde_json::Value> =
            serde_json::from_str(&model.fields).unwrap_or_default();

        text_result(&serde_json::json!({
            "id": model.id,
            "project_id": model.project_id,
            "name": model.name,
            "description": model.description,
            "parent_model_id": model.parent_model_id,
            "mixin_model_ids": serde_json::from_str::<serde_json::Value>(&model.mixin_model_ids).unwrap_or_default(),
            "fields": fields,
            "field_count": fields.len(),
            "sort_order": model.sort_order,
            "version": model.version,
            "created_at": model.created_at,
            "updated_at": model.updated_at,
        }))
    }

    #[tool(description = "Update a data model's name, description, fields, or sort order.")]
    async fn update_model(
        &self,
        Parameters(p): Parameters<UpdateModelParam>,
    ) -> Result<CallToolResult, McpError> {
        if let Some(ref fields_json) = p.fields {
            // Retrieve project_id for ref validation
            let existing = db::models::get_model(&p.model_id)
                .await
                .map_err(mcp_err)?
                .ok_or_else(|| mcp_err(format!("Model {} not found", p.model_id)))?;
            db::models::validate_model_refs(&existing.project_id, fields_json)
                .await
                .map_err(mcp_err)?;
        }

        let desc = p.description.as_ref().map(|o| o.as_deref());
        let model = db::models::update_model(
            &p.model_id,
            p.name.as_deref(),
            desc,
            p.fields.as_deref(),
            p.sort_order,
            None,
            None,
        )
        .await
        .map_err(mcp_err)?;

        emit_data_changed(
            "model",
            "updated",
            Some(&p.model_id),
            Some(&model.project_id),
        );

        let fields: Vec<serde_json::Value> =
            serde_json::from_str(&model.fields).unwrap_or_default();

        text_result(&serde_json::json!({
            "id": model.id,
            "project_id": model.project_id,
            "name": model.name,
            "description": model.description,
            "fields": fields,
            "field_count": fields.len(),
            "sort_order": model.sort_order,
            "version": model.version,
            "created_at": model.created_at,
            "updated_at": model.updated_at,
        }))
    }

    #[tool(
        description = "Delete a data model. References to this model in other models' fields will be automatically cleared."
    )]
    async fn delete_model(
        &self,
        Parameters(p): Parameters<ModelIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let model_info = db::models::get_model(&p.model_id).await.ok().flatten();
        let proj_id = model_info.as_ref().map(|m| m.project_id.as_str());
        db::models::delete_model(&p.model_id)
            .await
            .map_err(mcp_err)?;
        emit_data_changed("model", "deleted", Some(&p.model_id), proj_id);
        emit_data_changed("request", "updated", None, proj_id);
        text_result(&serde_json::json!({ "deleted": p.model_id }))
    }

    #[tool(
        description = "Generate a sample JSON request body from a data model's field definitions. Uses example values when available, with recursive model reference expansion."
    )]
    async fn generate_body_from_model(
        &self,
        Parameters(p): Parameters<ModelIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let model = db::models::get_model(&p.model_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Model {} not found", p.model_id)))?;

        // Load all sibling models for ref expansion
        let all_models = db::models::list_models(&model.project_id)
            .await
            .unwrap_or_default();

        fn build_sample(
            fields_json: &str,
            all_models: &[db::models::DataModel],
            visited: &mut std::collections::HashSet<String>,
            depth: u8,
        ) -> serde_json::Value {
            if depth > 5 {
                return serde_json::json!({});
            }
            let fields: Vec<serde_json::Value> =
                serde_json::from_str(fields_json).unwrap_or_default();
            let mut obj = serde_json::Map::new();
            for field in &fields {
                let name = field.get("name").and_then(|v| v.as_str()).unwrap_or("");
                if name.is_empty() {
                    continue;
                }
                let field_type = field
                    .get("field_type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("string");
                let example = field.get("example").and_then(|v| v.as_str());
                let ref_model_id = field
                    .get("ref_model_id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty());

                let value = if let Some(ref_id) = ref_model_id {
                    let raw = if visited.contains(ref_id) {
                        serde_json::json!(null)
                    } else if let Some(ref_model) = all_models.iter().find(|m| m.id == ref_id) {
                        visited.insert(ref_id.to_string());
                        let v = build_sample(&ref_model.fields, all_models, visited, depth + 1);
                        visited.remove(ref_id);
                        v
                    } else {
                        serde_json::json!({})
                    };
                    if field_type == "array" {
                        serde_json::json!([raw])
                    } else {
                        raw
                    }
                } else if let Some(ex) = example {
                    // Try to parse as JSON value first; fall back to string
                    serde_json::from_str(ex)
                        .unwrap_or_else(|_| serde_json::Value::String(ex.to_string()))
                } else {
                    match field_type {
                        "string" => serde_json::json!(""),
                        "number" | "integer" => serde_json::json!(0),
                        "boolean" => serde_json::json!(false),
                        "array" => serde_json::json!([]),
                        "object" => serde_json::json!({}),
                        _ => serde_json::json!(null),
                    }
                };
                obj.insert(name.to_string(), value);
            }
            serde_json::Value::Object(obj)
        }

        let mut visited = std::collections::HashSet::new();
        visited.insert(model.id.clone());
        let sample = build_sample(&model.fields, &all_models, &mut visited, 0);
        let pretty = serde_json::to_string_pretty(&sample).unwrap_or_else(|_| "{}".to_string());

        text_result(&serde_json::json!({
            "model_id": model.id,
            "model_name": model.name,
            "sample_body": pretty,
        }))
    }

    #[tool(
        description = "Validate a JSON response body against a data model's field definitions. Checks required fields and basic type matching."
    )]
    async fn validate_response_against_model(
        &self,
        Parameters(p): Parameters<ValidateResponseParam>,
    ) -> Result<CallToolResult, McpError> {
        let model = db::models::get_model(&p.model_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Model {} not found", p.model_id)))?;

        let fields: Vec<serde_json::Value> =
            serde_json::from_str(&model.fields).unwrap_or_default();

        let response: serde_json::Value = serde_json::from_str(&p.response_body)
            .map_err(|e| mcp_err(format!("Invalid JSON response body: {}", e)))?;

        let response_obj = response.as_object();

        let mut results: Vec<serde_json::Value> = Vec::new();
        let mut valid_count = 0usize;
        let mut missing_count = 0usize;
        let mut mismatch_count = 0usize;

        for field in &fields {
            let name = match field.get("name").and_then(|v| v.as_str()) {
                Some(n) if !n.is_empty() => n,
                _ => continue,
            };
            let expected_type = field
                .get("field_type")
                .and_then(|v| v.as_str())
                .unwrap_or("string");
            let required = field
                .get("required")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let actual_value = response_obj.and_then(|obj| obj.get(name));

            let (status, actual_type) = match actual_value {
                None => {
                    if required {
                        missing_count += 1;
                        ("missing", "absent")
                    } else {
                        // optional and absent — treat as valid
                        valid_count += 1;
                        ("valid", "absent")
                    }
                }
                Some(v) => {
                    let actual = match v {
                        serde_json::Value::String(_) => "string",
                        serde_json::Value::Number(n) => {
                            if n.is_f64() {
                                "number"
                            } else {
                                "integer"
                            }
                        }
                        serde_json::Value::Bool(_) => "boolean",
                        serde_json::Value::Array(_) => "array",
                        serde_json::Value::Object(_) => "object",
                        serde_json::Value::Null => "null",
                    };
                    // Loose type matching: integer satisfies number
                    let matches = actual == expected_type
                        || (expected_type == "number" && actual == "integer")
                        || (expected_type == "integer" && actual == "number");
                    if matches {
                        valid_count += 1;
                        ("valid", actual)
                    } else {
                        mismatch_count += 1;
                        ("type_mismatch", actual)
                    }
                }
            };

            results.push(serde_json::json!({
                "field": name,
                "expected_type": expected_type,
                "actual_type": actual_type,
                "required": required,
                "status": status,
            }));
        }

        text_result(&serde_json::json!({
            "model_id": model.id,
            "model_name": model.name,
            "is_valid": missing_count == 0 && mismatch_count == 0,
            "summary": {
                "valid": valid_count,
                "missing": missing_count,
                "type_mismatch": mismatch_count,
                "total_fields": results.len(),
            },
            "fields": results,
        }))
    }

    // ---- Model Relations ----

    #[tool(
        description = "Get a relationship graph of all data models in a project. Returns nodes (models) and edges (inheritance, mixin, field references). Use this to understand how models relate to each other."
    )]
    async fn get_model_relations(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let graph = mcp_relations::get_model_relations(&p.project_id)
            .await
            .map_err(mcp_err)?;
        text_result(&serde_json::json!(graph))
    }

    #[tool(
        description = "Get the inheritance hierarchy for a specific model: parent chain (ancestors), children (descendants), and mixin relationships. DAG-aware — mixins are returned as separate edges, not flattened into the tree."
    )]
    async fn get_model_hierarchy(
        &self,
        Parameters(p): Parameters<ModelIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let hierarchy = mcp_relations::get_model_hierarchy(&p.model_id)
            .await
            .map_err(mcp_err)?;
        text_result(&serde_json::json!(hierarchy))
    }

    #[tool(
        description = "Generate a Mermaid class diagram showing all model relationships in a project. Returns a Mermaid classDiagram string that LLMs and markdown renderers can display directly. Shows inheritance (<|--), mixin (<|..), and field reference (-->) relationships."
    )]
    async fn get_model_diagram(
        &self,
        Parameters(p): Parameters<GetModelDiagramParam>,
    ) -> Result<CallToolResult, McpError> {
        let diagram = mcp_relations::generate_mermaid_diagram(&p.project_id)
            .await
            .map_err(mcp_err)?;
        Ok(CallToolResult::success(vec![Content::text(diagram)]))
    }

    // ---- Model-Request Linking ----

    #[tool(
        description = "Set requestModelId or responseModelId on a request's config. Links a data model to a request so the model's schema documents the request or response shape. The model must belong to the same project as the request."
    )]
    async fn link_model_to_request(
        &self,
        Parameters(p): Parameters<LinkModelParam>,
    ) -> Result<CallToolResult, McpError> {
        let config_key = match p.model_type.as_str() {
            "request" => "requestModelId",
            "response" => "responseModelId",
            _ => return Err(mcp_err("model_type must be 'request' or 'response'")),
        };

        let req = db::get_request(&p.request_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Request {} not found", p.request_id)))?;

        // Validate model exists and belongs to the same project
        let model = db::models::get_model(&p.model_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Model {} not found", p.model_id)))?;

        // Validate model belongs to same project as request
        if let Some(ref req_project_id) = req.project_id {
            if req_project_id != &model.project_id {
                return Err(mcp_err(format!(
                    "Model '{}' belongs to project '{}' but request belongs to project '{}'",
                    p.model_id, model.project_id, req_project_id
                )));
            }
        }

        let mut config: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&req.config)
                .map_err(|_| mcp_err("Invalid request config object"))?;
        config.insert(
            config_key.into(),
            serde_json::Value::String(p.model_id.clone()),
        );

        let config_str =
            serde_json::to_string(&config).map_err(|e| mcp_err(format!("JSON error: {}", e)))?;

        let updated_req = db::update_request(
            &p.request_id,
            db::UpdateRequestParams {
                config: Some(&config_str),
                expected_version: Some(req.version),
                ..Default::default()
            },
        )
        .await
        .map_err(mcp_err)?;
        emit_data_changed(
            "request",
            "updated",
            Some(&p.request_id),
            updated_req.project_id.as_deref(),
        );

        text_result(&serde_json::json!({
            "request_id": p.request_id,
            "model_type": p.model_type,
            "model_id": p.model_id,
            "model_name": model.name,
        }))
    }

    #[tool(
        description = "Remove a requestModelId or responseModelId link from a request's config."
    )]
    async fn unlink_model_from_request(
        &self,
        Parameters(p): Parameters<UnlinkModelParam>,
    ) -> Result<CallToolResult, McpError> {
        let config_key = match p.model_type.as_str() {
            "request" => "requestModelId",
            "response" => "responseModelId",
            _ => return Err(mcp_err("model_type must be 'request' or 'response'")),
        };

        let req = db::get_request(&p.request_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Request {} not found", p.request_id)))?;

        let mut config: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&req.config)
                .map_err(|_| mcp_err("Invalid request config object"))?;
        config.remove(config_key);

        let config_str =
            serde_json::to_string(&config).map_err(|e| mcp_err(format!("JSON error: {}", e)))?;

        let updated_req = db::update_request(
            &p.request_id,
            db::UpdateRequestParams {
                config: Some(&config_str),
                expected_version: Some(req.version),
                ..Default::default()
            },
        )
        .await
        .map_err(mcp_err)?;
        emit_data_changed(
            "request",
            "updated",
            Some(&p.request_id),
            updated_req.project_id.as_deref(),
        );

        text_result(&serde_json::json!({
            "request_id": p.request_id,
            "model_type": p.model_type,
            "unlinked": true,
        }))
    }

    #[tool(
        description = "Get both linked models (request and response) for a request, with resolved fields including inherited and mixin fields. Returns null for unlinked slots."
    )]
    async fn get_request_models(
        &self,
        Parameters(p): Parameters<RequestIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let req = db::get_request(&p.request_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Request {} not found", p.request_id)))?;

        let config: serde_json::Value =
            serde_json::from_str(&req.config).unwrap_or_else(|_| serde_json::json!({}));

        let request_model_id = config
            .get("requestModelId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty());
        let response_model_id = config
            .get("responseModelId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty());

        async fn resolve_model_with_fields(model_id: &str) -> Option<serde_json::Value> {
            let model = db::models::get_model(model_id).await.ok()??;
            let fields = commands::resolve_model_fields(model_id.to_string())
                .await
                .ok()?;
            let field_values: Vec<serde_json::Value> = fields
                .iter()
                .map(|f| {
                    serde_json::json!({
                        "name": f.name,
                        "field_type": f.field_type,
                        "description": f.description,
                        "required": f.required,
                        "example": f.example,
                        "ref_model_id": f.ref_model_id,
                        "origin": f.origin,
                        "origin_model_id": f.origin_model_id,
                        "origin_model_name": f.origin_model_name,
                        "overridden": f.overridden,
                    })
                })
                .collect();
            Some(serde_json::json!({
                "id": model.id,
                "name": model.name,
                "description": model.description,
                "parent_model_id": model.parent_model_id,
                "resolved_fields": field_values,
                "field_count": field_values.len(),
            }))
        }

        let request_model = if let Some(mid) = request_model_id {
            resolve_model_with_fields(mid).await
        } else {
            None
        };
        let response_model = if let Some(mid) = response_model_id {
            resolve_model_with_fields(mid).await
        } else {
            None
        };

        text_result(&serde_json::json!({
            "request_id": p.request_id,
            "request_model": request_model,
            "response_model": response_model,
        }))
    }

    #[tool(
        description = "Resolve all fields for a data model including inherited fields from parent and mixin models. Returns each field with its origin ('own', 'parent', 'mixin'), source model info, and override status."
    )]
    async fn resolve_model_fields(
        &self,
        Parameters(p): Parameters<ModelIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let model = db::models::get_model(&p.model_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Model {} not found", p.model_id)))?;

        let fields = commands::resolve_model_fields(p.model_id)
            .await
            .map_err(mcp_err)?;

        let field_values: Vec<serde_json::Value> = fields
            .iter()
            .map(|f| {
                serde_json::json!({
                    "name": f.name,
                    "field_type": f.field_type,
                    "description": f.description,
                    "required": f.required,
                    "example": f.example,
                    "ref_model_id": f.ref_model_id,
                    "origin": f.origin,
                    "origin_model_id": f.origin_model_id,
                    "origin_model_name": f.origin_model_name,
                    "overridden": f.overridden,
                })
            })
            .collect();

        text_result(&serde_json::json!({
            "model_id": model.id,
            "model_name": model.name,
            "parent_model_id": model.parent_model_id,
            "mixin_model_ids": serde_json::from_str::<serde_json::Value>(&model.mixin_model_ids).unwrap_or_default(),
            "resolved_fields": field_values,
            "field_count": field_values.len(),
        }))
    }

    #[tool(
        description = "Import Hyperf scanner JSON (scanner, models, optional routes) into a project. Merge models by scan key, then link existing requests by method and path. Returns created, updated, skipped, link counts and warnings."
    )]
    async fn import_hyperf_scan(
        &self,
        Parameters(input): Parameters<crate::commands::scan_commands::ImportScanInput>,
    ) -> Result<CallToolResult, McpError> {
        let project_id = input.project_id.clone();
        let report = crate::commands::scan_commands::import_hyperf_scan(input)
            .await
            .map_err(|error| {
                McpError::internal_error(
                    format!("Hyperf scan failed: {error}"),
                    Some(serde_json::json!({
                        "project_id": project_id,
                        "warnings": [error],
                        "committed": false,
                    })),
                )
            })?;
        if !report.created.is_empty() || !report.updated.is_empty() {
            emit_data_changed("model", "updated", None, Some(&project_id));
        }
        if report.routes_linked > 0 {
            emit_data_changed("request", "updated", None, Some(&project_id));
        }
        text_result(&report)
    }

    #[tool(
        description = "Bulk create multiple data models in a project. Resolve parent, mixin and field references by model ID, scan key or earlier batch name. Returns created models with their IDs."
    )]
    async fn batch_create_models(
        &self,
        Parameters(p): Parameters<BatchCreateModelsParam>,
    ) -> Result<CallToolResult, McpError> {
        #[derive(Deserialize)]
        struct BatchModelInput {
            name: String,
            scan_key: Option<String>,
            description: Option<String>,
            fields: Option<String>,
            parent_model_id: Option<String>,
            mixin_model_ids: Option<String>,
        }

        impl BatchModelInput {
            fn resolve(&mut self, refs: &db::models::BatchModelRefs) -> db::DbResult<()> {
                if let Some(key) = &self.scan_key {
                    refs.validate_new_key(key)?;
                }
                if let Some(parent) = &mut self.parent_model_id {
                    *parent = refs.resolve(parent)?;
                }
                if let Some(mixins) = &mut self.mixin_model_ids {
                    *mixins = refs.mixins(mixins)?;
                }
                if let Some(fields) = &mut self.fields {
                    *fields = refs.fields(fields)?;
                }
                Ok(())
            }
        }

        let models: Vec<BatchModelInput> = serde_json::from_str(&p.models)
            .map_err(|e| mcp_err(format!("Invalid models JSON array: {}", e)))?;

        let mut refs = db::models::BatchModelRefs::load(&p.project_id)
            .await
            .map_err(mcp_err)?;
        let mut created: Vec<serde_json::Value> = Vec::new();
        let mut errors: Vec<serde_json::Value> = Vec::new();

        let total = models.len();

        for mut input in models {
            if let Err(error) = input.resolve(&refs) {
                errors.push(serde_json::json!({
                    "name": input.name,
                    "error": error.to_string(),
                }));
                continue;
            }

            let id = uuid::Uuid::new_v4().to_string();
            match db::models::create_model(
                &id,
                &p.project_id,
                &input.name,
                input.description.as_deref(),
                input.fields.as_deref(),
                input.parent_model_id.as_deref(),
                input.mixin_model_ids.as_deref(),
                input.scan_key.as_deref(),
                None,
            )
            .await
            {
                Ok(model) => {
                    let fields: Vec<serde_json::Value> =
                        serde_json::from_str(&model.fields).unwrap_or_default();
                    refs.insert(
                        model.id.clone(),
                        model.scan_key.as_deref(),
                        Some(&model.name),
                    );
                    created.push(serde_json::json!({
                        "id": model.id,
                        "name": model.name,
                        "field_count": fields.len(),
                    }));
                }
                Err(e) => {
                    errors.push(serde_json::json!({
                        "name": input.name,
                        "error": e.to_string(),
                    }));
                }
            }
        }

        if !created.is_empty() {
            emit_data_changed("model", "created", None, Some(&p.project_id));
        }

        text_result(&serde_json::json!({
            "created": created,
            "errors": errors,
            "total": total,
        }))
    }

    #[tool(
        description = "Bulk link models to requests. Each link sets requestModelId or responseModelId on the request's config. Skips existing links unless overwrite is true. Unchanged links are always skipped."
    )]
    async fn batch_link_models(
        &self,
        Parameters(p): Parameters<BatchLinkModelsParam>,
    ) -> Result<CallToolResult, McpError> {
        #[derive(Deserialize)]
        struct LinkInput {
            request_id: String,
            model_type: String,
            model_id: String,
        }

        let links: Vec<LinkInput> = serde_json::from_str(&p.links)
            .map_err(|e| mcp_err(format!("Invalid links JSON array: {}", e)))?;

        let mut linked = 0usize;
        let mut skipped = 0usize;
        let mut errors: Vec<serde_json::Value> = Vec::new();

        for link in &links {
            let config_key = match link.model_type.as_str() {
                "request" => "requestModelId",
                "response" => "responseModelId",
                _ => {
                    errors.push(serde_json::json!({
                        "request_id": link.request_id,
                        "error": "model_type must be 'request' or 'response'",
                    }));
                    continue;
                }
            };

            let req = match db::get_request(&link.request_id).await {
                Ok(Some(r)) => r,
                Ok(None) => {
                    errors.push(serde_json::json!({
                        "request_id": link.request_id,
                        "error": "Request not found",
                    }));
                    continue;
                }
                Err(e) => {
                    errors.push(serde_json::json!({
                        "request_id": link.request_id,
                        "error": e.to_string(),
                    }));
                    continue;
                }
            };

            let config_str =
                match batch_link_config(&req.config, config_key, &link.model_id, p.overwrite) {
                    Ok(Some(config)) => config,
                    Ok(None) => {
                        skipped += 1;
                        continue;
                    }
                    Err(e) => {
                        errors.push(serde_json::json!({
                            "request_id": link.request_id,
                            "error": e.to_string(),
                        }));
                        continue;
                    }
                };

            // Validate model exists and belongs to same project
            let model = match db::models::get_model(&link.model_id).await {
                Ok(Some(m)) => m,
                Ok(None) => {
                    errors.push(serde_json::json!({
                        "request_id": link.request_id,
                        "error": format!("Model {} not found", link.model_id),
                    }));
                    continue;
                }
                Err(e) => {
                    errors.push(serde_json::json!({
                        "request_id": link.request_id,
                        "error": e.to_string(),
                    }));
                    continue;
                }
            };
            if let Some(ref req_project_id) = req.project_id {
                if req_project_id != &model.project_id {
                    errors.push(serde_json::json!({
                        "request_id": link.request_id,
                        "error": format!(
                            "Model '{}' belongs to project '{}' but request belongs to project '{}'",
                            link.model_id, model.project_id, req_project_id
                        ),
                    }));
                    continue;
                }
            }

            match db::update_request(
                &link.request_id,
                db::UpdateRequestParams {
                    config: Some(&config_str),
                    expected_version: Some(req.version),
                    ..Default::default()
                },
            )
            .await
            {
                Ok(_) => linked += 1,
                Err(e) => {
                    errors.push(serde_json::json!({
                        "request_id": link.request_id,
                        "error": e.to_string(),
                    }));
                }
            }
        }

        if linked > 0 {
            emit_data_changed("request", "updated", None, None);
        }

        text_result(&serde_json::json!({
            "linked": linked,
            "updated": linked,
            "skipped": skipped,
            "errors": errors,
            "total": links.len(),
        }))
    }

    // ---- Execution ----

    #[tool(
        description = "Execute an API request by its ID. Resolves the full URL from environment.host + collection.path_prefix + request.url, interpolates {{variables}} from the active environment, merges shared headers, applies auth, and sends the HTTP request. Ensure an environment with a host URL is active before executing. Returns status, headers, body, size, and timing."
    )]
    async fn execute_request(
        &self,
        Parameters(p): Parameters<RequestIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let resolved = http::orchestrator::resolve_request(None, &p.request_id)
            .await
            .map_err(mcp_err)?;
        let config = resolved.config;
        let response = http::executor::execute(&config).await.map_err(mcp_err)?;
        let hooks = http::orchestrator::process_hooks(
            None,
            &p.request_id,
            resolved.environment_id.as_deref(),
            &response,
        )
        .await;

        text_result(&serde_json::json!({
            "status": response.status,
            "status_text": response.status_text,
            "headers": response.headers,
            "body": response.body,
            "size": response.size,
            "timing": response.timing,
            "request_context": {
                "resolved_url": config.url,
                "method": config.method,
                "environment": resolved.environment_name,
                "variables_evaluated": resolved.variables_evaluated,
                "hooks_fired": hooks.updated,
                "hook_warnings": hooks.warnings,
            },
        }))
    }

    // ---- Search & Discovery ----

    #[tool(
        description = "Search across all entity types (projects, collections, API requests, data models, environments) by keyword. Returns ranked results with auto-generated descriptions and relevance scores. Use this as the primary discovery tool — find anything by keyword. Supports phrases in quotes, boolean operators (AND, OR, NOT), and prefix matching with *."
    )]
    async fn search_entities(
        &self,
        Parameters(p): Parameters<SearchEntitiesParam>,
    ) -> Result<CallToolResult, McpError> {
        let limit = p.limit.unwrap_or(20).min(100) as usize;
        let results = db::search_entities(
            &p.query,
            p.project_id.as_deref(),
            p.entity_type.as_deref(),
            limit,
        )
        .await
        .map_err(mcp_err)?;

        let result_json: Vec<serde_json::Value> = results
            .iter()
            .map(|r| {
                serde_json::json!({
                    "entity_type": r.entity_type,
                    "entity_id": r.entity_id,
                    "name": r.name,
                    "description": r.description_text,
                    "snippet": r.snippet,
                    "relevance_score": r.relevance_score,
                })
            })
            .collect();

        text_result(&serde_json::json!({
            "results": result_json,
            "total": result_json.len(),
            "query": p.query,
        }))
    }

    #[tool(
        description = "Find all entities related to a given entity via containment, inheritance, field references, or model usage. Traverses relationships bidirectionally up to the specified depth. Use this to explore API topology — e.g., 'what endpoints use this model?' or 'what models does this collection reference?'"
    )]
    async fn find_related_entities(
        &self,
        Parameters(p): Parameters<FindRelatedParam>,
    ) -> Result<CallToolResult, McpError> {
        let max_depth = p.max_depth.unwrap_or(2).min(5);
        let related = db::find_related_entities(&p.entity_type, &p.entity_id, max_depth)
            .await
            .map_err(mcp_err)?;

        let result_json: Vec<serde_json::Value> = related
            .iter()
            .map(|r| {
                serde_json::json!({
                    "entity_type": r.entity_type,
                    "entity_id": r.entity_id,
                    "name": r.name,
                    "relation": r.relation,
                    "label": r.label,
                    "distance": r.distance,
                    "description": r.description_text,
                })
            })
            .collect();

        text_result(&serde_json::json!({
            "entity_type": p.entity_type,
            "entity_id": p.entity_id,
            "related": result_json,
            "total": result_json.len(),
            "max_depth": max_depth,
        }))
    }

    #[tool(
        description = "Get full details of any entity including its configuration, auto-generated description, and backlinks (what other entities reference it). Use this after search_entities to drill into a specific result."
    )]
    async fn get_entity_detail(
        &self,
        Parameters(p): Parameters<EntityDetailParam>,
    ) -> Result<CallToolResult, McpError> {
        // Get the entity detail based on type
        let entity_data: serde_json::Value = match p.entity_type.as_str() {
            "project" => {
                let proj = db::get_project(&p.entity_id)
                    .await
                    .map_err(mcp_err)?
                    .ok_or_else(|| mcp_err(format!("Project {} not found", p.entity_id)))?;
                serde_json::json!({
                    "id": proj.id, "name": proj.name, "description": proj.description,
                    "source_repo_url": proj.source_repo_url, "backend_type": proj.backend_type,
                    "version": proj.version, "created_at": proj.created_at, "updated_at": proj.updated_at,
                })
            }
            "collection" => {
                let col = db::get_collection(&p.entity_id)
                    .await
                    .map_err(mcp_err)?
                    .ok_or_else(|| mcp_err(format!("Collection {} not found", p.entity_id)))?;
                serde_json::json!({
                    "id": col.id, "name": col.name, "parent_id": col.parent_id,
                    "path_prefix": col.path_prefix, "description": col.description,
                    "shared_headers": col.shared_headers, "project_id": col.project_id,
                    "version": col.version, "created_at": col.created_at, "updated_at": col.updated_at,
                })
            }
            "request" => {
                let req = db::get_request(&p.entity_id)
                    .await
                    .map_err(mcp_err)?
                    .ok_or_else(|| mcp_err(format!("Request {} not found", p.entity_id)))?;
                let config = parse_config(&req.config);
                serde_json::json!({
                    "id": req.id, "name": req.name, "collection_id": req.collection_id,
                    "project_id": req.project_id, "config": config,
                    "version": req.version, "created_at": req.created_at, "updated_at": req.updated_at,
                })
            }
            "model" => {
                let model = db::get_model(&p.entity_id)
                    .await
                    .map_err(mcp_err)?
                    .ok_or_else(|| mcp_err(format!("Model {} not found", p.entity_id)))?;
                let fields: Vec<serde_json::Value> =
                    serde_json::from_str(&model.fields).unwrap_or_default();
                serde_json::json!({
                    "id": model.id, "name": model.name, "description": model.description,
                    "project_id": model.project_id, "fields": fields,
                    "parent_model_id": model.parent_model_id, "mixin_model_ids": model.mixin_model_ids,
                    "version": model.version, "created_at": model.created_at, "updated_at": model.updated_at,
                })
            }
            "environment" => {
                let env = db::list_environments(None)
                    .await
                    .map_err(mcp_err)?
                    .into_iter()
                    .find(|e| e.id == p.entity_id)
                    .ok_or_else(|| mcp_err(format!("Environment {} not found", p.entity_id)))?;
                let vars = db::list_env_variables(&p.entity_id)
                    .await
                    .unwrap_or_default();
                serde_json::json!({
                    "id": env.id, "name": env.name, "host": env.host,
                    "is_active": env.is_active, "project_id": env.project_id,
                    "variables": vars.iter().map(|v| serde_json::json!({
                        "key": v.key, "value": v.value, "enabled": v.enabled,
                    })).collect::<Vec<_>>(),
                    "version": env.version, "created_at": env.created_at, "updated_at": env.updated_at,
                })
            }
            _ => return Err(mcp_err(format!("Unknown entity type: {}", p.entity_type))),
        };

        // Get description
        let description: String = {
            let conn_guard = db::get_connection().await.map_err(mcp_err)?;
            let mut rows = conn_guard
                .query(
                    "SELECT description_text FROM entity_descriptions WHERE entity_type = ?1 AND entity_id = ?2",
                    turso::params![p.entity_type.as_str(), p.entity_id.as_str()],
                )
                .await
                .map_err(mcp_err)?;
            let desc = if let Some(row) = rows.next().await.map_err(mcp_err)? {
                row.get::<String>(0).unwrap_or_default()
            } else {
                String::new()
            };
            drop(rows);
            desc
        };

        // Get backlinks
        let backlinks = db::find_backlinks(&p.entity_type, &p.entity_id)
            .await
            .unwrap_or_default();

        let backlink_json: Vec<serde_json::Value> = backlinks
            .iter()
            .map(|b| {
                serde_json::json!({
                    "entity_type": b.entity_type,
                    "entity_id": b.entity_id,
                    "name": b.name,
                    "relation": b.relation,
                    "label": b.label,
                })
            })
            .collect();

        text_result(&serde_json::json!({
            "entity_type": p.entity_type,
            "entity_id": p.entity_id,
            "detail": entity_data,
            "description": description,
            "backlinks": backlink_json,
        }))
    }

    #[tool(
        description = "Get a structured summary of all API endpoints in a project, grouped by collection, with HTTP methods, paths, and model associations. Like a table of contents for the API."
    )]
    async fn get_api_surface(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let collections = db::list_collections(Some(&p.project_id))
            .await
            .map_err(mcp_err)?;
        let models = db::list_models(&p.project_id).await.map_err(mcp_err)?;
        let model_names: HashMap<String, String> = models
            .iter()
            .map(|m| (m.id.clone(), m.name.clone()))
            .collect();

        let mut sections = Vec::new();
        for col in &collections {
            let reqs = db::list_requests(&col.id).await.unwrap_or_default();
            let endpoints: Vec<serde_json::Value> = reqs
                .iter()
                .map(|r| {
                    let config = parse_config(&r.config);
                    let method = config
                        .get("method")
                        .and_then(|v| v.as_str())
                        .unwrap_or("GET");
                    let url = config.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    let full_path = format!("{}{}", col.path_prefix.as_deref().unwrap_or(""), url);
                    let req_model = config
                        .get("requestModelId")
                        .and_then(|v| v.as_str())
                        .and_then(|id| model_names.get(id));
                    let res_model = config
                        .get("responseModelId")
                        .and_then(|v| v.as_str())
                        .and_then(|id| model_names.get(id));
                    serde_json::json!({
                        "id": r.id, "name": r.name, "method": method, "path": full_path,
                        "request_model": req_model, "response_model": res_model,
                    })
                })
                .collect();
            if !endpoints.is_empty() || col.parent_id.is_none() {
                sections.push(serde_json::json!({
                    "collection_id": col.id, "name": col.name,
                    "path_prefix": col.path_prefix, "description": col.description,
                    "parent_id": col.parent_id,
                    "endpoints": endpoints, "endpoint_count": endpoints.len(),
                }));
            }
        }

        // Root requests (no collection)
        let root_reqs = db::list_root_requests(&p.project_id)
            .await
            .unwrap_or_default();
        if !root_reqs.is_empty() {
            let root_endpoints: Vec<serde_json::Value> = root_reqs
                .iter()
                .map(|r| {
                    let config = parse_config(&r.config);
                    let method = config
                        .get("method")
                        .and_then(|v| v.as_str())
                        .unwrap_or("GET");
                    let url = config.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    serde_json::json!({
                        "id": r.id, "name": r.name, "method": method, "path": url,
                    })
                })
                .collect();
            sections.push(serde_json::json!({
                "collection_id": serde_json::Value::Null, "name": "(Root endpoints)",
                "endpoints": root_endpoints, "endpoint_count": root_endpoints.len(),
            }));
        }

        text_result(&serde_json::json!({
            "project_id": p.project_id,
            "sections": sections,
            "total_sections": sections.len(),
        }))
    }

    #[tool(
        description = "Get a natural-language summary of a project's entire API surface: entity counts, method distribution, collection hierarchy, model inheritance graph, and environment setup. Use this as the first call when exploring a new project."
    )]
    async fn get_project_summary(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let project = db::get_project(&p.project_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| mcp_err(format!("Project {} not found", p.project_id)))?;

        let collections = db::list_collections(Some(&p.project_id))
            .await
            .map_err(mcp_err)?;
        let models = db::list_models(&p.project_id).await.map_err(mcp_err)?;
        let envs = db::list_environments(Some(&p.project_id))
            .await
            .map_err(mcp_err)?;

        // Count requests and methods
        let mut all_requests = Vec::new();
        for col in &collections {
            all_requests.extend(db::list_requests(&col.id).await.unwrap_or_default());
        }
        all_requests.extend(
            db::list_root_requests(&p.project_id)
                .await
                .unwrap_or_default(),
        );

        let mut method_counts: HashMap<String, usize> = HashMap::new();
        for req in &all_requests {
            let config = parse_config(&req.config);
            let method = config
                .get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET")
                .to_uppercase();
            *method_counts.entry(method).or_insert(0) += 1;
        }

        // Get description from entity_descriptions
        let description: String = {
            let conn_guard = db::get_connection().await.map_err(mcp_err)?;
            let mut rows = conn_guard
                .query(
                    "SELECT description_text FROM entity_descriptions WHERE entity_type = 'project' AND entity_id = ?1",
                    turso::params![p.project_id.as_str()],
                )
                .await
                .map_err(mcp_err)?;
            let desc = if let Some(row) = rows.next().await.map_err(mcp_err)? {
                row.get::<String>(0).unwrap_or_default()
            } else {
                String::new()
            };
            drop(rows);
            desc
        };

        // Model inheritance summary
        let models_with_parents: Vec<&str> = models
            .iter()
            .filter(|m| m.parent_model_id.is_some())
            .map(|m| m.name.as_str())
            .collect();

        // Top-level collections
        let root_collections: Vec<&str> = collections
            .iter()
            .filter(|c| c.parent_id.is_none())
            .map(|c| c.name.as_str())
            .collect();

        text_result(&serde_json::json!({
            "project": {
                "id": project.id, "name": project.name, "description": project.description,
                "source_repo_url": project.source_repo_url, "backend_type": project.backend_type,
            },
            "summary": description,
            "stats": {
                "collections": collections.len(),
                "requests": all_requests.len(),
                "models": models.len(),
                "environments": envs.len(),
            },
            "method_distribution": method_counts,
            "top_level_collections": root_collections,
            "models_with_inheritance": models_with_parents,
            "environments": envs.iter().map(|e| serde_json::json!({
                "name": e.name, "host": e.host, "is_active": e.is_active,
            })).collect::<Vec<_>>(),
        }))
    }

    // ---- Sync Status ----

    #[tool(
        description = "Get the sync status of a project imported from a git repository. Returns the project's source repository URL, project-level commit SHA, backend framework type, and per-entity commit tracking. Only commits verified behind the checkpoint via optional caller-supplied ancestry are stale. Unequal stamps without ancestry are different. Check summary.is_synced for exact alignment."
    )]
    async fn get_sync_status(
        &self,
        Parameters(p): Parameters<SyncStatusParam>,
    ) -> Result<CallToolResult, McpError> {
        let projects = db::list_projects().await.map_err(mcp_err)?;
        let project = projects
            .iter()
            .find(|proj| proj.id == p.project_id)
            .ok_or_else(|| mcp_err(format!("Project {} not found", p.project_id)))?;

        let project_commit = project.source_commit_id.as_deref();
        let has_sync_metadata = project
            .source_repo_url
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            && project_commit.is_some_and(|s| !s.trim().is_empty());
        let collections = db::list_collections(Some(&p.project_id))
            .await
            .map_err(mcp_err)?;

        let mut collection_status = Vec::new();
        let mut request_status = Vec::new();
        let mut collection_counts = HashMap::<_, usize>::new();
        let mut request_counts = HashMap::<_, usize>::new();
        let mut record_request = |req: db::ApiRequest| {
            let status = sync_status(
                project_commit,
                req.source_commit_id.as_deref(),
                p.ancestry.as_ref(),
            );
            *request_counts.entry(status).or_default() += 1;
            request_status.push(serde_json::json!({
                "id": req.id,
                "name": req.name,
                "collection_id": req.collection_id,
                "source_commit_id": req.source_commit_id,
                "sync_status": status,
                "is_stale": status == "behind",
            }));
        };

        for c in &collections {
            let status = sync_status(
                project_commit,
                c.source_commit_id.as_deref(),
                p.ancestry.as_ref(),
            );
            *collection_counts.entry(status).or_default() += 1;
            collection_status.push(serde_json::json!({
                "id": c.id,
                "name": c.name,
                "source_commit_id": c.source_commit_id,
                "sync_status": status,
                "is_stale": status == "behind",
            }));
            for req in db::list_requests(&c.id).await.map_err(mcp_err)? {
                record_request(req);
            }
        }

        for req in db::list_root_requests(&p.project_id)
            .await
            .map_err(mcp_err)?
        {
            record_request(req);
        }

        let is_synced = has_sync_metadata
            && collection_counts.keys().all(|s| *s == "current")
            && request_counts.keys().all(|s| *s == "current");

        text_result(&serde_json::json!({
            "project": {
                "id": project.id,
                "name": project.name,
                "source_repo_url": project.source_repo_url,
                "source_commit_id": project.source_commit_id,
                "backend_type": project.backend_type,
            },
            "summary": {
                "total_collections": collection_status.len(),
                "stale_collections": collection_counts.get("behind").copied().unwrap_or_default(),
                "collection_status_counts": collection_counts,
                "total_requests": request_status.len(),
                "stale_requests": request_counts.get("behind").copied().unwrap_or_default(),
                "request_status_counts": request_counts,
                "has_sync_metadata": has_sync_metadata,
                "is_synced": is_synced,
            },
            "collections": collection_status,
            "requests": request_status,
        }))
    }

    // ---- Changelog ----

    #[tool(
        description = "Query the audit trail of changes. Filter by entity type (project, collection, request, environment) and/or entity ID. Returns change summaries, version numbers, JSON diffs, and timestamps."
    )]
    async fn get_changelog(
        &self,
        Parameters(p): Parameters<ChangelogParam>,
    ) -> Result<CallToolResult, McpError> {
        let entries = db::get_changelog(
            p.entity_type.as_deref(),
            p.entity_id.as_deref(),
            p.limit.unwrap_or(50),
            p.offset.unwrap_or(0),
        )
        .await
        .map_err(mcp_err)?;

        let enriched: Vec<serde_json::Value> = entries
            .iter()
            .map(|e| {
                let diff_parsed = e
                    .diff
                    .as_ref()
                    .and_then(|d| serde_json::from_str::<serde_json::Value>(d).ok());
                serde_json::json!({
                    "id": e.id,
                    "entity_type": e.entity_type,
                    "entity_id": e.entity_id,
                    "entity_name": e.entity_name,
                    "version": e.version,
                    "summary": e.summary,
                    "diff": diff_parsed,
                    "created_at": e.created_at,
                })
            })
            .collect();

        text_result(&serde_json::json!({ "entries": enriched, "total": enriched.len() }))
    }

    // ---- OpenAPI Spec ----

    #[tool(
        description = "Generate an OpenAPI 3.1 JSON spec for a project from its collections, requests, and data models stored in the local database. Persists the spec and returns generation statistics (endpoint count, schema count, generated_at timestamp). After generation, the frontend is notified via a data-changed event."
    )]
    async fn generate_openapi_spec(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let result = crate::openapi::builder::build_openapi_spec(&p.project_id)
            .await
            .map_err(mcp_err)?;
        emit_data_changed("spec", "created", Some(&p.project_id), Some(&p.project_id));
        text_result(&serde_json::json!({
            "project_id": p.project_id,
            "generated_at": result.generated_at,
            "endpoint_count": result.endpoint_count,
            "schema_count": result.schema_count,
        }))
    }

    #[tool(
        description = "Retrieve the most recently generated OpenAPI 3.1 JSON spec for a project. Returns the raw spec JSON string and the timestamp it was generated. Use generate_openapi_spec first if no spec exists yet."
    )]
    async fn get_openapi_spec(
        &self,
        Parameters(p): Parameters<ProjectIdParam>,
    ) -> Result<CallToolResult, McpError> {
        let record = db::get_spec(&p.project_id)
            .await
            .map_err(mcp_err)?
            .ok_or_else(|| {
                mcp_err(format!(
                    "No spec found for project {}. Run generate_openapi_spec first.",
                    p.project_id
                ))
            })?;
        let (spec_json, generated_at) = record;
        text_result(&serde_json::json!({
            "project_id": p.project_id,
            "spec_json": spec_json,
            "generated_at": generated_at,
        }))
    }
}

// ============ ServerHandler ============

#[tool_handler]
impl ServerHandler for PiuMcp {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::V_2025_03_26,
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            server_info: Implementation {
                name: "piu-mcp".into(),
                title: Some("PIU MCP Server".into()),
                version: env!("CARGO_PKG_VERSION").into(),
                description: Some("Manage projects, collections, API requests, environments, data models, and execute HTTP calls.".into()),
                icons: None,
                website_url: None,
            },
            instructions: Some(
                "PIU is a desktop API management application (like Postman). Core concepts:\n\
                 \n\
                 - **Project**: Top-level container. Has collections, environments, requests, and data models.\n\
                 - **Collection**: Groups related API requests. Has a `path_prefix` (e.g. '/v1/users') prepended to all child request URLs.\n\
                 - **Request**: An API endpoint definition with method, URL path, headers, params, body, and auth.\n\
                 - **Environment**: Contains a `host` base URL and variables. One active per project.\n\
                 - **Data Model**: Typed schema (like a DTO/interface) with fields, used to document request/response shapes.\n\
                 \n\
                 URL Resolution: `environment.host + collection.path_prefix + request.url`\n\
                 Example: `https://api.example.com` + `/v1` + `/users/{{userId}}`\n\
                 \n\
                 Variable Interpolation: Use `{{variableName}}` in URLs, headers, params, body. Resolved from the active environment's variables.\n\
                 \n\
                 Typical workflows:\n\
                 1. **Import from repo**: create_project (with source_repo_url) → create_environment → create_collection(s) → create_request(s)\n\
                 2. **Set up environments**: create_environment → set_env_variables → set_active_environment\n\
                 3. **Test endpoints**: execute_request (resolves URL, interpolates vars, sends HTTP)\n\
                 4. **Track sync state**: get_sync_status (compare entity commit SHAs against the recorded project checkpoint)\n\
                 \n\
                 Request config JSON structure: {\"method\":\"GET\",\"url\":\"/path\",\"headers\":[{\"key\":\"k\",\"value\":\"v\",\"enabled\":true}],\"params\":[...],\"body\":{\"type\":\"json\",\"content\":\"\"},\"auth\":{\"type\":\"none\"},\"description\":\"...\",\"requestModelId\":\"...\",\"responseModelId\":\"...\"}"
                    .into(),
            ),
        }
    }
}

#[cfg(test)]
mod sync_status_tests {
    use super::*;

    #[test]
    fn direction_requires_evidence_for_the_same_checkpoint() {
        let params: SyncStatusParam = serde_json::from_value(serde_json::json!({
            "project_id": "project",
            "ancestry": {"checkpoint": "mid", "relations": {"aaa": "ahead", "zzz": "behind"}}
        }))
        .unwrap();
        let ancestry = params.ancestry.as_ref();
        assert_eq!(sync_status(Some("mid"), Some("aaa"), ancestry), "ahead");
        assert_eq!(sync_status(Some("mid"), Some("zzz"), ancestry), "behind");
        assert_eq!(sync_status(Some("mid"), Some("mid"), ancestry), "current");
        assert_eq!(sync_status(Some("mid"), Some("new"), ancestry), "different");
        assert_eq!(
            sync_status(Some("next"), Some("zzz"), ancestry),
            "different"
        );
        let legacy: SyncStatusParam =
            serde_json::from_value(serde_json::json!({"project_id": "project"})).unwrap();
        assert_eq!(
            sync_status(Some("mid"), Some("zzz"), legacy.ancestry.as_ref()),
            "different"
        );
        assert_eq!(sync_status(Some("mid"), None, ancestry), "missing");
        assert_eq!(sync_status(Some("mid"), Some(" "), ancestry), "missing");
        assert_eq!(sync_status(None, Some("zzz"), ancestry), "untracked");
        assert_eq!(sync_status(Some(""), None, ancestry), "untracked");
    }
}
#[cfg(test)]
#[tokio::test]
async fn scan_error_includes_project_and_cause() {
    let error = PiuMcp::new()
        .import_hyperf_scan(Parameters(
            crate::commands::scan_commands::ImportScanInput {
                project_id: "fixture".into(),
                scan_json: r#"{"scanner":"hyperf","models":[]}"#.into(),
            },
        ))
        .await
        .unwrap_err();
    let data = error.data.unwrap();
    assert_eq!(data["project_id"], "fixture");
    assert_eq!(data["committed"], false);
    let warning = data["warnings"][0].as_str().unwrap();
    assert!(warning.contains("validation: Scan data contains no models"));
    assert!(error.message.contains(warning));
}

#[cfg(test)]
mod auth_preview_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn auth_readback_omits_missing_and_legacy_null_fields() {
        let auth = json!({"type":"api_key","header_name":"X-Access","header_value":"fixture"});
        let mut legacy = auth.clone();
        for key in ["token", "username", "password"] {
            legacy[key] = serde_json::Value::Null;
        }
        for input in [auth.clone(), legacy, json!({"type":"none"})] {
            let config: http::types::RequestConfig =
                serde_json::from_value(json!({"method":"GET","url":"/","auth":input})).unwrap();
            let expected = if input["type"] == "none" {
                &input
            } else {
                &auth
            };
            assert_eq!(&serde_json::to_value(config).unwrap()["auth"], expected);
        }
    }

    #[test]
    fn preview_masks_only_complete_supported_auth_headers() {
        for (auth, name) in [
            (json!({"type":"bearer","token":"fixture"}), "Authorization"),
            (
                json!({"type":"basic","username":"fixture","password":"fixture"}),
                "Authorization",
            ),
            (
                json!({"type":"api_key","header_name":"X-Access","header_value":"fixture"}),
                "X-Access",
            ),
            (json!({"type":"basic","username":"fixture"}), ""),
            (
                json!({"type":"custom","header_name":"X-Access","header_value":"fixture"}),
                "",
            ),
            (json!({"type":"none"}), ""),
        ] {
            let config =
                serde_json::from_value(json!({"method":"GET","url":"/","auth":auth})).unwrap();
            let headers = effective_headers(config, vec![], &[], "");
            if name.is_empty() {
                assert!(headers.is_empty());
            } else {
                assert_eq!(
                    headers,
                    [json!({"key":name,"value":"***","source":"auth","enabled":true})]
                );
            }
        }
    }

    #[test]
    fn preview_respects_path_scoped_auth_and_collection_overrides() {
        let config: http::types::RequestConfig = serde_json::from_value(json!({
            "method":"GET", "url":"/admin",
            "headers":[{"key":"accept","value":"text/plain"}],
            "auth":{"type":"api_key","header_name":"X-Access"}
        }))
        .unwrap();
        let shared = serde_json::from_value(json!([
            {"key":"Accept","value":"application/json"},
            {"key":"AUTHORIZATION","value":"fixture"}
        ]))
        .unwrap();
        let variable = db::EnvVariable {
            id: "id".into(),
            environment_id: "env".into(),
            key: "access".into(),
            value: "fixture".into(),
            enabled: true,
            match_paths: r#"["admin"]"#.into(),
            target_location: "auth-apikey-value".into(),
            expires_at: None,
            priority: 0,
            created_at: 0,
            updated_at: 0,
        };
        let vars = [variable];
        let headers = effective_headers(config.clone(), shared, &vars, "admin");
        assert_eq!(headers.len(), 3);
        assert_eq!(headers[0]["value"], "***");
        assert_eq!(headers[1]["value"], "text/plain");
        assert_eq!(headers[2]["key"], "X-Access");
        assert_eq!(headers[2]["value"], "***");
        assert_eq!(effective_headers(config, vec![], &vars, "public").len(), 1);
    }
}
