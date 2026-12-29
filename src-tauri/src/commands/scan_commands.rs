use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::db::{get_connection, DbResult};

// ============================================================================
// Input / Output types
// ============================================================================

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ImportScanInput {
    pub project_id: String,
    pub scan_json: String,
}

#[derive(Debug, Serialize)]
pub struct ScanImportReport {
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub skipped: Vec<String>,
    pub warnings: Vec<String>,
    pub inheritance_chains: usize,
    pub mixin_links: usize,
    pub field_refs: usize,
    pub routes_linked: usize,
}

// ============================================================================
// Scan JSON schema (PHP scanner output)
// ============================================================================

#[derive(Debug, Deserialize)]
struct ScanData {
    #[allow(dead_code)]
    scanner: String,
    models: Vec<ScanModel>,
    #[serde(default)]
    routes: Vec<ScanRoute>,
}

#[derive(Debug, Deserialize)]
struct ScanModel {
    key: String,
    name: String,
    #[serde(default)]
    source_class: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    parent_key: Option<String>,
    #[serde(default)]
    mixin_keys: Vec<String>,
    #[serde(default)]
    fields: Vec<ScanField>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
struct ScanField {
    name: String,
    field_type: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    example: Option<String>,
    #[serde(default)]
    ref_model_key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ScanRoute {
    method: String,
    path: String,
    #[serde(default)]
    response_model_key: Option<String>,
    #[serde(default)]
    request_model_key: Option<String>,
}

// ============================================================================
// Tauri command
// ============================================================================

#[tauri::command]
pub async fn import_hyperf_scan(input: ImportScanInput) -> Result<ScanImportReport, String> {
    do_import(&input.project_id, &input.scan_json)
        .await
        .map_err(|e| e.to_string())
}

// ============================================================================
// Core import logic
// ============================================================================

const RETRY: &str = "Restart Piu, run sync-status and verify the stored state before retrying.";
const ROLLBACK: &str = "Rollback is attempted for this scan only.";

fn models_failed(error: impl std::fmt::Display) -> String {
    format!("models: Cannot merge models or record changes: {error}. {ROLLBACK} {RETRY}")
}

async fn do_import(project_id: &str, scan_json: &str) -> DbResult<ScanImportReport> {
    let mut report = ScanImportReport {
        created: Vec::new(),
        updated: Vec::new(),
        skipped: Vec::new(),
        warnings: Vec::new(),
        inheritance_chains: 0,
        mixin_links: 0,
        field_refs: 0,
        routes_linked: 0,
    };

    // ------------------------------------------------------------------
    // Step 1: Parse & validate
    // ------------------------------------------------------------------
    let scan: ScanData = serde_json::from_str(scan_json.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("parse: Invalid scan JSON: {e}. Fix the input and retry. No scan changes were made."))?;

    let invalid = |reason: String| {
        format!("validation: {reason}. Fix the scan and retry. No scan changes were made.")
    };
    let mut validation_warnings = validate_scan(&scan).map_err(invalid)?;
    report.warnings.append(&mut validation_warnings);

    detect_cycles(&scan.models).map_err(invalid)?;

    // ------------------------------------------------------------------
    // Allocate IDs up front so even forward references are merged before comparing versions.
    if crate::db::get_project(project_id)
        .await
        .map_err(|e| {
            format!("project: Cannot read project: {e}. No scan changes were made. {RETRY}")
        })?
        .is_none()
    {
        return Err(
            format!("project: Unknown project {project_id}. Check the project ID and retry. No scan changes were made.")
                .into(),
        );
    }
    let conn = get_connection().await.map_err(|e| {
        format!("begin: Cannot start the import: {e}. No scan changes were made. {RETRY}")
    })?;
    let tx = crate::db::begin_immediate(&conn).await.map_err(|e| {
        format!("begin: Cannot start the import: {e}. No scan changes were made. {RETRY}")
    })?;
    {
        let existing = crate::db::models::list_models_on(&conn, project_id)
            .await
            .map_err(models_failed)?;
        let mut keyed = HashMap::new();
        let mut manual = HashMap::new();
        for model in &existing {
            if let Some(key) = &model.scan_key {
                if keyed.insert(key, model).is_some() {
                    return Err(format!("models: Ambiguous existing scan key: {key}. Resolve duplicate keys and retry. No scan changes were made.").into());
                }
            } else {
                manual
                    .entry(&model.name)
                    .or_insert_with(Vec::new)
                    .push(model);
            }
        }
        let mut ids = HashMap::new();
        let mut matched = HashMap::new();
        for model in &scan.models {
            let old = match keyed.get(&model.key) {
                Some(&old) => Some(old),
                None => match manual.get(&model.name).map(Vec::as_slice) {
                    Some([old]) => Some(*old),
                    Some(_) => return Err(format!("models: Ambiguous model name: {}. Resolve duplicate names and retry. No scan changes were made.", model.name).into()),
                    None => None,
                },
            };
            let id = if let Some(old) = old {
                matched.insert(&model.key, old);
                old.id.clone()
            } else {
                uuid::Uuid::new_v4().to_string()
            };
            ids.insert(model.key.clone(), id);
        }
        let now = chrono::Utc::now().timestamp_millis();
        for model in &scan.models {
            let id = &ids[&model.key];
            let old = matched.get(&model.key).copied();
            let parent = model
                .parent_key
                .as_ref()
                .and_then(|key| ids.get(key))
                .cloned();
            let mixins: Vec<_> = model
                .mixin_keys
                .iter()
                .filter_map(|key| ids.get(key))
                .collect();
            let mixin_json = serde_json::to_string(&mixins).map_err(models_failed)?;
            let metadata = serde_json::json!({
                "source_class": model.source_class,
                "source_description": model.description,
            })
            .to_string();
            let merged = merge_fields(old.map_or("[]", |m| m.fields.as_str()), &model.fields)
                .map_err(|e| format!("models: Invalid stored fields: {e}. {ROLLBACK} Repair the stored model fields before retrying."))?;
            let fields = resolve_field_refs(&merged, &ids);
            report.inheritance_chains += usize::from(parent.is_some());
            report.mixin_links += mixins.len();
            report.field_refs += model
                .fields
                .iter()
                .filter(|f| {
                    f.ref_model_key
                        .as_ref()
                        .is_some_and(|key| ids.contains_key(key))
                })
                .count();
            let (version, summary, diff) = if let Some(old) = old {
                let description =
                    decide_description(&old.description, &old.scan_metadata, &model.description);
                if old.name == model.name
                    && old.description == description
                    && old.fields == fields
                    && old.scan_key.as_ref() == Some(&model.key)
                    && old.scan_metadata.as_ref() == Some(&metadata)
                    && old.parent_model_id == parent
                    && old.mixin_model_ids == mixin_json
                {
                    report.skipped.push(model.name.clone());
                    continue;
                }
                let diff = serde_json::json!({
                    "name": { "old": old.name, "new": model.name },
                    "description": { "old": old.description, "new": description },
                    "fields": { "old": old.fields, "new": fields },
                    "parent_model_id": { "old": old.parent_model_id, "new": parent },
                    "mixin_model_ids": { "old": old.mixin_model_ids, "new": mixin_json },
                });
                conn.execute(
                    "UPDATE data_models SET name=?1, description=?2, fields=?3, version=version+1,
                     updated_at=?4, scan_key=?5, scan_metadata=?6, parent_model_id=?7, mixin_model_ids=?8 WHERE id=?9",
                    turso::params![model.name.clone(), description, fields, now, model.key.clone(), metadata, parent, mixin_json, id.as_str()],
                ).await.map_err(models_failed)?;
                report.updated.push(model.name.clone());
                (
                    old.version + 1,
                    format!("Updated model '{}' from scan import", model.name),
                    Some(diff.to_string()),
                )
            } else {
                conn.execute(
                    "INSERT INTO data_models (id, project_id, name, description, fields, created_at, updated_at,
                     parent_model_id, mixin_model_ids, scan_key, scan_metadata)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9, ?10)",
                    turso::params![id.as_str(), project_id, model.name.clone(), model.description.clone(), fields, now, parent, mixin_json, model.key.clone(), metadata],
                ).await.map_err(models_failed)?;
                report.created.push(model.name.clone());
                (
                    1,
                    format!("Created model '{}' from scan import", model.name),
                    None,
                )
            };
            crate::db::changelog::insert_changelog_on(
                &conn,
                "model",
                id,
                &model.name,
                version,
                &summary,
                diff.as_deref(),
            )
            .await
            .map_err(models_failed)?;
        }
        if !scan.routes.is_empty() {
            link_routes(&conn, project_id, &scan.routes, &ids, &mut report)
                .await
                .map_err(|e| {
                    format!("links: Cannot link requests to models: {e}. {ROLLBACK} {RETRY}")
                })?;
        }
    }
    tx.commit().await.map_err(|e| format!("commit: Could not confirm the scan commit: {e}. Restart Piu, run sync-status and verify models and links before retrying missing changes."))?;
    drop(conn);
    if let Err(error) = crate::db::relations::rebuild_entity_relations(project_id).await {
        report.warnings.push(format!(
            "relations: Imported, but relation refresh failed: {error}. Scan committed. Check the model graph before continuing."
        ));
    }
    Ok(report)
}

