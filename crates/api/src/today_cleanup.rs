//! Today cleanup (`today.cleanup`, Home only): removes from Today, in one workspace, what no longer needs the owner.
//! - Waiting Suggestions (discarded) and report cards that ask nothing (marked read) about a GitHub issue or pull
//!   request that is now closed or merged, read live from GitHub at the preview and again just before each write;
//!   a read that fails keeps the item.
//! - The same, superseded by a newer one of the same author (bot, else session) about the same item
//!   (`today_cleanup::superseded`), and Suggestions a newer Suggestion of their item marked superseded when it was
//!   saved (`suggestions::supersede_older`, any author).
//! - Finished automation threads with nothing waiting, by the rules of Archive automation threads (`bulk_archive`),
//!   counting the cards and Suggestions this cleanup removes as gone.
//!
//! Questions (needs_you reports), failed or uncertain cards and Suggestions, open items, and everything
//! `bulk_archive` keeps (the owner's threads, working, sleeping, asking or failed sessions, Local PRs, follow-ups)
//! stay. The preview changes nothing; apply takes the previewed IDs, checks each one again and acts only on those
//! still eligible, so a second apply is a no-op. Each apply keeps a record for its Undo (`today.cleanup-undo`).
use std::collections::{HashMap, HashSet};

use anyhow::Result;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use launchpad_automation::proposals::{self, ProposalBody, ProposalState, ReportOutcome};
use launchpad_automation::today_cleanup::{self as tc, CleanupItem, CleanupKept, CleanupOutcome, CleanupPreview, CleanupUndo, ItemState};
use launchpad_automation::{bulk_archive, task_archive};
use launchpad_core::App;
use launchpad_github::suggestions::{self, Suggestion, SuggestionTarget};
use serde::Deserialize;

use crate::Ctx;
use crate::error::{ApiError, ApiResult};

pub fn router() -> Router<Ctx> {
    Router::new()
        .route("/api/context/today-cleanup", get(preview_route))
        .route("/api/workspaces/{workspace}/today-cleanup", post(apply_route))
        .route("/api/today-cleanups/{id}/undo", post(undo_route))
}

fn bad(e: anyhow::Error) -> ApiError {
    ApiError::bad_request(format!("{e:#}"))
}

#[derive(Deserialize)]
struct Q {
    workspace: Option<String>,
}

async fn preview_route(State(s): State<Ctx>, Query(q): Query<Q>) -> ApiResult<CleanupPreview> {
    let ws = bulk_archive::workspace_id(&s.app, q.workspace.as_deref().unwrap_or_default()).await.map_err(bad)?;
    Ok(Json(preview(&s.app, &ws).await.map_err(bad)?))
}

#[derive(Deserialize)]
struct Apply {
    ids: Vec<String>,
}

async fn apply_route(State(s): State<Ctx>, Path(workspace): Path<String>, Json(b): Json<Apply>) -> ApiResult<CleanupOutcome> {
    let ws = bulk_archive::workspace_id(&s.app, &workspace).await.map_err(bad)?;
    Ok(Json(apply(&s.app, &ws, &b.ids).await.map_err(bad)?))
}

async fn undo_route(State(s): State<Ctx>, Path(id): Path<String>) -> ApiResult<CleanupUndo> {
    Ok(Json(undo(&s.app, &id).await.map_err(bad)?))
}

/// A Suggestion or report card of the workspace about a GitHub item.
struct Card {
    id: String,
    kind: &'static str,
    title: String,
    /// `owner/repo#n` (repository in lowercase).
    github: String,
    repo: String,
    number: u64,
    session_id: Option<String>,
    bot_name: Option<String>,
    /// Waits for the owner as it is: a draft Suggestion or a Proposed card (also a question).
    waiting: bool,
    /// Why it stays whatever its item says (a question, a failed or uncertain one), None when it may go.
    stays: Option<String>,
    author: String,
    variant: String,
    created_at: i64,
    /// A Suggestion's newer Suggestion of the same item (`Suggestion::superseded_by`).
    superseded_by: Option<String>,
}

