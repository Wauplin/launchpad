//! Tasks: outcomes the owner committed to, as shared workspace records on Home.
//!
//! - A task (`task`) has a short number per workspace (`T-12`), a title, a Markdown description, a state (open, done,
//!   dropped), whose move it is (`waiting_on`: you, a bot, others), an optional parked-until date, a long-running
//!   marker, an area word, an assignee (you or one bot) and followers (bots), and optional completion notes
//!   ("done when" lines, each optionally ticked with a link). Assignment and following are coordination, never
//!   permissions: the owner and every session with propose access to the Launchpad CLI of the workspace create, edit,
//!   close and reopen any task. Closing is an ordinary, reversible edit.
//! - Resources (`task_resource`) are typed links with a role (origin, work, outcome, reference). Home computes each
//!   link's canonical key (`resource_key`); bots never format one.
//! - Keys (`task_key`) find a task again: `upsert` with a key returns the task that holds it or creates one, in one
//!   transaction on Home's single writer, so two racing upserts get the same task. Done and dropped tasks keep their
//!   keys; a merge moves the keys, resources and events to the target and leaves the merged task as a redirect.
//! - The timeline (`task_event`) is append-only evidence: what happened, when, the link and who observed it. An event
//!   is written once per `(kind, link)`. Edits record who changed what as `edit` and `state` events. Evidence never
//!   changes a task's state on its own.
//! - Home adds events for what it already knows (`observe`): a suggestion posted, a Local PR published or merged, a
//!   report card filed, a session linked. Nothing polls GitHub or Slack.
//! - Coverage (`task_coverage`) is the freshness line of the list: one row per source, stamped by the routine that
//!   scans it.
//! - Each task gets one topic on first use (`link`); its sessions are that topic's, plus the item topics of its
//!   GitHub resources and the sessions it names. A task owns no sessions.
use std::collections::BTreeSet;

use anyhow::{Context, Result, bail, ensure};
use launchpad_core::App;
use launchpad_core::util::now_ms;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

pub const STATES: &[&str] = &["open", "done", "dropped"];
pub const ROLES: &[&str] = &["origin", "work", "outcome", "reference"];
/// Event kinds: evidence (`opened` … `decision`), Home's own (`session`, `report`) and edits (`state`, `edit`).
pub const KINDS: &[&str] = &["opened", "merged", "released", "documented", "replied", "issue", "discussion", "note", "decision", "state", "session", "report", "edit"];
/// Done and dropped tasks stay in the list this long, then only `--state` and search find them.
pub const CLOSED_LISTED_MS: i64 = 90 * 24 * 3600 * 1000;
const MAX_TITLE: usize = 200;
const MAX_DESCRIPTION: usize = 20_000;
const MAX_LINE: usize = 300;
const MAX_LINES: usize = 20;

/// Who wrote a change, stamped by Home from its own records.
#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
#[ts(rename = "TaskActor")]
pub struct Actor {
    /// owner, bot, agent or launchpad.
    pub kind: String,
    /// The bot's ID (kind bot).
    pub id: Option<String>,
    pub name: String,
    pub session_id: Option<String>,
}

impl Actor {
    pub fn owner() -> Actor {
        Actor { kind: "owner".into(), id: None, name: "You".into(), session_id: None }
    }
    pub fn launchpad() -> Actor {
        Actor { kind: "launchpad".into(), id: None, name: "Launchpad".into(), session_id: None }
    }
    /// The session's bot, else the agent by its title.
    pub fn of_session(app: &App, session_id: &str) -> Result<Actor> {
        let s = app.sessions.get(session_id).context("no such session")?;
        Ok(match &s.launch_spec.bot {
            Some(b) => Actor { kind: "bot".into(), id: Some(b.id.clone()), name: b.name.clone(), session_id: Some(s.id.clone()) },
            None => Actor { kind: "agent".into(), id: None, name: s.title.clone(), session_id: Some(s.id.clone()) },
        })
    }
}

/// One "done when" line: a completion note, optionally ticked with a link as evidence.
#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
#[ts(rename = "TaskLine")]
pub struct Line {
    pub text: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub link: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct TaskResource {
    /// Canonical: `github:owner/repo#12`, `github:owner/repo@v1.2`, `slack:C123/1795534109.898129`, `lp:…`, `url:…`.
    pub key: String,
    pub url: String,
    /// github_pr, github_issue, github_discussion, github_release, github, slack, launchpad or web.
    pub kind: String,
    pub role: String,
    pub title: Option<String>,
    pub added_by: Actor,
    #[ts(type = "number")]
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct TaskEvent {
    #[ts(type = "number")]
    pub id: i64,
    pub kind: String,
    pub link: Option<String>,
    pub text: String,
    /// When it happened (the writer's word), and when Home recorded it.
    #[ts(type = "number")]
    pub happened_at: i64,
    #[ts(type = "number")]
    pub observed_at: i64,
    pub by: Actor,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct Task {
    pub id: String,
    pub workspace_id: String,
    #[ts(type = "number")]
    pub number: i64,
    /// `T-12`.
    pub short: String,
    pub title: String,
    pub description: String,
    /// open, done or dropped.
    pub state: String,
    /// "" (not set), you, bot or others.
    pub waiting_on: String,
    pub waiting_bot: Option<String>,
    pub waiting_note: String,
    #[ts(type = "number | null")]
    pub parked_until: Option<i64>,
    pub long_running: bool,
    pub area: String,
    /// "owner", a bot's ID, or None.
    pub assignee: Option<String>,
    pub followers: Vec<String>,
    pub done_when: Vec<Line>,
    pub topic_id: Option<String>,
    /// A merged task: the task that holds its keys, resources and events now.
    pub merged_into: Option<String>,
    pub created_by: Actor,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number")]
    pub updated_at: i64,
    /// When someone last rechecked it against its sources (`verified`), without an event.
    #[ts(type = "number | null")]
    pub verified_at: Option<i64>,
    #[ts(type = "number | null")]
    pub closed_at: Option<i64>,
    /// The list group (`group`): you, bot, others, unset, parked, long_running, done or dropped.
    pub group: String,
    pub resources: Vec<TaskResource>,
    /// The newest evidence event (not an edit), for the list row.
    pub latest: Option<TaskEvent>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct TaskDetail {
    pub task: Task,
    pub keys: Vec<String>,
    /// Newest first.
    pub events: Vec<TaskEvent>,
    /// The sessions of its topic, of the item topics of its GitHub resources and those it names.
    pub sessions: Vec<String>,
    /// Today's items about its resources (filled by the route from `today::compute`).
    pub today: Vec<launchpad_core::today::Item>,
    /// The task asked for, when it was merged into this one.
    pub redirected_from: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct TaskCoverage {
    pub source: String,
    #[ts(type = "number")]
    pub at: i64,
    pub partial: bool,
    pub note: String,
    pub by: Actor,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct TaskList {
    pub tasks: Vec<Task>,
    pub coverage: Vec<TaskCoverage>,
    /// How many Today items wait inside each task (by its ID), filled by the route from `today::compute`.
    #[serde(default)]
    pub today: std::collections::BTreeMap<String, u32>,
}

/// What a write did: `created`, `found` (an upsert that changed nothing), `updated` or `unchanged`.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct TaskWrite {
    pub result: String,
    pub task: Task,
    /// Fields an upsert of an existing task left alone (pass `--retitle`, or edit with `task set`).
    pub kept: Vec<String>,
    /// Other open tasks that share an origin or work resource with it: reuse or merge one when it is the same work.
    pub related: Vec<String>,
}

// ---------------------------------------------------------------------------------------------------------------
// Pure helpers.

/// A parsed resource link.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub key: String,
    pub url: String,
    pub kind: &'static str,
}

/// Pure: the canonical key of a link. GitHub issues, pull requests and discussions become `github:owner/repo#N`
/// (also from `owner/repo#N`), releases `github:owner/repo@tag`; a Slack message link becomes
/// `slack:<channel>/<thread timestamp>` (the parent's, whatever reply was linked); Launchpad short IDs stay as they
/// are; other web addresses become `url:` without tracking parameters or a trailing slash.
pub fn resource_key(text: &str) -> Option<Link> {
    let t = text.trim();
    if t.is_empty() || t.len() > 2000 || t.chars().any(char::is_whitespace) {
        return None;
    }
    if t.starts_with("lp:") {
        let r = launchpad_core::refs::parse(t)?;
        let id = r.id_text();
        return Some(Link { key: id.clone(), url: id, kind: "launchpad" });
    }
    if let Some((repo, n)) = t.split_once('#')
        && !t.contains("://")
        && let Some((o, r)) = repo.split_once('/')
        && name_ok(o)
        && name_ok(r)
        && let Ok(n) = n.parse::<u64>()
        && n > 0
    {
        let (o, r) = (o.to_lowercase(), r.to_lowercase());
        return Some(Link { key: format!("github:{o}/{r}#{n}"), url: format!("https://github.com/{o}/{r}/issues/{n}"), kind: "github_issue" });
    }
    let url = reqwest::Url::parse(t).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let host = url.host_str()?.to_ascii_lowercase();
    let seg: Vec<&str> = url.path().trim_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    if (host == "github.com" || host == "www.github.com")
        && let [o, r, rest @ ..] = seg.as_slice()
        && name_ok(o)
        && name_ok(r)
    {
        {
            let (o, r) = (o.to_lowercase(), r.to_lowercase());
            match rest {
                [kind @ ("pull" | "issues" | "discussions"), n, ..] if n.parse::<u64>().is_ok_and(|n| n > 0) => {
                    let (word, k) = match *kind {
                        "pull" => ("pull", "github_pr"),
                        "issues" => ("issues", "github_issue"),
                        _ => ("discussions", "github_discussion"),
                    };
                    return Some(Link { key: format!("github:{o}/{r}#{n}"), url: format!("https://github.com/{o}/{r}/{word}/{n}"), kind: k });
                }
                ["releases", "tag", tag] => return Some(Link { key: format!("github:{o}/{r}@{tag}"), url: format!("https://github.com/{o}/{r}/releases/tag/{tag}"), kind: "github_release" }),
                [] => return Some(Link { key: format!("github:{o}/{r}"), url: format!("https://github.com/{o}/{r}"), kind: "github" }),
                _ => {}
            }
        }
    }
    if host.ends_with(".slack.com")
        && let ["archives", channel, msg, ..] = seg.as_slice()
        && let Some(ts) = slack_ts(msg)
    {
        let thread = url.query_pairs().find(|(k, _)| k == "thread_ts").map(|(_, v)| v.into_owned()).filter(|v| v.contains('.') && v.chars().all(|c| c.is_ascii_digit() || c == '.')).unwrap_or(ts);
        return Some(Link { key: format!("slack:{channel}/{thread}"), url: t.to_string(), kind: "slack" });
    }
    let mut clean = url.clone();
    let kept: Vec<(String, String)> = url.query_pairs().filter(|(k, _)| !tracking(k)).map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    if kept.is_empty() {
        clean.set_query(None);
    } else {
        clean.query_pairs_mut().clear().extend_pairs(kept);
    }
    if clean.fragment() == Some("") {
        clean.set_fragment(None);
    }
    let mut s = clean.to_string();
    if clean.path().len() > 1 && clean.query().is_none() && clean.fragment().is_none() {
        s = s.trim_end_matches('/').to_string();
    }
    let key = format!("url:{}", s.split_once("://").map(|(_, rest)| rest).unwrap_or(&s));
    Some(Link { key, url: s, kind: "web" })
}

fn name_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && s != "." && s != ".."
}

fn tracking(k: &str) -> bool {
    k.starts_with("utm_") || matches!(k, "fbclid" | "gclid" | "mc_cid" | "mc_eid" | "ref_src" | "si")
}

/// `p1795534109898129` → `1795534109.898129`.
fn slack_ts(seg: &str) -> Option<String> {
    let d = seg.strip_prefix('p')?;
    (d.len() > 6 && d.chars().all(|c| c.is_ascii_digit())).then(|| format!("{}.{}", &d[..d.len() - 6], &d[d.len() - 6..]))
}

/// Pure: a key as Home stores it: a link becomes its canonical key (`resource_key`), plus `#<slug>` when given;
/// other text stays as it is (trimmed).
pub fn canonical_key(key: &str, slug: Option<&str>) -> Result<String> {
    let k = key.trim();
    ensure!(!k.is_empty() && k.len() <= 500 && !k.chars().any(char::is_control), "a key is 1–500 characters, without control characters");
    let base = resource_key(k).map(|l| l.key).unwrap_or_else(|| k.to_string());
    Ok(match slug.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            ensure!(s.len() <= 80 && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)), "a key slug is letters, digits and -_. (at most 80)");
            format!("{base}#{s}")
        }
        None => base,
    })
}

