use super::executor;
use super::extractor::{self, ExtractionResult};
use super::glob_match;
use super::types::{ExecutionProgress, HttpResponse, KeyValuePair, RequestConfig};
use crate::db;
use crate::db::EnvVariable;
use tauri::Emitter;

/// Orchestrate a full request execution from just a request ID.
/// Resolves collection context (path_prefix, shared_headers),
/// environment context (host, variables), builds the effective config,
/// and executes via the existing executor. Progress is emitted as events.
pub async fn orchestrate_request(
    app: &tauri::AppHandle,
    request_id: &str,
    execution_id: &str,
    cancellation: tokio_util::sync::CancellationToken,
) -> Result<(), String> {
    // Phase: Resolving
    let _ = app.emit(
        "request-progress",
        ExecutionProgress::Resolving {
            execution_id: execution_id.to_string(),
        },
    );

    let resolved = resolve_request(Some(app), request_id).await?;
    let config = resolved.config;
    // Phase: Connecting
    let _ = app.emit(
        "request-progress",
        ExecutionProgress::Connecting {
            execution_id: execution_id.to_string(),
            url: config.url.clone(),
        },
    );

    // Phase: Sending
    let _ = app.emit(
        "request-progress",
        ExecutionProgress::Sending {
            execution_id: execution_id.to_string(),
        },
    );

    // 6. Execute
    let result = tokio::select! {
        biased;
        _ = cancellation.cancelled() => return Err("Request cancelled".into()),
        result = executor::execute(&config) => result,
    };

    // 7. Post-response hook processing
    // If the source request has hooks, extract values and update target variables.
    if let Ok(ref response) = result {
        let report = process_hooks(
            Some((app, execution_id)),
            request_id,
            resolved.environment_id.as_deref(),
            response,
        )
        .await;
        if !report.warnings.is_empty() {
            let _ = app.emit("hook-warning", report.warnings.join("\n"));
        }
    }

    match result {
        Ok(response) => {
            let _ = app.emit(
                "request-progress",
                ExecutionProgress::Complete {
                    execution_id: execution_id.to_string(),
                    response,
                },
            );
        }
        Err(error) => {
            let _ = app.emit(
                "request-progress",
                ExecutionProgress::Error {
                    execution_id: execution_id.to_string(),
                    error,
                },
            );
        }
    }

    Ok(())
}

pub struct ResolvedRequest {
    pub config: RequestConfig,
    pub environment_id: Option<String>,
    pub environment_name: Option<String>,
    pub variables_evaluated: usize,
}

/// Prepend enabled collection headers unless the request overrides them.
/// Return the number prepended so the MCP preview can identify their source.
pub(crate) fn merge_shared_headers(
    config: &mut RequestConfig,
    mut shared: Vec<KeyValuePair>,
) -> usize {
    let request_keys: std::collections::HashSet<_> = config
        .headers
        .iter()
        .filter(|h| h.enabled && !h.key.is_empty())
        .map(|h| h.key.to_ascii_lowercase())
        .collect();
    shared.retain(|h| {
        h.enabled && !h.key.is_empty() && !request_keys.contains(&h.key.to_ascii_lowercase())
    });
    let count = shared.len();
    shared.append(&mut config.headers);
    config.headers = shared;
    count
}