impl Card {
    fn item(&self, why: String) -> CleanupItem {
        CleanupItem { id: self.id.clone(), kind: self.kind.into(), title: self.title.clone(), github: Some(self.github.clone()), why, session_id: self.session_id.clone(), bot_name: self.bot_name.clone() }
    }
    fn kept(&self, reason: String) -> CleanupKept {
        CleanupKept { id: self.id.clone(), kind: self.kind.into(), title: self.title.clone(), github: Some(self.github.clone()), reason }
    }
}

fn bot_name(app: &App, session: Option<&str>) -> Option<String> {
    app.sessions.get(session?)?.launch_spec.bot.map(|b| b.name)
}

/// The workspace's Suggestions (not yet posted) and report cards (not yet handled) about GitHub items.
async fn cards(app: &App, ws: &str) -> Result<Vec<Card>> {
    let repos = launchpad_core::scope::repos(app, ws).await;
    let mut out = vec![];
    for s in suggestions::list(app).await? {
        let SuggestionTarget::GitHub { repo, number, reply_to } = &s.target else { continue };
        let inside = match s.session_id.as_deref() {
            Some(id) => launchpad_core::scope::of_session(app, id).await.as_deref() == Some(ws),
            None => repos.contains(&repo.to_ascii_lowercase()),
        };
        let stays = match s.status.as_str() {
            "draft" => None,
            "posting" | "uncertain" => Some("its publication is uncertain: check GitHub before you discard it".to_string()),
            _ => continue,
        };
        if !inside {
            continue;
        }
        let github = format!("{}#{number}", repo.to_ascii_lowercase());
        out.push(Card {
            title: format!("{} on {repo}#{number}", suggestions::headline(&s)),
            kind: "suggestion",
            repo: repo.to_ascii_lowercase(),
            number: *number,
            session_id: s.session_id.clone(),
            bot_name: bot_name(app, s.session_id.as_deref()),
            waiting: s.status == "draft",
            stays,
            author: proposals::author_key(app, s.session_id.as_deref()).unwrap_or_default(),
            variant: format!("suggestion:{}:{}", serde_json::to_string(&s.kind)?, serde_json::to_string(reply_to)?),
            created_at: s.created_at,
            superseded_by: s.superseded_by.clone(),
            id: s.id,
            github,
        });
    }
    for p in proposals::list(app).await? {
        let ProposalBody::Report { outcome, github: Some(g), .. } = &p.body else { continue };
        if p.workspace_id.as_deref() != Some(ws) {
            continue;
        }
        let Some((repo, number)) = tc::parse_github(g) else { continue };
        let stays = match (&p.state, outcome) {
            (ProposalState::Proposed, ReportOutcome::NeedsYou) => Some("a question that waits for your answer".to_string()),
            (ProposalState::Proposed, _) => None,
            (ProposalState::Failed | ProposalState::Uncertain | ProposalState::Starting, _) => Some("its reply failed or is uncertain".to_string()),
            _ => continue,
        };
        out.push(Card {
            id: p.id.clone(),
            kind: "report",
            title: p.title.clone(),
            github: format!("{repo}#{number}"),
            repo,
            number,
            session_id: p.session_id.clone(),
            bot_name: bot_name(app, p.session_id.as_deref()),
            waiting: p.state == ProposalState::Proposed,
            stays,
            author: proposals::author_key(app, p.session_id.as_deref()).unwrap_or_default(),
            variant: "report".into(),
            created_at: p.created_at,
            superseded_by: None,
        });
    }
    Ok(out)
}

/// The waiting cards a newer one of the same author, item and variant supersedes, and the waiting Suggestions marked
/// superseded by a newer one of their item: ID → the newer one's.
fn superseded(cards: &[Card]) -> HashMap<String, String> {
    let list: Vec<tc::Candidate> = cards.iter().filter(|c| c.waiting).map(|c| tc::Candidate { id: c.id.clone(), author: c.author.clone(), github: c.github.clone(), variant: c.variant.clone(), created_at: c.created_at }).collect();
    let mut out = tc::superseded(&list);
    for c in cards.iter().filter(|c| c.waiting) {
        if let Some(n) = &c.superseded_by {
            out.entry(c.id.clone()).or_insert_with(|| n.clone());
        }
    }
    out
}

