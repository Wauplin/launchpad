//! Tasks on Home (`launchpad_automation::tasks`): the list, one task, and its writes (`task.*` in the action list).
//! Runners forward every `/api/tasks…` request to Home, which checks an agent's workspace
//! (`agent_auth::within_workspace`) and its access: every level reads; propose writes (create, edit, close and
//! reopen, events, resources, merge, verified, coverage, link its own session), stamped with the session's bot or
//! title from Home's own records. Ask (a message to the assignee's thread) is the owner's.
use std::collections::BTreeSet;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use launchpad_automation::tasks::{self, Actor, Edit, ListQuery, NewEvent, ResourceInput, Task, TaskCoverage, TaskDetail, TaskList, TaskWrite, Upsert};
use launchpad_http::AgentSession;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Ctx;
use crate::error::{ApiError, ApiResult};

pub fn router() -> Router<Ctx> {
    Router::new()
        .route("/api/tasks/{workspace}", get(list).post(upsert))
        .route("/api/tasks/{workspace}/_find", get(find))
        .route("/api/tasks/{workspace}/_verified", post(verified))
        .route("/api/tasks/{workspace}/_coverage", post(coverage))
        .route("/api/tasks/{workspace}/{task}", get(show).patch(edit))
        .route("/api/tasks/{workspace}/{task}/events", post(event))
        .route("/api/tasks/{workspace}/{task}/resources", post(resource_add))
        .route("/api/tasks/{workspace}/{task}/resources/remove", post(resource_rm))
        .route("/api/tasks/{workspace}/{task}/link", post(link))
        .route("/api/tasks/{workspace}/{task}/merge", post(merge))
        .route("/api/tasks/{workspace}/{task}/ask", post(ask))
}

fn bad(e: anyhow::Error) -> ApiError {
    ApiError::bad_request(format!("{e:#}"))
}

fn actor(s: &Ctx, agent: &Option<Extension<AgentSession>>) -> Result<Actor, ApiError> {
    match agent {
        Some(a) => Actor::of_session(&s.app, &a.0.0).map_err(bad),
        None => Ok(Actor::owner()),
    }
}

async fn list(State(s): State<Ctx>, Path(ws): Path<String>, Query(q): Query<ListQuery>) -> ApiResult<TaskList> {
    let mut l = tasks::list(&s.app, &ws, q).await.map_err(bad)?;
    if l.tasks.iter().any(|t| !t.resources.is_empty())
        && let Ok(today) = launchpad_core::today::compute(&s.app).await
    {
        let items: Vec<_> = today.items.into_iter().filter(|i| i.workspaces.is_empty() || i.workspaces.contains(&ws)).collect();
        for t in &l.tasks {
            let keys: BTreeSet<String> = t.resources.iter().map(|r| r.key.clone()).collect();
            let n = items.iter().filter(|i| tasks::today_matches(i, &keys)).count() as u32;
            if n > 0 {
                l.today.insert(t.id.clone(), n);
            }
        }
    }
    Ok(Json(l))
}

#[derive(Deserialize, Default)]
struct FindQuery {
    resource: Option<String>,
    key: Option<String>,
    #[serde(default)]
    q: String,
}

async fn find(State(s): State<Ctx>, Path(ws): Path<String>, Query(q): Query<FindQuery>) -> ApiResult<Vec<Task>> {
    if q.resource.is_none() && q.key.is_none() && q.q.trim().is_empty() {
        return Err(ApiError::bad_request("give --resource <url>, --key <key> or words"));
    }
    Ok(Json(tasks::find_tasks(&s.app, &ws, q.resource, q.key, q.q).await.map_err(bad)?))
}

async fn upsert(State(s): State<Ctx>, Path(ws): Path<String>, agent: Option<Extension<AgentSession>>, Json(b): Json<Upsert>) -> ApiResult<TaskWrite> {
    let by = actor(&s, &agent)?;
    Ok(Json(tasks::upsert_task(&s.app, &ws, b, by).await.map_err(bad)?))
}

/// One task with its timeline, sessions and the Today items about its resources.
async fn show(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>) -> ApiResult<TaskDetail> {
    let mut d = tasks::detail(&s.app, &ws, &task).await.map_err(|e| ApiError::not_found(format!("{e:#}")))?;
    let keys: BTreeSet<String> = d.task.resources.iter().map(|r| r.key.clone()).collect();
    if !keys.is_empty()
        && let Ok(t) = launchpad_core::today::compute(&s.app).await
    {
        d.today = t.items.into_iter().filter(|i| (i.workspaces.is_empty() || i.workspaces.contains(&ws)) && tasks::today_matches(i, &keys)).collect();
    }
    Ok(Json(d))
}

