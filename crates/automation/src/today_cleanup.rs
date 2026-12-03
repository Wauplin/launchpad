//! Home: Today cleanup, the parts that need no GitHub crate: what its preview and outcome look like (shared with the
//! UI), the pure rules (which cards a newer one supersedes, what a live GitHub read says) and the record each apply
//! keeps for its Undo. `launchpad_api::today_cleanup` reads the records, GitHub and Suggestions, and acts.
use std::collections::HashMap;

use anyhow::{Context, Result};
use launchpad_core::App;
use launchpad_core::util::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// One Today item the cleanup removes (or removed): a waiting Suggestion (discarded), a report card (marked read) or
/// a finished automation thread (archived).
#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct CleanupItem {
    /// The Suggestion's, card's or session's ID: what `today.cleanup` takes in `ids`.
    pub id: String,
    /// `suggestion`, `report` or `thread`.
    pub kind: String,
    pub title: String,
    /// `owner/repo#number` it is about.
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<String>,
    /// Why it goes: "closed", "merged", "superseded by a newer …", or "Done with nothing waiting".
    pub why: String,
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_name: Option<String>,
}

/// An item the cleanup looked at and keeps, and why.
#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct CleanupKept {
    pub id: String,
    pub kind: String,
    pub title: String,
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, TS)]
pub struct CleanupPreview {
    pub workspace_id: String,
    pub count: usize,
    pub items: Vec<CleanupItem>,
    pub kept: Vec<CleanupKept>,
}

#[derive(Clone, Debug, Serialize, TS)]
pub struct CleanupOutcome {
    /// The record of this apply (`today.cleanup-undo` takes it); None when nothing changed.
    #[ts(optional)]
    pub id: Option<String>,
    /// "Cleaned up N Today items" (the activity list's name for it).
    pub title: String,
    pub done: Vec<CleanupItem>,
    /// Asked for but no longer eligible (or the live GitHub read failed or said open): nothing happened to them.
    pub kept: Vec<CleanupKept>,
    /// Tried, outcome not known: never retried, check them by hand.
    pub failed: Vec<CleanupKept>,
}

#[derive(Clone, Debug, Serialize, TS)]
pub struct CleanupUndo {
    pub title: String,
    /// What came back.
    pub restored: Vec<String>,
    /// What stayed as it was, and why.
    pub kept: Vec<String>,
}

/// What a live read of a GitHub issue or pull request says.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemState {
    Open,
    Closed,
    Merged,
    /// The read failed or the answer is not understood: the item's cards stay.
    Unknown(String),
}

impl ItemState {
    /// "closed" or "merged" when its cards may go.
    pub fn gone(&self) -> Option<&'static str> {
        match self {
            ItemState::Closed => Some("closed"),
            ItemState::Merged => Some("merged"),
            _ => None,
        }
    }
}

/// Pure: the state of an issue or pull request from GitHub's REST answer (`GET /repos/{repo}/issues/{n}`).
pub fn item_state(v: &Value) -> ItemState {
    match v["state"].as_str() {
        Some("open") => ItemState::Open,
        Some("closed") if v["pull_request"]["merged_at"].as_str().is_some_and(|m| !m.is_empty()) => ItemState::Merged,
        Some("closed") => ItemState::Closed,
        _ => ItemState::Unknown("GitHub's answer has no state".into()),
    }
}

/// Pure: `owner/repo#123` as (`owner/repo` in lowercase, 123), None when it is not one.
pub fn parse_github(r: &str) -> Option<(String, u64)> {
    let (repo, n) = r.trim().split_once('#')?;
    let n: u64 = n.parse().ok()?;
    (launchpad_core::github::valid_repo(repo) && n > 0).then(|| (repo.to_ascii_lowercase(), n))
}

/// A waiting card or Suggestion about a GitHub item, as the supersede rule sees it.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: String,
    /// Its author: the bot, else the session (`proposals::author_key`).
    pub author: String,
    /// `owner/repo#n` in lowercase.
    pub github: String,
    /// What must match for a newer one to replace it: the record kind, and for a Suggestion its kind and the comment
    /// it answers.
    pub variant: String,
    pub created_at: i64,
}