/// The issue or pull request, read from GitHub now (never cached).
async fn read_state(app: &App, repo: &str, number: u64) -> ItemState {
    match launchpad_github::items::issue(app, repo, number).await {
        Ok(v) => tc::item_state(&v),
        Err(e) => ItemState::Unknown(format!("{e:#}")),
    }
}

/// Pure: whether a card goes (Ok: why) or stays (Err: why), from its own state, a newer card and its item's state
/// (None: not read, because it stays or a newer card supersedes it).
fn decide(c: &Card, newer: Option<&String>, state: Option<&ItemState>) -> std::result::Result<String, String> {
    if let Some(why) = &c.stays {
        return Err(why.clone());
    }
    if let Some(n) = newer {
        return Ok(format!("superseded by a newer {} about {} ({n})", c.kind, c.github));
    }
    match state {
        Some(s) => match s.gone() {
            Some(gone) => Ok(gone.to_string()),
            None => Err(match s {
                ItemState::Unknown(e) => format!("GitHub could not be read, so it stays: {e}"),
                _ => format!("{} is still open", c.github),
            }),
        },
        None => Err(format!("{} was not read", c.github)),
    }
}

/// What Today cleanup would remove in workspace `ws` now, and what it keeps (changes nothing).
pub async fn preview(app: &App, ws: &str) -> Result<CleanupPreview> {
    let cards = cards(app, ws).await?;
    let newer = superseded(&cards);
    let mut states: HashMap<(String, u64), ItemState> = HashMap::new();
    for c in cards.iter().filter(|c| c.stays.is_none() && !newer.contains_key(&c.id)) {
        if let std::collections::hash_map::Entry::Vacant(e) = states.entry((c.repo.clone(), c.number)) {
            e.insert(read_state(app, &c.repo, c.number).await);
        }
    }
    let (mut items, mut kept) = (vec![], vec![]);
    let mut removed: HashSet<String> = HashSet::new();
    for c in &cards {
        match decide(c, newer.get(&c.id), states.get(&(c.repo.clone(), c.number))) {
            Ok(why) => {
                removed.insert(c.id.clone());
                items.push(c.item(why));
            }
            Err(why) => kept.push(c.kept(why)),
        }
    }
    // The automation threads that go once those cards and Suggestions are gone.
    let mut waiting: HashMap<String, String> = HashMap::new();
    for s in suggestions::list(app).await? {
        if let Some(sid) = s.session_id.as_deref().filter(|_| !suggestions::is_posted(&s.status) && !removed.contains(&s.id)) {
            waiting.entry(sid.to_string()).or_insert_with(|| format!("Suggestion {} is {}", s.id, s.status));
        }
    }
    let except = task_archive::Except { proposals: removed.clone(), suggestions: Some(waiting) };
    let threads = bulk_archive::preview_except(app, ws, &bulk_archive::Filter::default(), &except).await?;
    items.extend(threads.items.into_iter().map(thread_item));
    kept.extend(threads.kept.into_iter().map(|k| CleanupKept { id: k.session_id, kind: "thread".into(), title: k.title, github: None, reason: k.reason }));
    Ok(CleanupPreview { workspace_id: ws.to_string(), count: items.len(), items, kept })
}

fn thread_item(i: bulk_archive::ArchiveItem) -> CleanupItem {
    CleanupItem { id: i.session_id.clone(), kind: "thread".into(), title: i.title, github: None, why: format!("{} thread, Done with nothing waiting", i.origin), session_id: Some(i.session_id), bot_name: i.bot_name }
}