async fn link_routes(
    conn: &turso::Connection,
    project_id: &str,
    routes: &[ScanRoute],
    ids: &HashMap<String, String>,
    report: &mut ScanImportReport,
) -> DbResult<()> {
    let mut rows = conn
        .query(
            "SELECT r.id, r.name, r.config, r.version, c.path_prefix FROM api_requests r
         LEFT JOIN collections c ON c.id=r.collection_id WHERE r.project_id=?1",
            turso::params![project_id],
        )
        .await?;
    let mut index = HashMap::new();
    while let Some(row) = rows.next().await? {
        let id: String = row.get(0)?;
        let name: String = row.get(1)?;
        let raw: String = row.get(2)?;
        let version: i64 = row.get(3)?;
        let prefix: Option<String> = row.get(4)?;
        let Ok(config) = serde_json::from_str::<serde_json::Value>(&raw) else {
            report
                .warnings
                .push(format!("Invalid request config: {name}"));
            continue;
        };
        let (Some(method), Some(url)) = (config["method"].as_str(), config["url"].as_str()) else {
            report
                .warnings
                .push(format!("Missing method or URL: {name}"));
            continue;
        };
        let path = format!(
            "{}/{}",
            prefix.unwrap_or_default().trim_end_matches('/'),
            url.trim_start_matches('/')
        );
        let key = (method.to_ascii_uppercase(), normalize_path(&path));
        index
            .entry(key)
            .and_modify(|entry| *entry = None)
            .or_insert(Some((id, name, version, config, false)));
    }
    drop(rows);
    for route in routes {
        if route.request_model_key.is_none() && route.response_model_key.is_none() {
            continue;
        }
        for method in route.method.split('|') {
            let key = (
                method.trim().to_ascii_uppercase(),
                normalize_path(&route.path),
            );
            let Some(Some((_, _, _, config, changed))) = index.get_mut(&key) else {
                report
                    .warnings
                    .push(format!("No unique request for {} {}", key.0, key.1));
                continue;
            };
            for (field, reference) in [
                ("requestModelId", &route.request_model_key),
                ("responseModelId", &route.response_model_key),
            ] {
                let Some(reference) = reference else { continue };
                let Some(id) = ids.get(reference) else {
                    report
                        .warnings
                        .push(format!("Unknown route model: {reference}"));
                    continue;
                };
                if config[field].is_null() || config[field] == "" {
                    config[field] = serde_json::Value::String(id.clone());
                    *changed = true;
                } else if config[field].as_str() != Some(id) {
                    report
                        .warnings
                        .push(format!("Kept conflicting {field} for {} {}", key.0, key.1));
                }
            }
        }
    }
    let now = chrono::Utc::now().timestamp_millis();
    for (id, name, version, config, changed) in index.into_values().flatten() {
        if !changed {
            continue;
        }
        conn.execute(
            "UPDATE api_requests SET config=?1, updated_at=?2, version=version+1 WHERE id=?3",
            turso::params![config.to_string(), now, id.as_str()],
        )
        .await?;
        crate::db::changelog::insert_changelog_on(
            conn,
            "request",
            &id,
            &name,
            version + 1,
            "Linked models from scan",
            None,
        )
        .await?;
        report.routes_linked += 1;
    }
    Ok(())
}

