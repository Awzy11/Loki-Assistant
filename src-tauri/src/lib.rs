pub mod paths;
pub mod hierarchy;
pub mod usage_ledger;
pub mod version;
pub mod agent;
pub mod agent_limits;
pub mod auth;
pub mod bridge;
pub mod bus;
pub mod claude;
pub mod commands;
pub mod config;
pub mod config_api;
pub mod content_classifier;
pub mod context_stats;
pub mod context_window;
pub mod conversation_log;
pub mod device;
pub mod core;
pub mod jobs;
pub mod schedules;
pub mod spaces;
pub mod main_chat;
pub mod levels;
pub mod shared_context;
pub mod start_page;
pub mod checkin;
pub mod memory_marks;
pub mod engines;
pub mod audit;
pub mod event_log;
pub mod events;
pub mod home_cache;
pub mod setup;
pub mod improve;
pub mod lessons;
pub mod knowledge;
pub mod local_context;
pub mod mcp_hub;
pub mod profile;
pub mod mcp_manage;
pub mod needs_you;
pub mod mcp_server;
pub mod obsidian;
pub mod note_ops;
pub mod routine_pipeline;
pub mod activity_log;
pub mod permission_rules;
pub mod permissions;
pub mod providers;
pub mod proactive;
pub mod push;
pub mod router;
pub mod safety;
pub mod secrets;
pub mod server;
pub mod skills;
pub mod pdf_export;
pub mod daily_brief;
pub mod private;
pub mod tool_home;
pub mod note_store;
pub mod briefing_providers;
pub use private::{finance_brief, homelab, troubleshoot};
pub mod files;
pub mod request_watch;
pub mod tool_policy;
pub mod session_store;

/// #13 (device-context snapshot) — the one deliberate, narrow exception to the thin-client
/// refactor's "no local IPC" rule (see `run`'s doc comment below). Shells out to `grim`
/// (Wayland/wlroots screenshot tool — already present on this Hyprland/Omarchy machine) to
/// capture the whole screen, returns it as a base64 PNG string for the frontend to attach to
/// a chat message via `Message::images`. Reachable only from the origin explicitly allowlisted
/// in `capabilities/remote-capture.json` — every other Tauri IPC surface stays closed.
///
/// Full-screen only, not the active window specifically — `grim` can target a geometry (via
/// `slurp` for interactive selection, or `hyprctl activewindow` for the focused window's
/// exact geometry programmatically) but that's a `-g` flag away if narrower scope is ever
/// wanted; whole-screen is the simpler default for "look at what I'm doing" context.
#[cfg(feature = "desktop")]
#[tauri::command]
fn capture_screenshot() -> Result<String, String> {
    use base64::Engine;
    let output =
        std::process::Command::new("grim").arg("-t").arg("png").arg("-").output().map_err(|e| format!("couldn't run grim: {e}"))?;
    if !output.status.success() {
        return Err(format!("grim exited with {}: {}", output.status, String::from_utf8_lossy(&output.stderr)));
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(&output.stdout))
}

/// Runs one `device_*` tool (file read/list/write/edit, shell) on this machine on behalf of the
/// page, which relays requests from `loki-server`. The single device entry point — see
/// `device.rs` for the policy it enforces (protected paths, `[desktop]` switches). Async so a
/// slow shell command doesn't block the webview's IPC thread.
#[cfg(feature = "desktop")]
#[tauri::command]
async fn device_call(name: String, input: serde_json::Value) -> Result<String, String> {
    let cfg = config::load_desktop();
    tauri::async_runtime::spawn_blocking(move || device::call(&name, &input, &cfg))
        .await
        .map_err(|e| e.to_string())?
}

/// Shows a system notification on this machine (`notify-send`). The text is passed as arguments, never through a shell.
#[cfg(feature = "desktop")]
#[tauri::command]
fn notify(title: String, body: String) -> Result<(), String> {
    let clip = |s: &str, n: usize| s.chars().take(n).collect::<String>().replace('<', "‹").replace('>', "›").replace('&', "+");
    std::process::Command::new("notify-send")
        .args(["--app-name=Loki", "--icon=loki", "--"])
        .arg(clip(&title, 120))
        .arg(clip(&body, 600))
        .status()
        .map_err(|e| format!("couldn't run notify-send: {e}"))
        .and_then(|s| s.success().then_some(()).ok_or_else(|| format!("notify-send exited with {s}")))
}

/// A system notification with buttons (`notify-send --action`), waiting until it is answered or dismissed.
/// Returns the key of the button pressed ("default" for a click on the notification itself), or `None` when
/// it was dismissed or timed out. Buttons are fixed pairs of a short key and label; nothing goes through a shell.
#[cfg(feature = "desktop")]
#[tauri::command]
async fn notify_choice(title: String, body: String, actions: Vec<(String, String)>, timeout_secs: Option<u64>) -> Result<Option<String>, String> {
    let clip = |s: &str, n: usize| s.chars().take(n).collect::<String>().replace('<', "‹").replace('>', "›").replace('&', "+");
    let key_ok = |k: &str| !k.is_empty() && k.len() <= 20 && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if actions.len() > 4 || actions.iter().any(|(k, _)| !key_ok(k)) {
        return Err("notify_choice: up to 4 buttons, keys of letters, digits or _".into());
    }
    let timeout = timeout_secs.unwrap_or(600).min(3600);
    tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = std::process::Command::new("notify-send");
        cmd.args(["--app-name=Loki", "--icon=loki", "--urgency=critical", &format!("--expire-time={}", timeout * 1000), "--action=default=Open"]);
        for (k, label) in &actions {
            cmd.arg(format!("--action={k}={}", clip(label, 24)));
        }
        let out = cmd
            .arg("--")
            .arg(clip(&title, 120))
            .arg(clip(&body, 600))
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("couldn't run notify-send: {e}"))?;
        let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok((!picked.is_empty()).then_some(picked))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Loki's desktop app is a thin native shell (2026-08-30) — no embedded `Core`, no local