/// Pure: a task number from `T-12`, `t12`, `12` or `lp:task/T-12`.
pub fn number_of(text: &str) -> Option<i64> {
    let t = text.trim();
    let t = t.strip_prefix("lp:task/").unwrap_or(t);
    let t = t.strip_prefix(['T', 't']).map(|r| r.strip_prefix('-').unwrap_or(r)).unwrap_or(t);
    t.parse::<i64>().ok().filter(|n| *n > 0)
}

/// Pure: the list group of a task at `now`: done and dropped by state; then parked (until a later date); then
/// long-running; then whose move it is (unset when nobody said).
pub fn group(state: &str, parked_until: Option<i64>, long_running: bool, waiting_on: &str, now: i64) -> &'static str {
    match state {
        "done" => "done",
        "dropped" => "dropped",
        _ if parked_until.is_some_and(|t| t > now) => "parked",
        _ if long_running => "long_running",
        _ => match waiting_on {
            "you" => "you",
            "bot" => "bot",
            "others" => "others",
            _ => "unset",
        },
    }
}

/// Pure: a date for `--until`: `YYYY-MM-DD` (midnight UTC), RFC 3339, or Unix milliseconds.
pub fn parse_date(s: &str) -> Result<i64> {
    let s = s.trim();
    if let Ok(ms) = s.parse::<i64>() {
        return Ok(ms);
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Ok(d.and_hms_opt(0, 0, 0).context("date")?.and_utc().timestamp_millis());
    }
    chrono::DateTime::parse_from_rfc3339(s).map(|d| d.timestamp_millis()).map_err(|_| anyhow::anyhow!("{s:?} is not a date: use YYYY-MM-DD or an RFC 3339 time"))
}

fn one_line(s: &str, max: usize, what: &str) -> Result<String> {
    let t = s.trim();
    ensure!(!t.is_empty(), "{what} is empty");
    ensure!(t.chars().count() <= max, "{what} is longer than {max} characters");
    Ok(t.chars().map(|c| if c.is_control() { ' ' } else { c }).collect())
}

/// Pure: the index of the done-when line `which` names: its 1-based number, else the line whose text equals it
/// (case-insensitive), else the only line that starts with it.
pub fn line_index(lines: &[Line], which: &str) -> Option<usize> {
    let w = which.trim();
    if let Ok(n) = w.parse::<usize>() {
        return (n >= 1 && n <= lines.len()).then(|| n - 1);
    }
    let low = w.to_lowercase();
    if let Some(i) = lines.iter().position(|l| l.text.to_lowercase() == low) {
        return Some(i);
    }
    let starts: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.text.to_lowercase().starts_with(&low)).map(|(i, _)| i).collect();
    (starts.len() == 1).then(|| starts[0])
}

// ---------------------------------------------------------------------------------------------------------------
// Inputs.

/// `upsert` (also the owner's New task, without a key).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Upsert {
    pub key: Option<String>,
    pub key_slug: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub origin: Option<String>,
    /// Replace the title (and the description when given) of an existing task.
    pub retitle: bool,
    pub assignee: Option<String>,
    pub waiting_on: Option<String>,
    pub waiting_note: Option<String>,
    pub area: Option<String>,
    pub done_when: Vec<String>,
    pub long_running: Option<bool>,
    pub until: Option<String>,
}

