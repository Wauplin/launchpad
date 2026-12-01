//! Incoming hooks on Home (`launchpad_channels::hooks`). Runners forward `/api/connections` to Home.
//! `POST /hooks/<id>` skips the browser sign-in: it authenticates with the hook's own secret.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use launchpad_channels::hooks::{self, CreatedHook, NewHook};
use serde_json::{Value, json};

use crate::Ctx;
use crate::error::{ApiError, ApiResult};

pub fn router() -> Router<Ctx> {
    Router::new()
        .route("/api/connections", get(overview))
        .route("/api/connections/hooks", post(hook_create))
        .route("/api/connections/hooks/{id}", delete(hook_delete))
        .route("/api/bots/{id}/queued", get(queued))
        .route("/api/bots/{id}/queued/{n}", delete(queued_cancel))
        .route("/api/context/hops", get(hops))
        .route("/hooks/{id}", post(receive).layer(DefaultBodyLimit::max(1 << 20)))
}

/// Home's address in hook URLs: the configured public origin, the Space's host, or the local port.
fn home_origin(app: &launchpad_core::App) -> String {
    if let Ok(Some(o)) = app.config.get().server.origin() {
        return o;
    }
    if let Ok(h) = std::env::var("SPACE_HOST")
        && !h.trim().is_empty()
    {
        return format!("https://{}", h.trim());
    }
    app.paths.base_url()
}

fn bad(e: anyhow::Error) -> ApiError {
    ApiError::bad_request(format!("{e:#}"))
}

async fn overview(State(s): State<Ctx>) -> ApiResult<Value> {
    let app = &s.app;
    let here = launchpad_core::vault::here(app);
    Ok(Json(json!({
        "here": here,
        "origin": home_origin(app),
        "hooks": if here { hooks::list(app).await? } else { vec![] },
    })))
}
async fn hook_create(State(s): State<Ctx>, Json(n): Json<NewHook>) -> ApiResult<CreatedHook> {
    Ok(Json(hooks::create(&s.app, n).await.map_err(bad)?))
}
async fn hook_delete(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Value> {
    hooks::delete(&s.app, &id).await.map_err(bad)?;
    Ok(Json(json!({"ok": true})))
}

/// Hook, channel and agent messages waiting for the bot's current turn to end.
async fn queued(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Vec<hooks::QueuedMessage>> {
    Ok(Json(hooks::queued(&s.app, &id).await.map_err(bad)?))
}
async fn queued_cancel(State(s): State<Ctx>, Path((id, n)): Path<(String, i64)>) -> ApiResult<Value> {
    hooks::cancel(&s.app, &id, n).await.map_err(bad)?;
    Ok(Json(json!({"ok": true})))
}

/// `launchpad hops`: the hop count an agent sends with `X-Launchpad-Hops` when it calls an incoming hook, one after the
/// message its current turn answers (`senders::hops_of`), from Home's records of the CLI token's session.
async fn hops(State(s): State<Ctx>, agent: Option<axum::Extension<launchpad_http::AgentSession>>) -> ApiResult<Value> {
    let Some(a) = agent else { return Err(ApiError::bad_request("only an agent session has a hop count")) };
    Ok(Json(json!({"hops": launchpad_core::senders::hops_of(&s.app, &a.0.0).await + 1})))
}

async fn receive(State(s): State<Ctx>, Path(id): Path<String>, headers: HeaderMap, body: Bytes) -> Response {
    let secret = headers.get("x-launchpad-hook-secret").and_then(|v| v.to_str().ok());
    let hops = headers.get("x-launchpad-hops").map(|v| v.to_str().unwrap_or("?"));
    match hooks::receive(&s.app, &id, secret, hops, &body).await {
        Ok(d) => {
            let note = if d.queued { "queued: the target is busy; the message is sent when its current turn ends" } else { "sent" };
            (StatusCode::ACCEPTED, Json(json!({"ok": true, "session_id": d.session.map(|s| s.id), "queued": d.queued, "status": note}))).into_response()
        }
        Err(hooks::Refused(status, message)) => (StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST), Json(json!({"error": message}))).into_response(),
    }
}
