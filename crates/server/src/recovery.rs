//! Recovery mode: the daemon could not start (`App::start` failed, for example a Home backup that cannot be
//! restored). Instead of exiting, and on a Space restarting in a loop, it listens on its own port on 127.0.0.1 and
//! explains why, until it is stopped. It opens no database and runs no backup, pruning, runner or agent, so it
//! changes nothing on disk or in the backup destination. `/api/health` answers 503 with `{"recovery": <reason>}`,
//! which the Space's entry point shows on its own page; every other path answers the same page.

use anyhow::{Context, Result};
use axum::Router;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn page(role: &str, reason: &str) -> String {
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>Launchpad: recovery mode</title>
<body style="font: 13px system-ui, sans-serif; max-width: 720px; margin: 48px auto; padding: 0 16px">
<h1 style="font-size: 18px">Launchpad {role} did not start</h1>
<p>The daemon is in recovery mode: it changed nothing on disk or in the backup destination and runs no agents, backups or schedules. Fix the cause below, then restart the daemon (on a Space: restart the Space).</p>
<pre style="white-space: pre-wrap; padding: 12px; border: 1px solid #8884; border-radius: 6px">{}</pre>
<p>The daemon log has the details.</p>
</body>"#,
        escape(reason)
    )
}

/// Serves the recovery page on `port` until a stop signal. Returns once stopped.
pub async fn serve_recovery(role: &str, port: u16, error: &anyhow::Error) -> Result<()> {
    let reason = format!("{error:#}");
    tracing::error!("recovery mode: {reason}");
    let html = page(role, &reason);
    let health = serde_json::json!({ "recovery": reason }).to_string();
    let router = Router::new()
        .route("/api/health", axum::routing::get(move || async move { (StatusCode::SERVICE_UNAVAILABLE, [(header::CONTENT_TYPE, "application/json")], health) }))
        .fallback(move || async move { (StatusCode::SERVICE_UNAVAILABLE, [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], html).into_response() });
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.with_context(|| format!("bind 127.0.0.1:{port} for recovery mode"))?;
    tracing::info!("recovery mode: explaining the failure on http://127.0.0.1:{port}");
    axum::serve(listener, router).with_graceful_shutdown(crate::shutdown_signal()).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn page_escapes_the_reason() {
        let p = super::page("Home", "<script>&");
        assert!(p.contains("&lt;script&gt;&amp;") && !p.contains("<script>"));
    }
}