/// Pure: the candidates a newer one of the same author, GitHub item and variant supersedes, each with the newest
/// one's ID. Candidates without an author are never superseded; one created at the same moment as the newest stays.
pub fn superseded(cands: &[Candidate]) -> HashMap<String, String> {
    let mut newest: HashMap<(&str, &str, &str), &Candidate> = HashMap::new();
    for c in cands.iter().filter(|c| !c.author.is_empty()) {
        let e = newest.entry((c.author.as_str(), c.github.as_str(), c.variant.as_str())).or_insert(c);
        if c.created_at > e.created_at {
            *e = c;
        }
    }
    cands
        .iter()
        .filter(|c| !c.author.is_empty())
        .filter_map(|c| {
            let n = newest[&(c.author.as_str(), c.github.as_str(), c.variant.as_str())];
            (c.created_at < n.created_at).then(|| (c.id.clone(), n.id.clone()))
        })
        .collect()
}

/// A bot thread or session an apply archived, for Undo.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Archived {
    pub session_id: String,
    pub bot_id: Option<String>,
    pub thread_id: Option<String>,
}

/// What one apply did, kept for its Undo (table `today_cleanup`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Record {
    /// The discarded Suggestions as they were.
    pub suggestions: Vec<Value>,
    /// The report cards it marked read.
    pub reports: Vec<String>,
    pub archived: Vec<Archived>,
    #[serde(default)]
    pub undone_at: Option<i64>,
}

pub async fn save(app: &App, ws: &str, r: &Record) -> Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    let (key, ws, json) = (id.clone(), ws.to_string(), serde_json::to_string(r)?);
    app.state_db.call(move |c| Ok(c.execute("INSERT INTO today_cleanup (id, workspace_id, at, json) VALUES (?1, ?2, ?3, ?4)", rusqlite::params![key, ws, now_ms(), json]).map(|_| ())?)).await?;
    Ok(id)
}

/// The record of apply `id`, claimed for its Undo once (a second Undo is refused). Agents reach it only in their own
/// workspace (`agent_auth`, `TodayCleanup`).
pub async fn claim_undo(app: &App, id: &str) -> Result<Record> {
    let key = id.to_string();
    app.state_db
        .call(move |c| {
            let tx = c.transaction()?;
            let json: String = tx.query_row("SELECT json FROM today_cleanup WHERE id = ?1", [&key], |r| r.get(0)).context("no such Today cleanup")?;
            let mut r: Record = serde_json::from_str(&json)?;
            anyhow::ensure!(r.undone_at.is_none(), "this Today cleanup was already undone");
            r.undone_at = Some(now_ms());
            tx.execute("UPDATE today_cleanup SET json = ?2 WHERE id = ?1", rusqlite::params![key, serde_json::to_string(&r)?])?;
            tx.commit()?;
            Ok(r)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: &str, author: &str, github: &str, variant: &str, at: i64) -> Candidate {
        Candidate { id: id.into(), author: author.into(), github: github.into(), variant: variant.into(), created_at: at }
    }

    #[test]
    fn only_a_newer_one_of_the_same_author_item_and_kind_supersedes() {
        let list = [
            c("old", "bot:a", "o/r#1", "report", 1),
            c("mid", "bot:a", "o/r#1", "report", 2),
            c("new", "bot:a", "o/r#1", "report", 3),
            // Another author, item or kind: never.
            c("b", "bot:b", "o/r#1", "report", 1),
            c("other", "bot:a", "o/r#2", "report", 1),
            c("sugg", "bot:a", "o/r#1", "suggestion:comment:", 1),
            // No known author: never.
            c("x", "", "o/r#1", "report", 0),
            // Same moment as the newest: both stay.
            c("t1", "bot:c", "o/r#3", "report", 5),
            c("t2", "bot:c", "o/r#3", "report", 5),
        ];
        let out = superseded(&list);
        assert_eq!(out.len(), 2, "{out:?}");
        assert_eq!(out["old"], "new");
        assert_eq!(out["mid"], "new");
    }

    #[test]
    fn github_states_and_refs() {
        assert_eq!(item_state(&serde_json::json!({"state": "open"})), ItemState::Open);
        assert_eq!(item_state(&serde_json::json!({"state": "closed"})), ItemState::Closed);
        assert_eq!(item_state(&serde_json::json!({"state": "closed", "pull_request": {"merged_at": null}})), ItemState::Closed);
        assert_eq!(item_state(&serde_json::json!({"state": "closed", "pull_request": {"merged_at": "2026-01-01T00:00:00Z"}})), ItemState::Merged);
        assert!(matches!(item_state(&serde_json::json!({"message": "Not Found"})), ItemState::Unknown(_)));
        assert_eq!(ItemState::Open.gone(), None);
        assert_eq!(parse_github("Owner/Repo#12"), Some(("owner/repo".into(), 12)));
        assert_eq!(parse_github("owner/repo"), None);
        assert_eq!(parse_github("owner/repo#0"), None);
        assert_eq!(parse_github("bad#1"), None);
    }
}