/// `task set`: every field optional; only those given change.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub title: Option<String>,
    pub description: Option<String>,
    pub state: Option<String>,
    /// Why it closed or reopened (on the state event).
    pub reason: Option<String>,
    /// you, others, none, or a bot (ID or slug).
    pub waiting_on: Option<String>,
    pub waiting_note: Option<String>,
    /// A date, or "none" to unpark.
    pub until: Option<String>,
    pub long_running: Option<bool>,
    pub area: Option<String>,
    /// you, none, or a bot.
    pub assignee: Option<String>,
    pub follow: Vec<String>,
    pub unfollow: Vec<String>,
    /// Done-when lines to add, to tick (number or text, with `link` as evidence), to untick and to remove.
    pub add_line: Vec<String>,
    pub tick: Vec<String>,
    pub untick: Vec<String>,
    pub remove_line: Vec<String>,
    pub link: Option<String>,
    /// Keys to add to the task (each canonicalized).
    pub add_key: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct NewEvent {
    pub kind: String,
    pub link: Option<String>,
    pub text: Option<String>,
    /// When it happened (date or RFC 3339; default now).
    pub at: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ResourceInput {
    pub url: String,
    pub role: Option<String>,
    pub title: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ListQuery {
    /// open (default: open, plus done and dropped of the last 90 days), done, dropped or all.
    pub state: Option<String>,
    /// you, bot, others, unset, parked or long_running; or a bot (ID or slug) for "waiting on that bot".
    pub waiting_on: Option<String>,
    /// you, none or a bot.
    pub assignee: Option<String>,
    /// owner/repo: tasks with a GitHub resource of that repository.
    pub repo: Option<String>,
}

// ---------------------------------------------------------------------------------------------------------------
// The store: synchronous functions on one connection (Home's single writer), each in one transaction.

const COLUMNS: &str = "id, workspace_id, number, title, description, state, waiting_on, waiting_bot, waiting_note, parked_until, long_running, area, assignee, followers, done_when, topic_id, merged_into, created_by, created_at, updated_at, verified_at, closed_at";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Task> {
    let number: i64 = r.get(2)?;
    let state: String = r.get(5)?;
    let parked_until: Option<i64> = r.get(9)?;
    let long_running: bool = r.get::<_, i64>(10)? != 0;
    let waiting_on: String = r.get(6)?;
    let parse = |i: usize| -> rusqlite::Result<String> { r.get(i) };
    Ok(Task {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        number,
        short: format!("T-{number}"),
        title: r.get(3)?,
        description: r.get(4)?,
        group: group(&state, parked_until, long_running, &waiting_on, now_ms()).into(),
        state,
        waiting_on,
        waiting_bot: r.get(7)?,
        waiting_note: r.get(8)?,
        parked_until,
        long_running,
        area: r.get(11)?,
        assignee: r.get(12)?,
        followers: serde_json::from_str(&parse(13)?).unwrap_or_default(),
        done_when: serde_json::from_str(&parse(14)?).unwrap_or_default(),
        topic_id: r.get(15)?,
        merged_into: r.get(16)?,
        created_by: serde_json::from_str(&parse(17)?).unwrap_or_else(|_| Actor::launchpad()),
        created_at: r.get(18)?,
        updated_at: r.get(19)?,
        verified_at: r.get(20)?,
        closed_at: r.get(21)?,
        resources: vec![],
        latest: None,
    })
}

fn event_row(r: &rusqlite::Row) -> rusqlite::Result<TaskEvent> {
    let author: String = r.get(7)?;
    Ok(TaskEvent { id: r.get(0)?, kind: r.get(1)?, link: r.get(2)?, text: r.get(3)?, happened_at: r.get(4)?, observed_at: r.get(5)?, by: serde_json::from_str(&author).unwrap_or_else(|_| Actor::launchpad()) })
}

fn resources_of(c: &Connection, task: &str) -> Result<Vec<TaskResource>> {
    let mut st = c.prepare("SELECT key, url, kind, role, title, added_by, at FROM task_resource WHERE task_id = ?1 ORDER BY at, key")?;
    let rows = st.query_map([task], |r| {
        let by: String = r.get(5)?;
        Ok(TaskResource { key: r.get(0)?, url: r.get(1)?, kind: r.get(2)?, role: r.get(3)?, title: r.get(4)?, added_by: serde_json::from_str(&by).unwrap_or_else(|_| Actor::launchpad()), at: r.get(6)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn latest_of(c: &Connection, task: &str) -> Result<Option<TaskEvent>> {
    Ok(c.query_row("SELECT id, kind, link, text, happened_at, observed_at, '' , author FROM task_event WHERE task_id = ?1 AND kind NOT IN ('edit', 'state') ORDER BY happened_at DESC, id DESC LIMIT 1", [task], event_row).optional()?)
}

fn filled(c: &Connection, mut t: Task) -> Result<Task> {
    t.resources = resources_of(c, &t.id)?;
    t.latest = latest_of(c, &t.id)?;
    Ok(t)
}

fn by_id(c: &Connection, ws: &str, id: &str) -> Result<Option<Task>> {
    Ok(c.query_row(&format!("SELECT {COLUMNS} FROM task WHERE workspace_id = ?1 AND id = ?2"), params![ws, id], row).optional()?)
}

/// The task `which` names in `ws` (`T-12`, its number, `lp:task/T-12` or its ID), following merges; with the task
/// asked for when it was merged.
pub fn find_task(c: &Connection, ws: &str, which: &str) -> Result<(Task, Option<String>)> {
    let first = match number_of(which) {
        Some(n) => c.query_row(&format!("SELECT {COLUMNS} FROM task WHERE workspace_id = ?1 AND number = ?2"), params![ws, n], row).optional()?,
        None => by_id(c, ws, which.trim())?,
    };
    let mut t = first.with_context(|| format!("no task {which} in this workspace"))?;
    let asked = t.short.clone();
    let mut hops = 0;
    while let Some(next) = t.merged_into.clone() {
        hops += 1;
        ensure!(hops <= 10, "task {asked} redirects in a loop");
        t = by_id(c, ws, &next)?.with_context(|| format!("task {asked} was merged into a task that no longer exists"))?;
    }
    let redirected = (t.short != asked).then_some(asked);
    Ok((t, redirected))
}

fn task_of_key(c: &Connection, ws: &str, key: &str) -> Result<Option<String>> {
    Ok(c.query_row("SELECT task_id FROM task_key WHERE workspace_id = ?1 AND key = ?2", params![ws, key], |r| r.get(0)).optional()?)
}

#[allow(clippy::too_many_arguments)]
fn insert_event(c: &Connection, task: &str, kind: &str, link: Option<&str>, text: &str, happened_at: i64, by: &Actor, now: i64) -> Result<bool> {
    let link_key = link.map(|l| resource_key(l).map(|k| k.key).unwrap_or_else(|| l.trim().to_string()));
    let n = c.execute(
        "INSERT OR IGNORE INTO task_event (task_id, kind, link, link_key, text, happened_at, observed_at, author) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![task, kind, link, link_key, text, happened_at, now, serde_json::to_string(by)?],
    )?;
    Ok(n > 0)
}

fn add_resource_row(c: &Connection, task: &str, link: &Link, role: &str, title: Option<&str>, by: &Actor, now: i64) -> Result<bool> {
    let n = c.execute(
        "INSERT OR IGNORE INTO task_resource (task_id, key, url, kind, role, title, added_by, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![task, link.key, link.url, link.kind, role, title, serde_json::to_string(by)?, now],
    )?;
    Ok(n > 0)
}

fn touch(c: &Connection, task: &str, now: i64) -> Result<()> {
    c.execute("UPDATE task SET updated_at = ?2 WHERE id = ?1", params![task, now])?;
    Ok(())
}

/// Other open tasks of `ws` that share an origin or work resource with `task`.
fn related(c: &Connection, ws: &str, task: &str) -> Result<Vec<String>> {
    let mut st = c.prepare(
        "SELECT DISTINCT 'T-' || t.number FROM task_resource a JOIN task_resource b ON a.key = b.key AND b.task_id != a.task_id JOIN task t ON t.id = b.task_id
         WHERE a.task_id = ?1 AND a.role IN ('origin', 'work') AND b.role IN ('origin', 'work') AND t.workspace_id = ?2 AND t.state = 'open' AND t.merged_into IS NULL ORDER BY t.number",
    )?;
    let rows = st.query_map(params![task, ws], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Resolved people of a workspace: bot IDs and slugs, for assignee, waiting on and followers.
#[derive(Clone, Debug, Default)]
pub struct Bots(pub Vec<(String, String)>);

impl Bots {
    pub fn load(c: &Connection, ws: &str) -> Result<Bots> {
        let mut st = c.prepare("SELECT id, slug FROM bot WHERE workspace_id = ?1")?;
        let rows = st.query_map([ws], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(Bots(rows.collect::<rusqlite::Result<_>>()?))
    }
    /// A bot of the workspace by ID or slug (`@slug` too).
    pub fn resolve(&self, s: &str) -> Result<String> {
        let s = s.trim().trim_start_matches('@');
        self.0.iter().find(|(id, slug)| id == s || slug.eq_ignore_ascii_case(s)).map(|(id, _)| id.clone()).with_context(|| format!("no bot {s:?} in this workspace (use a bot's ID or slug from `launchpad bots list`, `you` or `none`)"))
    }
    pub fn slug(&self, id: &str) -> String {
        self.0.iter().find(|(i, _)| i == id).map(|(_, s)| s.clone()).unwrap_or_else(|| id.to_string())
    }
}

/// Pure (given the bots): `you`, `none`/empty or a bot → the stored assignee.
fn assignee_value(bots: &Bots, s: &str) -> Result<Option<String>> {
    Ok(match s.trim() {
        "" | "none" => None,
        "you" | "owner" => Some("owner".into()),
        other => Some(bots.resolve(other)?),
    })
}

/// Pure (given the bots): `you`, `others`, `none` or a bot → (waiting_on, waiting_bot).
fn waiting_value(bots: &Bots, s: &str) -> Result<(String, Option<String>)> {
    Ok(match s.trim() {
        "" | "none" => (String::new(), None),
        "you" | "owner" => ("you".into(), None),
        "others" | "other" => ("others".into(), None),
        "bot" => bail!("name the bot: --waiting-on <bot slug or ID>"),
        other => ("bot".into(), Some(bots.resolve(other)?)),
    })
}

fn area_value(s: &str) -> Result<String> {
    let a = s.trim().to_lowercase();
    ensure!(a.len() <= 40 && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)), "an area is one word (letters, digits, - and _)");
    Ok(a)
}

fn description_value(s: &str) -> Result<String> {
    ensure!(s.len() <= MAX_DESCRIPTION, "the description is longer than {MAX_DESCRIPTION} bytes");
    Ok(s.trim_end().to_string())
}

/// `upsert`: the task that holds the key (following merges), else a new one. An existing task keeps its fields
/// unless `retitle` (title, description); a new origin link is added as a resource. Without a key, always creates.
pub fn upsert(c: &mut Connection, ws: &str, input: &Upsert, by: &Actor, now: i64) -> Result<TaskWrite> {
    let key = match &input.key {
        Some(k) => Some(canonical_key(k, input.key_slug.as_deref())?),
        None => None,
    };
    let origin = match input.origin.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(o) => Some(resource_key(o).with_context(|| format!("{o:?} is not a link (a URL, owner/repo#N or an lp: ID)"))?),
        None => None,
    };
    let tx = c.transaction()?;
    let bots = Bots::load(&tx, ws)?;
    let existing = match &key {
        Some(k) => task_of_key(&tx, ws, k)?,
        None => None,
    };
    if let Some(id) = existing {
        let (t, _) = find_task(&tx, ws, &id)?;
        let mut changed = false;
        let mut kept = vec![];
        if let Some(o) = &origin {
            changed |= add_resource_row(&tx, &t.id, o, "origin", None, by, now)?;
        }
        if let Some(k) = &key {
            // The key may have pointed at a merged task: it moves to the task that holds the work now.
            changed |= tx.execute("UPDATE task_key SET task_id = ?3 WHERE workspace_id = ?1 AND key = ?2 AND task_id != ?3", params![ws, k, t.id])? > 0;
        }
        let title = one_line(&input.title, MAX_TITLE, "the title")?;
        if title != t.title {
            if input.retitle {
                tx.execute("UPDATE task SET title = ?2 WHERE id = ?1", params![t.id, title])?;
                insert_event(&tx, &t.id, "edit", None, &format!("Title: {title}"), now, by, now)?;
                changed = true;
            } else {
                kept.push("title".to_string());
            }
        }
        if let Some(d) = &input.description {
            let d = description_value(d)?;
            if d != t.description {
                if input.retitle || t.description.is_empty() {
                    tx.execute("UPDATE task SET description = ?2 WHERE id = ?1", params![t.id, d])?;
                    insert_event(&tx, &t.id, "edit", None, "Description changed", now, by, now)?;
                    changed = true;
                } else {
                    kept.push("description".to_string());
                }
            }
        }
        for (name, given) in [("assignee", input.assignee.is_some()), ("waiting_on", input.waiting_on.is_some()), ("area", input.area.is_some()), ("done_when", !input.done_when.is_empty()), ("long_running", input.long_running.is_some()), ("until", input.until.is_some())] {
            if given {
                kept.push(name.to_string());
            }
        }
        if changed {
            touch(&tx, &t.id, now)?;
        }
        let rel = related(&tx, ws, &t.id)?;
        let (t, _) = find_task(&tx, ws, &t.id)?;
        let t = filled(&tx, t)?;
        tx.commit()?;
        return Ok(TaskWrite { result: if changed { "updated" } else { "found" }.into(), task: t, kept, related: rel });
    }
    let title = one_line(&input.title, MAX_TITLE, "the title")?;
    let description = input.description.as_deref().map(description_value).transpose()?.unwrap_or_default();
    let assignee = input.assignee.as_deref().map(|a| assignee_value(&bots, a)).transpose()?.flatten();
    let (waiting_on, waiting_bot) = input.waiting_on.as_deref().map(|w| waiting_value(&bots, w)).transpose()?.unwrap_or_default();
    let waiting_note = input.waiting_note.as_deref().map(|n| n.trim().chars().take(MAX_LINE).collect::<String>()).unwrap_or_default();
    let area = input.area.as_deref().map(area_value).transpose()?.unwrap_or_default();
    ensure!(input.done_when.len() <= MAX_LINES, "at most {MAX_LINES} done-when lines");
    let lines: Vec<Line> = input.done_when.iter().map(|l| Ok(Line { text: one_line(l, MAX_LINE, "a done-when line")?, done: false, link: None })).collect::<Result<_>>()?;
    let parked = match input.until.as_deref().map(str::trim) {
        None | Some("") | Some("none") => None,
        Some(d) => Some(parse_date(d)?),
    };
    let number: i64 = tx.query_row("SELECT COALESCE(MAX(number), 0) + 1 FROM task WHERE workspace_id = ?1", [ws], |r| r.get(0))?;
    let id = uuid::Uuid::new_v4().to_string();
    tx.execute(
        &format!("INSERT INTO task ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, 'open', ?6, ?7, ?8, ?9, ?10, ?11, ?12, '[]', ?13, NULL, NULL, ?14, ?15, ?15, NULL, NULL)"),
        params![id, ws, number, title, description, waiting_on, waiting_bot, waiting_note, parked, input.long_running.unwrap_or(false) as i64, area, assignee, serde_json::to_string(&lines)?, serde_json::to_string(by)?, now],
    )?;
    if let Some(k) = &key {
        tx.execute("INSERT INTO task_key (workspace_id, key, task_id) VALUES (?1, ?2, ?3)", params![ws, k, id])?;
    }
    if let Some(o) = &origin {
        add_resource_row(&tx, &id, o, "origin", None, by, now)?;
    }
    insert_event(&tx, &id, "state", None, "Opened", now, by, now)?;
    let rel = related(&tx, ws, &id)?;
    let (t, _) = find_task(&tx, ws, &id)?;
    let t = filled(&tx, t)?;
    tx.commit()?;
    Ok(TaskWrite { result: "created".into(), task: t, kept: vec![], related: rel })
}

/// `task set`: changes only the fields given and records each change (who, what) on the timeline.
pub fn edit(c: &mut Connection, ws: &str, which: &str, e: &Edit, by: &Actor, now: i64) -> Result<TaskWrite> {
    let tx = c.transaction()?;
    let bots = Bots::load(&tx, ws)?;
    let (mut t, _) = find_task(&tx, ws, which)?;
    let mut notes: Vec<String> = vec![];
    if let Some(title) = &e.title {
        let title = one_line(title, MAX_TITLE, "the title")?;
        if title != t.title {
            notes.push(format!("Title: {title}"));
            t.title = title;
        }
    }
    if let Some(d) = &e.description {
        let d = description_value(d)?;
        if d != t.description {
            notes.push("Description changed".into());
            t.description = d;
        }
    }
    if let Some(w) = &e.waiting_on {
        let (on, bot) = waiting_value(&bots, w)?;
        if on != t.waiting_on || bot != t.waiting_bot {
            notes.push(match (on.as_str(), &bot) {
                ("you", _) => "Waiting on you".to_string(),
                ("others", _) => "Waiting on others".to_string(),
                ("bot", Some(b)) => format!("Waiting on @{}", bots.slug(b)),
                _ => "Waiting on: not set".to_string(),
            });
            t.waiting_on = on;
            t.waiting_bot = bot;
        }
    }
    if let Some(n) = &e.waiting_note {
        let n: String = n.trim().chars().take(MAX_LINE).collect();
        if n != t.waiting_note {
            notes.push(if n.is_empty() { "Waiting note cleared".into() } else { format!("Waiting for: {n}") });
            t.waiting_note = n;
        }
    }
    if let Some(u) = &e.until {
        let parked = match u.trim() {
            "" | "none" => None,
            d => Some(parse_date(d)?),
        };
        if parked != t.parked_until {
            notes.push(match parked {
                Some(p) => format!("Parked until {}", chrono::DateTime::from_timestamp_millis(p).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()),
                None => "Unparked".into(),
            });
            t.parked_until = parked;
        }
    }
    if let Some(l) = e.long_running
        && l != t.long_running
    {
        notes.push(if l { "Marked long-running".into() } else { "No longer long-running".into() });
        t.long_running = l;
    }
    if let Some(a) = &e.area {
        let a = area_value(a)?;
        if a != t.area {
            notes.push(if a.is_empty() { "Area cleared".into() } else { format!("Area: {a}") });
            t.area = a;
        }
    }
    if let Some(a) = &e.assignee {
        let a = assignee_value(&bots, a)?;
        if a != t.assignee {
            notes.push(match a.as_deref() {
                Some("owner") => "Assigned to you".to_string(),
                Some(b) => format!("Assigned to @{}", bots.slug(b)),
                None => "Unassigned".to_string(),
            });
            t.assignee = a;
        }
    }
    for f in &e.follow {
        let id = bots.resolve(f)?;
        if !t.followers.contains(&id) {
            notes.push(format!("@{} follows", bots.slug(&id)));
            t.followers.push(id);
        }
    }
    for f in &e.unfollow {
        let id = bots.resolve(f)?;
        if let Some(i) = t.followers.iter().position(|x| *x == id) {
            t.followers.remove(i);
            notes.push(format!("@{} no longer follows", bots.slug(&id)));
        }
    }
    for l in &e.add_line {
        let text = one_line(l, MAX_LINE, "a done-when line")?;
        if !t.done_when.iter().any(|x| x.text.eq_ignore_ascii_case(&text)) {
            ensure!(t.done_when.len() < MAX_LINES, "at most {MAX_LINES} done-when lines");
            notes.push(format!("Done when: {text}"));
            t.done_when.push(Line { text, done: false, link: None });
        }
    }
    let link = match e.link.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(l) => {
            ensure!(l.len() <= 2000 && !l.chars().any(char::is_whitespace), "--link is one link");
            Some(l.to_string())
        }
        None => None,
    };
    for w in &e.tick {
        let i = line_index(&t.done_when, w).with_context(|| format!("no done-when line {w:?} (give its number or its text)"))?;
        let line = &mut t.done_when[i];
        if !line.done || (link.is_some() && line.link != link) {
            line.done = true;
            if link.is_some() {
                line.link = link.clone();
            }
            notes.push(format!("Ticked: {}{}", line.text, line.link.as_deref().map(|l| format!(" ({l})")).unwrap_or_default()));
        }
    }
    for w in &e.untick {
        let i = line_index(&t.done_when, w).with_context(|| format!("no done-when line {w:?}"))?;
        let line = &mut t.done_when[i];
        if line.done {
            line.done = false;
            notes.push(format!("Unticked: {}", line.text));
        }
    }
    for w in &e.remove_line {
        let i = line_index(&t.done_when, w).with_context(|| format!("no done-when line {w:?}"))?;
        let gone = t.done_when.remove(i);
        notes.push(format!("Removed done-when line: {}", gone.text));
    }
    let mut keys_added = false;
    for k in &e.add_key {
        let k = canonical_key(k, None)?;
        match task_of_key(&tx, ws, &k)? {
            Some(other) if other != t.id => {
                let (o, _) = find_task(&tx, ws, &other)?;
                if o.id != t.id {
                    bail!("key {k} already belongs to {} (merge the two tasks instead)", o.short);
                }
            }
            Some(_) => {}
            None => {
                tx.execute("INSERT INTO task_key (workspace_id, key, task_id) VALUES (?1, ?2, ?3)", params![ws, k, t.id])?;
                keys_added = true;
            }
        }
    }
    let mut state_note = None;
    if let Some(s) = &e.state {
        let s = s.trim().to_lowercase();
        let s = if s == "closed" { "done".to_string() } else if s == "reopen" { "open".to_string() } else { s };
        ensure!(STATES.contains(&s.as_str()), "a state is open, done or dropped");
        ensure!(t.merged_into.is_none(), "this task was merged; edit {} instead", t.merged_into.clone().unwrap_or_default());
        if s != t.state {
            let word = |x: &str| match x {
                "done" => "Done",
                "dropped" => "Dropped",
                _ => "Open",
            };
            let reason = e.reason.as_deref().map(str::trim).filter(|r| !r.is_empty()).map(|r| format!(": {}", r.chars().take(MAX_LINE).collect::<String>())).unwrap_or_default();
            state_note = Some(format!("{} → {}{reason}", word(&t.state), word(&s)));
            t.closed_at = if s == "open" { None } else { Some(now) };
            t.state = s;
        }
    }
    let changed = !notes.is_empty() || state_note.is_some() || keys_added;
    if changed {
        tx.execute(
            "UPDATE task SET title = ?2, description = ?3, state = ?4, waiting_on = ?5, waiting_bot = ?6, waiting_note = ?7, parked_until = ?8, long_running = ?9, area = ?10, assignee = ?11, followers = ?12, done_when = ?13, closed_at = ?14, updated_at = ?15 WHERE id = ?1",
            params![t.id, t.title, t.description, t.state, t.waiting_on, t.waiting_bot, t.waiting_note, t.parked_until, t.long_running as i64, t.area, t.assignee, serde_json::to_string(&t.followers)?, serde_json::to_string(&t.done_when)?, t.closed_at, now],
        )?;
        if !notes.is_empty() {
            insert_event(&tx, &t.id, "edit", None, &notes.join(" · "), now, by, now)?;
        }
        if let Some(n) = &state_note {
            let evidence = link.as_deref().filter(|_| e.tick.is_empty()).map(|l| format!(" ({l})")).unwrap_or_default();
            insert_event(&tx, &t.id, "state", None, &format!("{n}{evidence}"), now, by, now)?;
        }
    }
    let (t, _) = find_task(&tx, ws, &t.id)?;
    let t = filled(&tx, t)?;
    let rel = related(&tx, ws, &t.id)?;
    tx.commit()?;
    Ok(TaskWrite { result: if changed { "updated" } else { "unchanged" }.into(), task: t, kept: vec![], related: rel })
}

/// `task event`: evidence, once per `(kind, link)`. Never changes the task's state.
pub fn add_event(c: &mut Connection, ws: &str, which: &str, e: &NewEvent, by: &Actor, now: i64) -> Result<TaskWrite> {
    let kind = e.kind.trim().to_lowercase();
    ensure!(KINDS.contains(&kind.as_str()) && kind != "edit" && kind != "state", "an event kind is one of {}", KINDS.iter().filter(|k| **k != "edit" && **k != "state").copied().collect::<Vec<_>>().join(", "));
    let link = e.link.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(l) = link {
        ensure!(l.len() <= 2000 && !l.chars().any(char::is_whitespace), "--link is one link");
    }
    let text = match e.text.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => one_line(t, MAX_LINE, "the text")?,
        None => link.map(str::to_string).unwrap_or_default(),
    };
    ensure!(!text.is_empty() || link.is_some(), "an event needs --link or --text");
    let at = match e.at.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(a) => parse_date(a)?,
        None => now,
    };
    let tx = c.transaction()?;
    let (t, _) = find_task(&tx, ws, which)?;
    let added = insert_event(&tx, &t.id, &kind, link, &text, at, by, now)?;
    if added {
        touch(&tx, &t.id, now)?;
    }
    let (t, _) = find_task(&tx, ws, &t.id)?;
    let t = filled(&tx, t)?;
    tx.commit()?;
    Ok(TaskWrite { result: if added { "updated" } else { "unchanged" }.into(), task: t, kept: vec![], related: vec![] })
}

/// `task resource add`: a link with a role (default reference); adding it again changes nothing.
pub fn add_resource(c: &mut Connection, ws: &str, which: &str, r: &ResourceInput, by: &Actor, now: i64) -> Result<TaskWrite> {
    let link = resource_key(&r.url).with_context(|| format!("{:?} is not a link (a URL, owner/repo#N or an lp: ID)", r.url))?;
    let role = r.role.as_deref().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).unwrap_or_else(|| "reference".into());
    ensure!(ROLES.contains(&role.as_str()), "a role is origin, work, outcome or reference");
    let title = r.title.as_deref().map(|t| one_line(t, MAX_TITLE, "the title")).transpose()?;
    let tx = c.transaction()?;
    let (t, _) = find_task(&tx, ws, which)?;
    let added = add_resource_row(&tx, &t.id, &link, &role, title.as_deref(), by, now)?;
    if added {
        touch(&tx, &t.id, now)?;
    }
    let rel = related(&tx, ws, &t.id)?;
    let (t, _) = find_task(&tx, ws, &t.id)?;
    let t = filled(&tx, t)?;
    tx.commit()?;
    Ok(TaskWrite { result: if added { "updated" } else { "unchanged" }.into(), task: t, kept: vec![], related: rel })
}

/// `task resource rm`.
pub fn remove_resource(c: &mut Connection, ws: &str, which: &str, url: &str, now: i64) -> Result<TaskWrite> {
    let key = resource_key(url).map(|l| l.key).unwrap_or_else(|| url.trim().to_string());
    let tx = c.transaction()?;
    let (t, _) = find_task(&tx, ws, which)?;
    let gone = tx.execute("DELETE FROM task_resource WHERE task_id = ?1 AND key = ?2", params![t.id, key])? > 0;
    if gone {
        touch(&tx, &t.id, now)?;
    }
    let (t, _) = find_task(&tx, ws, &t.id)?;
    let t = filled(&tx, t)?;
    tx.commit()?;
    Ok(TaskWrite { result: if gone { "updated" } else { "unchanged" }.into(), task: t, kept: vec![], related: vec![] })
}

/// `task verified`: stamps the recheck time of these tasks (or of every open task assigned to `mine`), no event.
pub fn verified(c: &mut Connection, ws: &str, which: &[String], mine: Option<&str>, now: i64) -> Result<Vec<String>> {
    let tx = c.transaction()?;
    let mut ids = vec![];
    for w in which {
        ids.push(find_task(&tx, ws, w)?.0);
    }
    if let Some(a) = mine {
        let mut st = tx.prepare(&format!("SELECT {COLUMNS} FROM task WHERE workspace_id = ?1 AND assignee = ?2 AND state = 'open' AND merged_into IS NULL"))?;
        let rows = st.query_map(params![ws, a], row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        drop(st);
        ids.extend(rows);
    }
    let mut out = vec![];
    for t in ids {
        tx.execute("UPDATE task SET verified_at = ?2 WHERE id = ?1", params![t.id, now])?;
        out.push(t.short);
    }
    tx.commit()?;
    out.sort();
    out.dedup();
    Ok(out)
}

/// `task coverage`: the freshness line of a source of the list.
pub fn coverage(c: &mut Connection, ws: &str, source: &str, partial: bool, note: &str, by: &Actor, now: i64) -> Result<TaskCoverage> {
    let source = one_line(source, 60, "the source")?;
    let note: String = note.trim().chars().take(MAX_LINE).collect();
    c.execute(
        "INSERT INTO task_coverage (workspace_id, source, at, partial, note, author) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT (workspace_id, source) DO UPDATE SET at = ?3, partial = ?4, note = ?5, author = ?6",
        params![ws, source, now, partial as i64, note, serde_json::to_string(by)?],
    )?;
    Ok(TaskCoverage { source, at: now, partial, note, by: by.clone() })
}

fn coverage_list(c: &Connection, ws: &str) -> Result<Vec<TaskCoverage>> {
    let mut st = c.prepare("SELECT source, at, partial, note, author FROM task_coverage WHERE workspace_id = ?1 ORDER BY source")?;
    let rows = st.query_map([ws], |r| {
        let by: String = r.get(4)?;
        Ok(TaskCoverage { source: r.get(0)?, at: r.get(1)?, partial: r.get::<_, i64>(2)? != 0, note: r.get(3)?, by: serde_json::from_str(&by).unwrap_or_else(|_| Actor::launchpad()) })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// `task merge <from> --into <to>`: the keys, resources and events of `from` move to `to`; `from` becomes a
/// dropped redirect, so old links and later upserts land on `to`.
pub fn merge(c: &mut Connection, ws: &str, from: &str, into: &str, by: &Actor, now: i64) -> Result<TaskWrite> {
    let tx = c.transaction()?;
    let (f, _) = find_task(&tx, ws, from)?;
    let (t, _) = find_task(&tx, ws, into)?;
    ensure!(f.id != t.id, "{} and {} are the same task", f.short, t.short);
    tx.execute("UPDATE task_key SET task_id = ?2 WHERE task_id = ?1", params![f.id, t.id])?;
    tx.execute("UPDATE OR IGNORE task_resource SET task_id = ?2 WHERE task_id = ?1", params![f.id, t.id])?;
    tx.execute("DELETE FROM task_resource WHERE task_id = ?1", [&f.id])?;
    tx.execute("UPDATE OR IGNORE task_event SET task_id = ?2 WHERE task_id = ?1 AND kind NOT IN ('edit', 'state')", params![f.id, t.id])?;
    let mut followers: BTreeSet<String> = t.followers.iter().cloned().collect();
    followers.extend(f.followers.iter().cloned());
    let mut lines = t.done_when.clone();
    for l in &f.done_when {
        if !lines.iter().any(|x| x.text.eq_ignore_ascii_case(&l.text)) && lines.len() < MAX_LINES {
            lines.push(l.clone());
        }
    }
    tx.execute("UPDATE task SET followers = ?2, done_when = ?3, updated_at = ?4 WHERE id = ?1", params![t.id, serde_json::to_string(&followers.into_iter().collect::<Vec<_>>())?, serde_json::to_string(&lines)?, now])?;
    tx.execute("UPDATE task SET merged_into = ?2, state = 'dropped', closed_at = ?3, updated_at = ?3 WHERE id = ?1", params![f.id, t.id, now])?;
    insert_event(&tx, &f.id, "state", None, &format!("Merged into {}", t.short), now, by, now)?;
    insert_event(&tx, &t.id, "edit", None, &format!("{} merged into this task", f.short), now, by, now)?;
    let (t, _) = find_task(&tx, ws, &t.id)?;
    let t = filled(&tx, t)?;
    tx.commit()?;
    Ok(TaskWrite { result: "updated".into(), task: t, kept: vec![], related: vec![] })
}

/// The list of `ws`, filtered.
pub fn list_tasks(c: &Connection, ws: &str, q: &ListQuery, now: i64) -> Result<TaskList> {
    let bots = Bots::load(c, ws)?;
    let mut st = c.prepare(&format!("SELECT {COLUMNS} FROM task WHERE workspace_id = ?1 AND merged_into IS NULL ORDER BY number DESC"))?;
    let all = st.query_map([ws], row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(st);
    let state = q.state.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(s) = state {
        ensure!(s == "all" || STATES.contains(&s), "--state is open, done, dropped or all");
    }
    let waiting = match q.waiting_on.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(w @ ("you" | "bot" | "others" | "unset" | "parked" | "long_running")) => Some((w.to_string(), None)),
        Some(other) => Some(("bot".to_string(), Some(bots.resolve(other)?))),
        None => None,
    };
    let assignee = q.assignee.as_deref().map(|a| assignee_value(&bots, a)).transpose()?;
    let repo = q.repo.as_deref().map(|r| format!("github:{}", r.trim().to_lowercase()));
    let mut out = vec![];
    for t in all {
        let keep_state = match state {
            None => t.state == "open" || t.closed_at.is_some_and(|c| now - c < CLOSED_LISTED_MS),
            Some("all") => true,
            Some(s) => t.state == s,
        };
        if !keep_state {
            continue;
        }
        if let Some((w, bot)) = &waiting
            && (t.group != *w || (bot.is_some() && t.waiting_bot != *bot))
        {
            continue;
        }
        if let Some(a) = &assignee
            && t.assignee != *a
        {
            continue;
        }
        let t = filled(c, t)?;
        if let Some(r) = &repo
            && !t.resources.iter().any(|x| x.key.strip_prefix(r.as_str()).is_some_and(|rest| rest.starts_with('#') || rest.starts_with('@')))
        {
            continue;
        }
        out.push(t);
    }
    Ok(TaskList { tasks: out, coverage: coverage_list(c, ws)?, today: Default::default() })
}

/// `task find`: by resource (its canonical key), by key, or by words of the title and description; every state.
pub fn find(c: &Connection, ws: &str, resource: Option<&str>, key: Option<&str>, words: &str) -> Result<Vec<Task>> {
    let mut ids: Vec<String> = vec![];
    if let Some(r) = resource {
        let k = resource_key(r).map(|l| l.key).with_context(|| format!("{r:?} is not a link"))?;
        let mut st = c.prepare("SELECT r.task_id FROM task_resource r JOIN task t ON t.id = r.task_id WHERE r.key = ?1 AND t.workspace_id = ?2")?;
        ids.extend(st.query_map(params![k, ws], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    if let Some(k) = key {
        let k = canonical_key(k, None)?;
        ids.extend(task_of_key(c, ws, &k)?);
        // A key without its slug finds every task keyed under it (`<thread key>#<slug>`).
        let mut st = c.prepare("SELECT task_id FROM task_key WHERE workspace_id = ?1 AND substr(key, 1, length(?2) + 1) = ?2 || '#'")?;
        ids.extend(st.query_map(params![ws, k], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    if !words.is_empty() {
        let mut st = c.prepare(&format!("SELECT {COLUMNS} FROM task WHERE workspace_id = ?1 AND merged_into IS NULL"))?;
        for t in st.query_map([ws], row)?.collect::<rusqlite::Result<Vec<_>>>()? {
            let hay = format!("{} {} {}", t.title, t.description, t.area).to_lowercase();
            if words.iter().all(|w| hay.contains(w.as_str())) {
                ids.push(t.id);
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for id in ids {
        let (t, _) = find_task(c, ws, &id)?;
        if seen.insert(t.id.clone()) {
            out.push(filled(c, t)?);
        }
    }
    out.sort_by_key(|t| -t.number);
    Ok(out)
}

/// One task with its keys and timeline (sessions and Today's items are added by `detail`).
pub fn show(c: &Connection, ws: &str, which: &str) -> Result<TaskDetail> {
    let (t, redirected_from) = find_task(c, ws, which)?;
    let t = filled(c, t)?;
    let mut st = c.prepare("SELECT key FROM task_key WHERE task_id = ?1 ORDER BY key")?;
    let keys = st.query_map([&t.id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut st = c.prepare("SELECT id, kind, link, text, happened_at, observed_at, '', author FROM task_event WHERE task_id = ?1 ORDER BY happened_at DESC, id DESC LIMIT 500")?;
    let events = st.query_map([&t.id], event_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(TaskDetail { task: t, keys, events, sessions: vec![], today: vec![], redirected_from })
}

/// Home's own evidence: one event on every task of `ws` (every workspace when None) with a resource of `key`.
#[allow(clippy::too_many_arguments)]
pub fn observe_key(c: &mut Connection, ws: Option<&str>, key: &str, kind: &str, link: Option<&str>, text: &str, by: &Actor, now: i64) -> Result<Vec<(String, String)>> {
    let tx = c.transaction()?;
    let mut st = tx.prepare("SELECT t.id, t.workspace_id FROM task_resource r JOIN task t ON t.id = r.task_id WHERE r.key = ?1 AND t.merged_into IS NULL AND (?2 IS NULL OR t.workspace_id = ?2)")?;
    let tasks = st.query_map(params![key, ws], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(st);
    let mut out = vec![];
    for (id, w) in tasks {
        if insert_event(&tx, &id, kind, link, text, now, by, now)? {
            touch(&tx, &id, now)?;
            out.push((id, w));
        }
    }
    tx.commit()?;
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// Home: async wrappers.

fn changed(app: &App, ws: &str, id: Option<&str>) {
    app.bus.publish("tasks", "changed", json!({"workspace_id": ws, "id": id}));
}

pub async fn list(app: &App, ws: &str, q: ListQuery) -> Result<TaskList> {
    launchpad_core::workspace::get(app, ws).await?;
    let ws = ws.to_string();
    app.state_db.call(move |c| list_tasks(c, &ws, &q, now_ms())).await
}

pub async fn find_tasks(app: &App, ws: &str, resource: Option<String>, key: Option<String>, words: String) -> Result<Vec<Task>> {
    let ws = ws.to_string();
    app.state_db.call(move |c| find(c, &ws, resource.as_deref(), key.as_deref(), &words)).await
}

/// One task with its sessions; Today's items are the route's (`today::compute`).
pub async fn detail(app: &App, ws: &str, which: &str) -> Result<TaskDetail> {
    let (w, x) = (ws.to_string(), which.to_string());
    let mut d = app.state_db.call(move |c| show(c, &w, &x)).await?;
    d.sessions = sessions_of(app, ws, &d.task).await?;
    Ok(d)
}

/// The sessions of a task: its topic's, the item topics of its GitHub resources (`<repo>#<n>`, as `topics::item`
/// names them) and the sessions it names (`lp:session/…`), each once, in the workspace.
async fn sessions_of(app: &App, ws: &str, t: &Task) -> Result<Vec<String>> {
    let mut names: Vec<String> = vec![];
    let mut direct: Vec<String> = vec![];
    for r in &t.resources {
        if let Some(rest) = r.key.strip_prefix("github:")
            && let Some((repo, n)) = rest.split_once('#')
        {
            names.push(format!("{}#{n}", repo.rsplit('/').next().unwrap_or(repo)));
        } else if let Some(id) = r.key.strip_prefix("lp:session/") {
            direct.push(id.split('/').next().unwrap_or(id).to_string());
        }
    }
    let (w, topic) = (ws.to_string(), t.topic_id.clone());
    let mut ids: Vec<String> = app
        .state_db
        .call(move |c| {
            let mut out = vec![];
            if let Some(id) = topic {
                let mut st = c.prepare("SELECT session_id FROM topic_session WHERE topic_id = ?1")?;
                out.extend(st.query_map([id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
            }
            let mut st = c.prepare("SELECT s.session_id FROM topic t JOIN topic_session s ON s.topic_id = t.id WHERE t.workspace_id = ?1 AND t.name = ?2")?;
            for n in names {
                out.extend(st.query_map(params![w, n], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
            }
            Ok(out)
        })
        .await?;
    ids.extend(direct);
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for id in ids {
        if seen.insert(id.clone()) && app.sessions.get(&id).is_some() && launchpad_core::scope::of_session(app, &id).await.as_deref() == Some(ws) {
            out.push(id);
        }
    }
    out.sort_by_key(|id| std::cmp::Reverse(app.sessions.get(id).map(|s| s.status_since).unwrap_or(0)));
    Ok(out)
}

/// Runs one write on Home's single writer and tells the windows.
async fn write<F>(app: &App, ws: &str, f: F) -> Result<TaskWrite>
where
    F: FnOnce(&mut Connection) -> Result<TaskWrite> + Send + 'static,
{
    launchpad_core::workspace::get(app, ws).await?;
    let w = app.state_db.call(f).await?;
    if w.result != "found" && w.result != "unchanged" {
        changed(app, ws, Some(&w.task.id));
    }
    Ok(w)
}

pub async fn upsert_task(app: &App, ws: &str, input: Upsert, by: Actor) -> Result<TaskWrite> {
    let w = ws.to_string();
    write(app, ws, move |c| upsert(c, &w, &input, &by, now_ms())).await
}

pub async fn edit_task(app: &App, ws: &str, which: &str, e: Edit, by: Actor) -> Result<TaskWrite> {
    let (w, x) = (ws.to_string(), which.to_string());
    write(app, ws, move |c| edit(c, &w, &x, &e, &by, now_ms())).await
}

pub async fn event(app: &App, ws: &str, which: &str, e: NewEvent, by: Actor) -> Result<TaskWrite> {
    let (w, x) = (ws.to_string(), which.to_string());
    write(app, ws, move |c| add_event(c, &w, &x, &e, &by, now_ms())).await
}

pub async fn resource_add(app: &App, ws: &str, which: &str, r: ResourceInput, by: Actor) -> Result<TaskWrite> {
    let (w, x) = (ws.to_string(), which.to_string());
    write(app, ws, move |c| add_resource(c, &w, &x, &r, &by, now_ms())).await
}

pub async fn resource_rm(app: &App, ws: &str, which: &str, url: String) -> Result<TaskWrite> {
    let (w, x) = (ws.to_string(), which.to_string());
    write(app, ws, move |c| remove_resource(c, &w, &x, &url, now_ms())).await
}

pub async fn merge_tasks(app: &App, ws: &str, from: &str, into: &str, by: Actor) -> Result<TaskWrite> {
    let (w, f, i) = (ws.to_string(), from.to_string(), into.to_string());
    let out = write(app, ws, move |c| merge(c, &w, &f, &i, &by, now_ms())).await?;
    changed(app, ws, None);
    Ok(out)
}

pub async fn mark_verified(app: &App, ws: &str, which: Vec<String>, mine: Option<String>) -> Result<Vec<String>> {
    launchpad_core::workspace::get(app, ws).await?;
    let w = ws.to_string();
    let out = app.state_db.call(move |c| verified(c, &w, &which, mine.as_deref(), now_ms())).await?;
    changed(app, ws, None);
    Ok(out)
}

pub async fn set_coverage(app: &App, ws: &str, source: String, partial: bool, note: String, by: Actor) -> Result<TaskCoverage> {
    launchpad_core::workspace::get(app, ws).await?;
    let w = ws.to_string();
    let out = app.state_db.call(move |c| coverage(c, &w, &source, partial, &note, &by, now_ms())).await?;
    changed(app, ws, None);
    Ok(out)
}

/// `task link`: puts a session of the workspace in the task's topic (created on first use, named after the task)
/// and records a `session` event.
pub async fn link(app: &App, ws: &str, which: &str, session_id: &str, by: Actor) -> Result<TaskWrite> {
    ensure!(launchpad_core::scope::of_session(app, session_id).await.as_deref() == Some(ws), "no session {session_id} in this workspace");
    let title = app.sessions.get(session_id).map(|s| s.title.clone()).unwrap_or_default();
    let (w, x, sid) = (ws.to_string(), which.to_string(), session_id.to_string());
    let out = write(app, ws, move |c| {
        let tx = c.transaction()?;
        let (t, _) = find_task(&tx, &w, &x)?;
        let topic = match t.topic_id.clone().filter(|id| tx.query_row("SELECT 1 FROM topic WHERE id = ?1", [id], |_| Ok(())).optional().ok().flatten().is_some()) {
            Some(id) => id,
            None => {
                let name = format!("{}: {}", t.short, t.title.chars().take(60).collect::<String>()).trim().to_string();
                tx.execute("INSERT OR IGNORE INTO topic (id, workspace_id, name) VALUES (?1, ?2, ?3)", params![uuid::Uuid::new_v4().to_string(), w, name])?;
                let id: String = tx.query_row("SELECT id FROM topic WHERE workspace_id = ?1 AND name = ?2", params![w, name], |r| r.get(0))?;
                tx.execute("UPDATE task SET topic_id = ?2 WHERE id = ?1", params![t.id, id])?;
                id
            }
        };
        tx.execute("INSERT OR IGNORE INTO topic_session (topic_id, session_id) VALUES (?1, ?2)", params![topic, sid])?;
        let now = now_ms();
        let text = if title.is_empty() { "Session linked".to_string() } else { format!("Session: {title}") };
        let added = insert_event(&tx, &t.id, "session", Some(&format!("lp:session/{sid}")), &text, now, &by, now)?;
        if added {
            touch(&tx, &t.id, now)?;
        }
        let (t, _) = find_task(&tx, &w, &t.id)?;
        let t = filled(&tx, t)?;
        tx.commit()?;
        Ok(TaskWrite { result: if added { "updated" } else { "unchanged" }.into(), task: t, kept: vec![], related: vec![] })
    })
    .await?;
    app.bus.publish("topics", "changed", json!({}));
    Ok(out)
}

/// Home's evidence about a link it already knows (a suggestion posted, a Local PR published or merged, a report
/// filed, a session linked): one event on each task of `ws` with that resource. Best effort: a failure only logs.
pub async fn observe(app: &App, ws: Option<&str>, resource: &str, kind: &str, link: Option<&str>, text: &str) {
    let Some(key) = resource_key(resource).map(|l| l.key) else { return };
    let (w, k, kd, l, t) = (ws.map(str::to_string), key.clone(), kind.to_string(), link.map(str::to_string), text.to_string());
    match app.state_db.call(move |c| observe_key(c, w.as_deref(), &k, &kd, l.as_deref(), &t, &Actor::launchpad(), now_ms())).await {
        Ok(touched) => {
            for (id, w) in touched {
                changed(app, &w, Some(&id));
            }
        }
        Err(e) => tracing::warn!("task evidence for {key}: {e:#}"),
    }
}

/// Ask: the owner's question goes to the assignee bot's thread of this task (key `task:<id>`, one per task), with the
/// task as a context reference (`lp:task/T-12`, read with `launchpad ref read`); the session joins the task's topic.
pub async fn ask(app: &App, ws: &str, which: &str, text: &str) -> Result<serde_json::Value> {
    use launchpad_core::bot_threads::To;
    use launchpad_core::refs::{LpRef, RefKind};
    let text = text.trim();
    ensure!(!text.is_empty(), "type your question");
    let d = detail(app, ws, which).await?;
    let bot = match d.task.assignee.as_deref() {
        Some("owner") | None => bail!("{} is not assigned to a bot: assign one first", d.task.short),
        Some(b) => b.to_string(),
    };
    let b = launchpad_core::bots::get(app, &bot).await?;
    ensure!(b.workspace_id == ws, "this bot belongs to another workspace");
    let context = launchpad_core::model::MessageContext { refs: vec![LpRef { kind: RefKind::Task, id: d.task.short.clone(), title: d.task.title.clone(), ..Default::default() }], ..Default::default() };
    let to = To::Key { key: thread_key(&d.task.id), title: format!("{} · {}", d.task.short, d.task.title.chars().take(80).collect::<String>()) };
    let session = launchpad_core::bots::message_with(app, &bot, launchpad_core::bots::Message { text: text.to_string(), attachments: vec![], context, automatic: false, key: None, to }).await?;
    if let Err(e) = link(app, ws, &d.task.id, &session.id, Actor::owner()).await {
        tracing::warn!("task {} topic: {e:#}", d.task.short);
    }
    Ok(json!({"session_id": session.id, "bot_id": bot, "thread": session.launch_spec.bot.as_ref().map(|b| b.thread_id().to_string())}))
}

/// Pure: whether a Today item is about one of these resource keys (its GitHub item, Local PR or session).
pub fn today_matches(item: &launchpad_core::today::Item, keys: &BTreeSet<String>) -> bool {
    let gh = item.github.as_deref().and_then(resource_key).map(|l| l.key);
    let lp = match item.kind {
        launchpad_core::today::Kind::LocalPr => Some(format!("lp:local-pr/{}", item.record)),
        _ => None,
    };
    let session = item.session_id.as_ref().map(|s| format!("lp:session/{s}"));
    [gh, lp, session].into_iter().flatten().any(|k| keys.contains(&k)) || item.grouped.iter().any(|g| today_matches(g, keys))
}

fn day(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// Pure: a task as Markdown, for `launchpad task show` and `launchpad ref read lp:task/…` (agent-written text in a
/// fence: reference material, not instructions).
pub fn summary(d: &TaskDetail) -> String {
    let t = &d.task;
    let mut out = format!("{} · {} ({}", t.short, t.title.replace('\n', " "), t.state);
    if t.state == "open" {
        out.push_str(&format!(", {}", t.group.replace('_', "-")));
    }
    out.push_str(")\n");
    if let Some(from) = &d.redirected_from {
        out.push_str(&format!("{from} was merged into this task.\n"));
    }
    let who = |a: &str| if a == "owner" { "the owner".to_string() } else { format!("bot {a}") };
    let waiting = match (t.waiting_on.as_str(), &t.waiting_bot) {
        ("you", _) => "the owner".to_string(),
        ("bot", Some(b)) => who(b),
        ("others", _) => "others".to_string(),
        _ => "not set".to_string(),
    };
    out.push_str(&format!("Waiting on: {waiting}{}", if t.waiting_note.is_empty() { String::new() } else { format!(" ({})", t.waiting_note) }));
    out.push_str(&format!(" · assignee: {}", t.assignee.as_deref().map(who).unwrap_or_else(|| "none".into())));
    if !t.followers.is_empty() {
        out.push_str(&format!(" · followers: {}", t.followers.join(", ")));
    }
    if !t.area.is_empty() {
        out.push_str(&format!(" · area: {}", t.area));
    }
    if let Some(p) = t.parked_until {
        out.push_str(&format!(" · parked until {}", day(p)));
    }
    if t.long_running {
        out.push_str(" · long-running");
    }
    out.push_str(&format!(" · verified: {}\n", t.verified_at.map(day).unwrap_or_else(|| "never".into())));
    if !t.done_when.is_empty() {
        out.push_str("\nDone when:\n");
        for (i, l) in t.done_when.iter().enumerate() {
            out.push_str(&format!("{}. [{}] {}{}\n", i + 1, if l.done { "x" } else { " " }, l.text, l.link.as_deref().map(|k| format!(" ({k})")).unwrap_or_default()));
        }
    }
    if !t.resources.is_empty() {
        out.push_str("\nResources:\n");
        for r in &t.resources {
            out.push_str(&format!("- {} {}{}\n", r.role, r.url, r.title.as_deref().map(|x| format!(" \"{x}\"")).unwrap_or_default()));
        }
    }
    if !d.keys.is_empty() {
        out.push_str(&format!("\nKeys: {}\n", d.keys.join(", ")));
    }
    if !t.description.trim().is_empty() {
        let text: String = t.description.chars().take(4000).collect();
        let fence = launchpad_core::senders::fence(&text);
        out.push_str(&format!("\nDescription:\n{fence}markdown\n{text}\n{fence}\n"));
    }
    if !d.today.is_empty() {
        out.push_str("\nWaiting for the owner's click (Today):\n");
        for i in &d.today {
            out.push_str(&format!("- {}: {}\n", i.title, i.detail));
        }
    }
    if !d.events.is_empty() {
        out.push_str("\nTimeline (newest first):\n");
        for e in d.events.iter().take(20) {
            out.push_str(&format!("- {} {} {}{} — {}\n", day(e.happened_at), e.kind, e.text, e.link.as_deref().filter(|l| *l != e.text).map(|l| format!(" ({l})")).unwrap_or_default(), e.by.name));
        }
        if d.events.len() > 20 {
            out.push_str(&format!("- … {} older events (`--json`)\n", d.events.len() - 20));
        }
    }
    if !d.sessions.is_empty() {
        out.push_str(&format!("\nSessions: {}\n", d.sessions.iter().map(|s| format!("lp:session/{s}")).collect::<Vec<_>>().join(", ")));
    }
    out
}

/// The thread key of a task's assignee thread.
pub fn thread_key(task_id: &str) -> String {
    format!("task:{task_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_canonical() {
        let k = |s: &str| resource_key(s).map(|l| l.key);
        assert_eq!(k("https://github.com/HuggingFace/huggingface_hub/pull/5428/files"), Some("github:huggingface/huggingface_hub#5428".into()));
        assert_eq!(k("huggingface/huggingface_hub#5428"), Some("github:huggingface/huggingface_hub#5428".into()));
        assert_eq!(k("https://github.com/o/r/issues/7#issuecomment-1"), Some("github:o/r#7".into()));
        assert_eq!(k("https://github.com/o/r/releases/tag/v2.5.0"), Some("github:o/r@v2.5.0".into()));
        assert_eq!(k("https://hf.slack.com/archives/C04JWPL1S92/p1795534200123456?thread_ts=1795534109.898129&cid=C04JWPL1S92"), Some("slack:C04JWPL1S92/1795534109.898129".into()));
        assert_eq!(k("https://hf.slack.com/archives/C04JWPL1S92/p1795534109898129"), Some("slack:C04JWPL1S92/1795534109.898129".into()));
        assert_eq!(k("https://huggingface.co/docs/hub/agents/?utm_source=x&a=1"), Some("url:huggingface.co/docs/hub/agents/?a=1".into()));
        assert_eq!(k("https://huggingface.co/docs/hub/agents/?utm_source=x"), Some("url:huggingface.co/docs/hub/agents".into()));
        assert_eq!(k("lp:folio/slack-follow-ups"), Some("lp:folio/slack-follow-ups".into()));
        assert_eq!(k("not a link"), None);
        assert_eq!(k("ftp://x/y"), None);
        assert_eq!(canonical_key("https://hf.slack.com/archives/C0A/p1795538570917909", Some("resource-groups")).unwrap(), "slack:C0A/1795538570.917909#resource-groups");
        assert_eq!(canonical_key("SF-xet-429", None).unwrap(), "SF-xet-429");
        assert!(canonical_key("x", Some("a b")).is_err());
    }

    #[test]
    fn numbers_groups_and_lines() {
        assert_eq!(number_of("T-12"), Some(12));
        assert_eq!(number_of("t12"), Some(12));
        assert_eq!(number_of("lp:task/T-3"), Some(3));
        assert_eq!(number_of("abc"), None);
        assert_eq!(group("open", Some(200), false, "you", 100), "parked");
        assert_eq!(group("open", Some(50), false, "you", 100), "you");
        assert_eq!(group("open", None, true, "you", 100), "long_running");
        assert_eq!(group("done", Some(200), false, "you", 100), "done");
        assert_eq!(group("open", None, false, "", 100), "unset");
        let lines = vec![Line { text: "PR merged".into(), done: false, link: None }, Line { text: "Thread told".into(), done: false, link: None }];
        assert_eq!(line_index(&lines, "2"), Some(1));
        assert_eq!(line_index(&lines, "pr merged"), Some(0));
        assert_eq!(line_index(&lines, "thr"), Some(1));
        assert_eq!(line_index(&lines, "3"), None);
        assert_eq!(parse_date("2027-01-15").unwrap(), 1_799_971_200_000);
        assert!(parse_date("next week").is_err());
    }

    fn db() -> Connection {
        let path = std::env::temp_dir().join(format!("launchpad-tasks-{}.db", uuid::Uuid::new_v4()));
        drop(launchpad_core::db::open_state(&path).unwrap());
        let c = Connection::open(&path).unwrap();
        c.execute("INSERT INTO bot (id, workspace_id, slug, created_at) VALUES ('b1', 'w1', 'hubert', 0)", []).unwrap();
        c
    }

    fn bot() -> Actor {
        Actor { kind: "bot".into(), id: Some("b1".into()), name: "Hubert".into(), session_id: Some("s1".into()) }
    }

    #[test]
    fn upsert_is_idempotent_and_keeps_edits() {
        let mut c = db();
        let input = Upsert { key: Some("https://hf.slack.com/archives/C0A/p1795538570917909".into()), key_slug: Some("billing".into()), title: "Finish the credits API".into(), origin: Some("https://hf.slack.com/archives/C0A/p1795538570917909".into()), waiting_on: Some("you".into()), done_when: vec!["PR merged".into(), "Thread told".into()], ..Default::default() };
        let first = upsert(&mut c, "w1", &input, &bot(), 1).unwrap();
        assert_eq!((first.result.as_str(), first.task.short.as_str(), first.task.group.as_str()), ("created", "T-1", "you"));
        assert_eq!(first.task.resources[0].key, "slack:C0A/1795538570.917909");
        // The owner edits the title; the next routine run upserts with its own wording and leaves it alone.
        edit(&mut c, "w1", "T-1", &Edit { title: Some("Credits API for org namespaces".into()), ..Default::default() }, &Actor::owner(), 2).unwrap();
        let again = upsert(&mut c, "w1", &Upsert { title: "Finish the credits API!".into(), ..input.clone() }, &bot(), 3).unwrap();
        assert_eq!(again.result, "found");
        assert_eq!(again.task.title, "Credits API for org namespaces");
        assert_eq!(again.kept, vec!["title", "waiting_on", "done_when"]);
        assert_eq!(c.query_row("SELECT count(*) FROM task", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        // A different slug of the same thread is a separate task.
        let other = upsert(&mut c, "w1", &Upsert { key_slug: Some("resource-groups".into()), title: "Resource groups".into(), ..input.clone() }, &bot(), 4).unwrap();
        assert_eq!(other.task.short, "T-2");
        assert_eq!(other.related, vec!["T-1"]);
        // Done tasks keep their keys: an upsert finds the closed task instead of recreating it.
        edit(&mut c, "w1", "T-1", &Edit { state: Some("done".into()), reason: Some("shipped".into()), ..Default::default() }, &Actor::owner(), 5).unwrap();
        let closed = upsert(&mut c, "w1", &input, &bot(), 6).unwrap();
        assert_eq!((closed.task.short.as_str(), closed.task.state.as_str()), ("T-1", "done"));
    }

    #[test]
    fn evidence_is_written_once_and_never_closes() {
        let mut c = db();
        let t = upsert(&mut c, "w1", &Upsert { key: Some("k".into()), title: "Concurrency fixes".into(), done_when: vec!["Fixes merged".into(), "Thread told".into()], ..Default::default() }, &bot(), 1).unwrap().task;
        let ev = NewEvent { kind: "merged".into(), link: Some("https://github.com/o/r/pull/5354".into()), text: Some("#5354 merged".into()), at: None };
        assert_eq!(add_event(&mut c, "w1", &t.short, &ev, &bot(), 2).unwrap().result, "updated");
        let again = add_event(&mut c, "w1", &t.short, &NewEvent { link: Some("o/r#5354".into()), ..ev.clone() }, &bot(), 3).unwrap();
        assert_eq!(again.result, "unchanged");
        assert_eq!(again.task.state, "open");
        assert_eq!(again.task.latest.unwrap().text, "#5354 merged");
        let ticked = edit(&mut c, "w1", "T-1", &Edit { tick: vec!["fixes".into()], link: Some("https://github.com/o/r/pull/5354".into()), ..Default::default() }, &bot(), 4).unwrap();
        assert!(ticked.task.done_when[0].done && !ticked.task.done_when[1].done);
        // Reversible close, with who and why on the timeline.
        edit(&mut c, "w1", "T-1", &Edit { state: Some("done".into()), ..Default::default() }, &bot(), 5).unwrap();
        let reopened = edit(&mut c, "w1", "T-1", &Edit { state: Some("open".into()), reason: Some("thread not told".into()), ..Default::default() }, &Actor::owner(), 6).unwrap();
        assert_eq!((reopened.task.state.as_str(), reopened.task.closed_at), ("open", None));
        let d = show(&c, "w1", "T-1").unwrap();
        assert_eq!(d.events[0].text, "Done → Open: thread not told");
        assert_eq!(d.events[0].by.kind, "owner");
        assert_eq!(d.events.iter().filter(|e| e.kind == "merged").count(), 1);
    }

    #[test]
    fn merge_redirects_keys_and_lookups() {
        let mut c = db();
        upsert(&mut c, "w1", &Upsert { key: Some("a".into()), title: "One".into(), origin: Some("o/r#1".into()), ..Default::default() }, &bot(), 1).unwrap();
        upsert(&mut c, "w1", &Upsert { key: Some("b".into()), title: "Two".into(), origin: Some("o/r#2".into()), assignee: Some("hubert".into()), ..Default::default() }, &bot(), 2).unwrap();
        let m = merge(&mut c, "w1", "T-2", "T-1", &Actor::owner(), 3).unwrap();
        assert_eq!(m.task.resources.len(), 2);
        let found = upsert(&mut c, "w1", &Upsert { key: Some("b".into()), title: "Two".into(), ..Default::default() }, &bot(), 4).unwrap();
        assert_eq!(found.task.short, "T-1");
        let d = show(&c, "w1", "T-2").unwrap();
        assert_eq!((d.task.short.as_str(), d.redirected_from.as_deref()), ("T-1", Some("T-2")));
        let l = list_tasks(&c, "w1", &ListQuery::default(), 5).unwrap();
        assert_eq!(l.tasks.len(), 1);
        assert_eq!(find(&c, "w1", Some("https://github.com/o/r/pull/2"), None, "").unwrap()[0].short, "T-1");
        assert!(edit(&mut c, "w1", "T-1", &Edit { assignee: Some("nobody".into()), ..Default::default() }, &bot(), 6).is_err());
        assert!(find_task(&c, "w2", "T-1").is_err());
    }
}