// Helper: validate scan data
// ============================================================================

/// Returns a list of warnings. Returns Err only for fatal issues.
fn validate_scan(scan: &ScanData) -> Result<Vec<String>, String> {
    let mut warnings: Vec<String> = Vec::new();

    if scan.models.is_empty() {
        return Err("Scan data contains no models".to_string());
    }

    // Check for duplicate keys
    let mut seen_keys: HashMap<&str, usize> = HashMap::new();
    let mut names = HashSet::new();
    for (idx, model) in scan.models.iter().enumerate() {
        if model.name.trim().is_empty() || !names.insert(&model.name) {
            return Err(format!("Empty or duplicate model name: {}", model.name));
        }
        let mut fields = HashSet::new();
        for field in &model.fields {
            if field.name.trim().is_empty()
                || field.field_type.trim().is_empty()
                || !fields.insert(&field.name)
            {
                return Err(format!(
                    "Invalid or duplicate field in {}: {}",
                    model.name, field.name
                ));
            }
        }
        if model.key.trim().is_empty() {
            return Err(format!("Model at index {} has an empty key", idx));
        }
        if let Some(prev_idx) = seen_keys.insert(&model.key, idx) {
            return Err(format!(
                "Duplicate model key '{}' at indices {} and {}",
                model.key, prev_idx, idx
            ));
        }
    }

    // Build set of all known keys for reference validation
    let all_keys: HashSet<&str> = scan.models.iter().map(|m| m.key.as_str()).collect();

    for model in &scan.models {
        // Warn about unresolvable parent_key
        if let Some(ref pk) = model.parent_key {
            if !all_keys.contains(pk.as_str()) {
                warnings.push(format!(
                    "Model '{}': parent_key '{}' not found in scan data",
                    model.name, pk
                ));
            }
        }

        // Warn about unresolvable mixin_keys
        for mk in &model.mixin_keys {
            if !all_keys.contains(mk.as_str()) {
                warnings.push(format!(
                    "Model '{}': mixin_key '{}' not found in scan data",
                    model.name, mk
                ));
            }
        }

        // Warn about unresolvable field ref_model_key
        for field in &model.fields {
            if let Some(ref rk) = field.ref_model_key {
                if !all_keys.contains(rk.as_str()) {
                    warnings.push(format!(
                        "Model '{}', field '{}': ref_model_key '{}' not found in scan data",
                        model.name, field.name, rk
                    ));
                }
            }
        }
    }

    Ok(warnings)
}

