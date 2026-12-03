use crate::{Ctx, error::ApiResult};
use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{get, post},
};
use launchpad_github::ledger;
use launchpad_github::suggestions::{self, Create, Edit};
use serde_json::{Value, json};
pub fn router() -> Router<Ctx> {
    Router::new()
        .route("/api/suggestions", get(list).post(create))
        .route(
            "/api/suggestions/{id}",
            axum::routing::patch(edit).delete(discard),
        )
        .route("/api/suggestions/{id}/post", post(publish))
        .route("/api/suggestions/ledger", get(ledger))
        .route("/api/suggestions/{id}/shown", post(shown))
        .route("/api/suggestions/{id}/inserted", post(inserted))
        .route("/api/suggestions/{id}/posted-by-hand", post(posted_by_hand))
        .route("/api/suggestions/{id}/dismiss-comment", post(dismiss_comment))
        .route("/api/notes", get(notes).post(write_note))
        .route("/api/context/notes", get(context_notes))
        .route("/api/notes/owner", post(write_owner_note))
        .route("/api/notes/read", post(read_notes))
        .route("/api/notes/{id}", axum::routing::delete(delete_note))
}
#[derive(serde::Deserialize)]
struct NotesQuery {
    repo: String,
    number: u64,
}
/// The private notes about one GitHub item (`GET /api/notes?repo=&number=`, the owner's).
async fn notes(State(s): State<Ctx>, axum::extract::Query(q): axum::extract::Query<NotesQuery>) -> ApiResult<Value> {
    launchpad_github::items::validate(&q.repo)?;
    Ok(Json(json!(launchpad_github::notes::of_item(&s.app, &q.repo, q.number).await?)))
}
#[derive(serde::Deserialize)]
struct ContextNotesQuery {
    repo: String,
    number: u64,
    workspace: String,
}
/// `launchpad notes`: the private notes of one item in a workspace (an agent's own, forced by `agent_auth`), oldest
/// first, each with its link.
async fn context_notes(State(s): State<Ctx>, axum::extract::Query(q): axum::extract::Query<ContextNotesQuery>) -> ApiResult<Value> {
    use launchpad_github::notes;
    launchpad_github::items::validate(&q.repo)?;
    let list = notes::of_item(&s.app, &q.repo, q.number).await?;
    Ok(Json(Value::Array(list.iter().filter(|n| n.workspace_id.as_deref() == Some(q.workspace.as_str())).map(notes::with_link).collect())))
}
/// `launchpad note`: an agent's own write (`agent_auth` checks the body's `session_id`).
async fn write_note(State(s): State<Ctx>, Json(q): Json<launchpad_github::notes::Write>) -> ApiResult<Value> {
    Ok(Json(launchpad_github::notes::with_link(&launchpad_github::notes::write(&s.app, q).await?)))
}
/// `note.write`: the owner's private note on an item's timeline, then a message to each agent that wrote about the
/// item in the workspace (its bot's thread of the item, else its session), else to the item's default bot. The owner's
/// own click: an owner message (no sender header, no hop). A delivery that fails is reported, never fails the note.
async fn write_owner_note(State(s): State<Ctx>, Json(q): Json<launchpad_github::notes::OwnerWrite>) -> ApiResult<Value> {
    use launchpad_core::{bot_threads, bots, model::{GitHubRef, MessageContext}};
    use launchpad_github::notes::{self, Recipient};
    let app = &s.app;
    let note = notes::write_owner(app, &q).await?;
    // Read live (never stored): whether it is a pull request, and its title, for the agents' message.
    let item = launchpad_github::items::issue(app, &q.repo, q.number).await.map_err(|e| tracing::warn!("Owner note {}: reading {}#{}: {e:#}", note.id, q.repo, q.number)).ok();
    let pr = item.as_ref().is_some_and(|v| v["pull_request"].is_object());
    let url = format!("https://github.com/{}/{}/{}", q.repo, if pr { "pull" } else { "issues" }, q.number);
    let title = item.as_ref().and_then(|v| v["title"].as_str()).map(str::to_string);
    let refs = vec![GitHubRef { url: url.clone(), kind: if pr { "pr" } else { "issue" }.into(), repo: q.repo.clone(), number: Some(q.number), title }];
    let text = notes::owner_message(app, &note, &url);
    let mut sent = vec![];
    for r in notes::recipients(app, &q.repo, q.number, &q.workspace).await.unwrap_or_default() {
        let context = MessageContext { github_refs: refs.clone(), ..Default::default() };
        let result = match &r {
            Recipient::Bot { id, .. } => {
                let to = bot_threads::route(bot_threads::Source::Items { refs: &refs });
                bots::message_with(app, id, bots::Message { text: text.clone(), attachments: vec![], context, automatic: false, key: None, to, run_as: None }).await.map(|_| ())
            }
            Recipient::Session { id, .. } => match app.sessions.get(id) {
                Some(x) if x.status != launchpad_core::model::SessionStatus::Closed => launchpad_core::runners::send_anywhere_with(app, id, &text, vec![], context, None).await,
                Some(_) => Err(anyhow::anyhow!("archived")),
                None => Err(anyhow::anyhow!("session not found")),
            },
        };
        let error = result.err().map(|e| format!("{e:#}"));
        if let Some(e) = &error {
            tracing::warn!("Owner note {}: message to {r:?}: {e}", note.id);
        }
        sent.push(json!({"recipient": r, "error": error}));
    }
    Ok(Json(json!({"note": note, "sent": sent})))
}
/// `note.read`: the owner saw the agents' notes of an item, or marks every note of the workspace read.
async fn read_notes(State(s): State<Ctx>, Json(q): Json<launchpad_github::notes::Read>) -> ApiResult<Value> {
    let marked = launchpad_github::notes::mark_read(&s.app, &q).await.map_err(|e| crate::ApiError::bad_request(format!("{e:#}")))?;
    Ok(Json(json!({"marked": marked})))
}
/// `note.delete`: the owner's.
async fn delete_note(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Value> {
    launchpad_github::notes::delete(&s.app, &id).await?;
    Ok(Json(json!({"ok": true})))
}
/// The part of a suggestion a ledger action is about: `body` (the default) or `line:<path>:<line>:<side>`.
#[derive(serde::Deserialize)]
struct Part {
    #[serde(default = "body")]
    part: String,
    #[serde(default)]
    text: Option<String>,
}
fn body() -> String {
    "body".into()
}
#[derive(serde::Deserialize)]
struct LedgerQuery {
    suggestion: Option<String>,
}
async fn ledger(State(s): State<Ctx>, axum::extract::Query(q): axum::extract::Query<LedgerQuery>) -> ApiResult<Value> {
    Ok(Json(json!(ledger::list(&s.app, q.suggestion.as_deref()).await?)))
}
async fn shown(State(s): State<Ctx>, Path(id): Path<String>, Json(q): Json<Part>) -> ApiResult<Value> {
    ledger::shown(&s.app, &id, &q.part).await?;
    Ok(Json(json!({"ok": true})))
}
async fn inserted(State(s): State<Ctx>, Path(id): Path<String>, Json(q): Json<Part>) -> ApiResult<Value> {
    Ok(Json(json!(ledger::inserted(&s.app, &id, &q.part, q.text).await?)))
}
async fn posted_by_hand(State(s): State<Ctx>, Path(id): Path<String>, Json(q): Json<Part>) -> ApiResult<Value> {
    let text = q.text.ok_or_else(|| crate::ApiError::bad_request("text: the final text that was posted"))?;
    ledger::posted_by_hand(&s.app, &id, &q.part, text).await?;
    Ok(Json(json!({"ok": true})))
}
async fn dismiss_comment(State(s): State<Ctx>, Path(id): Path<String>, Json(q): Json<Part>) -> ApiResult<Value> {
    ledger::dismiss_comment(&s.app, &id, &q.part).await?;
    Ok(Json(json!({"ok": true})))
}
async fn list(State(s): State<Ctx>) -> ApiResult<Value> {
    Ok(Json(json!(suggestions::list(&s.app).await?)))
}
async fn create(State(s): State<Ctx>, agent: Option<axum::Extension<launchpad_http::AgentSession>>, Json(q): Json<Create>) -> ApiResult<Value> {
    if !q.post {
        return Ok(Json(json!(suggestions::create(&s.app, q).await?)));
    }
    direct_post(&s.app, agent.map(|a| a.0.0), q).await
}
/// `launchpad suggest … --post`: the agent posts at once what the owner explicitly asked of it, signed `posted
/// automatically`, with the ledger and topic links of any suggestion. Home's gate, from its own records: an agent
/// session (`agent_auth` checked the body's `session_id`) with propose or admin access, in which the owner wrote
/// (`senders::owner_wrote`), about a repository of its workspace, and nothing the owner keeps a click for
/// (`suggestions::direct_refusal`: merge, close, CI). Each post becomes an activity line.
async fn direct_post(app: &launchpad_core::App, agent: Option<String>, q: Create) -> ApiResult<Value> {
    use axum::http::StatusCode;
    let refuse = |why: String| crate::ApiError::new(StatusCode::FORBIDDEN, why);
    let Some(sid) = agent.filter(|a| q.session_id.as_deref() == Some(a.as_str())) else {
        return Err(refuse("--post is an agent's own write (with its --session-id); the owner posts from the suggestion's card".into()));
    };
    if let Some(why) = suggestions::direct_refusal(&q) {
        return Err(refuse(why.into()));
    }
    let access = launchpad_core::vault::session_access(app, &sid).await.ok().flatten();
    if access.is_none_or(|a| a < launchpad_core::vault::LaunchpadAccess::Propose) {
        return Err(refuse("--post needs propose or admin Launchpad CLI access; leave the suggestion for the owner's click".into()));
    }
    if !launchpad_core::senders::owner_wrote(app, &sid).await {
        return Err(refuse(launchpad_core::senders::NOT_ASKED.into()));
    }
    let suggestions::SuggestionTarget::GitHub { repo, number, .. } = &q.target else { return Err(refuse("--post is for GitHub items".into())) };
    let (repo, number) = (repo.clone(), *number);
    launchpad_github::items::validate(&repo)?;
    let Some(ws) = launchpad_core::kb::workspace_of_session(app, &sid).await else {
        return Err(refuse("this session has no workspace: leave the suggestion for the owner's click".into()));
    };
    if launchpad_core::scope::repo_outside(app, &ws, &repo).await {
        return Err(refuse(format!("{repo} belongs to another workspace's folders")));
    }
    let created = suggestions::create(app, q).await?;
    let posted = suggestions::post(app, &created.id, None, None, launchpad_core::attribution::Origin::Automatic).await;
    let body = json!({"suggestion": created.id, "kind": created.kind, "url": posted.as_ref().ok().and_then(|p| p.url.clone()), "error": posted.as_ref().err().map(|e| format!("{e:#}"))});
    if let Err(e) = launchpad_automation::activity::record_github(app, &sid, "github.post", format!("{repo}#{number}"), body).await {
        tracing::warn!("Direct post on {repo}#{number}: activity: {e:#}");
    }
    let posted = posted.map_err(|e| crate::ApiError::new(StatusCode::CONFLICT, format!("{e:#} (suggestion {})", created.id)))?;
    Ok(Json(json!(posted)))
}
async fn edit(
    State(s): State<Ctx>,
    Path(id): Path<String>,
    Json(q): Json<Edit>,
) -> ApiResult<Value> {
    Ok(Json(json!(suggestions::edit(&s.app, &id, q).await?)))
}
async fn discard(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Value> {
    suggestions::discard(&s.app, &id).await?;
    Ok(Json(json!({"ok":true})))
}
#[derive(serde::Deserialize, Default)]
struct Publish {
    /// Comment and close: also close the issue or pull request once the comment is posted. Absent: the suggestion's
    /// own `close` (the agent's `--close`).
    #[serde(default)]
    close: Option<bool>,
    /// The actions to run, as the owner left them (unticked ones out, reviewers edited). Absent: the suggestion's own.
    #[serde(default)]
    actions: Option<Vec<suggestions::ItemAction>>,
}
async fn publish(State(s): State<Ctx>, Path(id): Path<String>, body: Option<Json<Publish>>) -> ApiResult<Value> {
    let b = body.map(|Json(b)| b).unwrap_or_default();
    Ok(Json(json!(suggestions::post(&s.app, &id, b.close, b.actions, launchpad_core::attribution::Origin::Manual).await?)))
}
