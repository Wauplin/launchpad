//! `launchpad task …`: the workspace's shared todo list (`/api/tasks/{workspace}…` on Home). Reads print compact text
//! (`--json` for the records); writes print what Home did.
//!
//! The commands of the earlier task records (`upsert`, `event`, `set`, `resource`, `verified`, `coverage`, `merge`
//! and `link <T-12>`) stay as hidden, short-lived compatibility for existing routines: each maps onto the todo list
//! (a key or an event becomes a line of the notes) or does nothing, and says so on stderr.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use launchpad_automation::tasks::{Task, TaskList, TaskWrite};
use launchpad_core::paths::Paths;
use serde_json::{Value, json};

use crate::{Client, query, url_segment};

#[derive(Subcommand, Debug)]
pub enum TaskCommand {
    /// The list: open tasks first, then done ones.
    List {
        /// open, done or all (default).
        #[arg(long)]
        state: Option<String>,
        #[arg(long, hide = true)]
        waiting_on: Option<String>,
        #[arg(long, hide = true)]
        assignee: Option<String>,
        #[arg(long, hide = true)]
        repo: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// One task with its notes and links.
    Show {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Look up before adding: the tasks with a link (any form of it), or whose title and notes hold every word.
    Find {
        #[arg(long)]
        resource: Option<String>,
        #[arg(long, hide = true)]
        key: Option<String>,
        words: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Add a task: only the title is required.
    Add {
        title: String,
        #[arg(long, conflicts_with = "notes_file")]
        notes: Option<String>,
        #[arg(long)]
        notes_file: Option<PathBuf>,
        /// A link (repeat it): a URL, owner/repo#N or an lp: ID.
        #[arg(long)]
        link: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Change the title or the notes. Prefer --append: it never loses another writer's text.
    Edit {
        id: String,
        #[arg(long)]
        title: Option<String>,
        /// A line added at the end of the notes.
        #[arg(long)]
        append: Option<String>,
        /// The whole new notes (refused when they changed since you read them with `task show`).
        #[arg(long)]
        notes_file: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Tick a task as done.
    Done { id: String },
    /// Untick a done task.
    Reopen { id: String },
    /// Add or remove a link: `task link add|rm <T-12> <url>`.
    #[command(args_conflicts_with_subcommands = true)]
    Link {
        #[command(subcommand)]
        command: Option<LinkCommand>,
        #[arg(hide = true)]
        id: Option<String>,
        #[arg(long, hide = true)]
        session_id: Option<String>,
    },
    /// Delete a task added by mistake (its notes and links too).
    Delete { id: String },
    // Compatibility with the earlier task records (hidden).
    #[command(hide = true)]
    Upsert {
        #[arg(long)]
        key: String,
        #[arg(long)]
        key_slug: Option<String>,
        #[arg(long)]
        title: String,
        #[arg(long)]
        origin: Option<String>,
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long)]
        retitle: bool,
        #[arg(long)]
        assignee: Option<String>,
        #[arg(long)]
        waiting_on: Option<String>,
        #[arg(long)]
        waiting_note: Option<String>,
        #[arg(long)]
        area: Option<String>,
        #[arg(long)]
        done_when: Vec<String>,
        #[arg(long)]
        long_running: bool,
        #[arg(long)]
        until: Option<String>,
        #[arg(long)]
        json: bool,
    },
    #[command(hide = true)]
    Event {
        id: String,
        #[arg(long)]
        kind: String,
        #[arg(long)]
        link: Option<String>,
        #[arg(long)]
        at: Option<String>,
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        json: bool,
    },
    #[command(hide = true)]
    Resource {
        #[command(subcommand)]
        command: ResourceCommand,
    },
    #[command(hide = true)]
    Set {
        id: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        description_file: Option<PathBuf>,
        #[arg(long)]
        state: Option<String>,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        waiting_on: Option<String>,
        #[arg(long)]
        waiting_note: Option<String>,
        #[arg(long)]
        until: Option<String>,
        #[arg(long)]
        long_running: Option<bool>,
        #[arg(long)]
        area: Option<String>,
        #[arg(long)]
        assignee: Option<String>,
        #[arg(long)]
        follow: Vec<String>,
        #[arg(long)]
        unfollow: Vec<String>,
        #[arg(long)]
        done_when: Vec<String>,
        #[arg(long)]
        tick: Vec<String>,
        #[arg(long)]
        untick: Vec<String>,
        #[arg(long)]
        remove_line: Vec<String>,
        #[arg(long)]
        link: Option<String>,
        #[arg(long)]
        add_key: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    #[command(hide = true)]
    Verified {
        ids: Vec<String>,
        #[arg(long)]
        all_mine: bool,
    },
    #[command(hide = true)]
    Coverage {
        #[arg(long)]
        source: String,
        #[arg(long)]
        partial: bool,
        #[arg(long, default_value = "")]
        note: String,
    },
    #[command(hide = true)]
    Merge {
        id: String,
        #[arg(long)]
        into: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum LinkCommand {
    Add { id: String, url: String },
    Rm { id: String, url: String },
}

#[derive(Subcommand, Debug)]
pub enum ResourceCommand {
    Add {
        id: String,
        url: String,
        #[arg(long)]
        role: Option<String>,
        #[arg(long)]
        title: Option<String>,
    },
    Rm { id: String, url: String },
}

fn read_file(path: &PathBuf) -> Result<String> {
    std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))
}

/// Pure: one list line: `[ ] T-12  Title  (2 links)`.
pub fn line(t: &Task) -> String {
    let mut s = format!("[{}] {}  {}", if t.done { "x" } else { " " }, t.short, t.title);
    if !t.links.is_empty() {
        s.push_str(&format!("  ({} link{})", t.links.len(), if t.links.len() == 1 { "" } else { "s" }));
    }
    s
}

fn print_write(w: &TaskWrite, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(w)?);
    } else {
        println!("{} {} · {} ({})", w.task.short, w.result, w.task.title, if w.task.done { "done" } else { "open" });
    }
    Ok(())
}

fn deprecated(what: &str, instead: &str) {
    eprintln!("note: `launchpad task {what}` belongs to the earlier task records and goes away soon: {instead}");
}

/// Pure: the notes line an earlier `task event` becomes: `- 2026-11-27 merged: #5403 merged (https://…)`.
pub fn event_line(day: &str, kind: &str, text: Option<&str>, link: Option<&str>) -> String {
    let text = text.map(str::trim).filter(|t| !t.is_empty());
    let link = link.map(str::trim).filter(|l| !l.is_empty());
    let body = match (text, link) {
        (Some(t), Some(l)) if t != l => format!("{t} ({l})"),
        (Some(t), _) => t.to_string(),
        (None, Some(l)) => l.to_string(),
        (None, None) => String::new(),
    };
    format!("- {day} {kind}: {body}").trim_end().to_string()
}

/// Pure: whether notes hold `key` on a `Key: a, b` line (how keys of the earlier records are kept).
pub fn has_key(notes: &str, key: &str) -> bool {
    notes.lines().filter_map(|l| l.trim().strip_prefix("Key:")).any(|ks| ks.split(',').any(|k| k.trim().eq_ignore_ascii_case(key.trim())))
}

struct Api {
    client: Client,
    base: String,
}

impl Api {
    fn at(&self, id: &str, rest: &str) -> String {
        format!("{}/{}{rest}", self.base, url_segment(id))
    }
    async fn write(&self, method: &str, path: &str, body: Option<Value>) -> Result<TaskWrite> {
        serde_json::from_value(self.client.json(method, path, body).await?).context("Home's answer")
    }
    async fn edit(&self, id: &str, body: Value) -> Result<TaskWrite> {
        self.write("PATCH", &self.at(id, ""), Some(body)).await
    }
    async fn find(&self, resource: Option<&str>, words: &str) -> Result<Vec<Task>> {
        let mut pairs = vec![("q", words)];
        if let Some(r) = resource {
            pairs.push(("resource", r));
        }
        Ok(serde_json::from_value(self.client.json("GET", &query(&format!("{}/_find", self.base), &pairs), None).await?)?)
    }
}

pub async fn command(paths: &Paths, workspace: Option<String>, command: TaskCommand) -> Result<()> {
    let client = Client::new(paths)?;
    let ws = crate::folio::workspace_of(&client, workspace).await?;
    let api = Api { client, base: format!("/api/tasks/{}", url_segment(&ws)) };
    let today = launchpad_automation::tasks::day(launchpad_core::util::now_ms());
    match command {
        TaskCommand::List { state, waiting_on, assignee, repo, json } => {
            if waiting_on.is_some() || assignee.is_some() || repo.is_some() {
                deprecated("list --waiting-on|--assignee|--repo", "tasks have no owner or state besides done; the filter is ignored");
            }
            let state = state.filter(|s| s != "dropped");
            let pairs: Vec<(&str, &str)> = state.as_deref().map(|s| vec![("state", s)]).unwrap_or_default();
            let v = api.client.json("GET", &query(&api.base, &pairs), None).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
                return Ok(());
            }
            let list: TaskList = serde_json::from_value(v)?;
            if list.tasks.is_empty() {
                println!("No tasks.");
            }
            let open = list.tasks.iter().filter(|t| !t.done).count();
            if open > 0 {
                println!("Open ({open})");
            }
            let mut done_header = false;
            for t in &list.tasks {
                if t.done && !done_header {
                    println!("Done ({})", list.tasks.len() - open);
                    done_header = true;
                }
                println!("  {}", line(t));
            }
        }
        TaskCommand::Show { id, json } => {
            let v = api.client.json("GET", &api.at(&id, ""), None).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                let t: Task = serde_json::from_value(v)?;
                print!("{}", launchpad_automation::tasks::summary(&t));
            }
        }
        TaskCommand::Find { resource, key, words, json } => {
            let mut words = words.join(" ");
            let mut resource = resource;
            if let Some(k) = key {
                deprecated("find --key", "keys are gone: use --resource <url> or words");
                if launchpad_automation::tasks::resource_key(&k).is_some() && resource.is_none() {
                    resource = Some(k);
                } else {
                    words = format!("{words} {k}");
                }
            }
            let tasks = api.find(resource.as_deref(), words.trim()).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&tasks)?);
                return Ok(());
            }
            if tasks.is_empty() {
                println!("No task found.");
            }
            for t in &tasks {
                println!("{}", line(t));
            }
        }
        TaskCommand::Add { title, notes, notes_file, link, json } => {
            let notes = match notes_file {
                Some(f) => Some(read_file(&f)?),
                None => notes,
            };
            print_write(&api.write("POST", &api.base, Some(json!({"title": title, "notes": notes, "links": link}))).await?, json)?;
        }
        TaskCommand::Edit { id, title, append, notes_file, json } => {
            let mut body = json!({"title": title, "append": append});
            if let Some(f) = notes_file {
                // Refused when the notes changed since this read: another writer's append is never lost.
                let current: Task = serde_json::from_value(api.client.json("GET", &api.at(&id, ""), None).await?)?;
                body["notes"] = json!(read_file(&f)?);
                body["notes_base"] = json!(current.notes);
            }
            print_write(&api.edit(&id, body).await?, json)?;
        }
        TaskCommand::Done { id } => print_write(&api.edit(&id, json!({"done": true})).await?, false)?,
        TaskCommand::Reopen { id } => print_write(&api.edit(&id, json!({"done": false})).await?, false)?,
        TaskCommand::Link { command: Some(LinkCommand::Add { id, url }), .. } => print_write(&api.write("POST", &api.at(&id, "/links"), Some(json!({"url": url}))).await?, false)?,
        TaskCommand::Link { command: Some(LinkCommand::Rm { id, url }), .. } => print_write(&api.write("POST", &api.at(&id, "/links/remove"), Some(json!({"url": url}))).await?, false)?,
        TaskCommand::Link { command: None, id, .. } => match id {
            Some(id) => deprecated(&format!("link {id}"), "tasks no longer link sessions; nothing changed (add a link with `task link add <T-12> <url>`)"),
            None => bail!("use `launchpad task link add|rm <T-12> <url>`"),
        },
        TaskCommand::Delete { id } => print_write(&api.write("DELETE", &api.at(&id, ""), None).await?, false)?,
        TaskCommand::Upsert { key, key_slug, title, origin, file, done_when, json, .. } => {
            deprecated("upsert", "use `task find --resource <url>` (or words), then `task add`; other fields are ignored");
            let key_link = launchpad_automation::tasks::resource_key(&key).is_some();
            let mut links: Vec<String> = origin.into_iter().collect();
            if key_link {
                links.push(key.clone());
            }
            let mut found = None;
            for l in &links {
                if let Some(t) = api.find(Some(l), "").await?.into_iter().next() {
                    found = Some(t);
                    break;
                }
            }
            let label = match key_slug.as_deref().filter(|s| !s.is_empty()) {
                Some(s) => format!("{key}#{s}"),
                None => key.clone(),
            };
            if found.is_none() && !key_link {
                found = api.find(None, &label).await?.into_iter().find(|t| has_key(&t.notes, &label));
            }
            if let Some(t) = found {
                print_write(&TaskWrite { result: "found".into(), task: t }, json)?;
                return Ok(());
            }
            let mut parts: Vec<String> = file.as_ref().map(read_file).transpose()?.into_iter().map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).collect();
            if !done_when.is_empty() {
                parts.push(format!("Done when:\n{}", done_when.iter().map(|l| format!("- [ ] {l}")).collect::<Vec<_>>().join("\n")));
            }
            if !key_link || key_slug.is_some() {
                parts.push(format!("Key: {label}"));
            }
            print_write(&api.write("POST", &api.base, Some(json!({"title": title, "notes": parts.join("\n\n"), "links": links}))).await?, json)?;
        }
        TaskCommand::Event { id, kind, link, at, text, json } => {
            deprecated("event", "append a line to the notes with `task edit <T-12> --append \"…\"`");
            let day = at.as_deref().map(|a| a.get(..10).unwrap_or(a).to_string()).unwrap_or(today);
            print_write(&api.edit(&id, json!({"append": event_line(&day, &kind, text.as_deref(), link.as_deref())})).await?, json)?;
        }
        TaskCommand::Resource { command: ResourceCommand::Add { id, url, .. } } => {
            deprecated("resource add", "use `task link add <T-12> <url>`");
            print_write(&api.write("POST", &api.at(&id, "/links"), Some(json!({"url": url}))).await?, false)?;
        }
        TaskCommand::Resource { command: ResourceCommand::Rm { id, url } } => {
            deprecated("resource rm", "use `task link rm <T-12> <url>`");
            print_write(&api.write("POST", &api.at(&id, "/links/remove"), Some(json!({"url": url}))).await?, false)?;
        }
        TaskCommand::Set { id, title, description_file, state, reason, done_when, tick, link, json, .. } => {
            deprecated("set", "use `task edit`, `task done` and `task reopen`; waiting, assignee, area, parking and keys are ignored");
            let mut lines: Vec<String> = done_when.iter().map(|l| format!("- [ ] {l}")).collect();
            lines.extend(tick.iter().map(|t| format!("- {today} ticked: {t}{}", link.as_deref().map(|l| format!(" ({l})")).unwrap_or_default())));
            let done = match state.as_deref().map(str::trim) {
                Some("done" | "closed" | "dropped") => Some(true),
                Some("open" | "reopen") => Some(false),
                Some(other) => bail!("{other:?}: a task is open or done"),
                None => None,
            };
            if let (Some(s), Some(r)) = (state.as_deref(), reason.as_deref().filter(|r| !r.trim().is_empty())) {
                lines.push(format!("- {today} {s}: {}", r.trim()));
            }
            let mut body = json!({"title": title, "done": done});
            if let Some(f) = description_file {
                body["notes"] = json!(read_file(&f)?);
            }
            if !lines.is_empty() {
                body["append"] = json!(lines.join("\n"));
            }
            print_write(&api.edit(&id, body).await?, json)?;
        }
        TaskCommand::Verified { .. } => deprecated("verified", "tasks keep no recheck time; nothing changed"),
        TaskCommand::Coverage { .. } => deprecated("coverage", "tasks keep no coverage line; nothing changed (keep scan cutoffs in your bot memory)"),
        TaskCommand::Merge { id, into } => bail!("tasks are no longer merged: copy what {id} holds into {into} (`task edit {into} --append …`, `task link add`), then `task delete {id}`"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    #[test]
    fn commands_parse() {
        let cli = Cli::try_parse_from(["launchpad", "task", "add", "Update the thread", "--link", "https://github.com/o/r/pull/2", "--link", "o/r#3"]).unwrap();
        assert!(matches!(cli.command, Command::Task { command: TaskCommand::Add { ref title, ref link, .. }, .. } if title == "Update the thread" && link.len() == 2));
        let cli = Cli::try_parse_from(["launchpad", "task", "link", "add", "T-3", "o/r#5"]).unwrap();
        assert!(matches!(cli.command, Command::Task { command: TaskCommand::Link { command: Some(LinkCommand::Add { .. }), .. }, .. }));
        let cli = Cli::try_parse_from(["launchpad", "task", "link", "T-3"]).unwrap();
        assert!(matches!(cli.command, Command::Task { command: TaskCommand::Link { command: None, id: Some(ref id), .. }, .. } if id == "T-3"));
        assert!(Cli::try_parse_from(["launchpad", "task", "done", "T-3"]).is_ok());
        assert!(Cli::try_parse_from(["launchpad", "task", "edit", "T-3", "--append", "PR merged"]).is_ok());
        // The earlier commands still parse (hidden compatibility).
        assert!(Cli::try_parse_from(["launchpad", "task", "upsert", "--key", "k", "--title", "T", "--waiting-on", "you", "--done-when", "x"]).is_ok());
        assert!(Cli::try_parse_from(["launchpad", "task", "set", "T-3", "--state", "done", "--tick", "1", "--link", "o/r#2"]).is_ok());
        assert!(Cli::try_parse_from(["launchpad", "task", "verified", "--all-mine"]).is_ok());
        assert!(Cli::try_parse_from(["launchpad", "task", "add"]).is_err());
    }

    #[test]
    fn events_become_note_lines() {
        assert_eq!(event_line("2026-11-27", "merged", Some("#5403 merged"), Some("https://github.com/o/r/pull/5403")), "- 2026-11-27 merged: #5403 merged (https://github.com/o/r/pull/5403)");
        assert_eq!(event_line("2026-11-27", "note", None, Some("o/r#1")), "- 2026-11-27 note: o/r#1");
        assert!(has_key("Imported.\n\nKey: SF-R-unsafe-etag, other#a", "other#a"));
        assert!(!has_key("Key: SF-R-unsafe-etag-2", "SF-R-unsafe-etag"));
    }
}
