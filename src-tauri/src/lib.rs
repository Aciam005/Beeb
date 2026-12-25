pub mod models;
pub mod services;
pub mod tray;

use services::process::{ProcessManager, ServerEvent};
use services::registry::Registry;
use services::telemetry;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let registry = Registry::load(config_dir)?;
            let manager = ProcessManager::new(registry.clone());

            app.manage(registry);
            app.manage(manager.clone());
            app.manage(tray::QuitState::default());

            spawn_event_bridge(app.handle().clone(), manager.clone());
            tauri::async_runtime::spawn(telemetry::run(manager.clone()));
            tray::setup(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<ProcessManager>().has_active_servers() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Beeb");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            if app_handle.state::<ProcessManager>().has_active_servers() {
                api.prevent_exit();
                tray::request_quit(app_handle.clone());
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
