//! Proposals and the read-only context the Launchpad CLI tool reads (`/api/context/*`, workspace-scoped JSON
//! without secrets).

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use launchpad_core::model::Session;
use launchpad_automation::proposals::{self, Create, Proposal};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Ctx;
use crate::error::{ApiError, ApiResult};

pub fn router() -> Router<Ctx> {
    Router::new()
        .route("/api/proposals", get(list).post(create))
        .route("/api/proposals/{id}/accept", post(accept))
        .route("/api/proposals/{id}/dismiss", post(dismiss))
        .route("/api/proposals/{id}/edit", post(edited))
        .route("/api/proposals/{id}/recheck", post(recheck))
        .route("/api/proposals/{id}/ran", post(ran))
        .route("/api/proposals/{id}/reply", post(reply))
        .route("/api/context/folders", get(folders))
        .route("/api/context/bots", get(bots))
        .route("/api/context/bots/{id}", get(bot))
        .route("/api/context/sessions", get(sessions))
        .route("/api/context/sessions/{id}", get(session))
        .route("/api/context/profiles", get(profiles))
        .route("/api/context/presets", get(presets))
        .route("/api/context/schedules", get(schedules))
}

fn bad(e: anyhow::Error) -> ApiError {
    ApiError::bad_request(format!("{e:#}"))
}

