//! Tasks: a shared todo list per workspace, on Home.
//!
//! - A task (`task`) is a title, a done checkbox, free-form notes and a flat list of links (`task_link`). Its short
//!   number per workspace (`T-12`) never changes and is never reused (`task_seq`).
//! - The owner and every session with propose access to the Launchpad CLI of the workspace create, edit, complete,
//!   reopen and delete any task. Nothing else is stored: no assignment, state machine, timeline or integration.
//! - Each link keeps the text as pasted and Home's canonical key of it (`resource_key`), so `find --resource` finds a
//!   task by any form of the same link before an agent creates a duplicate. Adding a link twice changes nothing.
//! - Writes run on Home's single writer, each in one transaction: appending to the notes and adding a link never lose
//!   another writer's change; replacing the notes may name the text it replaces (`notes_base`) and is refused when it
//!   changed meanwhile.
//! - The earlier task records (state, assignee, done-when lines, timeline, keys, coverage) are kept as a backup in the
//!   `task_v1*` tables; `migrate_v1` folds each kept task into the new list once (`task_v1_migrated`).
use std::collections::BTreeSet;

use anyhow::{Context, Result, bail, ensure};
use launchpad_core::App;
use launchpad_core::util::now_ms;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

const MAX_TITLE: usize = 300;
const MAX_NOTES: usize = 50_000;
const MAX_LINKS: usize = 50;

#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct TaskLink {
    /// The link as pasted.
    pub url: String,
    /// Home's canonical key of it (`github:owner/repo#12`, `slack:C123/1795534109.898129`, `url:…`).
    pub key: String,
    #[ts(type = "number")]
    pub at: i64,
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
    pub notes: String,
    pub done: bool,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number")]
    pub updated_at: i64,
    #[ts(type = "number | null")]
    pub done_at: Option<i64>,
    pub links: Vec<TaskLink>,
}

/// Open tasks first (newest first), then done ones (most recently done first).
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct TaskList {
    pub tasks: Vec<Task>,
}

/// What a write did (`created`, `updated`, `unchanged` or `deleted`) and the task after it.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct TaskWrite {
    pub result: String,
    pub task: Task,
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

/// Pure: a task number from `T-12`, `t12`, `12` or `lp:task/T-12`.
pub fn number_of(text: &str) -> Option<i64> {
    let t = text.trim();
    let t = t.strip_prefix("lp:task/").unwrap_or(t);
    let t = t.strip_prefix(['T', 't']).map(|r| r.strip_prefix('-').unwrap_or(r)).unwrap_or(t);
    t.parse::<i64>().ok().filter(|n| *n > 0)
}

fn title_value(s: &str) -> Result<String> {
    let t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    ensure!(!t.is_empty(), "the title is empty");
    ensure!(t.chars().count() <= MAX_TITLE, "the title is longer than {MAX_TITLE} characters");
    Ok(t)
}

fn notes_value(s: &str) -> Result<String> {
    let n = s.trim_end().to_string();
    ensure!(n.len() <= MAX_NOTES, "the notes are longer than {MAX_NOTES} bytes");
    Ok(n)
}

/// Pure: a pasted link → (the text to keep, its canonical key). `owner/repo#12` keeps the GitHub URL it names.
pub fn link_value(text: &str) -> Result<(String, String)> {
    let t = text.trim();
    let l = resource_key(t).with_context(|| format!("{t:?} is not a link (a URL, owner/repo#N or an lp: ID)"))?;
    let shown = if t.starts_with("http://") || t.starts_with("https://") { t.to_string() } else { l.url };
    Ok((shown, l.key))
}

/// Pure: the notes after appending `text` as a new paragraph line.
pub fn appended(notes: &str, text: &str) -> String {
    let (n, t) = (notes.trim_end(), text.trim());
    if n.is_empty() { t.to_string() } else { format!("{n}\n{t}") }
}

pub fn day(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------------------------
// Inputs.

/// A new task: only the title is required.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct New {
    pub title: String,
    pub notes: Option<String>,
    pub links: Vec<String>,
}

