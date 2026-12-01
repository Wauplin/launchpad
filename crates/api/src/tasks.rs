//! Tasks on Home (`launchpad_automation::tasks`): the workspace's shared todo list (`task.*` in the action list).
//! Runners forward every `/api/tasks…` request to Home, which checks an agent's workspace
//! (`agent_auth::within_workspace`) and its access: every level reads; propose writes (add, edit, done and reopen,
//! links, delete), like the owner.
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use launchpad_automation::tasks::{self, Edit, New, Task, TaskList, TaskWrite};
use serde::Deserialize;

use crate::Ctx;
use crate::error::{ApiError, ApiResult};

pub fn router() -> Router<Ctx> {
    Router::new()
        .route("/api/tasks/{workspace}", get(list).post(create))
        .route("/api/tasks/{workspace}/_find", get(find))
        .route("/api/tasks/{workspace}/{task}", get(show).patch(edit).delete(delete))
        .route("/api/tasks/{workspace}/{task}/links", post(link_add))
        .route("/api/tasks/{workspace}/{task}/links/remove", post(link_rm))
}

fn bad(e: anyhow::Error) -> ApiError {
    ApiError::bad_request(format!("{e:#}"))
}

#[derive(Deserialize, Default)]
struct ListQuery {
    state: Option<String>,
}

async fn list(State(s): State<Ctx>, Path(ws): Path<String>, Query(q): Query<ListQuery>) -> ApiResult<TaskList> {
    Ok(Json(tasks::list(&s.app, &ws, q.state).await.map_err(bad)?))
}

#[derive(Deserialize, Default)]
struct FindQuery {
    resource: Option<String>,
    #[serde(default)]
    q: String,
}

async fn find(State(s): State<Ctx>, Path(ws): Path<String>, Query(q): Query<FindQuery>) -> ApiResult<Vec<Task>> {
    if q.resource.is_none() && q.q.trim().is_empty() {
        return Err(ApiError::bad_request("give --resource <url> or words"));
    }
    Ok(Json(tasks::find_tasks(&s.app, &ws, q.resource, q.q).await.map_err(bad)?))
}

async fn create(State(s): State<Ctx>, Path(ws): Path<String>, Json(b): Json<New>) -> ApiResult<TaskWrite> {
    Ok(Json(tasks::create_task(&s.app, &ws, b).await.map_err(bad)?))
}

async fn show(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>) -> ApiResult<Task> {
    Ok(Json(tasks::get(&s.app, &ws, &task).await.map_err(|e| ApiError::not_found(format!("{e:#}")))?))
}

async fn edit(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>, Json(b): Json<Edit>) -> ApiResult<TaskWrite> {
    Ok(Json(tasks::edit_task(&s.app, &ws, &task, b).await.map_err(bad)?))
}

async fn delete(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>) -> ApiResult<TaskWrite> {
    Ok(Json(tasks::delete_task(&s.app, &ws, &task).await.map_err(bad)?))
}

#[derive(Deserialize)]
struct Url {
    url: String,
}

async fn link_add(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>, Json(b): Json<Url>) -> ApiResult<TaskWrite> {
    Ok(Json(tasks::link_add(&s.app, &ws, &task, b.url).await.map_err(bad)?))
}

async fn link_rm(State(s): State<Ctx>, Path((ws, task)): Path<(String, String)>, Json(b): Json<Url>) -> ApiResult<TaskWrite> {
    Ok(Json(tasks::link_rm(&s.app, &ws, &task, b.url).await.map_err(bad)?))
}