/// One apply or undo at a time.
static APPLY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Removes the items of `ids` (a preview's) that are still eligible: each card's GitHub item is read again just
/// before its write; then the automation threads of `ids` go through `bulk_archive::apply`. Uncertain writes are
/// reported, never retried.
pub async fn apply(app: &App, ws: &str, ids: &[String]) -> Result<CleanupOutcome> {
    let _one = APPLY.lock().await;
    let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let cards = cards(app, ws).await?;
    let newer = superseded(&cards);
    let (mut done, mut kept, mut failed) = (vec![], vec![], vec![]);
    let mut record = tc::Record::default();
    let mut seen: HashSet<&str> = HashSet::new();
    for c in cards.iter().filter(|c| wanted.contains(c.id.as_str())) {
        seen.insert(c.id.as_str());
        // Read again right before the write: an item reopened since the preview keeps its cards.
        let state = if c.stays.is_none() && !newer.contains_key(&c.id) { Some(read_state(app, &c.repo, c.number).await) } else { None };
        let why = match decide(c, newer.get(&c.id), state.as_ref()) {
            Ok(why) => why,
            Err(reason) => {
                kept.push(c.kept(reason));
                continue;
            }
        };
        match c.kind {
            "suggestion" => match suggestions::discard_draft(app, &c.id).await {
                Ok(Some(s)) => {
                    record.suggestions.push(serde_json::to_value(&s)?);
                    done.push(c.item(why));
                }
                Ok(None) => kept.push(c.kept("it changed since the preview".into())),
                Err(e) => failed.push(c.kept(format!("{e:#}"))),
            },
            _ => match proposals::dismiss_report(app, &c.id).await {
                Ok(true) => {
                    record.reports.push(c.id.clone());
                    done.push(c.item(why));
                }
                Ok(false) => kept.push(c.kept("it changed since the preview".into())),
                Err(e) => failed.push(c.kept(format!("{e:#}"))),
            },
        }
    }
    let threads: Vec<String> = ids.iter().filter(|id| !seen.contains(id.as_str())).cloned().collect();
    if !threads.is_empty() {
        let out = bulk_archive::apply(app, ws, &bulk_archive::Filter::default(), &threads).await?;
        for i in out.archived {
            record.archived.push(tc::Archived { session_id: i.session_id.clone(), bot_id: i.bot_id.clone(), thread_id: i.thread_id.clone() });
            done.push(thread_item(i));
        }
        // An ID that is no longer anywhere: removed by an earlier apply, or changed since the preview.
        let kept_of = |k: bulk_archive::Kept| {
            let reason = if k.reason == "not an open automation thread of this workspace" { "no longer in Today: already cleaned up, or changed since the preview".into() } else { k.reason };
            CleanupKept { id: k.session_id, kind: "thread".into(), title: k.title, github: None, reason }
        };
        kept.extend(out.kept.into_iter().map(kept_of));
        failed.extend(out.failed.into_iter().map(kept_of));
    }
    let id = if done.is_empty() { None } else { Some(tc::save(app, ws, &record).await?) };
    let n = done.len();
    tracing::info!("Today cleanup in workspace {ws}: {n} removed, {} kept, {} uncertain", kept.len(), failed.len());
    Ok(CleanupOutcome { id, title: format!("Cleaned up {n} Today item{}", if n == 1 { "" } else { "s" }), done, kept, failed })
}

/// Undoes apply `id`: its Suggestions come back, its report cards wait again and its threads are unarchived, each
/// unless something changed it since. Once per apply.
pub async fn undo(app: &App, id: &str) -> Result<CleanupUndo> {
    let _one = APPLY.lock().await;
    let r = tc::claim_undo(app, id).await?;
    let (mut restored, mut kept) = (vec![], vec![]);
    for v in r.suggestions {
        let s: Suggestion = serde_json::from_value(v)?;
        let what = format!("Suggestion {}", s.id);
        match suggestions::restore(app, s).await {
            Ok(true) => restored.push(what),
            Ok(false) => kept.push(format!("{what}: one with its ID exists again")),
            Err(e) => kept.push(format!("{what}: {e:#}")),
        }
    }
    for p in r.reports {
        match proposals::restore_report(app, &p).await {
            Ok(true) => restored.push(format!("report {p}")),
            Ok(false) => kept.push(format!("report {p}: changed since")),
            Err(e) => kept.push(format!("report {p}: {e:#}")),
        }
    }
    for a in r.archived {
        let done = match (&a.bot_id, &a.thread_id) {
            (Some(b), Some(t)) => launchpad_core::bot_threads::archive(app, b, t, false).await.map(|_| ()),
            _ => launchpad_core::runners::session_action(app, &a.session_id, "unarchive").await,
        };
        match done {
            Ok(()) => restored.push(format!("thread {}", a.session_id)),
            Err(e) => kept.push(format!("thread {}: {e:#}", a.session_id)),
        }
    }
    let n = restored.len();
    Ok(CleanupUndo { title: format!("Brought back {n} Today item{}", if n == 1 { "" } else { "s" }), restored, kept })
}