/// knowledge store, no local Ollama/Obsidian credentials on this machine at all. It just opens
/// a window pointed at a real `loki-server` instance's URL (`config::DesktopConfig`). The
/// bundled React frontend already knows how to be a plain web client — bearer-token `fetch`
/// calls via `transport.ts`'s `isTauri() === false` path — and Tauri only injects its IPC
/// bridge into locally-loaded content by default, not a remote origin the window navigates to
/// (no `dangerousRemoteDomainIpcAccess`/`remote` capability configured for most origins), so
/// `isTauri()` correctly evaluates false in this window with zero frontend changes needed. One
/// `Core` ever running anywhere — on whichever machine runs `loki-server` — not a separate
/// instance per device. One deliberate, narrow exception (#13, 2026-08-31): the specific
/// `loki-server` origin this window loads *is* granted IPC access, via
/// `capabilities/remote-capture.json` — but scoped to that one origin and carrying zero
/// `core:default`/plugin permissions, so `capture_screenshot` (below) is the only thing it can
/// actually reach, not a reopening of the old embedded-IPC surface.
///
/// Replaces an earlier version of this function that ran its own embedded `Core` behind Tauri
/// IPC commands (`send_message_v1`, `get_history_v1`, etc.) — removed entirely, not
/// deauthorized or left dormant, once "one unified information pool, not separate instances"
/// became the explicit goal: a desktop app on a different machine than `loki-server` had a
/// fully separate session/knowledge pool under that model, which is exactly what this fixes.
#[cfg(feature = "desktop")]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let desktop_cfg = config::load_desktop();
    let url: tauri::Url = desktop_cfg
        .server_url
        .parse()
        .unwrap_or_else(|e| panic!("desktop.server_url '{}' isn't a valid URL: {e}", desktop_cfg.server_url));

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![capture_screenshot, device_call, notify, notify_choice])
        .setup(move |app| {
            use tauri_plugin_opener::OpenerExt;
            // This window is a view on the server's web app. Anything that leaves that origin (a Gmail, news or
            // obsidian:// link) goes to the system's handler instead of loading inside the window, where the
            // webview can't show it ("This URL can't be shown").
            let origin = (url.scheme().to_string(), url.host_str().map(str::to_string), url.port_or_known_default());
            let same = move |u: &tauri::Url| matches!(u.scheme(), "about" | "data" | "blob") || (u.scheme() == origin.0 && u.host_str().map(str::to_string) == origin.1 && u.port_or_known_default() == origin.2);
            let (h1, same1) = (app.handle().clone(), same.clone());
            let h2 = app.handle().clone();
            // Sign the window in with this machine's API token (same file the CLI uses), so a new server address
            // doesn't ask for a token nobody has written down. Only set when the page has none of its own.
            let sign_in = dirs_token()
                .map(|t| format!("try{{if(!localStorage.getItem('loki_api_token'))localStorage.setItem('loki_api_token',{});}}catch(e){{}}", serde_json::to_string(&t).unwrap_or_default()))
                .unwrap_or_default();
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(url))
                .initialization_script(&sign_in)
                .title("Loki")
                .inner_size(1000.0, 720.0)
                .on_navigation(move |u| {
                    if same1(u) {
                        return true;
                    }
                    let _ = h1.opener().open_url(u.as_str(), None::<&str>);
                    false
                })
                .on_new_window(move |u, _features| {
                    if !same(&u) {
                        let _ = h2.opener().open_url(u.as_str(), None::<&str>);
                    }
                    tauri::webview::NewWindowResponse::Deny
                })
                .build()
                .map(|w| enable_mic(&w))?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// WebKitGTK ships with getUserMedia switched off, so the Meeting recorder and voice mode had no
/// `navigator.mediaDevices` in the desktop window. Switch media streams on and grant the window's own
/// microphone/camera requests (the window only ever shows the Loki server's origin).
#[cfg(feature = "desktop")]
fn enable_mic(w: &tauri::WebviewWindow) {
    #[cfg(target_os = "linux")]
    let _ = w.with_webview(|wv| {
        use webkit2gtk::glib::object::Cast;
        use webkit2gtk::{PermissionRequestExt, SettingsExt, WebViewExt};
        let view = wv.inner();
        if let Some(settings) = view.settings() {
            settings.set_enable_media_stream(true);
            settings.set_enable_mediasource(true);
        }
        view.connect_permission_request(|_, req| {
            if req.downcast_ref::<webkit2gtk::UserMediaPermissionRequest>().is_some() {
                req.allow();
                true
            } else {
                false
            }
        });
    });
    #[cfg(not(target_os = "linux"))]
    let _ = w;
}

#[cfg(feature = "desktop")]
fn dirs_token() -> Option<String> {
    let home = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    let t = std::fs::read_to_string(home.join("loki/api_token")).ok()?.trim().to_string();
    (!t.is_empty()).then_some(t)
}

pub mod features;
pub use features::{breach, fitness, library, meeting_vault};
pub use features::notes::{backlog_edit, captures, note_tasks, notes_ai, extract};
pub use features::routines::{routine_forms, forms};
pub use features::mail::{mail, mail_inbox, mail_review, newsletters};
pub use features::voice::{speech, recordings};