// ============================================================================
// Helper: DFS cycle detection on parent_key references
// ============================================================================

fn detect_cycles(models: &[ScanModel]) -> Result<(), String> {
    // Build adjacency list: key -> parent_key
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    let all_keys: HashSet<&str> = models.iter().map(|m| m.key.as_str()).collect();

    for model in models {
        let mut edges: Vec<&str> = Vec::new();
        if let Some(ref pk) = model.parent_key {
            if all_keys.contains(pk.as_str()) {
                edges.push(pk.as_str());
            }
        }
        for mk in &model.mixin_keys {
            if all_keys.contains(mk.as_str()) {
                edges.push(mk.as_str());
            }
        }
        adjacency.insert(model.key.as_str(), edges);
    }

    // DFS from each node
    let mut visited: HashSet<&str> = HashSet::new();
    let mut in_stack: HashSet<&str> = HashSet::new();

    for model in models {
        if !visited.contains(model.key.as_str()) {
            dfs_cycle_check(model.key.as_str(), &adjacency, &mut visited, &mut in_stack)?;
        }
    }

    Ok(())
}

fn dfs_cycle_check<'a>(
    node: &'a str,
    adjacency: &HashMap<&'a str, Vec<&'a str>>,
    visited: &mut HashSet<&'a str>,
    in_stack: &mut HashSet<&'a str>,
) -> Result<(), String> {
    visited.insert(node);
    in_stack.insert(node);

    if let Some(neighbors) = adjacency.get(node) {
        for &neighbor in neighbors {
            if in_stack.contains(neighbor) {
                return Err(format!(
                    "Cycle detected in model hierarchy: '{}' -> '{}'",
                    node, neighbor
                ));
            }
            if !visited.contains(neighbor) {
                dfs_cycle_check(neighbor, adjacency, visited, in_stack)?;
            }
        }
    }

    in_stack.remove(node);
    Ok(())
}