async fn list(State(s): State<Ctx>, Query(q): Query<Scope>) -> ApiResult<Vec<Proposal>> {
    let mut proposals = proposals::list(&s.app).await?;
    if let Some(w) = q.workspace.filter(|w| !w.is_empty() && w != "all") {
        let workspaces = launchpad_core::workspace::list(&s.app).await?;
        let ws = workspaces.iter().find(|x| x.id == w || x.name.eq_ignore_ascii_case(&w)).ok_or_else(|| ApiError::not_found(format!("no workspace {w}")))?;
        proposals.retain(|p| p.workspace_id.as_deref() == Some(&ws.id));
    }
    Ok(Json(proposals))
}
async fn create(State(s): State<Ctx>, Json(c): Json<Create>) -> ApiResult<Proposal> {
    Ok(Json(proposals::create(&s.app, c).await.map_err(bad)?))
}
#[derive(Deserialize)]
struct AcceptQuery {
    /// The browser's IANA time zone, for routines and crons.
    time_zone: Option<String>,
}
async fn accept(State(s): State<Ctx>, Path(id): Path<String>, agent: Option<axum::Extension<launchpad_http::AgentSession>>, Query(q): Query<AcceptQuery>) -> ApiResult<Proposal> {
    Ok(Json(proposals::accept_in(&s.app, &id, q.time_zone, agent.map(|a| a.0.0)).await.map_err(bad)?))
}
async fn dismiss(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Proposal> {
    Ok(Json(proposals::dismiss(&s.app, &id).await.map_err(bad)?))
}
async fn edited(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Proposal> {
    Ok(Json(proposals::edited(&s.app, &id).await.map_err(bad)?))
}
/// A ready card's action ran from the owner's click.
async fn ran(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Proposal> {
    Ok(Json(proposals::ran(&s.app, &id).await.map_err(bad)?))
}
#[derive(Deserialize)]
struct Reply {
    text: String,
}
/// The owner's reply to a report, sent to its author's thread.
async fn reply(State(s): State<Ctx>, Path(id): Path<String>, Json(r): Json<Reply>) -> ApiResult<Proposal> {
    Ok(Json(proposals::reply(&s.app, &id, &r.text).await.map_err(bad)?))
}
async fn recheck(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Proposal> {
    Ok(Json(proposals::recheck(&s.app, &id).await.map_err(bad)?))
}

#[derive(Deserialize)]
struct Scope {
    workspace: Option<String>,
}


/// The workspace (by ID or name) and its folder IDs; None means every folder.
async fn scope(s: &Ctx, workspace: Option<&str>) -> Result<Option<Vec<String>>, ApiError> {
    let Some(w) = workspace.filter(|w| !w.is_empty() && *w != "all") else { return Ok(None) };
    let all = launchpad_core::workspace::list(&s.app).await?;
    let ws = all.iter().find(|x| x.id == w || x.name.eq_ignore_ascii_case(w)).ok_or_else(|| ApiError::not_found(format!("no workspace {w}")))?;
    Ok(Some(launchpad_core::workspace::project_ids(&s.app, &ws.id).await?))
}

async fn folders(State(s): State<Ctx>, Query(q): Query<Scope>) -> ApiResult<Value> {
    let ids = scope(&s, q.workspace.as_deref()).await?;
    let list = launchpad_core::projects::list(&s.app).await?;
    // Temporary folders belong to their agents: they are not folders to work on.
    Ok(Json(json!(list.into_iter().filter(|p| !p.is_temp && ids.as_ref().is_none_or(|ids| ids.contains(&p.id))).map(|p| json!({
        "id": p.id, "name": p.name, "path": p.path, "description": p.description, "github": p.gh_repo,
        "kind": if p.home_git { "git" } else if p.plain { "plain" } else { "local" },
    })).collect::<Vec<_>>())))
}

/// Bots without their instructions' history: name, the start of their BOT.md (`bots show` reads all of it), profile,
/// folder and the current session.
async fn bots(State(s): State<Ctx>, Query(q): Query<Scope>) -> ApiResult<Value> {
    let ws = match q.workspace.as_deref().filter(|w| !w.is_empty() && *w != "all") {
        Some(w) => Some(launchpad_core::workspace::list(&s.app).await?.into_iter().find(|x| x.id == w || x.name.eq_ignore_ascii_case(w)).ok_or_else(|| ApiError::not_found(format!("no workspace {w}")))?.id),
        None => None,
    };
    let list = launchpad_core::bots::list(&s.app).await.map_err(bad)?;
    let folders = launchpad_core::projects::list(&s.app).await?;
    Ok(Json(json!(list.into_iter().filter(|b| ws.as_ref().is_none_or(|w| &b.workspace_id == w)).map(|b| {
        let thread = launchpad_core::bots::all_sessions(&s.app, &b.id);
        let open_list = launchpad_core::bot_threads::open_sessions(&s.app, &b.id);
        // The most recent open thread's session.
        let current = open_list.iter().max_by_key(|x| x.status_since);
        let open: Vec<Value> = open_list.iter().map(|x| json!({"thread": launchpad_core::bot_threads::of(x), "session": session_json(x)})).collect();
        json!({
            "id": b.id, "name": b.settings.name, "workspace_id": b.workspace_id, 
            // A preview only, never a text to save back: `bots show <id>` (GET /api/bots/{id}) gives the whole BOT.md.
            "instructions_preview": b.instructions.chars().take(400).collect::<String>(), "instructions_chars": b.instructions.chars().count(),
            "instructions_truncated": b.instructions.chars().count() > 400,
            "profile": b.settings.profile, "folder_id": b.settings.folder, "folder": b.settings.folder.as_ref().map(|f| folders.iter().find(|p| &p.id == f).map_or("a removed folder", |p| p.name.as_str()).to_string()).unwrap_or_else(|| "a temporary folder per session".into()),
            "current_session": current.map(session_json), "open_threads": open, "sessions": thread.len(),
        })
    }).collect::<Vec<_>>())))
}

/// `launchpad bots show <id>`: one bot with its whole BOT.md, the text to start an edit of its instructions from.
async fn bot(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<launchpad_core::bots::Bot> {
    Ok(Json(launchpad_core::bots::get(&s.app, &id).await.map_err(|e| ApiError::not_found(format!("{e:#}")))?))
}

fn session_json(s: &Session) -> Value {
    json!({
        "id": s.id, "title": s.title, "status": s.status, "needs_you": s.needs_you(), "folder_id": s.project_id, "cwd": s.cwd,
        "harness": s.harness, "profile": s.launch_spec.profile, "started_at": s.started_at, "status_since": s.status_since,
        "last_message": s.last_message, "open_question": s.open_question, "sleeping_until": s.sleep.as_ref().filter(|_| s.sleeping()).and_then(|z| z.until), "sleeping_waits_for": s.sleep.as_ref().filter(|z| s.sleeping() && !z.waits.is_empty()).map(|z| &z.waits),
        "runner_id": s.runner_id, "generation": s.generation, "ended_at": s.ended_at, "live": s.live, "bot": s.launch_spec.bot.as_ref().map(|b| &b.id),
    })
}

async fn sessions(State(s): State<Ctx>, Query(q): Query<Scope>) -> ApiResult<Value> {
    let ids = scope(&s, q.workspace.as_deref()).await?;
    let list: Vec<Value> = s.app.sessions.list().iter()
        .filter(|x| ids.as_ref().is_none_or(|ids| x.project_id.as_ref().is_some_and(|p| ids.contains(p))))
        .map(session_json).collect();
    Ok(Json(json!(list)))
}

async fn session(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Value> {
    let x = s.app.sessions.get(&id).ok_or_else(|| ApiError::not_found("no such session"))?;
    let mut v = session_json(&x);
    v["prompt"] = json!(x.launch_spec.text.chars().take(4000).collect::<String>());
    v["usage"] = json!(x.usage);
    v["workspace_id"] = json!(launchpad_core::kb::workspace_of_session(&s.app, &x.id).await);
    if let Some(run) = run_json(&s.app, &x).await {
        v["run"] = run;
    }
    Ok(Json(crate::diagnostics::session_detail(&s, &x, v).await))
}

/// The routine run a bot session's thread belongs to (`bot_threads::run_threads`): its root (`<bot>:<thread>` of the
/// run's own thread), the run's session and routine, a reference to open it, and every thread of its group with its
/// session and state, so agents and the owner follow a handoff back to its run.
async fn run_json(app: &launchpad_core::App, x: &launchpad_core::model::Session) -> Option<Value> {
    use launchpad_core::bot_threads;
    let root = bot_threads::run_of_session(app, x).await?;
    let (bot, thread) = root.split_once(':')?;
    let first = bot_threads::sessions(app, bot, thread).into_iter().next();
    let threads = bot_threads::run_threads(app, &root).await.ok()?;
    Some(json!({
        "root": root,
        "is_root": bot_threads::of(x) == Some(thread) && x.launch_spec.bot.as_ref().is_some_and(|b| b.id == bot),
        "bot": bot,
        "thread": thread,
        "session": first.as_ref().map(|s| s.id.clone()),
        "routine": first.as_ref().and_then(|s| s.launch_spec.from.as_ref().filter(|f| f.kind == launchpad_core::model::SenderKind::Routine).map(|f| f.name.clone())),
        "ref": format!("lp:chat/{bot}/{thread}"),
        "threads": threads.iter().map(|t| {
            let s = bot_threads::session(app, &t.bot_id, &t.id);
            json!({"bot": t.bot_id, "thread": t.id, "title": t.title, "archived": t.archived_at.is_some() || s.as_ref().is_some_and(|s| s.status == launchpad_core::model::SessionStatus::Closed), "session": s.as_ref().map(|s| s.id.clone()), "status": s.as_ref().map(|s| s.status)})
        }).collect::<Vec<_>>(),
    }))
}

/// Profiles without their environment (keys stay private), with the quota of each subscription login.
async fn profiles(State(s): State<Ctx>) -> ApiResult<Value> {
    let config = s.app.config.get();
    let status = s.app.status.get();
    Ok(Json(json!({
        "profiles": config.profiles.iter().map(|p| json!({"id": p.id, "name": p.name, "harness": p.harness, "model": p.model, "effort": p.effort, "billing": p.billing})).collect::<Vec<_>>(),
        "quotas": status.quotas,
    })))
}

async fn presets(State(s): State<Ctx>) -> ApiResult<Value> {
    Ok(Json(json!(s.app.config.get().presets)))
}

/// Scheduled launches and routines, by their workspace (a routine's bot's, a follow-up's session's, else the
/// spec's: its folder, else its own `workspace_id`, so bots without a folder see theirs).
async fn schedules(State(s): State<Ctx>, Query(q): Query<Scope>) -> ApiResult<Value> {
    use launchpad_core::scope;
    let ws = match q.workspace.as_deref().filter(|w| !w.is_empty() && *w != "all") {
        Some(w) => Some(launchpad_core::workspace::list(&s.app).await?.into_iter().find(|x| x.id == w || x.name.eq_ignore_ascii_case(w)).ok_or_else(|| ApiError::not_found(format!("no workspace {w}")))?.id),
        None => None,
    };
    let mut launches: Vec<Value> = vec![];
    for l in launchpad_automation::schedules::list(&s.app).await? {
        let of = match &l.resume_session_id {
            Some(sid) => scope::of_session(&s.app, sid).await,
            None => scope::of_spec(&s.app, &l.spec).await,
        };
        if ws.is_none() || of == ws {
            launches.push(json!({"id": l.id, "title": l.title, "conditions": l.conditions, "status": l.status, "resume_session_id": l.resume_session_id}));
        }
    }
    let mut crons: Vec<Value> = vec![];
    for c in launchpad_automation::crons::list(&s.app).await? {
        let of = match &c.bot_id {
            Some(b) => scope::of_bot(&s.app, b).await,
            None => scope::of_spec(&s.app, &c.spec).await,
        };
        if ws.is_none() || of == ws {
            crons.push(json!({"id": c.id, "title": c.title, "schedule": c.schedule, "next_run_at": c.next_run_at, "paused": c.paused}));
        }
    }
    Ok(Json(json!({"scheduled": launches, "crons": crons})))
}