async fn edit(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>, agent: Option<Extension<AgentSession>>, Json(b): Json<Edit>) -> ApiResult<TaskWrite> {
    let by = actor(&s, &agent)?;
    Ok(Json(tasks::edit_task(&s.app, &ws, &task, b, by).await.map_err(bad)?))
}

async fn event(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>, agent: Option<Extension<AgentSession>>, Json(b): Json<NewEvent>) -> ApiResult<TaskWrite> {
    let by = actor(&s, &agent)?;
    Ok(Json(tasks::event(&s.app, &ws, &task, b, by).await.map_err(bad)?))
}

async fn resource_add(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>, agent: Option<Extension<AgentSession>>, Json(b): Json<ResourceInput>) -> ApiResult<TaskWrite> {
    let by = actor(&s, &agent)?;
    Ok(Json(tasks::resource_add(&s.app, &ws, &task, b, by).await.map_err(bad)?))
}

#[derive(Deserialize)]
struct Url {
    url: String,
}

async fn resource_rm(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>, Json(b): Json<Url>) -> ApiResult<TaskWrite> {
    Ok(Json(tasks::resource_rm(&s.app, &ws, &task, b.url).await.map_err(bad)?))
}

#[derive(Deserialize)]
struct LinkBody {
    session_id: String,
}

/// An agent links only its own session (agents have no general topic write); the owner any of the workspace.
async fn link(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>, agent: Option<Extension<AgentSession>>, Json(b): Json<LinkBody>) -> ApiResult<TaskWrite> {
    if let Some(a) = &agent
        && a.0.0 != b.session_id
    {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "an agent links only its own session to a task (`--session-id` defaults to it)"));
    }
    let by = actor(&s, &agent)?;
    Ok(Json(tasks::link(&s.app, &ws, &task, &b.session_id, by).await.map_err(bad)?))
}

#[derive(Deserialize)]
struct MergeBody {
    into: String,
}

async fn merge(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>, agent: Option<Extension<AgentSession>>, Json(b): Json<MergeBody>) -> ApiResult<TaskWrite> {
    let by = actor(&s, &agent)?;
    Ok(Json(tasks::merge_tasks(&s.app, &ws, &task, &b.into, by).await.map_err(bad)?))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct VerifiedBody {
    tasks: Vec<String>,
    /// Every open task assigned to the caller (its bot, or the owner).
    mine: bool,
}

async fn verified(State(s): State<Ctx>, Path(ws): Path<String>, agent: Option<Extension<AgentSession>>, Json(b): Json<VerifiedBody>) -> ApiResult<Value> {
    let by = actor(&s, &agent)?;
    let mine = b.mine.then(|| if by.kind == "owner" { Some("owner".to_string()) } else { by.id.clone() }).flatten();
    if b.mine && mine.is_none() {
        return Err(ApiError::bad_request("--all-mine needs a bot's session: name the tasks instead"));
    }
    if b.tasks.is_empty() && mine.is_none() {
        return Err(ApiError::bad_request("name the tasks, or --all-mine"));
    }
    Ok(Json(json!({"verified": tasks::mark_verified(&s.app, &ws, b.tasks, mine).await.map_err(bad)?})))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CoverageBody {
    source: String,
    partial: bool,
    note: String,
}

async fn coverage(State(s): State<Ctx>, Path(ws): Path<String>, agent: Option<Extension<AgentSession>>, Json(b): Json<CoverageBody>) -> ApiResult<TaskCoverage> {
    let by = actor(&s, &agent)?;
    Ok(Json(tasks::set_coverage(&s.app, &ws, b.source, b.partial, b.note, by).await.map_err(bad)?))
}

#[derive(Deserialize)]
struct AskBody {
    text: String,
}

/// Ask: the owner's question goes to the assignee bot's thread of this task, with the task as context.
async fn ask(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>, agent: Option<Extension<AgentSession>>, Json(b): Json<AskBody>) -> ApiResult<Value> {
    if agent.is_some() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Ask on a task is the owner's: bots talk to each other with `launchpad dm`"));
    }
    Ok(Json(Box::pin(tasks::ask(&s.app, &ws, &task, &b.text)).await.map_err(bad)?))
}
