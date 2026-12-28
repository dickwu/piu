use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

mod commands;
pub mod db;
pub mod http;
pub mod mcp;
pub mod mcp_relations;
pub mod openapi;
pub mod sync;

const APP_NAME: &str = "piu";

async fn init_db_with_recovery<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    db_path: &std::path::Path,
) -> Result<(), String> {
    if let Err(err) = db::init_db(db_path).await {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let message = format!(
            "Failed to load local database:\n{}\n\nLocation: {}\n\nRemove the database file and recreate it?",
            err,
            db_path.display()
        );

        app.dialog()
            .message(&message)
            .title(APP_NAME)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Remove DB File".to_string(),
                "Quit".to_string(),
            ))
            .show(move |confirmed| {
                let _ = tx.send(confirmed);
            });

        let should_reset = rx.await.unwrap_or(false);
        if !should_reset {
            return Err(format!("Database initialization failed: {}", err));
        }

        if let Err(remove_err) = std::fs::remove_file(db_path) {
            if remove_err.kind() != std::io::ErrorKind::NotFound {
                return Err(format!(
                    "Failed to remove database file {}: {}",
                    db_path.display(),
                    remove_err
                ));
            }
        }

        db::init_db(db_path)
            .await
            .map_err(|e| format!("Failed to reinitialize database: {}", e))?;
    }

    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init());

    #[cfg(feature = "devtools")]
    let builder = builder.plugin(tauri_plugin_connector::init());

    builder
        .setup(|app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to get app data dir");
            std::fs::create_dir_all(&app_data_dir).expect("Failed to create app data dir");

            let db_path = app_data_dir.join("piu.db");

            let rt = tokio::runtime::Runtime::new().expect("Failed to create runtime");
            let app_handle = app.handle();
            let init_result =
                rt.block_on(async { init_db_with_recovery(app_handle, &db_path).await });

            if let Err(err) = init_result {
                let exit_handle = app_handle.clone();
                app_handle
                    .dialog()
                    .message(&err)
                    .title(APP_NAME)
                    .buttons(MessageDialogButtons::OkCancelCustom(
                        "OK".to_string(),
                        "Quit".to_string(),
                    ))
                    .show(move |_| {
                        exit_handle.exit(1);
                    });
                return Ok(());
            }

            // Rebuild search indexes, descriptions, and relations on startup
            tauri::async_runtime::spawn(async {
                if let Ok(projects) = db::list_projects().await {
                    for project in &projects {
                        let _ = db::rebuild_project_descriptions(&project.id).await;
                        let _ = db::rebuild_search_index(&project.id).await;
                        let _ = db::rebuild_entity_relations(&project.id).await;
                    }
                }
            });

            // Auto-start MCP server on port 3333
            let mcp_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                match commands::start_mcp_server(mcp_app, 3333, None).await {
                    Ok(url) => log::info!("MCP server auto-started at {}", url),
                    Err(e) => log::warn!("MCP server auto-start failed: {}", e),
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Project commands
            commands::create_project,
            commands::update_project,
            commands::delete_project,
            commands::list_projects,
            commands::get_active_project,
            commands::set_active_project,
            // Collection commands
            commands::create_collection,
            commands::update_collection,
            commands::delete_collection,
            commands::list_collections,
            // Request commands
            commands::create_request,
            commands::update_request,
            commands::delete_request,
            commands::list_requests,
            commands::get_request,
            commands::duplicate_request,
            commands::list_root_requests,
            commands::count_requests_in_collection,
            // HTTP execution
            commands::execute_request,
            commands::execute_request_by_id,
            commands::cancel_request,
            // Environment commands
            commands::create_environment,
            commands::update_environment,
            commands::delete_environment,
            commands::list_environments,
            commands::set_active_environment,
            commands::get_active_environment,
            // Environment variable commands
            commands::set_env_variables,
            commands::list_env_variables,
            commands::update_env_variable,
            // Environment hook commands
            commands::create_env_hook,
            commands::list_env_hooks,
            commands::list_env_hook_targets,
            commands::update_env_hook,
            commands::delete_env_hook,
            // Changelog commands
            commands::get_changelog,
            // Model commands
            commands::create_model,
            commands::update_model,
            commands::delete_model,
            commands::get_model,
            commands::list_models,
            commands::generate_json_from_model,
            commands::resolve_model_fields,
            // Graph LPG commands
            commands::build_project_graph,
            commands::save_graph_positions,
            // MCP server commands
            commands::start_mcp_server,
            commands::stop_mcp_server,
            commands::get_mcp_server_status,
            commands::run_claude_mcp_install,
            // Sync server commands
            commands::start_sync_server,
            commands::stop_sync_server,
            commands::get_sync_server_status,
            commands::sync_connect,
            commands::sync_clone,
            // OpenAPI commands
            commands::generate_openapi_spec,
            commands::get_openapi_spec,
            // Scan import commands
            commands::scan_commands::import_hyperf_scan,
            // Search & discovery commands
            commands::search_commands::search_entities,
            commands::search_commands::find_related_entities,
            // Hook picker commands
            commands::resolve_hook_pick,
            commands::cancel_hook_pick,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
