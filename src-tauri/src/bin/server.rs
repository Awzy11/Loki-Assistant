use loki_lib::core::Core;
use loki_lib::{config, server};
use std::path::PathBuf;
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Defaults to INFO if RUST_LOG isn't set — enough for TraceLayer's per-request lines
    // (method, path, status, latency) without needing to opt in explicitly every deploy.
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let cfg = config::load()?;
    let core = Arc::new(Core::new(cfg));
    core.spawn_knowledge_reconciliation();

    let bind = std::env::var("LOKI_BIND").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port: u16 = std::env::var("LOKI_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8420);
    let static_dir: PathBuf = std::env::var("LOKI_STATIC_DIR").unwrap_or_else(|_| "dist".to_string()).into();

    let static_dir = if static_dir.exists() {
        Some(static_dir)
    } else {
        eprintln!(
            "warning: static dir '{}' not found — serving API only, no frontend. \
             Run `npm run build` and either set LOKI_STATIC_DIR or run this from the project root.",
            static_dir.display()
        );
        None
    };

    let app = server::router(core, static_dir);
    let addr = format!("{bind}:{port}");
    println!("Loki web server listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
