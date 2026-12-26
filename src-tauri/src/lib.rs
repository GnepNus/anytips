mod commands;
mod shortcuts;
mod state;
mod sync_manager;

use std::path::PathBuf;

use tauri::{
    AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_global_shortcut::ShortcutState;

use crate::shortcuts::{QuickAction, ShortcutBindings};
use crate::state::AppState;

fn data_root() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("AnyTips");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".anytips");
    }
    std::env::temp_dir().join("AnyTips")
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn show_quick(app: &AppHandle, capture: bool) {
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(vault) = state.vault.lock() {
            if !vault.status().unlocked {
                show_main(app);
                return;
            }
        }
    }
    if let Some(window) = app.get_webview_window("quick") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        let _ = window.emit("quick-open", capture);
    }
}

fn build_quick_window(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window("quick").is_some() {
        return Ok(());
    }
    WebviewWindowBuilder::new(
        app,
        "quick",
        WebviewUrl::App("index.html?mode=quick".into()),
    )
    .title("AnyTips")
    .inner_size(720.0, 560.0)
    .min_inner_size(560.0, 360.0)
    .resizable(false)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .visible(false)
    .build()?;
    Ok(())
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let bindings = app.state::<ShortcutBindings>();
    let status = bindings.status();
    let show = MenuItem::with_id(app, "show", "打开 AnyTips", true, None::<&str>)?;
    let quick = MenuItem::with_id(
        app,
        "quick",
        format!("快捷查找  {}", status.quick_search),
        true,
        None::<&str>,
    )?;
    let capture = MenuItem::with_id(
        app,
        "capture",
        format!("快速记录  {}", status.quick_capture),
        true,
        None::<&str>,
    )?;
    let lock = MenuItem::with_id(app, "lock", "锁定保险库", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quick, &capture, &lock, &quit])?;
    bindings.set_tray_items(quick.clone(), capture.clone());

    TrayIconBuilder::with_id("anytips-tray")
        .tooltip("AnyTips")
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "quick" => show_quick(app, false),
            "capture" => show_quick(app, true),
            "lock" => {
                if let Some(state) = app.try_state::<AppState>() {
                    let _ = state.sync.lock().map(|mut sync| sync.stop());
                    if let Ok(mut vault) = state.vault.lock() {
                        let _ = vault.lock();
                    }
                }
                show_main(app);
                let _ = app.emit("vault-locked", ());
            }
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
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn setup_shortcuts(app: &AppHandle) {
    app.state::<ShortcutBindings>().register_configured(app);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let Some(bindings) = app.try_state::<ShortcutBindings>() else {
                        return;
                    };
                    match bindings.action_for(shortcut) {
                        Some(QuickAction::Search) => show_quick(app, false),
                        Some(QuickAction::Capture) => show_quick(app, true),
                        None => {}
                    }
                })
                .build(),
        )
        .setup(|app| {
            let root = data_root();
            app.manage(AppState::new(root.clone()).map_err(std::io::Error::other)?);
            app.manage(ShortcutBindings::new(root));
            build_quick_window(app.handle())?;
            setup_tray(app)?;
            setup_shortcuts(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::vault_status,
            commands::vault_init,
            commands::vault_unlock,
            commands::vault_lock,
            commands::vault_change_password,
            commands::compact_and_rotate,
            commands::vault_reset,
            commands::list_items,
            commands::search_items,
            commands::get_item,
            commands::create_item,
            commands::update_item,
            commands::delete_item,
            commands::reveal_secret,
            commands::list_conflicts,
            commands::resolve_conflict,
            commands::copy_text,
            commands::sync_status,
            commands::sync_list_peers,
            commands::sync_pair_offer,
            commands::sync_join_offer,
            commands::sync_now,
            commands::sync_revoke_peer,
            commands::sync_update_peer_address,
            commands::shortcut_get,
            commands::shortcut_set,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AnyTips");
}