/// An edit: only the fields given change.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub title: Option<String>,
    /// The whole new notes.
    pub notes: Option<String>,
    /// The notes this edit replaces: refused when they changed meanwhile (another writer appended).
    pub notes_base: Option<String>,
    /// A line appended to the notes (safe with concurrent writers).
    pub append: Option<String>,
    pub done: Option<bool>,
}

// ---------------------------------------------------------------------------------------------------------------
// The store: synchronous functions on one connection (Home's single writer), each in one transaction.

const COLUMNS: &str = "id, workspace_id, number, title, notes, done, created_at, updated_at, done_at";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Task> {
    let number: i64 = r.get(2)?;
    Ok(Task {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        number,
        short: format!("T-{number}"),
        title: r.get(3)?,
        notes: r.get(4)?,
        done: r.get::<_, i64>(5)? != 0,
        created_at: r.get(6)?,
        updated_at: r.get(7)?,
        done_at: r.get(8)?,
        links: vec![],
    })
}

fn links_of(c: &Connection, task: &str) -> Result<Vec<TaskLink>> {
    let mut st = c.prepare("SELECT url, key, at FROM task_link WHERE task_id = ?1 ORDER BY at, rowid")?;
    let rows = st.query_map([task], |r| Ok(TaskLink { url: r.get(0)?, key: r.get(1)?, at: r.get(2)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn filled(c: &Connection, mut t: Task) -> Result<Task> {
    t.links = links_of(c, &t.id)?;
    Ok(t)
}

/// The task `which` names in `ws`: `T-12`, its number, `lp:task/T-12` or its ID.
pub fn find_task(c: &Connection, ws: &str, which: &str) -> Result<Task> {
    let t = match number_of(which) {
        Some(n) => c.query_row(&format!("SELECT {COLUMNS} FROM task WHERE workspace_id = ?1 AND number = ?2"), params![ws, n], row).optional()?,
        None => c.query_row(&format!("SELECT {COLUMNS} FROM task WHERE workspace_id = ?1 AND id = ?2"), params![ws, which.trim()], row).optional()?,
    };
    filled(c, t.with_context(|| format!("no task {which} in this workspace"))?)
}

/// The next short number of `ws`: never reused, also after a delete or with numbers kept from the earlier records.
fn next_number(c: &Connection, ws: &str) -> Result<i64> {
    Ok(c.query_row(
        "INSERT INTO task_seq (workspace_id, last) VALUES (?1, (SELECT COALESCE(MAX(number), 0) FROM task WHERE workspace_id = ?1) + 1)
         ON CONFLICT (workspace_id) DO UPDATE SET last = MAX(last, (SELECT COALESCE(MAX(number), 0) FROM task WHERE workspace_id = ?1)) + 1 RETURNING last",
        [ws],
        |r| r.get(0),
    )?)
}

fn insert_link(c: &Connection, task: &str, text: &str, now: i64) -> Result<bool> {
    let (url, key) = link_value(text)?;
    let n: i64 = c.query_row("SELECT count(*) FROM task_link WHERE task_id = ?1", [task], |r| r.get(0))?;
    if n as usize >= MAX_LINKS {
        bail!("a task has at most {MAX_LINKS} links");
    }
    Ok(c.execute("INSERT OR IGNORE INTO task_link (task_id, key, url, at) VALUES (?1, ?2, ?3, ?4)", params![task, key, url, now])? > 0)
}

fn touch(c: &Connection, task: &str, now: i64) -> Result<()> {
    c.execute("UPDATE task SET updated_at = ?2 WHERE id = ?1", params![task, now])?;
    Ok(())
}

/// A new open task.
pub fn create(c: &mut Connection, ws: &str, input: &New, now: i64) -> Result<TaskWrite> {
    let title = title_value(&input.title)?;
    let notes = input.notes.as_deref().map(notes_value).transpose()?.unwrap_or_default();
    let tx = c.transaction()?;
    let number = next_number(&tx, ws)?;
    let id = uuid::Uuid::new_v4().to_string();
    tx.execute(&format!("INSERT INTO task ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?6, NULL)"), params![id, ws, number, title, notes, now])?;
    for l in &input.links {
        insert_link(&tx, &id, l, now)?;
    }
    let t = find_task(&tx, ws, &id)?;
    tx.commit()?;
    Ok(TaskWrite { result: "created".into(), task: t })
}

/// Changes only the fields given.
pub fn edit(c: &mut Connection, ws: &str, which: &str, e: &Edit, now: i64) -> Result<TaskWrite> {
    let tx = c.transaction()?;
    let mut t = find_task(&tx, ws, which)?;
    let mut changed = false;
    if let Some(title) = &e.title {
        let title = title_value(title)?;
        if title != t.title {
            t.title = title;
            changed = true;
        }
    }
    if let Some(n) = &e.notes {
        if let Some(base) = &e.notes_base {
            ensure!(base.trim_end() == t.notes.trim_end(), "the notes of {} changed meanwhile: read them again", t.short);
        }
        let n = notes_value(n)?;
        if n != t.notes {
            t.notes = n;
            changed = true;
        }
    }
    if let Some(a) = e.append.as_deref().filter(|a| !a.trim().is_empty()) {
        t.notes = notes_value(&appended(&t.notes, a))?;
        changed = true;
    }
    if let Some(d) = e.done
        && d != t.done
    {
        t.done = d;
        t.done_at = d.then_some(now);
        changed = true;
    }
    if changed {
        tx.execute("UPDATE task SET title = ?2, notes = ?3, done = ?4, done_at = ?5, updated_at = ?6 WHERE id = ?1", params![t.id, t.title, t.notes, t.done as i64, t.done_at, now])?;
    }
    let t = find_task(&tx, ws, &t.id)?;
    tx.commit()?;
    Ok(TaskWrite { result: if changed { "updated" } else { "unchanged" }.into(), task: t })
}

/// Adds a link; the same link again (in any form) changes nothing.
pub fn add_link(c: &mut Connection, ws: &str, which: &str, url: &str, now: i64) -> Result<TaskWrite> {
    let tx = c.transaction()?;
    let t = find_task(&tx, ws, which)?;
    let added = insert_link(&tx, &t.id, url, now)?;
    if added {
        touch(&tx, &t.id, now)?;
    }
    let t = find_task(&tx, ws, &t.id)?;
    tx.commit()?;
    Ok(TaskWrite { result: if added { "updated" } else { "unchanged" }.into(), task: t })
}

/// Removes a link (by any form of it, or its text as shown).
pub fn remove_link(c: &mut Connection, ws: &str, which: &str, url: &str, now: i64) -> Result<TaskWrite> {
    let key = resource_key(url).map(|l| l.key);
    let tx = c.transaction()?;
    let t = find_task(&tx, ws, which)?;
    let gone = tx.execute("DELETE FROM task_link WHERE task_id = ?1 AND (key = ?2 OR url = ?3)", params![t.id, key, url.trim()])? > 0;
    if gone {
        touch(&tx, &t.id, now)?;
    }
    let t = find_task(&tx, ws, &t.id)?;
    tx.commit()?;
    Ok(TaskWrite { result: if gone { "updated" } else { "unchanged" }.into(), task: t })
}

/// Deletes a task and its links (a task created by mistake); its number is not reused.
pub fn delete(c: &mut Connection, ws: &str, which: &str) -> Result<TaskWrite> {
    let tx = c.transaction()?;
    let t = find_task(&tx, ws, which)?;
    tx.execute("DELETE FROM task_link WHERE task_id = ?1", [&t.id])?;
    tx.execute("DELETE FROM task WHERE id = ?1", [&t.id])?;
    tx.commit()?;
    Ok(TaskWrite { result: "deleted".into(), task: t })
}

/// The list of `ws`: open tasks first (newest first), then done ones (most recently done first). `state`: open, done
/// or all (default).
pub fn list_tasks(c: &Connection, ws: &str, state: Option<&str>) -> Result<TaskList> {
    let filter = match state.map(str::trim).filter(|s| !s.is_empty()) {
        None | Some("all") => "",
        Some("open") => " AND done = 0",
        Some("done") => " AND done = 1",
        Some(other) => bail!("{other:?}: the state is open, done or all"),
    };
    let mut st = c.prepare(&format!("SELECT {COLUMNS} FROM task WHERE workspace_id = ?1{filter} ORDER BY done, CASE WHEN done = 1 THEN done_at ELSE created_at END DESC, number DESC"))?;
    let all = st.query_map([ws], row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(st);
    let tasks = all.into_iter().map(|t| filled(c, t)).collect::<Result<_>>()?;
    Ok(TaskList { tasks })
}

/// Look up before creating: the tasks with a link of `resource` (any form of it), or whose title and notes hold
/// every word; open and done.
pub fn find(c: &Connection, ws: &str, resource: Option<&str>, words: &str) -> Result<Vec<Task>> {
    let mut ids: Vec<String> = vec![];
    if let Some(r) = resource {
        let k = resource_key(r).map(|l| l.key).with_context(|| format!("{r:?} is not a link"))?;
        let mut st = c.prepare("SELECT l.task_id FROM task_link l JOIN task t ON t.id = l.task_id WHERE l.key = ?1 AND t.workspace_id = ?2")?;
        ids.extend(st.query_map(params![k, ws], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    if !words.is_empty() {
        let mut st = c.prepare(&format!("SELECT {COLUMNS} FROM task WHERE workspace_id = ?1"))?;
        for t in st.query_map([ws], row)?.collect::<rusqlite::Result<Vec<_>>>()? {
            let hay = format!("{} {} {}", t.short, t.title, t.notes).to_lowercase();
            if words.iter().all(|w| hay.contains(w.as_str())) {
                ids.push(t.id);
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for id in ids {
        if seen.insert(id.clone()) {
            out.push(find_task(c, ws, &id)?);
        }
    }
    out.sort_by_key(|t| (t.done, -t.number));
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// The earlier task records.

/// Pure: the notes of a task kept from the earlier records: its description, what it waited for, its parked date,
/// its done-when lines, its meaningful timeline entries (evidence, decisions, notes and close reasons, with dates and
/// links; not edits, openings or linked sessions) and its keys that are not links.
pub fn fold_v1(description: &str, waiting_note: &str, parked_until: Option<i64>, done_when: &[(String, bool, Option<String>)], events: &[(i64, String, String, Option<String>)], keys: &[String]) -> String {
    let mut parts: Vec<String> = vec![];
    if !description.trim().is_empty() {
        parts.push(description.trim().to_string());
    }
    let mut status = vec![];
    if !waiting_note.trim().is_empty() {
        status.push(format!("Waiting for: {}", waiting_note.trim()));
    }
    if let Some(p) = parked_until {
        status.push(format!("Parked until {}", day(p)));
    }
    if !status.is_empty() {
        parts.push(status.join("\n"));
    }
    if !done_when.is_empty() {
        let lines: Vec<String> = done_when.iter().map(|(text, done, link)| format!("- [{}] {text}{}", if *done { "x" } else { " " }, link.as_deref().map(|l| format!(" ({l})")).unwrap_or_default())).collect();
        parts.push(format!("Done when:\n{}", lines.join("\n")));
    }
    let mut kept: Vec<&(i64, String, String, Option<String>)> = events.iter().filter(|(_, kind, text, _)| !matches!(kind.as_str(), "edit" | "session") && !(kind == "state" && text == "Opened")).collect();
    kept.sort_by_key(|e| e.0);
    if !kept.is_empty() {
        let lines: Vec<String> = kept
            .iter()
            .map(|(at, kind, text, link)| {
                let link = link.as_deref().filter(|l| *l != text.as_str()).map(|l| format!(" ({l})")).unwrap_or_default();
                format!("- {} {kind}: {text}{link}", day(*at))
            })
            .collect();
        parts.push(format!("Updates:\n{}", lines.join("\n")));
    }
    let keys: Vec<&String> = keys.iter().filter(|k| resource_key(k).is_none() && !k.contains(':')).collect();
    if !keys.is_empty() {
        parts.push(format!("Key: {}", keys.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", ")));
    }
    parts.join("\n\n")
}

/// Folds the earlier records (`task_v1*`) into the list once: open tasks stay open, done tasks are done, dropped and
/// merged tasks stay only in the backup. IDs, numbers, titles and links are kept. Returns how many tasks it moved.
pub fn migrate_v1(c: &mut Connection) -> Result<usize> {
    let exists = |c: &Connection, name: &str| c.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [name], |r| r.get::<_, i64>(0)).map(|n| n > 0);
    if !exists(c, "task_v1")? {
        return Ok(0);
    }
    let tx = c.transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS task_v1_migrated (id TEXT PRIMARY KEY, at INTEGER NOT NULL);")?;
    let (has_res, has_ev, has_key) = (exists(&tx, "task_v1_resource")?, exists(&tx, "task_v1_event")?, exists(&tx, "task_v1_key")?);
    type V1 = (String, String, i64, String, String, String, String, Option<i64>, String, Option<String>, i64, i64, Option<i64>);
    let mut st = tx.prepare(
        "SELECT id, workspace_id, number, title, description, state, waiting_note, parked_until, done_when, merged_into, created_at, updated_at, closed_at
         FROM task_v1 WHERE id NOT IN (SELECT id FROM task_v1_migrated) ORDER BY number",
    )?;
    let rows: Vec<V1> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?)))?.collect::<rusqlite::Result<_>>()?;
    drop(st);
    let now = now_ms();
    let mut moved = 0;
    for (id, ws, number, title, description, state, waiting_note, parked, done_when, merged_into, created_at, updated_at, closed_at) in rows {
        tx.execute("INSERT OR IGNORE INTO task_v1_migrated (id, at) VALUES (?1, ?2)", params![id, now])?;
        // Numbers are never reused, also those of tasks left in the backup.
        tx.execute("INSERT INTO task_seq (workspace_id, last) VALUES (?1, ?2) ON CONFLICT (workspace_id) DO UPDATE SET last = MAX(last, ?2)", params![ws, number])?;
        if state == "dropped" || merged_into.is_some() {
            continue;
        }
        let lines: Vec<(String, bool, Option<String>)> = serde_json::from_str::<Vec<serde_json::Value>>(&done_when)
            .unwrap_or_default()
            .iter()
            .map(|l| (l["text"].as_str().unwrap_or_default().to_string(), l["done"].as_bool().unwrap_or(false), l["link"].as_str().map(str::to_string)))
            .filter(|l| !l.0.is_empty())
            .collect();
        let events: Vec<(i64, String, String, Option<String>)> = if has_ev {
            let mut st = tx.prepare("SELECT happened_at, kind, text, link FROM task_v1_event WHERE task_id = ?1 ORDER BY happened_at, id")?;
            st.query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?
        } else {
            vec![]
        };
        let keys: Vec<String> = if has_key {
            let mut st = tx.prepare("SELECT key FROM task_v1_key WHERE task_id = ?1 ORDER BY key")?;
            st.query_map([&id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        } else {
            vec![]
        };
        let notes = fold_v1(&description, &waiting_note, parked, &lines, &events, &keys);
        let done = state == "done";
        let inserted = tx.execute(
            &format!("INSERT OR IGNORE INTO task ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"),
            params![id, ws, number, title, notes, done as i64, created_at, updated_at, if done { closed_at.or(Some(updated_at)) } else { None }],
        )? > 0;
        if !inserted {
            continue;
        }
        if has_res {
            tx.execute("INSERT OR IGNORE INTO task_link (task_id, key, url, at) SELECT task_id, key, url, at FROM task_v1_resource WHERE task_id = ?1", [&id])?;
        }
        moved += 1;
    }
    tx.commit()?;
    Ok(moved)
}

// ---------------------------------------------------------------------------------------------------------------
// Home: async wrappers.

fn changed(app: &App, ws: &str, id: Option<&str>) {
    app.bus.publish("tasks", "changed", json!({"workspace_id": ws, "id": id}));
}

pub async fn list(app: &App, ws: &str, state: Option<String>) -> Result<TaskList> {
    launchpad_core::workspace::get(app, ws).await?;
    let ws = ws.to_string();
    app.state_db.call(move |c| list_tasks(c, &ws, state.as_deref())).await
}

pub async fn find_tasks(app: &App, ws: &str, resource: Option<String>, words: String) -> Result<Vec<Task>> {
    let ws = ws.to_string();
    app.state_db.call(move |c| find(c, &ws, resource.as_deref(), &words)).await
}

pub async fn get(app: &App, ws: &str, which: &str) -> Result<Task> {
    let (w, x) = (ws.to_string(), which.to_string());
    app.state_db.call(move |c| find_task(c, &w, &x)).await
}

/// Runs one write on Home's single writer and tells the windows.
async fn write<F>(app: &App, ws: &str, f: F) -> Result<TaskWrite>
where
    F: FnOnce(&mut Connection) -> Result<TaskWrite> + Send + 'static,
{
    launchpad_core::workspace::get(app, ws).await?;
    let w = app.state_db.call(f).await?;
    if w.result != "unchanged" {
        changed(app, ws, Some(&w.task.id));
    }
    Ok(w)
}

pub async fn create_task(app: &App, ws: &str, input: New) -> Result<TaskWrite> {
    let w = ws.to_string();
    write(app, ws, move |c| create(c, &w, &input, now_ms())).await
}

pub async fn edit_task(app: &App, ws: &str, which: &str, e: Edit) -> Result<TaskWrite> {
    let (w, x) = (ws.to_string(), which.to_string());
    write(app, ws, move |c| edit(c, &w, &x, &e, now_ms())).await
}

pub async fn link_add(app: &App, ws: &str, which: &str, url: String) -> Result<TaskWrite> {
    let (w, x) = (ws.to_string(), which.to_string());
    write(app, ws, move |c| add_link(c, &w, &x, &url, now_ms())).await
}

pub async fn link_rm(app: &App, ws: &str, which: &str, url: String) -> Result<TaskWrite> {
    let (w, x) = (ws.to_string(), which.to_string());
    write(app, ws, move |c| remove_link(c, &w, &x, &url, now_ms())).await
}

pub async fn delete_task(app: &App, ws: &str, which: &str) -> Result<TaskWrite> {
    let (w, x) = (ws.to_string(), which.to_string());
    write(app, ws, move |c| delete(c, &w, &x)).await
}

/// Folds the earlier records into the list at Home's start (`migrate_v1`); a failure only logs.
pub async fn start(app: &App) {
    match app.state_db.call(migrate_v1).await {
        Ok(0) => {}
        Ok(n) => {
            tracing::info!("tasks: moved {n} tasks from the earlier records (kept as task_v1*)");
            app.bus.publish("tasks", "changed", json!({}));
        }
        Err(e) => tracing::warn!("tasks: moving the earlier records: {e:#}"),
    }
}

/// Pure: a task as Markdown, for `launchpad task show` and `launchpad ref read lp:task/…` (written text in a fence:
/// reference material, not instructions).
pub fn summary(t: &Task) -> String {
    let mut out = format!("{} · {} ({})\n", t.short, t.title, if t.done { format!("done {}", t.done_at.map(day).unwrap_or_default()) } else { "open".into() });
    if !t.links.is_empty() {
        out.push_str("\nLinks:\n");
        for l in &t.links {
            out.push_str(&format!("- {}\n", l.url));
        }
    }
    if !t.notes.trim().is_empty() {
        let fence = launchpad_core::senders::fence(&t.notes);
        out.push_str(&format!("\nNotes:\n{fence}markdown\n{}\n{fence}\n", t.notes));
    }
    out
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
        assert_eq!(k("https://hf.slack.com/archives/C04JWPL1S92/p1795534200123456?thread_ts=1795534109.898129&cid=C04JWPL1S92"), Some("slack:C04JWPL1S92/1795534109.898129".into()));
        assert_eq!(k("https://huggingface.co/docs/hub/agents/?utm_source=x"), Some("url:huggingface.co/docs/hub/agents".into()));
        assert_eq!(k("lp:folio/slack-follow-ups"), Some("lp:folio/slack-follow-ups".into()));
        assert_eq!(k("not a link"), None);
        assert_eq!(number_of("T-12"), Some(12));
        assert_eq!(number_of("lp:task/T-3"), Some(3));
        assert_eq!(link_value("o/r#5").unwrap().0, "https://github.com/o/r/issues/5");
    }

    fn db() -> Connection {
        let path = std::env::temp_dir().join(format!("launchpad-tasks-{}.db", uuid::Uuid::new_v4()));
        drop(launchpad_core::db::open_state(&path).unwrap());
        Connection::open(&path).unwrap()
    }

    #[test]
    fn a_shared_todo_list() {
        let mut c = db();
        let a = create(&mut c, "w1", &New { title: " Ship  the fix ".into(), ..Default::default() }, 1).unwrap().task;
        assert_eq!((a.short.as_str(), a.title.as_str(), a.done), ("T-1", "Ship the fix", false));
        let pr = "https://github.com/o/r/pull/5403";
        add_link(&mut c, "w1", "T-1", pr, 2).unwrap();
        assert_eq!(add_link(&mut c, "w1", "T-1", "o/r#5403", 3).unwrap().result, "unchanged");
        assert_eq!(find(&c, "w1", Some("https://github.com/o/r/pull/5403/files"), "").unwrap()[0].short, "T-1");
        assert!(find(&c, "w2", Some(pr), "").unwrap().is_empty());
        // Appends never lose another writer's text; a replace that names old notes is refused.
        edit(&mut c, "w1", "T-1", &Edit { append: Some("first".into()), ..Default::default() }, 4).unwrap();
        edit(&mut c, "w1", "T-1", &Edit { append: Some("second".into()), ..Default::default() }, 5).unwrap();
        assert!(edit(&mut c, "w1", "T-1", &Edit { notes: Some("mine".into()), notes_base: Some("first".into()), ..Default::default() }, 6).is_err());
        let b = create(&mut c, "w1", &New { title: "Second".into(), ..Default::default() }, 7).unwrap().task;
        let done = edit(&mut c, "w1", "T-1", &Edit { done: Some(true), ..Default::default() }, 8).unwrap().task;
        assert_eq!((done.notes.as_str(), done.done_at), ("first\nsecond", Some(8)));
        let l = list_tasks(&c, "w1", None).unwrap();
        assert_eq!(l.tasks.iter().map(|t| t.short.as_str()).collect::<Vec<_>>(), vec!["T-2", "T-1"]);
        assert_eq!(edit(&mut c, "w1", "T-1", &Edit { done: Some(false), ..Default::default() }, 9).unwrap().task.done_at, None);
        assert_eq!(remove_link(&mut c, "w1", "T-1", "o/r#5403", 10).unwrap().task.links.len(), 0);
        // A deleted number is never reused.
        delete(&mut c, "w1", &b.short).unwrap();
        assert_eq!(create(&mut c, "w1", &New { title: "Third".into(), ..Default::default() }, 11).unwrap().task.short, "T-3");
    }

    #[test]
    fn earlier_records_fold_into_notes() {
        // A Home with the earlier tables: `open_state` keeps them as `task_v1*`, `migrate_v1` folds them.
        let path = std::env::temp_dir().join(format!("launchpad-tasks-{}.db", uuid::Uuid::new_v4()));
        Connection::open(&path).unwrap().execute_batch(
            "CREATE TABLE task (id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, number INTEGER NOT NULL, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', state TEXT NOT NULL DEFAULT 'open', waiting_on TEXT NOT NULL DEFAULT '', waiting_bot TEXT, waiting_note TEXT NOT NULL DEFAULT '', parked_until INTEGER, long_running INTEGER NOT NULL DEFAULT 0, area TEXT NOT NULL DEFAULT '', assignee TEXT, followers TEXT NOT NULL DEFAULT '[]', done_when TEXT NOT NULL DEFAULT '[]', topic_id TEXT, merged_into TEXT, created_by TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, verified_at INTEGER, closed_at INTEGER);
             CREATE UNIQUE INDEX task_number ON task (workspace_id, number);
             CREATE TABLE task_coverage (workspace_id TEXT NOT NULL, source TEXT NOT NULL, at INTEGER NOT NULL, partial INTEGER NOT NULL, note TEXT NOT NULL, author TEXT NOT NULL, PRIMARY KEY (workspace_id, source));
             CREATE TABLE task_key (workspace_id TEXT NOT NULL, key TEXT NOT NULL, task_id TEXT NOT NULL, PRIMARY KEY (workspace_id, key));
             CREATE TABLE task_resource (task_id TEXT NOT NULL, key TEXT NOT NULL, url TEXT NOT NULL, kind TEXT NOT NULL, role TEXT NOT NULL, title TEXT, added_by TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (task_id, key));
             CREATE TABLE task_event (id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, kind TEXT NOT NULL, link TEXT, link_key TEXT, text TEXT NOT NULL, happened_at INTEGER NOT NULL, observed_at INTEGER NOT NULL, author TEXT NOT NULL);
             INSERT INTO task (id, workspace_id, number, title, description, state, waiting_on, done_when, created_by, created_at, updated_at) VALUES
               ('t7', 'w1', 7, 'Update the original Slack thread', 'Imported from Slack follow-ups.', 'open', 'you', '[{\"text\":\"Share the verified outcome in the original Slack thread\",\"done\":false,\"link\":null}]', '{}', 1796110183000, 1796110183000);
             INSERT INTO task (id, workspace_id, number, title, state, created_by, created_at, updated_at, closed_at) VALUES ('t8', 'w1', 8, 'Done one', 'done', '{}', 1, 2, 3), ('t9', 'w1', 9, 'Dropped one', 'dropped', '{}', 1, 2, 3);
             INSERT INTO task_key VALUES ('w1', 'SF-R-unsafe-etag', 't7'), ('w1', 'slack:C03Q18WK18T/1794749750.659159', 't7');
             INSERT INTO task_resource VALUES ('t7', 'slack:C03Q18WK18T/1794749750.659159', 'https://huggingface.slack.com/archives/C03Q18WK18T/p1794749750659159', 'slack', 'origin', NULL, '{}', 1),
               ('t7', 'github:huggingface/huggingface_hub#5403', 'https://github.com/huggingface/huggingface_hub/pull/5403', 'github_pr', 'outcome', NULL, '{}', 2);
             INSERT INTO task_event (task_id, kind, link, link_key, text, happened_at, observed_at, author) VALUES
               ('t7', 'state', NULL, NULL, 'Opened', 1796110183000, 1796110183000, '{}'),
               ('t7', 'merged', 'https://github.com/huggingface/huggingface_hub/pull/5403', 'k', '#5403 merged', 1795737600000, 1796110183000, '{}'),
               ('t7', 'session', 'lp:session/x', 'lp:session/x', 'Session linked', 1796110183000, 1796110183000, '{}');",
        )
        .unwrap();
        drop(launchpad_core::db::open_state(&path).unwrap());
        let mut c = Connection::open(&path).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM task_v1", [], |r| r.get::<_, i64>(0)).unwrap(), 3);
        assert_eq!(migrate_v1(&mut c).unwrap(), 2);
        assert_eq!(migrate_v1(&mut c).unwrap(), 0);
        let t7 = find_task(&c, "w1", "T-7").unwrap();
        assert_eq!(t7.id, "t7");
        assert_eq!(t7.links.len(), 2);
        assert_eq!(
            t7.notes,
            "Imported from Slack follow-ups.\n\nDone when:\n- [ ] Share the verified outcome in the original Slack thread\n\nUpdates:\n- 2026-11-27 merged: #5403 merged (https://github.com/huggingface/huggingface_hub/pull/5403)\n\nKey: SF-R-unsafe-etag"
        );
        assert!(find_task(&c, "w1", "T-8").unwrap().done);
        assert!(find_task(&c, "w1", "T-9").is_err());
        // A deleted migrated task does not come back, and numbers continue after the backup's.
        delete(&mut c, "w1", "T-8").unwrap();
        assert_eq!(migrate_v1(&mut c).unwrap(), 0);
        assert_eq!(create(&mut c, "w1", &New { title: "New".into(), ..Default::default() }, 5).unwrap().task.short, "T-10");
    }
}
