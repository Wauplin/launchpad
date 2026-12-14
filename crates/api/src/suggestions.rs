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
        .route(launchpad_http::agent_auth::SUGGESTION_DISCARD, post(agent_discard))
        .route("/api/context/suggestions", get(context_suggestions))
        .route("/api/suggestions/ledger", get(ledger))
        .route("/api/suggestions/{id}/shown", post(shown))
        .route("/api/suggestions/{id}/inserted", post(inserted))
        .route("/api/suggestions/{id}/posted-by-hand", post(posted_by_hand))
        .route("/api/suggestions/{id}/dismiss-comment", post(dismiss_comment))
        .route("/api/suggestions/{id}/team-sync", post(team_sync))
        .route("/api/notes", get(notes).post(write_note))
        .route("/api/context/notes", get(context_notes))
        .route("/api/notes/owner", post(write_owner_note))
        .route("/api/notes/read", post(read_notes))
        .route("/api/notes/{id}", axum::routing::delete(delete_note))
        .route(launchpad_http::agent_auth::NOTE_DELETE, post(agent_delete_note))
        .route("/api/team", get(team_get).post(team_connect))
        .route("/api/team/{workspace}", axum::routing::delete(team_disconnect))
}
#[derive(serde::Deserialize)]
struct TeamQuery {
    workspace: String,
}
/// The workspace's team bucket (null: none), as Home last checked it.
async fn team_get(State(s): State<Ctx>, axum::extract::Query(q): axum::extract::Query<TeamQuery>) -> ApiResult<Value> {
    Ok(Json(json!(launchpad_github::team::get(&s.app, &q.workspace).await?)))
}
/// `team.connect`: Home checks the private bucket with its own Hugging Face login (read and write), then makes it the
/// workspace's destination of every new note.
async fn team_connect(State(s): State<Ctx>, Json(q): Json<launchpad_github::team::Connect>) -> ApiResult<Value> {
    let cfg = launchpad_github::team::connect(&s.app, &q).await.map_err(|e| crate::ApiError::bad_request(format!("{e:#}")))?;
    Ok(Json(json!(cfg)))
}
/// `team.disconnect`: new notes of the workspace stay on Home again; the bucket keeps its records.
async fn team_disconnect(State(s): State<Ctx>, Path(workspace): Path<String>) -> ApiResult<Value> {
    launchpad_github::team::disconnect(&s.app, &workspace).await.map_err(|e| crate::ApiError::bad_request(format!("{e:#}")))?;
    Ok(Json(json!({"ok": true})))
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
    let mut out: Vec<Value> = list.iter().filter(|n| n.workspace_id.as_deref() == Some(q.workspace.as_str())).map(notes::with_link).collect();
    // The workspace's team bucket: its records of the item (an unreadable bucket is an error, never an empty list).
    if let Some(cfg) = launchpad_github::team::get(&s.app, &q.workspace).await? {
        let read = launchpad_github::team::read_item(&s.app, &cfg, &q.repo, q.number).await.map_err(|e| crate::ApiError::new(axum::http::StatusCode::BAD_GATEWAY, format!("could not read team bucket {}: {e:#}", cfg.bucket)))?;
        for w in &read.warnings {
            tracing::warn!("team bucket {}: left out {w}", cfg.bucket);
        }
        out.extend(read.records.iter().map(launchpad_github::team::readable));
    }
    Ok(Json(Value::Array(out)))
}
/// `launchpad note`: an agent's own write (`agent_auth` checks the body's `session_id`).
async fn write_note(State(s): State<Ctx>, Json(q): Json<launchpad_github::notes::Write>) -> ApiResult<Value> {
    Ok(Json(launchpad_github::notes::write(&s.app, q).await?.json()))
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
    let item = launchpad_github::items::issue(app, &q.repo, q.number).await.map_err(|e| tracing::warn!("Owner note {}: reading {}#{}: {e:#}", note.id(), q.repo, q.number)).ok();
    let pr = item.as_ref().is_some_and(|v| v["pull_request"].is_object());
    let url = format!("https://github.com/{}/{}/{}", q.repo, if pr { "pull" } else { "issues" }, q.number);
    let title = item.as_ref().and_then(|v| v["title"].as_str()).map(str::to_string);
    let refs = vec![GitHubRef { url: url.clone(), kind: if pr { "pr" } else { "issue" }.into(), repo: q.repo.clone(), number: Some(q.number), title }];
    let team = matches!(note, notes::Written::Team(_));
    let text = notes::owner_message(app, &q.repo, q.number, note.id(), &q.body, &url, team);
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
            tracing::warn!("Owner note {}: message to {r:?}: {e}", note.id());
        }
        sent.push(json!({"recipient": r, "error": error}));
    }
    Ok(Json(json!({"note": note.owner_json(), "sent": sent})))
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
/// `suggestion.team-sync`: sends a posted Suggestion's result records that did not reach the team bucket again (the
/// same bytes and IDs).
async fn team_sync(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<Value> {
    let x = launchpad_github::team::sync_results(&s.app, &id).await.map_err(|e| crate::ApiError::new(axum::http::StatusCode::BAD_GATEWAY, format!("{e:#}")))?;
    Ok(Json(json!(x)))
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
/// session (`agent_auth` checked the body's `session_id`) with propose or admin access, about a repository of its
/// workspace, and nothing `suggestions::direct_refusal` keeps out (`--run-ci`: `ci approve` checks the diff). Whether to
/// act is the agent's instructions' call, not Home's: any session may post, close or merge (an approving review with
/// `--merge` merges at its reviewed head, under GitHub's permissions and branch protection). Each post becomes an
/// activity line.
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

/// `launchpad suggest list`: the Suggestions of one GitHub item in a workspace (forced to the agent's own by
/// `agent_auth`), oldest first: ID, kind, status, author, whether the caller wrote it (`mine`: its bot, else its
/// session) and the newer one that superseded it. Bodies are left out.
async fn context_suggestions(State(s): State<Ctx>, agent: Option<axum::Extension<launchpad_http::AgentSession>>, axum::extract::Query(q): axum::extract::Query<ContextNotesQuery>) -> ApiResult<Value> {
    launchpad_github::items::validate(&q.repo)?;
    let me = agent.and_then(|a| launchpad_automation::proposals::author_key(&s.app, Some(&a.0.0)));
    let mut out = vec![];
    for x in suggestions::list(&s.app).await? {
        let suggestions::SuggestionTarget::GitHub { repo, number, .. } = &x.target else { continue };
        if !repo.eq_ignore_ascii_case(&q.repo) || *number != q.number {
            continue;
        }
        let Some(sid) = x.session_id.as_deref() else { continue };
        if launchpad_core::kb::workspace_of_session(&s.app, sid).await.as_deref() != Some(q.workspace.as_str()) {
            continue;
        }
        let author = launchpad_automation::proposals::author_key(&s.app, Some(sid));
        let bot = s.app.sessions.get(sid).and_then(|x| x.launch_spec.bot.map(|b| b.name));
        out.push(json!({"id": x.id, "kind": x.kind, "headline": suggestions::headline(&x), "status": x.status, "url": x.url, "created_at": x.created_at, "session_id": x.session_id, "bot": bot, "mine": me.is_some() && author == me, "superseded_by": x.superseded_by}));
    }
    Ok(Json(Value::Array(out)))
}

#[derive(serde::Deserialize)]
struct Own {
    /// The record's ID, or a unique prefix of at least 8 characters.
    id: String,
    session_id: String,
}

/// The gate of an agent's removal of its own Suggestion or note (`suggest discard`, `note delete`): the calling agent
/// session (`agent_auth` checked the body's `session_id`), with a workspace. Returns its workspace and author key (its bot, else the session).
async fn own_gate(app: &launchpad_core::App, agent: Option<axum::Extension<launchpad_http::AgentSession>>, q: &Own, what: &str) -> Result<(String, String), crate::ApiError> {
    use axum::http::StatusCode;
    let refuse = |why: String| crate::ApiError::new(StatusCode::FORBIDDEN, why);
    let Some(sid) = agent.map(|a| a.0.0).filter(|a| *a == q.session_id) else {
        return Err(refuse(format!("{what} is an agent's own removal (with its --session-id); the owner removes it in the extension or Today")));
    };
    let Some(ws) = launchpad_core::kb::workspace_of_session(app, &sid).await else { return Err(refuse("this session has no workspace".into())) };
    let Some(me) = launchpad_automation::proposals::author_key(app, Some(&sid)) else { return Err(refuse("session not found".into())) };
    Ok((ws, me))
}

/// Pure: the one ID that is `id` or starts with it (a prefix of at least 8 characters).
fn resolve_id<'a>(id: &str, ids: impl Iterator<Item = &'a str>) -> Result<String, String> {
    let id = id.trim();
    let all: Vec<&str> = ids.collect();
    if let Some(x) = all.iter().find(|x| **x == id) {
        return Ok(x.to_string());
    }
    if id.len() < 8 {
        return Err(format!("no {id}: give the whole ID or at least its first 8 characters"));
    }
    let found: Vec<&&str> = all.iter().filter(|x| x.starts_with(id)).collect();
    match found.as_slice() {
        [one] => Ok(one.to_string()),
        [] => Err(format!("no {id}")),
        _ => Err(format!("{id} names several records: give more of the ID")),
    }
}

/// `launchpad suggest discard`: an agent removes its own Suggestion from Launchpad when the owner asked (`own_gate`).
/// Only one its bot (else its session) wrote, in its workspace; a draft goes, a posted one leaves only Launchpad (the
/// GitHub comment stays); a claimed, uncertain or inserted one stays for the owner. Each removal is an activity line
/// with the Suggestion as it was.
async fn agent_discard(State(s): State<Ctx>, agent: Option<axum::Extension<launchpad_http::AgentSession>>, Json(q): Json<Own>) -> ApiResult<Value> {
    use axum::http::StatusCode;
    let (ws, me) = own_gate(&s.app, agent, &q, "suggestion").await?;
    let all = suggestions::list(&s.app).await?;
    let id = resolve_id(&q.id, all.iter().map(|x| x.id.as_str())).map_err(|e| crate::ApiError::new(StatusCode::NOT_FOUND, format!("suggestion {e}")))?;
    let x = all.iter().find(|x| x.id == id).expect("resolved");
    let author = launchpad_automation::proposals::author_key(&s.app, x.session_id.as_deref());
    let inside = match x.session_id.as_deref() {
        Some(sid) => launchpad_core::kb::workspace_of_session(&s.app, sid).await.as_deref() == Some(ws.as_str()),
        None => false,
    };
    if author.as_deref() != Some(me.as_str()) || !inside {
        return Err(crate::ApiError::new(StatusCode::FORBIDDEN, format!("suggestion {id} is not yours (another bot's, agent's or the owner's): only the owner discards it, in the extension or Today")));
    }
    let gone = suggestions::withdraw(&s.app, &id).await.map_err(|e| crate::ApiError::new(StatusCode::CONFLICT, format!("{e:#}")))?;
    let target = match &gone.target {
        suggestions::SuggestionTarget::GitHub { repo, number, .. } => format!("{repo}#{number}"),
        suggestions::SuggestionTarget::Predraft { id } => format!("Local PR {id}"),
    };
    let posted = suggestions::is_posted(&gone.status);
    if let Err(e) = launchpad_automation::activity::record_github(&s.app, &q.session_id, "suggestion.discard", target, json!({"suggestion": gone})).await {
        tracing::warn!("Agent discard of suggestion {id}: activity: {e:#}");
    }
    Ok(Json(json!({"discarded": id, "was": gone.status, "note": if posted { "removed from Launchpad only: the comment stays on GitHub" } else { "removed from Launchpad: nothing was posted" }})))
}

/// `launchpad note delete`: an agent deletes its own private note when the owner asked (`own_gate`). Only a note its
/// bot (else its session) wrote in its workspace, never the owner's; the suggestion the note carries stays (`suggest
/// discard` removes it). Each deletion is an activity line with the note as it was.
async fn agent_delete_note(State(s): State<Ctx>, agent: Option<axum::Extension<launchpad_http::AgentSession>>, Json(q): Json<Own>) -> ApiResult<Value> {
    use axum::http::StatusCode;
    use launchpad_github::notes;
    let (ws, me) = own_gate(&s.app, agent, &q, "note").await?;
    let all = notes::all(&s.app).await?;
    let id = resolve_id(&q.id, all.iter().map(|n| n.id.as_str())).map_err(|e| crate::ApiError::new(StatusCode::NOT_FOUND, format!("note {e}")))?;
    let n = all.iter().find(|n| n.id == id).expect("resolved");
    let author = match (&n.bot_id, &n.session_id) {
        (Some(b), _) => Some(format!("bot:{b}")),
        (None, Some(sid)) => Some(format!("session:{sid}")),
        (None, None) => None,
    };
    if n.by_owner || author.as_deref() != Some(me.as_str()) || n.workspace_id.as_deref() != Some(ws.as_str()) {
        return Err(crate::ApiError::new(StatusCode::FORBIDDEN, format!("note {id} is not yours (the owner's, another bot's or agent's): only the owner deletes it, in the extension")));
    }
    notes::delete(&s.app, &id).await?;
    if let Err(e) = launchpad_automation::activity::record_github(&s.app, &q.session_id, "note.delete", format!("{}#{}", n.repo, n.number), json!({"note": n})).await {
        tracing::warn!("Agent deletion of note {id}: activity: {e:#}");
    }
    Ok(Json(json!({"deleted": id, "suggestion": n.suggestion_id})))
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_resolve_whole_or_by_a_unique_prefix_of_eight() {
        let ids = ["f7fc4660-aaaa", "f7fc4660-bbbb", "01953a7c-cccc", "short"];
        let r = |id: &str| super::resolve_id(id, ids.iter().copied());
        assert_eq!(r("01953a7c"), Ok("01953a7c-cccc".into()));
        assert_eq!(r("short"), Ok("short".into()));
        assert!(r("f7fc4660").is_err());
        assert_eq!(r("f7fc4660-b"), Ok("f7fc4660-bbbb".into()));
        assert!(r("0195").is_err());
        assert!(r("deadbeef").is_err());
    }
}