// ============================================================================
// Helper: decide model description (preserve user edits)
// ============================================================================

fn decide_description(
    existing_description: &Option<String>,
    existing_scan_metadata: &Option<String>,
    scan_description: &Option<String>,
) -> Option<String> {
    // Extract the old source_description from scan_metadata
    let old_source_description: Option<String> = existing_scan_metadata
        .as_ref()
        .and_then(|meta| serde_json::from_str::<serde_json::Value>(meta).ok())
        .and_then(|v| {
            v.get("source_description")
                .and_then(|d| d.as_str().map(|s| s.to_string()))
        });

    // If the existing description matches the old source_description,
    // the user hasn't edited it — safe to overwrite with the new scan value
    if existing_description == &old_source_description {
        scan_description.clone()
    } else {
        // User edited the description — keep their version
        existing_description.clone()
    }
}

// ============================================================================
// Helper: merge scan fields into existing fields
// ============================================================================

fn merge_fields(existing_fields_json: &str, scan_fields: &[ScanField]) -> DbResult<String> {
    let mut existing: Vec<serde_json::Value> = serde_json::from_str(existing_fields_json)?;

    // Index existing fields by name
    let mut existing_by_name: HashMap<String, usize> = HashMap::new();
    for (idx, field) in existing.iter().enumerate() {
        if let Some(name) = field.get("name").and_then(|v| v.as_str()) {
            existing_by_name.insert(name.to_string(), idx);
        }
    }

    for scan_field in scan_fields {
        if let Some(&idx) = existing_by_name.get(&scan_field.name) {
            // Field exists — merge: scan wins for field_type, required, example
            if let Some(obj) = existing[idx].as_object_mut() {
                obj.insert(
                    "field_type".to_string(),
                    serde_json::Value::String(scan_field.field_type.clone()),
                );
                obj.insert(
                    "required".to_string(),
                    serde_json::Value::Bool(scan_field.required),
                );
                if let Some(ref example) = scan_field.example {
                    obj.insert(
                        "example".to_string(),
                        serde_json::Value::String(example.clone()),
                    );
                }
                if !obj.get("description").is_some_and(|v| v.is_string()) {
                    obj.insert(
                        "description".into(),
                        serde_json::Value::String(
                            scan_field.description.clone().unwrap_or_default(),
                        ),
                    );
                }
                // Preserve existing description (user may have edited it)
                // Store ref_model_key for later resolution
                if let Some(ref rk) = scan_field.ref_model_key {
                    obj.insert(
                        "ref_model_key".to_string(),
                        serde_json::Value::String(rk.clone()),
                    );
                }
            }
        } else {
            // New field from scan — add it
            let field_value = serde_json::json!({
                "name": scan_field.name,
                "field_type": scan_field.field_type,
                "description": scan_field.description.as_deref().unwrap_or(""),
                "required": scan_field.required,
                "example": scan_field.example,
                "ref_model_id": null,
                "ref_model_key": scan_field.ref_model_key,
            });
            existing.push(field_value);
        }
    }

    // Keep any existing fields not in scan (user-added custom fields) — they stay in place

    Ok(serde_json::to_string(&existing)?)
}

// ============================================================================
// Helper: resolve field ref_model_key -> ref_model_id using key_to_id map
// ============================================================================

