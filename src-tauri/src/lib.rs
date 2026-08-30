pub mod agent;
pub mod auth;
pub mod claude;
pub mod config;
pub mod config_api;
pub mod conversation_log;
pub mod core;
pub mod knowledge;
pub mod local_context;
pub mod mcp_server;
pub mod obsidian;
pub mod permissions;
pub mod providers;
pub mod secrets;
pub mod server;

/// Loki's desktop app is a thin native shell (2026-08-30) — no embedded `Core`, no local
/// knowledge store, no local Ollama/Obsidian credentials on this machine at all. It just opens
/// a window pointed at a real `loki-server` instance's URL (`config::DesktopConfig`). The
/// bundled React frontend already knows how to be a plain web client — bearer-token `fetch`
/// calls via `transport.ts`'s `isTauri() === false` path — and Tauri only injects its IPC
/// bridge into locally-loaded content by default, not a remote origin the window navigates to
/// (no `dangerousRemoteDomainIpcAccess` configured here), so `isTauri()` correctly evaluates
/// false in this window with zero frontend changes needed. One `Core` ever running anywhere —
/// on whichever machine runs `loki-server` — not a separate instance per device.
///
/// Replaces an earlier version of this function that ran its own embedded `Core` behind Tauri
/// IPC commands (`send_message_v1`, `get_history_v1`, etc.) — removed entirely, not
/// deauthorized or left dormant, once "one unified information pool, not separate instances"
/// became the explicit goal: a desktop app on a different machine than `loki-server` had a
/// fully separate session/knowledge pool under that model, which is exactly what this fixes.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let desktop_cfg = config::load_desktop();
    let url: tauri::Url = desktop_cfg
        .server_url
        .parse()
        .unwrap_or_else(|e| panic!("desktop.server_url '{}' isn't a valid URL: {e}", desktop_cfg.server_url));

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(url))
                .title("Loki")
                .inner_size(1000.0, 720.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