pub async fn resolve_request(
    app: Option<&tauri::AppHandle>,
    request_id: &str,
) -> Result<ResolvedRequest, String> {
    // 1. Fetch request from DB
    let request = db::get_request(request_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Request {} not found", request_id))?;

    // 2. Parse config
    let mut config: RequestConfig = serde_json::from_str(&request.config)
        .map_err(|e| format!("Invalid request config: {}", e))?;

    // 3. Resolve collection context
    let collection = if let Some(cid) = request.collection_id.as_deref() {
        db::collections::get_collection(cid)
            .await
            .map_err(|e| e.to_string())?
    } else {
        None
    };

    if let Some(ref col) = collection {
        // Apply path_prefix
        if let Some(ref prefix) = col.path_prefix {
            let prefix = prefix.trim_end_matches('/');
            if !prefix.is_empty() {
                let url = if config.url.starts_with('/') {
                    config.url.clone()
                } else if config.url.is_empty() {
                    "/".to_string()
                } else {
                    format!("/{}", config.url)
                };
                config.url = format!("{}{}", prefix, url);
            }
        }

        // Merge shared headers (collection headers first, request headers override)
        let shared_headers: Vec<KeyValuePair> = serde_json::from_str(&col.shared_headers)
            .map_err(|e| format!("Invalid shared headers: {e}"))?;

        merge_shared_headers(&mut config, shared_headers);
    }

    // 4. Resolve environment (host only) and targeted variables
    // Prefer project_id from collection; fall back to request.project_id for root requests
    let project_id = collection
        .as_ref()
        .and_then(|c| c.project_id.as_deref())
        .or(request.project_id.as_deref());

    let environment = match project_id {
        Some(pid) => db::get_active_environment(pid)
            .await
            .map_err(|e| e.to_string())?,
        None => None,
    };
    let mut variables_evaluated = 0;
    if let Some(env) = &environment {
        let api_path = config.url.trim_start_matches('/').to_owned();
        let host = env
            .host
            .as_deref()
            .unwrap_or_default()
            .trim()
            .trim_end_matches('/');
        if !host.is_empty() {
            if !config.url.is_empty() && !config.url.starts_with('/') {
                config.url.insert(0, '/');
            }
            config.url.insert_str(0, host);
        }
        let variables = db::list_env_variables(&env.id)
            .await
            .map_err(|e| e.to_string())?;
        variables_evaluated = variables.len();
        super::resolver::resolve_and_inject(&mut config, &variables, &api_path);
        if let Some(app) = app {
            emit_expired_variable_warnings(app, &variables, &api_path);
        }
    }
    Ok(ResolvedRequest {
        config,
        environment_id: environment.as_ref().map(|env| env.id.clone()),
        environment_name: environment.map(|env| env.name),
        variables_evaluated,
    })
}

#[derive(Default)]
pub struct HookReport {
    pub updated: u64,
    pub warnings: Vec<String>,
}

fn select_value(result: ExtractionResult, strategy: &str) -> Result<String, &'static str> {
    match result {
        ExtractionResult::Scalar(value) => Ok(value),
        ExtractionResult::Array(values) => {
            let selected = match strategy {
                "first" => values.first(),
                "last" => values.last(),
                _ => return Err("Multiple values require selection. Choose First or Last for automatic capture."),
            }.ok_or("Empty array")?;
            match selected {
                serde_json::Value::String(s) => Ok(s.clone()),
                serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
                    Ok(selected.to_string())
                }
                _ => Err("Expected a scalar array item"),
            }
        }
        ExtractionResult::NotFound => Err("Selector did not match"),
        ExtractionResult::InvalidJson => Err("Invalid response JSON"),
        ExtractionResult::NonScalar => Err("Expected a scalar value"),
    }
}

/// Pin writes to the environment used to send the request, even if the user switches mid-flight.
pub async fn process_hooks(
    desktop: Option<(&tauri::AppHandle, &str)>,
    request_id: &str,
    environment_id: Option<&str>,
    response: &HttpResponse,
) -> HookReport {
    let mut report = HookReport::default();
    let Some(env) = environment_id else {
        return report;
    };
    let hooks = match db::hooks::enabled_for_request(env, request_id).await {
        Ok(hooks) => hooks,
        Err(error) => {
            report.warnings.push(format!("Cannot load hooks: {error}"));
            return report;
        }
    };
    for hook in hooks {
        let result = match hook.response_location.as_str() {
            "body" => extractor::extract_from_body(&response.body, &hook.selector),
            "header" => extractor::extract_from_header(&response.headers, &hook.selector),
            _ => ExtractionResult::NotFound,
        };
        let value = match select_value(result, &hook.array_strategy) {
            Ok(value) => extractor::apply_template(&hook.value_template, &value),
            Err(reason) => {
                report.warnings.push(format!("Hook {}: {reason}", hook.id));
                continue;
            }
        };
        match db::hooks::capture(&hook, &value).await {
            Ok(count) => {
                report.updated += count;
                if let Some((app, execution_id)) = desktop {
                    let _ = app.emit(
                        "hook-captured",
                        serde_json::json!({
                            "hook_id": hook.id, "source_request_id": request_id,
                            "execution_id": execution_id, "target_count": count,
                        }),
                    );
                }
            }
            Err(error) => report.warnings.push(format!("Hook {}: {error}", hook.id)),
        }
    }
    report
}

/// Emit a `variable-expired` event for each enabled, path-matched variable
/// whose `expires_at` timestamp is in the past.
///
/// This is the detection-only phase of auto-refresh. The resolver has already
/// injected the (stale) value. Full auto-refresh -- executing the source
/// request through the single-flight gate -- will be wired in a future task.
fn emit_expired_variable_warnings(
    app: &tauri::AppHandle,
    variables: &[EnvVariable],
    api_path: &str,
) {
    let now = chrono::Utc::now().timestamp_millis();

    for var in variables {
        let is_expired = var.enabled
            && glob_match::matches_path(&var.match_paths, api_path)
            && var.expires_at.is_some_and(|exp| exp <= now);

        if is_expired {
            let _ = app.emit(
                "variable-expired",
                serde_json::json!({
                    "variable_id": var.id,
                    "key": var.key,
                    "match_paths": var.match_paths,
                }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_array_selection() {
        let extract = || extractor::extract_from_body(r#"{"tokens":["a","b"]}"#, "tokens");
        assert_eq!(select_value(extract(), "first").unwrap(), "a");
        assert_eq!(select_value(extract(), "last").unwrap(), "b");
        assert!(select_value(extract(), "pick").is_err());
        assert!(select_value(ExtractionResult::Array(vec![]), "last").is_err());
    }
}
