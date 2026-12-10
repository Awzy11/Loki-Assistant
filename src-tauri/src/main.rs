// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // WebKitGTK 2.54.3 + mesa 26.3 aborted the renderer at launch (2026-12-10). The DMA-BUF renderer is the usual
    // culprit; turn it off unless the user set it either way. Must happen before Tauri creates the webview.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    loki_lib::run()
}
