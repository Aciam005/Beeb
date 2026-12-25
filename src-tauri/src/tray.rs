use crate::models::ServerStatus;
use crate::services::ops::{graceful_stop_all_gated, OperationGate};
use crate::services::process::{ActiveServer, ProcessManager, ServerEvent};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::broadcast::error::RecvError;

const TRAY_ID: &str = "beeb-tray";
const MENU_SHOW: &str = "tray-show";
const MENU_SUMMARY: &str = "tray-summary";
const MENU_SERVER_PREFIX: &str = "tray-server-";
const MENU_STOP_QUIT: &str = "tray-stop-quit";
const MENU_QUIT: &str = "tray-quit";
const MAX_MENU_SERVERS: usize = 12;

#[derive(Default)]
pub struct QuitState {
    quitting: AtomicBool,
}

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_menu(app, &[])?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Beeb")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_SHOW => show_main_window(app),
            MENU_STOP_QUIT | MENU_QUIT => request_quit(app.clone()),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    spawn_menu_refresher(app.clone());
    Ok(())
}

pub fn request_quit(app: AppHandle) {
    let state = app.state::<QuitState>();
    if state.quitting.swap(true, Ordering::SeqCst) {
        return;
    }
    let manager = app.state::<ProcessManager>().inner().clone();
    let gate = app.state::<OperationGate>().inner().clone();
    manager.begin_shutdown();
    gate.close();

    tauri::async_runtime::spawn(async move {
        let result = graceful_stop_all_gated(&manager, &gate).await;
        if !manager.has_active_servers() {
            gate.wait_for_idle().await;
            app.exit(0);
            return;
        }

        eprintln!(
            "Failed to stop all servers before quitting: {}",
            result
                .err()
                .map(|error| error.to_string())
                .unwrap_or_else(|| "servers are still running".to_string())
        );
        manager.cancel_shutdown();
        gate.reopen();
        if let Some(state) = app.try_state::<QuitState>() {
            state.quitting.store(false, Ordering::SeqCst);
        }
        let app_for_main = app.clone();
        let _ = app.run_on_main_thread(move || show_main_window(&app_for_main));
    });
}

fn spawn_menu_refresher(app: AppHandle) {
    let mut events = app.state::<ProcessManager>().subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let refresh = match events.recv().await {
                Ok(ServerEvent::Status(_)) => true,
                Ok(_) => false,
                Err(RecvError::Lagged(_)) => true,
                Err(RecvError::Closed) => break,
            };
            if !refresh {
                continue;
            }
            let active = app.state::<ProcessManager>().active_servers().await;
            let app_for_main = app.clone();
            let _ = app.run_on_main_thread(move || apply_menu(&app_for_main, active));
        }
    });
}

fn apply_menu(app: &AppHandle, active: Vec<ActiveServer>) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    match build_menu(app, &active) {
        Ok(menu) => {
            if let Err(error) = tray.set_menu(Some(menu)) {
                eprintln!("Failed to update Beeb tray menu: {error}");
            }
        }
        Err(error) => eprintln!("Failed to build Beeb tray menu: {error}"),
    }
}

fn build_menu<R: Runtime>(app: &AppHandle<R>, active: &[ActiveServer]) -> tauri::Result<Menu<R>> {
    let has_active = !active.is_empty();
    let show = MenuItem::with_id(app, MENU_SHOW, "Show Beeb", true, None::<&str>)?;
    let top_separator = PredefinedMenuItem::separator(app)?;
    let summary_text = match active.len() {
        0 => "No servers running".to_string(),
        1 => "1 server running".to_string(),
        count => format!("{count} servers running"),
    };
    let summary = MenuItem::with_id(app, MENU_SUMMARY, summary_text, false, None::<&str>)?;

    let mut server_items = Vec::new();
    for server in active.iter().take(MAX_MENU_SERVERS) {
        let item = MenuItem::with_id(
            app,
            format!("{MENU_SERVER_PREFIX}{}", server.id),
            format!("{} — {}", server.name, status_label(server.status)),
            false,
            None::<&str>,
        )?;
        server_items.push(item);
    }
    if active.len() > MAX_MENU_SERVERS {
        let more = MenuItem::with_id(
            app,
            format!("{MENU_SERVER_PREFIX}more"),
            format!("+{} more", active.len() - MAX_MENU_SERVERS),
            false,
            None::<&str>,
        )?;
        server_items.push(more);
    }

    let bottom_separator = PredefinedMenuItem::separator(app)?;
    let stop_quit = MenuItem::with_id(
        app,
        MENU_STOP_QUIT,
        "Graceful Stop All & Quit",
        has_active,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit", !has_active, None::<&str>)?;

    let mut items: Vec<&dyn IsMenuItem<R>> = vec![&show, &top_separator, &summary];
    for item in &server_items {
        items.push(item);
    }
    items.push(&bottom_separator);
    items.push(&stop_quit);
    items.push(&quit);
    Menu::with_items(app, &items)
}

fn status_label(status: ServerStatus) -> &'static str {
    match status {
        ServerStatus::Stopped => "Stopped",
        ServerStatus::Starting => "Starting",
        ServerStatus::Online => "Online",
        ServerStatus::Stopping => "Stopping",
        ServerStatus::Crashed => "Crashed",
    }
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
