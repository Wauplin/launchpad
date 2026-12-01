//! `launchpad task …`: the tasks of a workspace (`/api/tasks/{workspace}…` on Home). Reads print compact text
//! (`--json` for the records); writes print what Home did (created, found, updated, unchanged), the fields an upsert
//! left alone and related open tasks.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Subcommand;
use launchpad_automation::tasks::{Task, TaskDetail, TaskList, TaskWrite};
use launchpad_core::paths::Paths;
use serde_json::{Value, json};

use crate::{Client, query, url_segment};

#[derive(Subcommand, Debug)]
pub enum TaskCommand {
    /// Open tasks (and those closed in the last 90 days), grouped by whose move it is.
    List {
        /// open, done, dropped or all.
        #[arg(long)]
        state: Option<String>,
        /// you, bot, others, unset, parked, long_running, or a bot's slug.
        #[arg(long)]
        waiting_on: Option<String>,
        /// you, none or a bot's slug.
        #[arg(long)]
        assignee: Option<String>,
        /// owner/repo: tasks with a GitHub link of that repository.
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// One task with its links, timeline, sessions and the Today items about it.
    Show {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Look up before writing: by a link, by a key, or by words of the title and description (every state).
    Find {
        #[arg(long)]
        resource: Option<String>,
        #[arg(long)]
        key: Option<String>,
        words: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Create a task, or find the task that holds the key. An existing task keeps its fields (pass --retitle to
    /// replace its title and description); a new --origin link is added.
    Upsert {
        /// A stable key: a link (Home makes it canonical) or your own id.
        #[arg(long)]
        key: String,
        /// Appended as `#<slug>`: one task per action of a thread.
        #[arg(long)]
        key_slug: Option<String>,
        #[arg(long)]
        title: String,
        /// Where the commitment was made: a Slack thread, an issue…
        #[arg(long)]
        origin: Option<String>,
        /// The description (Markdown file).
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long)]
        retitle: bool,
        /// you, none or a bot.
        #[arg(long)]
        assignee: Option<String>,
        /// you, others, none or a bot.
        #[arg(long)]
        waiting_on: Option<String>,
        #[arg(long)]
        waiting_note: Option<String>,
        #[arg(long)]
        area: Option<String>,
        /// A "done when" line (repeat it).
        #[arg(long)]
        done_when: Vec<String>,
        #[arg(long)]
        long_running: bool,
        /// Parked until this date (YYYY-MM-DD).
        #[arg(long)]
        until: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Add evidence to the timeline, once per (kind, link); never changes the state.
    Event {
        id: String,
        /// opened, merged, released, documented, replied, issue, discussion, note or decision.
        #[arg(long)]
        kind: String,
        #[arg(long)]
        link: Option<String>,
        /// When it happened (YYYY-MM-DD or RFC 3339; default now).
        #[arg(long)]
        at: Option<String>,
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Attach or detach a link.
    Resource {
        #[command(subcommand)]
        command: ResourceCommand,
    },
    /// Edit a task, close it (--state done or dropped) or reopen it (--state open).
    Set {
        id: String,
        #[arg(long)]
        title: Option<String>,
        /// The new description (Markdown file).
        #[arg(long)]
        description_file: Option<PathBuf>,
        #[arg(long)]
        state: Option<String>,
        /// Why it closed or reopened.
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        waiting_on: Option<String>,
        #[arg(long)]
        waiting_note: Option<String>,
        /// Parked until a date (YYYY-MM-DD), or none.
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
        /// Add a "done when" line (repeat it).
        #[arg(long)]
        done_when: Vec<String>,
        /// Tick a "done when" line (its number or text); with --link as its evidence.
        #[arg(long)]
        tick: Vec<String>,
        #[arg(long)]
        untick: Vec<String>,
        #[arg(long)]
        remove_line: Vec<String>,
        #[arg(long)]
        link: Option<String>,
        /// Another key that finds this task.
        #[arg(long)]
        add_key: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Stamp the recheck time without writing events.
    Verified {
        ids: Vec<String>,
        /// Every open task assigned to your bot.
        #[arg(long)]
        all_mine: bool,
    },
    /// Stamp the freshness line of a source at the end of a scan.
    Coverage {
        #[arg(long)]
        source: String,
        #[arg(long)]
        partial: bool,
        #[arg(long, default_value = "")]
        note: String,
    },
    /// Put this session in the task's topic (and on its timeline).
    Link {
        id: String,
        /// Your own session (default: LAUNCHPAD_SESSION_ID).
        #[arg(long)]
        session_id: Option<String>,
    },
    /// Merge a duplicate into another task: its keys, links and evidence move; it stays as a redirect.
    Merge {
        id: String,
        #[arg(long)]
        into: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum ResourceCommand {
    Add {
        id: String,
        url: String,
        /// origin, work, outcome or reference (default).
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

/// Pure: one list line: `T-12  Title  (you · 1/2 done · billing · @hubert)`.
pub fn line(t: &Task) -> String {
    let mut bits = vec![t.group.replace('_', "-")];
    if !t.done_when.is_empty() {
        bits.push(format!("{}/{} done", t.done_when.iter().filter(|l| l.done).count(), t.done_when.len()));
    }
    if !t.area.is_empty() {
        bits.push(t.area.clone());
    }
    let mut s = format!("{}  {}  ({})", t.short, t.title, bits.join(" · "));
    if let Some(e) = &t.latest {
        s.push_str(&format!("\n      latest: {} {}", e.kind, e.text));
    }
    s
}

fn print_write(w: &TaskWrite, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(w)?);
        return Ok(());
    }
    println!("{} {} · {} ({})", w.task.short, w.result, w.task.title, w.task.state);
    if !w.kept.is_empty() {
        println!("Kept as they were: {} (pass --retitle, or edit with `launchpad task set`)", w.kept.join(", "));
    }
    if !w.related.is_empty() {
        println!("Related open tasks with the same origin or work link: {} (reuse one, or `launchpad task merge`)", w.related.join(", "));
    }
    Ok(())
}

fn some_text(s: Option<String>) -> Value {
    s.map(Value::String).unwrap_or(Value::Null)
}

pub async fn command(paths: &Paths, workspace: Option<String>, command: TaskCommand) -> Result<()> {
    let client = Client::new(paths)?;
    let ws = crate::folio::workspace_of(&client, workspace).await?;
    let base = format!("/api/tasks/{}", url_segment(&ws));
    let at = |id: &str, rest: &str| format!("{base}/{}{rest}", url_segment(id));
    let write = |v: Value| -> Result<TaskWrite> { serde_json::from_value(v).context("Home's answer") };
    match command {
        TaskCommand::List { state, waiting_on, assignee, repo, json } => {
            let mut pairs = vec![];
            for (k, v) in [("state", &state), ("waiting_on", &waiting_on), ("assignee", &assignee), ("repo", &repo)] {
                if let Some(v) = v {
                    pairs.push((k, v.as_str()));
                }
            }
            let v = client.json("GET", &query(&base, &pairs), None).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
                return Ok(());
            }
            let list: TaskList = serde_json::from_value(v)?;
            if list.tasks.is_empty() {
                println!("No tasks match.");
            }
            for g in ["you", "bot", "others", "unset", "parked", "long_running", "done", "dropped"] {
                let tasks: Vec<&Task> = list.tasks.iter().filter(|t| t.group == g).collect();
                if tasks.is_empty() {
                    continue;
                }
                let name = match g {
                    "you" => "Waiting on the owner",
                    "bot" => "Waiting on a bot",
                    "others" => "Waiting on others",
                    "unset" => "Waiting on: not set",
                    "parked" => "Parked",
                    "long_running" => "Long-running",
                    "done" => "Done",
                    _ => "Dropped",
                };
                println!("{name} ({})", tasks.len());
                for t in tasks {
                    println!("  {}", line(t));
                }
            }
            for c in &list.coverage {
                println!("Coverage {}: {}{}{}", c.source, crate::utc(c.at), if c.partial { " (partial)" } else { "" }, if c.note.is_empty() { String::new() } else { format!(" · {}", c.note) });
            }
        }
        TaskCommand::Show { id, json } => {
            let v = client.json("GET", &at(&id, ""), None).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                let d: TaskDetail = serde_json::from_value(v)?;
                print!("{}", launchpad_automation::tasks::summary(&d));
            }
        }
        TaskCommand::Find { resource, key, words, json } => {
            let q = words.join(" ");
            let mut pairs = vec![("q", q.as_str())];
            if let Some(r) = &resource {
                pairs.push(("resource", r));
            }
            if let Some(k) = &key {
                pairs.push(("key", k));
            }
            let v = client.json("GET", &query(&format!("{base}/_find"), &pairs), None).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
                return Ok(());
            }
            let tasks: Vec<Task> = serde_json::from_value(v)?;
            if tasks.is_empty() {
                println!("No task found.");
            }
            for t in &tasks {
                println!("{} [{}]", line(t), t.state);
            }
        }
        TaskCommand::Upsert { key, key_slug, title, origin, file, retitle, assignee, waiting_on, waiting_note, area, done_when, long_running, until, json } => {
            let description = file.as_ref().map(read_file).transpose()?;
            let body = json!({"key": key, "key_slug": key_slug, "title": title, "origin": origin, "description": description, "retitle": retitle, "assignee": assignee, "waiting_on": waiting_on, "waiting_note": waiting_note, "area": area, "done_when": done_when, "long_running": long_running.then_some(true), "until": until});
            print_write(&write(client.json("POST", &base, Some(body)).await?)?, json)?;
        }
        TaskCommand::Event { id, kind, link, at: when, text, json } => {
            let body = json!({"kind": kind, "link": link, "at": when, "text": text});
            print_write(&write(client.json("POST", &at(&id, "/events"), Some(body)).await?)?, json)?;
        }
        TaskCommand::Resource { command: ResourceCommand::Add { id, url, role, title } } => {
            print_write(&write(client.json("POST", &at(&id, "/resources"), Some(json!({"url": url, "role": role, "title": title}))).await?)?, false)?;
        }
        TaskCommand::Resource { command: ResourceCommand::Rm { id, url } } => {
            print_write(&write(client.json("POST", &at(&id, "/resources/remove"), Some(json!({"url": url}))).await?)?, false)?;
        }
        TaskCommand::Set { id, title, description_file, state, reason, waiting_on, waiting_note, until, long_running, area, assignee, follow, unfollow, done_when, tick, untick, remove_line, link, add_key, json } => {
            let description = description_file.as_ref().map(read_file).transpose()?;
            let body = json!({
                "title": some_text(title), "description": some_text(description), "state": some_text(state), "reason": some_text(reason),
                "waiting_on": some_text(waiting_on), "waiting_note": some_text(waiting_note), "until": some_text(until), "long_running": long_running,
                "area": some_text(area), "assignee": some_text(assignee), "follow": follow, "unfollow": unfollow, "add_line": done_when,
                "tick": tick, "untick": untick, "remove_line": remove_line, "link": some_text(link), "add_key": add_key,
            });
            print_write(&write(client.json("PATCH", &at(&id, ""), Some(body)).await?)?, json)?;
        }
        TaskCommand::Verified { ids, all_mine } => {
            let v = client.json("POST", &format!("{base}/_verified"), Some(json!({"tasks": ids, "mine": all_mine}))).await?;
            let list: Vec<String> = serde_json::from_value(v["verified"].clone()).unwrap_or_default();
            println!("Verified: {}", if list.is_empty() { "no task".to_string() } else { list.join(", ") });
        }
        TaskCommand::Coverage { source, partial, note } => {
            client.json("POST", &format!("{base}/_coverage"), Some(json!({"source": source, "partial": partial, "note": note}))).await?;
            println!("Coverage of {source} stamped{}.", if partial { " (partial)" } else { "" });
        }
        TaskCommand::Link { id, session_id } => {
            let sid = session_id.or_else(|| std::env::var("LAUNCHPAD_SESSION_ID").ok()).filter(|s| !s.is_empty()).context("pass --session-id (outside an agent session)")?;
            print_write(&write(client.json("POST", &at(&id, "/link"), Some(json!({"session_id": sid}))).await?)?, false)?;
        }
        TaskCommand::Merge { id, into } => {
            print_write(&write(client.json("POST", &at(&id, "/merge"), Some(json!({"into": into}))).await?)?, false)?;
        }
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
        let cli = Cli::try_parse_from(["launchpad", "task", "upsert", "--key", "https://x.slack.com/archives/C1/p1795534109898129", "--key-slug", "billing", "--title", "Credits API", "--done-when", "PR merged", "--done-when", "Thread told", "--waiting-on", "you"]).unwrap();
        assert!(matches!(cli.command, Command::Task { command: TaskCommand::Upsert { ref done_when, ref key_slug, .. }, .. } if done_when.len() == 2 && key_slug.as_deref() == Some("billing")));
        let cli = Cli::try_parse_from(["launchpad", "task", "set", "T-3", "--state", "done", "--reason", "shipped", "--tick", "1", "--link", "https://github.com/o/r/pull/2"]).unwrap();
        assert!(matches!(cli.command, Command::Task { command: TaskCommand::Set { ref id, ref tick, .. }, .. } if id == "T-3" && tick == &["1"]));
        let cli = Cli::try_parse_from(["launchpad", "task", "resource", "add", "T-3", "o/r#5", "--role", "work"]).unwrap();
        assert!(matches!(cli.command, Command::Task { command: TaskCommand::Resource { command: ResourceCommand::Add { ref role, .. } }, .. } if role.as_deref() == Some("work")));
        let cli = Cli::try_parse_from(["launchpad", "task", "list", "--waiting-on", "you", "--workspace", "w1"]).unwrap();
        assert!(matches!(cli.command, Command::Task { workspace: Some(ref w), command: TaskCommand::List { .. } } if w == "w1"));
        assert!(Cli::try_parse_from(["launchpad", "task", "upsert", "--title", "No key"]).is_err());
        assert!(Cli::try_parse_from(["launchpad", "task", "verified", "--all-mine"]).is_ok());
    }
}
