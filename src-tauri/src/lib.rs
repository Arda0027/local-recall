mod db;
mod win_capture;

use db::{Database, FrameRecord};
use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, State, WindowEvent,
};
use win_capture::ActiveWindowInfo;

#[derive(Serialize)]
struct DbStatus {
    db_path: String,
    frame_count: i64,
}

#[tauri::command]
fn get_db_status(db: State<'_, Database>) -> Result<DbStatus, String> {
    let frame_count = db.frame_count().map_err(|e| e.to_string())?;
    Ok(DbStatus {
        db_path: db.db_path().display().to_string(),
        frame_count,
    })
}

#[tauri::command]
fn get_active_window() -> Result<ActiveWindowInfo, String> {
    win_capture::get_active_window_info()
}

#[tauri::command]
fn search_frames(
    db: State<'_, Database>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<FrameRecord>, String> {
    let max_results = limit.unwrap_or(50).min(200);
    if query.trim().is_empty() {
        return db.recent_frames(max_results).map_err(|e| e.to_string());
    }
    db.search_fts(&query, max_results).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_recent_frames(
    db: State<'_, Database>,
    limit: Option<usize>,
) -> Result<Vec<FrameRecord>, String> {
    let max_results = limit.unwrap_or(30).min(200);
    db.recent_frames(max_results).map_err(|e| e.to_string())
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let database = Database::init_default().expect("Yerel SQLite veritabanı başlatılamadı");

    tauri::Builder::default()
        .manage(database)
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let show_item = MenuItem::with_id(app, "show", "LocalRecall'u Aç", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Çıkış", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::with_id("local-recall-tray")
                .menu(&tray_menu)
                .tooltip("LocalRecall — Yerel Hafıza (Arka Planda Çalışıyor)")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }

            tray_builder.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Pencere kapatıldığında uygulamayı sonlandırmak yerine arka planda tut
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_db_status,
            get_active_window,
            search_frames,
            list_recent_frames,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
