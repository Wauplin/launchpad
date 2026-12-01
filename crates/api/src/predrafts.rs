//! Local PRs live on Home. A runner answers `create` and `resolve` for its own worktrees (it pushes the branch
//! first) and forwards everything else to Home.
use crate::{Ctx, error::ApiResult};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, post},
};
use launchpad_core::predrafts::{self, Create, MergeLocal, Patch, Publish};
use serde::Deserialize;
use serde_json::{Value, json};
pub fn router() -> Router<Ctx> {
    Router::new()
        .route("/api/predrafts", get(list).post(create))
        .route("/api/predrafts/resolve", get(resolve))
        .route("/api/predrafts/{id}", get(detail).patch(update))
        .route("/api/predrafts/{id}/record", get(record))
        .route("/api/predrafts/{id}/{action}", post(action))
}
/// Runner: sends the request to Home and returns its answer.
async fn home(s: &Ctx, method: &str, path: &str, body: Option<Value>) -> Option<ApiResult<Value>> {
    if launchpad_core::home_git::here(&s.app) {
        return None;
    }
    Some(launchpad_core::home_link::home_request(method, path, body).await.map(Json).map_err(|e| crate::ApiError::bad_request(format!("{e:#}"))))
}
#[derive(Deserialize)]
struct ListQuery {
    /// Workspace IDs, comma-separated: only their Local PRs (agents and runners read their own workspaces').
    workspace: Option<String>,
}
async fn list(State(s): State<Ctx>, Query(q): Query<ListQuery>) -> ApiResult<Value> {
    if let Some(r) = home(&s, "GET", "/api/predrafts", None).await { return r; }
    let mut all = predrafts::list(&s.app).await?;
    if let Some(w) = q.workspace {
        let keep: Vec<&str> = w.split(',').collect();
        let folders: std::collections::HashMap<String, Option<String>> = launchpad_core::projects::list(&s.app).await?.into_iter().map(|p| (p.id, p.workspace_id)).collect();
        all.retain(|p| folders.get(&p.project_id).cloned().flatten().is_some_and(|ws| keep.contains(&ws.as_str())));
    }
    Ok(Json(json!(all)))
}
/// Home never reads a worktree folder: a Local PR of a worktree (`cwd`) is created on its session's runner
/// (`runners::relay` routes requests that name the session).
fn no_worktree_on_home(s: &Ctx) -> Result<(), crate::ApiError> {
    if s.app.paths.role == launchpad_core::role::Role::Home {
        return Err(crate::ApiError::bad_request("Home has no worktrees: create this Local PR from the agent's session (reload the page and try again)."));
    }
    Ok(())
}
async fn create(State(s): State<Ctx>, Json(q): Json<Create>) -> ApiResult<Value> {
    if q.cwd.is_some() {
        no_worktree_on_home(&s)?;
    }
    if q.cwd.is_none() && let Some(r) = home(&s, "POST", "/api/predrafts", Some(serde_json::to_value(&q)?)).await { return r; }
    Ok(Json(json!(predrafts::create(&s.app, q).await?)))
}
#[derive(Deserialize)]
struct Cwd {
    cwd: String,
}
async fn resolve(State(s): State<Ctx>, Query(q): Query<Cwd>) -> ApiResult<Value> {
    no_worktree_on_home(&s)?;
    Ok(Json(json!(predrafts::resolve(&s.app, &q.cwd).await?)))
}
async fn record(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Value> {
    if let Some(r) = home(&s, "GET", &format!("/api/predrafts/{id}/record"), None).await { return r; }
    Ok(Json(json!(predrafts::get(&s.app, &id).await?)))
}
async fn detail(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Value> {
    if let Some(r) = home(&s, "GET", &format!("/api/predrafts/{id}"), None).await { return r; }
    Ok(Json(predrafts::detail(&s.app, &id, false).await?))
}
async fn update(State(s): State<Ctx>, Path(id): Path<String>, Json(q): Json<Value>) -> ApiResult<Value> {
    if let Some(r) = home(&s, "PATCH", &format!("/api/predrafts/{id}"), Some(q.clone())).await { return r; }
    let q: Patch = serde_json::from_value(q)?;
    Ok(Json(json!(predrafts::update(&s.app, &id, q).await?)))
}
async fn action(State(s): State<Ctx>, Path((id, a)): Path<(String, String)>, agent: Option<axum::Extension<launchpad_http::AgentSession>>, Json(q): Json<Value>) -> ApiResult<Value> {
    // An agent's `launchpad pr publish` and `pr update --github` write automatically; the owner's click manually.
    let origin = launchpad_core::attribution::Origin::of_caller(agent.is_some());
    if let Some(r) = home(&s, "POST", &format!("/api/predrafts/{id}/{a}"), Some(q.clone())).await { return r; }
    let v = match a.as_str() {
        "refresh" => predrafts::detail(&s.app, &id, true).await?,
        "feedback" => {
            predrafts::feedback(&s.app, &id).await?;
            json!({"ok":true})
        }
        "discard" => json!(predrafts::discard(&s.app, &id).await?),
        "reopen" => json!(predrafts::reopen(&s.app, &id).await?),
        "unlock" => json!(predrafts::unlock(&s.app, &id).await?),
        "publish" => json!(predrafts::publish(&s.app, &id, serde_json::from_value::<Publish>(q)?, origin).await?),
        "update-published" => json!(predrafts::update_published(&s.app, &id, serde_json::from_value::<predrafts::PublishedText>(q)?, origin).await?),
        "publish-set" => json!(predrafts::publish_set(&s.app, &id, serde_json::from_value::<predrafts::PublishSet>(q)?, origin).await?),
        "link-pr" => json!(predrafts::link_pr(&s.app, &id, serde_json::from_value::<predrafts::LinkPr>(q)?).await?),
        "merge-local" => json!(predrafts::merge_local(&s.app, &id, serde_json::from_value::<MergeLocal>(q)?).await?),
        _ => return Err(anyhow::anyhow!("unknown Local PR action").into()),
    };
    // Evidence on the tasks that name this Local PR (or its pull request).
    if matches!(a.as_str(), "publish" | "merge-local")
        && let Ok(p) = predrafts::get(&s.app, &id).await
    {
        let ws = launchpad_core::scope::of_project(&s.app, &p.project_id).await;
        let resource = format!("lp:local-pr/{id}");
        if a == "publish" {
            launchpad_automation::tasks::observe(&s.app, ws.as_deref(), &resource, "opened", p.published_url.as_deref(), &format!("Local PR published: {}", p.title)).await;
        } else {
            launchpad_automation::tasks::observe(&s.app, ws.as_deref(), &resource, "merged", Some(&resource), &format!("Local PR merged: {}", p.title)).await;
        }
    }
    Ok(Json(v))
}
