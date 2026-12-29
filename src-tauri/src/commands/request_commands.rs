use crate::{db, http};
use serde::Deserialize;
use std::{collections::HashMap, sync::LazyLock};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Deserialize)]
pub struct CreateRequestInput {
    pub collection_id: Option<String>,
    pub project_id: Option<String>,
    pub name: String,
    pub config: Option<String>,
    pub source_commit_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateRequestInput {
    pub id: String,
    pub expected_version: Option<i64>,
    pub name: Option<String>,
    pub config: Option<String>,
    pub collection_id: Option<String>,
    pub sort_order: Option<i64>,
    #[serde(default)]
    pub move_to_root: bool,
    #[serde(
        default,
        deserialize_with = "super::collection_commands::deserialize_optional_nullable"
    )]
    pub source_commit_id: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
pub struct ExecuteRequestInput {
    pub config: String,
    /// Deprecated: env_variables is no longer used by the executor.
    /// Variable resolution is handled by the orchestrator via `execute_request_by_id`.
    /// This field is kept for backward compatibility with existing frontend callers.
    #[serde(default)]
    #[allow(dead_code)]
    pub env_variables: Option<serde_json::Value>,
}

#[tauri::command]
pub async fn create_request(input: CreateRequestInput) -> Result<db::ApiRequest, String> {
    let id = uuid::Uuid::new_v4().to_string();

    // Derive project_id server-side from the collection when collection_id is present
    let project_id = if let Some(ref cid) = input.collection_id {
        let col = db::get_collection(cid)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Collection {} not found", cid))?;
        col.project_id
            .ok_or_else(|| format!("Collection {} has no project", cid))?
    } else {
        input
            .project_id
            .ok_or_else(|| "project_id required for root requests".to_string())?
    };

    db::create_request(
        &id,
        input.collection_id.as_deref(),
        &project_id,
        &input.name,
        input.config.as_deref(),
        input.source_commit_id.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_request(input: UpdateRequestInput) -> Result<db::ApiRequest, String> {
    let source_commit_id_ref = input.source_commit_id.as_ref().map(|opt| opt.as_deref());
    db::update_request(
        &input.id,
        db::UpdateRequestParams {
            name: input.name.as_deref(),
            config: input.config.as_deref(),
            collection_id: input.collection_id.as_deref(),
            sort_order: input.sort_order,
            move_to_root: input.move_to_root,
            source_commit_id: source_commit_id_ref,
            expected_version: input.expected_version,
        },
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_request(id: String) -> Result<(), String> {
    db::delete_request(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_requests(collection_id: String) -> Result<Vec<db::ApiRequest>, String> {
    db::list_requests(&collection_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_request(id: String) -> Result<Option<db::ApiRequest>, String> {
    db::get_request(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn duplicate_request(id: String) -> Result<db::ApiRequest, String> {
    let new_id = uuid::Uuid::new_v4().to_string();
    db::duplicate_request(&id, &new_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn execute_request(input: ExecuteRequestInput) -> Result<http::HttpResponse, String> {
    let config: http::types::RequestConfig = serde_json::from_str(&input.config)
        .map_err(|e| format!("Invalid request config: {}", e))?;

    // NOTE: env_variables is ignored — variable resolution now happens in the
    // orchestrator via resolver::resolve_and_inject. This legacy command executes
    // the config as-is. Use execute_request_by_id for full orchestration.
    http::executor::execute(&config).await
}

#[tauri::command]
pub async fn list_root_requests(project_id: String) -> Result<Vec<db::ApiRequest>, String> {
    db::list_root_requests(&project_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn count_requests_in_collection(collection_id: String) -> Result<i64, String> {
    db::count_requests_in_collection(&collection_id)
        .await
        .map_err(|e| e.to_string())
}

static RUNS: LazyLock<Mutex<HashMap<String, CancellationToken>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[tauri::command]
pub async fn cancel_request(execution_id: String) {
    if let Some(token) = RUNS.lock().await.get(&execution_id) {
        token.cancel();
    }
}

#[tauri::command]
pub async fn execute_request_by_id(
    app: tauri::AppHandle,
    request_id: String,
    execution_id: String,
) -> Result<(), String> {
    let token = CancellationToken::new();
    {
        let mut runs = RUNS.lock().await;
        if runs.contains_key(&execution_id) {
            return Err("Duplicate request execution ID".into());
        }
        runs.insert(execution_id.clone(), token.clone());
    }
    let result =
        http::orchestrator::orchestrate_request(&app, &request_id, &execution_id, token).await;
    RUNS.lock().await.remove(&execution_id);
    result
}