fn resolve_field_refs(fields_json: &str, key_to_id: &HashMap<String, String>) -> String {
    let mut fields: Vec<serde_json::Value> = serde_json::from_str(fields_json).unwrap_or_default();

    for field in fields.iter_mut() {
        if let Some(obj) = field.as_object_mut() {
            // If ref_model_key exists and resolves to an ID, set ref_model_id
            let resolved_id = obj
                .get("ref_model_key")
                .and_then(|v| v.as_str())
                .and_then(|k| key_to_id.get(k))
                .cloned();

            if let Some(ref_id) = resolved_id {
                obj.insert(
                    "ref_model_id".to_string(),
                    serde_json::Value::String(ref_id),
                );
            }

            // Remove transient ref_model_key — it should not be persisted
            obj.remove("ref_model_key");
        }
    }

    serde_json::to_string(&fields).unwrap_or_else(|_| "[]".to_string())
}

// ============================================================================
/// Strip trailing `/`, convert `{param}` to `{{param}}`.
fn normalize_path(path: &str) -> String {
    let trimmed = path
        .trim()
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_matches('/');
    // Replace {param} with {{param}} — but only single-brace patterns.
    // Avoid double-converting already-double-braced patterns.
    let mut result = String::with_capacity(trimmed.len());
    let mut chars = trimmed.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '{' {
            if chars.peek() == Some(&'{') {
                // Already double-braced — pass through as-is
                result.push('{');
                result.push(chars.next().unwrap()); // consume second '{'
                                                    // Read until closing '}}'
                loop {
                    match chars.next() {
                        Some('}') => {
                            result.push('}');
                            if chars.peek() == Some(&'}') {
                                result.push(chars.next().unwrap());
                                break;
                            }
                        }
                        Some(c) => result.push(c),
                        None => break,
                    }
                }
            } else {
                // Single brace — convert to double
                result.push('{');
                result.push('{');
                loop {
                    match chars.next() {
                        Some('}') => {
                            result.push('}');
                            result.push('}');
                            break;
                        }
                        Some(c) => result.push(c),
                        None => break,
                    }
                }
            }
        } else {
            result.push(ch);
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    #[tokio::test]
    async fn invalid_scan_errors_preserve_causes() {
        let input = r#"{"scanner":"hyperf","models":"bad-value"}"#;
        let cause = serde_json::from_str::<ScanData>(input).unwrap_err();
        let error = do_import("p", input).await.unwrap_err().to_string();
        assert!(error.starts_with(&format!("parse: Invalid scan JSON: {cause}")));

        for (models, cause) in [
            (
                r#"[{"name":"User","key":"a","parent_key":"a"}]"#,
                "Cycle detected in model hierarchy: 'a' -> 'a'",
            ),
            (
                r#"[{"name":"User","key":"a"},{"name":"User","key":"b"}]"#,
                "Empty or duplicate model name: User",
            ),
            (
                r#"[{"name":"User","key":"a","fields":[{"name":"age","field_type":""}]}]"#,
                "Invalid or duplicate field in User: age",
            ),
            (
                r#"[{"name":"User","key":"a"},{"name":"Team","key":"a"}]"#,
                "Duplicate model key 'a' at indices 0 and 1",
            ),
        ] {
            let input = format!(r#"{{"scanner":"hyperf","models":{models}}}"#);
            let error = do_import("p", &input).await.unwrap_err().to_string();
            assert!(
                error.starts_with(&format!("validation: {cause}")),
                "{error}"
            );
            assert!(error.contains("No scan changes"));
        }
    }

    #[tokio::test]
    async fn repeat_scan_keeps_versions_and_merges_route_links() -> DbResult<()> {
        db::init_db(std::path::Path::new(":memory:")).await?;
        db::create_project("p", "Fixture", None, None, None, None).await?;
        db::create_request(
            "r",
            None,
            "p",
            "User",
            Some(r#"{"method":"POST","url":"users/{{id}}?full=true","description":"keep"}"#),
            None,
        )
        .await?;
        let scan = r#"{"scanner":"hyperf","models":[
            {"name":"User","key":"a","fields":[{"name":"team","field_type":"object","ref_model_key":"b"}]},
            {"name":"Team","key":"b"}
        ],"routes":[
            {"method":"post","path":"/users/{id}/","request_model_key":"a"},
            {"method":"POST","path":"/users/{id}","response_model_key":"b"}
        ]}"#;
        let first = do_import("p", scan).await?;
        assert_eq!(first.created.len(), 2);
        assert_eq!(first.routes_linked, 1);
        let second = do_import("p", scan).await?;
        assert_eq!(second.skipped.len(), 2);
        assert_eq!(second.routes_linked, 0);
        let req = db::get_request("r").await?.unwrap();
        let config: serde_json::Value = serde_json::from_str(&req.config)?;
        assert_eq!(config["description"], "keep");
        assert_eq!(req.version, 2);
        let models = db::list_models("p").await?;
        assert!(models.iter().all(|model| model.version == 1));
        let team = &models.iter().find(|m| m.name == "Team").unwrap().id;
        let user = models.iter().find(|m| m.name == "User").unwrap();
        assert_eq!(config["requestModelId"], user.id);
        assert_eq!(config["responseModelId"], *team);
        let fields: Vec<db::models::ModelField> = serde_json::from_str(&user.fields)?;
        assert_eq!(fields[0].ref_model_id.as_ref(), Some(team));
        // The same request may source hooks in multiple environments.
        for env in ["dev", "prod"] {
            db::create_environment(env, env, Some("p"), Some("https://example.invalid")).await?;
            db::set_env_variables(
                env,
                vec![(
                    "".into(),
                    "Authorization".into(),
                    "old".into(),
                    true,
                    r#"["*"]"#.into(),
                    "header".into(),
                    None,
                    1,
                )],
            )
            .await?;
            let vars = db::list_env_variables(env).await?;
            db::create_hook(
                env,
                env,
                "r",
                "body",
                "tokens[*]",
                "Bearer {{value}}",
                None,
                "last",
                &[vars[0].id.clone()],
            )
            .await?;
        }
        db::set_active_environment("dev", "p").await?;
        use crate::http::orchestrator::{process_hooks, resolve_request};
        let resolved = resolve_request(None, "r").await?;
        db::set_active_environment("prod", "p").await?;
        let response = serde_json::from_value(serde_json::json!({
            "status": 200, "status_text": "OK", "headers": {}, "body": r#"{"tokens":["a","b"]}"#,
            "size": 20, "timing": { "total_ms": 1 }
        }))?;
        let hooks = process_hooks(None, "r", resolved.environment_id.as_deref(), &response).await;
        assert_eq!(hooks.updated, 1, "{:?}", hooks.warnings);
        assert_eq!(db::list_env_variables("prod").await?[0].value, "old");
        db::set_active_environment("dev", "p").await?;
        let next = resolve_request(None, "r").await?;
        assert_eq!(next.config.headers[0].value, "Bearer b");

        db::create_request(
            "other",
            None,
            "p",
            "Other",
            Some(r#"{"method":"POST","url":"/other"}"#),
            None,
        )
        .await?;
        // Fail changelog writes first after a model insert, then after a request update.
        db::get_connection()
            .await?
            .execute("DROP TABLE changelog", ())
            .await?;
        let single = r#"{"scanner":"hyperf","models":[{"name":"Root","key":"root"}]}"#;
        let error = do_import("p", single).await.unwrap_err().to_string();
        assert!(error.starts_with("models:"));
        assert!(error.contains("changelog"), "{error}");
        assert!(error.contains("Rollback"));
        assert!(error.contains("sync-status"));
        assert_eq!(db::list_models("p").await?.len(), 2);

        let before = db::get_request("other").await?.unwrap();
        let links = scan.replace("/users/{id}", "/other");
        let error = do_import("p", &links).await.unwrap_err().to_string();
        assert!(error.starts_with("links:"));
        assert!(error.contains("changelog"), "{error}");
        assert!(error.contains("Rollback"));
        let after = db::get_request("other").await?.unwrap();
        assert_eq!(after.version, before.version);
        assert_eq!(after.config, before.config);

        db::get_connection()
            .await?
            .execute_batch(db::changelog::get_table_sql())
            .await?;
        assert_eq!(do_import("p", single).await?.created, ["Root"]);
        Ok(())
    }
}
