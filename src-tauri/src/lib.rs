pub mod commands;
pub mod models;
pub mod services;
pub mod tray;

use services::backups::{self, BackupService};
use services::ops::OperationGate;
use services::process::{ProcessManager, ServerEvent};
use services::registry::Registry;
use services::telemetry;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .invoke_handler(tauri::generate_handler![
            commands::list_servers,
            commands::add_server,
            commands::update_server,
            commands::reorder_servers,
            commands::remove_server,
            commands::get_settings,
            commands::save_settings,
            commands::discover_java,
            commands::probe_java,
            commands::detect_server,
            commands::start_server,
            commands::accept_eula,
            commands::stop_server,
            commands::kill_server,
            commands::restart_server,
            commands::send_command,
            commands::get_server_status,
            commands::list_server_statuses,
            commands::get_console_tail,
            commands::read_latest_log,
            commands::get_simple_properties,
            commands::save_simple_properties,
            commands::get_raw_properties,
            commands::save_raw_properties,
            commands::list_players,
            commands::player_action,
            commands::list_mods,
            commands::toggle_mod,
            commands::install_mod_files,
            commands::delete_mod,
            commands::list_backups,
            commands::create_backup,
            commands::restore_backup,
            commands::delete_backup,
            commands::update_backup_policy,
        ])
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let registry = Registry::load(config_dir)?;
            let manager = ProcessManager::new(registry.clone());
            let gate = OperationGate::default();
            let backups = BackupService::new(registry.clone(), manager.clone(), gate.clone());

            app.manage(registry);
            app.manage(manager.clone());
            app.manage(gate);
            app.manage(backups.clone());
            app.manage(tray::QuitState::default());

            spawn_event_bridge(app.handle().clone(), manager.clone());
            spawn_backup_bridge(app.handle().clone(), backups.clone());
            tauri::async_runtime::spawn(telemetry::run(manager.clone()));
            tauri::async_runtime::spawn(backups::run_scheduler(backups));
            tray::setup(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<ProcessManager>().has_active_servers()
                    || window.state::<OperationGate>().has_active_operations()
                {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Beeb");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            if app_handle.state::<ProcessManager>().has_active_servers()
                || app_handle.state::<OperationGate>().has_active_operations()
            {
                api.prevent_exit();
                tray::request_quit(app_handle.clone());
            }
        }
    });
}

fn spawn_backup_bridge(app: tauri::AppHandle, service: BackupService) {
    let mut events = service.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(payload) => {
                    let _ = app.emit("backup:progress", payload);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

fn spawn_event_bridge(app: tauri::AppHandle, manager: ProcessManager) {
    let mut events = manager.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(ServerEvent::Status(payload)) => {
                    let _ = app.emit("server:status", payload);
                }
                Ok(ServerEvent::Console(payload)) => {
                    let _ = app.emit("server:console", payload);
                }
                Ok(ServerEvent::Telemetry(payload)) => {
                    let _ = app.emit("server:telemetry", payload);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}
