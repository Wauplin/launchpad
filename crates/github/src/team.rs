//! Team notes on Home (`docs/team-notes.md`): one private Hugging Face bucket per workspace is the destination of every
//! new note about a GitHub item (`launchpad note`, Home's own notes, the owner's `note.write`). The owner registers it
//! (`team.connect`: Settings, or the extension); Home checks with its own Hugging Face login that it can read and write
//! that private bucket, and writes records of protocol v1 (`team_protocol`) there with the same login, so agents'
//! notes reach the team whether or not a browser is open. A note whose upload fails is not sent: the caller gets the
//! error, Home keeps no copy elsewhere and never writes to another bucket. Older Home notes (`item_note`) stay where
//! they are and never go to the bucket.
//!
//! `LAUNCHPAD_TEAM_NOTES_DIR` makes Home use the folder `<dir>/<namespace>/<name>/` as the bucket, without any call to
//! the Hub: the dry run that checks use. Checks never create, update or delete a real bucket.
use anyhow::{Context, Result, bail, ensure};
use launchpad_core::App;
use launchpad_core::util::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;

use crate::team_protocol::{self as protocol, By, Item, NoteData, Record};

/// The team bucket of a workspace, as Home checked it.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct TeamBucket {
    pub workspace_id: String,
    /// `namespace/name`.
    pub bucket: String,
    /// The repositories whose items take team notes (lowercase `owner/name`).
    pub repos: Vec<String>,
    /// Home's Hugging Face account: `by.hf` of the records Home writes.
    pub hf_account: String,
    /// Home's GitHub login: `by.github` of the records Home writes.
    pub github_login: String,
    #[ts(type = "number")]
    pub connected_at: i64,
    /// When Home last checked its read and write access.
    #[ts(type = "number")]
    pub checked_at: i64,
    /// The last upload or check that failed (cleared by the next one that works).
    pub error: Option<String>,
    /// A local folder stands for the bucket (`LAUNCHPAD_TEAM_NOTES_DIR`).
    #[serde(default)]
    pub dry_run: bool,
}

/// `team.connect`.
#[derive(Clone, Debug, Deserialize)]
pub struct Connect {
    pub workspace: String,
    pub bucket: String,
    pub repos: Vec<String>,
}

/// What Home keeps of a record it wrote: never read back as a note (the bucket is the timeline), only to know which
/// agents wrote about an item (`notes::recipients`) and which Suggestion a team note carries.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Receipt {
    pub id: String,
    pub workspace_id: String,
    pub repo: String,
    pub number: u64,
    pub bucket: String,
    pub path: String,
    pub session_id: Option<String>,
    pub bot_id: Option<String>,
    /// The agent label of the record (None: the owner's note).
    pub agent: Option<String>,
    pub body: String,
    pub reply_to: Option<String>,
    pub suggestion_id: Option<String>,
    pub created_at: i64,
}

fn dry_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LAUNCHPAD_TEAM_NOTES_DIR").filter(|v| !v.is_empty()).map(Into::into)
}

fn endpoint() -> String {
    std::env::var("HF_ENDPOINT").unwrap_or_else(|_| "https://huggingface.co".into()).trim_end_matches('/').to_string()
}

static CLIENT: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).user_agent("launchpad-home").build().expect("HTTP client"));

async fn token(app: &App) -> Result<String> {
    launchpad_core::vault::home_token(app, launchpad_core::vault::HomeToken::Huggingface).await.context("Home has no Hugging Face login: sign in with `hf auth login` on Home (Settings → Home and runners)")
}

async fn hub_get(app: &App, url: &str) -> Result<reqwest::Response> {
    CLIENT.get(url).bearer_auth(token(app).await?).send().await.context("could not reach Hugging Face")
}

/// Pure: a bucket ID `namespace/name` (each part of `[A-Za-z0-9_.-]`, not `.` or `..`).
pub fn valid_bucket(id: &str) -> bool {
    let ok = |s: &str| !s.is_empty() && s.len() <= 96 && s != "." && s != ".." && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    id.split_once('/').is_some_and(|(ns, name)| ok(ns) && ok(name))
}

/// Pure: the allowed repositories, lowercase, each once, in order.
pub fn normalize_repos(repos: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = vec![];
    for r in repos.iter().map(|r| r.trim()).filter(|r| !r.is_empty()) {
        crate::items::validate(r)?;
        let r = r.to_lowercase();
        if !out.contains(&r) {
            out.push(r);
        }
    }
    ensure!(!out.is_empty(), "name at least one repository (owner/name) whose items take team notes");
    Ok(out)
}

impl TeamBucket {
    /// Whether items of `repo` take team notes.
    pub fn allows(&self, repo: &str) -> bool {
        self.repos.iter().any(|r| r.eq_ignore_ascii_case(repo))
    }
}

/// Pure: the label of an agent's records: its bot's name, else "Launchpad agent", naming the tool (at most 100
/// characters, no control characters). Session titles never go there: they may hold private text.
pub fn agent_label(bot: Option<&str>) -> String {
    let name: String = bot.map(str::trim).filter(|b| !b.is_empty()).unwrap_or("Launchpad agent").chars().filter(|c| !c.is_control()).take(80).collect();
    format!("{} (Launchpad)", name.trim())
}

/// Pure: the files of a bucket tree listing page (`GET /api/buckets/{id}/tree/{prefix}?recursive=true`).
pub fn tree_files(page: &Value) -> Vec<(String, Option<String>)> {
    page.as_array().into_iter().flatten().filter(|e| e["type"].as_str() == Some("file")).filter_map(|e| Some((e["path"].as_str()?.to_string(), e["uploadedAt"].as_str().map(str::to_string)))).collect()
}

/// Pure: the `rel="next"` URL of a `Link` header.
pub fn next_link(header: &str) -> Option<String> {
    header.split(',').find(|p| p.contains("rel=\"next\"")).and_then(|p| Some(p.split(';').next()?.trim().trim_start_matches('<').trim_end_matches('>').to_string()))
}

pub async fn get(app: &App, workspace: &str) -> Result<Option<TeamBucket>> {
    let ws = workspace.to_string();
    let json: Option<String> = app
        .state_db
        .call(move |c| {
            use rusqlite::OptionalExtension;
            Ok(c.query_row("SELECT json FROM team_bucket WHERE workspace=?1", [ws], |r| r.get(0)).optional()?)
        })
        .await?;
    // A row Home cannot read is an error, never "no team bucket": notes would silently stay on Home.
    json.map(|j| serde_json::from_str(&j).context("the workspace's team bucket record is unreadable: connect the bucket again in Settings → GitHub → Team notes")).transpose()
}

async fn save(app: &App, cfg: &TeamBucket) -> Result<()> {
    let (ws, json) = (cfg.workspace_id.clone(), serde_json::to_string(cfg)?);
    app.state_db.call(move |c| Ok(c.execute("INSERT INTO team_bucket(workspace,json) VALUES(?1,?2) ON CONFLICT(workspace) DO UPDATE SET json=excluded.json", rusqlite::params![ws, json])?)).await?;
    app.bus.publish("team", "changed", json!({"workspace": cfg.workspace_id}));
    Ok(())
}

/// Checks that Home's Hugging Face login can read and write the private bucket; returns the account name.
async fn check_access(app: &App, bucket: &str) -> Result<String> {
    let base = endpoint();
    let info = hub_get(app, &format!("{base}/api/buckets/{bucket}")).await?;
    match info.status().as_u16() {
        200 => {}
        401 | 403 | 404 => bail!("Home's Hugging Face login has no read access to bucket {bucket} (or it does not exist): grant read and write access to Home's account, then connect again"),
        s => bail!("Hugging Face answered {s} for bucket {bucket}"),
    }
    let info: Value = info.json().await.context("unexpected bucket information")?;
    ensure!(info["private"].as_bool() == Some(true), "bucket {bucket} is public: team notes need a private bucket, since everyone who can read it reads every note");
    let write = hub_get(app, &format!("{base}/api/buckets/{bucket}/xet-write-token")).await?;
    match write.status().as_u16() {
        200 => {}
        401 | 403 | 404 => bail!("Home's Hugging Face login can read bucket {bucket} but has no write access: grant write access to Home's account, then connect again"),
        s => bail!("Hugging Face answered {s} for write access to bucket {bucket}"),
    }
    let me: Value = hub_get(app, &format!("{base}/api/whoami-v2")).await?.json().await.context("unexpected Hugging Face account")?;
    let name = me["name"].as_str().context("Hugging Face sent no account name")?.to_string();
    ensure!(!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')), "Hugging Face sent an account name team notes cannot use: {name}");
    Ok(name)
}

/// `team.connect`: checks the bucket with Home's own logins, then makes it the workspace's destination of new notes.
pub async fn connect(app: &App, q: &Connect) -> Result<TeamBucket> {
    ensure!(launchpad_core::workspace::get(app, &q.workspace).await.is_ok(), "no such workspace");
    let bucket = q.bucket.trim().trim_start_matches("hf://buckets/").trim_matches('/').to_string();
    ensure!(valid_bucket(&bucket), "a bucket is namespace/name (letters, digits, `_`, `.`, `-`)");
    let repos = normalize_repos(&q.repos)?;
    let dry = dry_dir();
    let hf_account = match &dry {
        Some(dir) => {
            std::fs::create_dir_all(dir.join(&bucket)).with_context(|| format!("create the dry-run bucket folder in {}", dir.display()))?;
            "owner".to_string()
        }
        None => check_access(app, &bucket).await?,
    };
    let github_login = match app.github.login().await {
        Ok(l) => l,
        Err(_) if dry.is_some() => "owner".into(),
        Err(e) => bail!("Home could not read its GitHub login ({e:#}): sign in with `gh auth login` on Home"),
    };
    ensure!(protocol::valid_login(&github_login), "Home's GitHub login {github_login} cannot sign records");
    let now = now_ms();
    let connected_at = get(app, &q.workspace).await?.filter(|c| c.bucket == bucket).map_or(now, |c| c.connected_at);
    let cfg = TeamBucket { workspace_id: q.workspace.clone(), bucket, repos, hf_account, github_login, connected_at, checked_at: now, error: None, dry_run: dry.is_some() };
    save(app, &cfg).await?;
    Ok(cfg)
}

/// `team.disconnect`: new notes of the workspace go back to Home only. Records already in the bucket stay there.
pub async fn disconnect(app: &App, workspace: &str) -> Result<()> {
    let ws = workspace.to_string();
    let gone = app.state_db.call(move |c| Ok(c.execute("DELETE FROM team_bucket WHERE workspace=?1", [ws])?)).await?;
    ensure!(gone > 0, "this workspace has no team bucket");
    app.bus.publish("team", "changed", json!({"workspace": workspace}));
    Ok(())
}

async fn note_error(app: &App, cfg: &TeamBucket, error: Option<String>) {
    let mut c = cfg.clone();
    if c.error == error {
        return;
    }
    c.error = error;
    if let Err(e) = save(app, &c).await {
        tracing::warn!("team bucket state: {e:#}");
    }
}

/// Writes one record's bytes: a new object of the bucket (or of the dry-run folder, never overwriting a file).
async fn upload(app: &App, cfg: &TeamBucket, path: &str, bytes: Vec<u8>) -> Result<()> {
    match dry_dir() {
        Some(dir) => {
            let file = dir.join(&cfg.bucket).join(path);
            std::fs::create_dir_all(file.parent().context("record path")?)?;
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&file).with_context(|| format!("write {}", file.display()))?;
            f.write_all(&bytes)?;
            Ok(())
        }
        None => launchpad_core::hf::bucket_put(&app.env, &cfg.bucket, path, bytes).await,
    }
}

/// What a note to publish says.
pub struct NewNote<'a> {
    pub repo: &'a str,
    pub number: u64,
    pub text: String,
    pub reply_to: Option<String>,
    pub head: Option<String>,
    /// The agent label (None: the owner's own note).
    pub agent: Option<String>,
    pub session_id: Option<String>,
    pub bot_id: Option<String>,
}

/// Pure: the allowlist refusal of a repository.
pub fn check_allowed(cfg: &TeamBucket, repo: &str) -> Result<()> {
    ensure!(cfg.allows(repo), "not sent: {repo} is not one of the repositories of team bucket {} ({}); add it to the team bucket's repositories in Settings → Team notes", cfg.bucket, cfg.repos.join(", "));
    Ok(())
}

/// Publishes a note as a record of the workspace's team bucket and keeps its receipt. Any failure is an error that
/// says the note was not sent: nothing is kept elsewhere.
pub async fn publish_note(app: &App, cfg: &TeamBucket, n: NewNote<'_>) -> Result<Receipt> {
    check_allowed(cfg, n.repo)?;
    let item = crate::items::issue(app, n.repo, n.number).await.map_err(|e| anyhow::anyhow!("not sent: could not read {}#{} on GitHub to tell an issue from a pull request ({e:#})", n.repo, n.number))?;
    let pr = item["pull_request"].is_object();
    let head = n.head.map(|h| h.trim().to_ascii_lowercase()).filter(|h| !h.is_empty());
    ensure!(pr || head.is_none(), "not sent: --head is only for pull requests, and {}#{} is an issue", n.repo, n.number);
    if let Some(r) = &n.reply_to {
        let records = read_item(app, cfg, n.repo, n.number).await.map_err(|e| anyhow::anyhow!("not sent: could not read the team notes of {}#{} to find the note it answers ({e:#})", n.repo, n.number))?;
        ensure!(records.records.iter().any(|x| &x.id == r && matches!(x.kind.as_str(), "note" | "suggest")), "not sent: no team note or suggestion {r} about {}#{} in bucket {}", n.repo, n.number, cfg.bucket);
    }
    let by = By { hf: cfg.hf_account.clone(), github: cfg.github_login.clone(), agent: n.agent.clone() };
    let item = Item { repo: n.repo.to_string(), number: n.number, kind: if pr { "pr" } else { "issue" }.into() };
    let record = protocol::new_note(by, item, NoteData { text: n.text.clone(), reply_to: n.reply_to.clone(), head }, now_ms()).map_err(|e| anyhow::anyhow!("not sent: {e}"))?;
    let path = protocol::path_of(&record);
    if let Err(e) = upload(app, cfg, &path, protocol::canonical(&record).into_bytes()).await {
        let msg = format!("not sent: the upload to team bucket {} failed ({e:#}); nothing was kept elsewhere", cfg.bucket);
        note_error(app, cfg, Some(msg.clone())).await;
        bail!(msg);
    }
    note_error(app, cfg, None).await;
    let receipt = Receipt {
        id: record.id.clone(),
        workspace_id: cfg.workspace_id.clone(),
        repo: n.repo.to_string(),
        number: n.number,
        bucket: cfg.bucket.clone(),
        path,
        session_id: n.session_id,
        bot_id: n.bot_id,
        agent: n.agent,
        body: n.text,
        reply_to: n.reply_to,
        suggestion_id: None,
        created_at: now_ms(),
    };
    save_receipt(app, &receipt).await?;
    Ok(receipt)
}

fn item_key(repo: &str, number: u64) -> String {
    format!("{}#{number}", repo.to_lowercase())
}

pub async fn save_receipt(app: &App, r: &Receipt) -> Result<()> {
    let (id, ws, key, json) = (r.id.clone(), r.workspace_id.clone(), item_key(&r.repo, r.number), serde_json::to_string(r)?);
    app.state_db.call(move |c| Ok(c.execute("INSERT INTO team_note(id,workspace,item,json) VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET json=excluded.json", rusqlite::params![id, ws, key, json])?)).await?;
    app.bus.publish("notes", "changed", json!({"repo": r.repo, "number": r.number, "team": true}));
    Ok(())
}

/// Home's receipts of an item in a workspace, oldest first.
pub async fn receipts(app: &App, workspace: &str, repo: &str, number: u64) -> Result<Vec<Receipt>> {
    let (ws, key) = (workspace.to_string(), item_key(repo, number));
    let mut out: Vec<Receipt> = app
        .state_db
        .call(move |c| {
            let mut q = c.prepare("SELECT json FROM team_note WHERE workspace=?1 AND item=?2")?;
            let rows = q.query_map([ws, key], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows.iter().filter_map(|j| serde_json::from_str(j).ok()).collect())
        })
        .await?;
    out.sort_by_key(|r| r.created_at);
    Ok(out)
}

/// The records of an item in the bucket, as read now, with the paths that did not pass validation.
pub struct ItemRecords {
    pub records: Vec<Record>,
    pub uploaded: std::collections::HashMap<String, String>,
    pub warnings: Vec<String>,
}

/// At most this many objects of one item are read.
const MAX_OBJECTS: usize = 300;

/// Reads every record of an item (all pages of the listing). An unreadable bucket is an error, never an empty list.
pub async fn read_item(app: &App, cfg: &TeamBucket, repo: &str, number: u64) -> Result<ItemRecords> {
    let prefix = protocol::item_prefix(repo, number);
    let mut files: Vec<(String, Option<String>, String)> = vec![];
    match dry_dir() {
        Some(dir) => {
            let folder = dir.join(&cfg.bucket).join(&prefix);
            if folder.is_dir() {
                for e in std::fs::read_dir(&folder)? {
                    let e = e?;
                    let name = e.file_name().to_string_lossy().into_owned();
                    files.push((format!("{prefix}{name}"), None, std::fs::read_to_string(e.path()).unwrap_or_default()));
                }
            }
        }
        None => {
            let base = endpoint();
            let mut url = Some(format!("{base}/api/buckets/{}/tree/{}?recursive=true", cfg.bucket, prefix.trim_end_matches('/')));
            let mut listed: Vec<(String, Option<String>)> = vec![];
            while let Some(u) = url.take() {
                ensure!(u.starts_with(&format!("{base}/")), "unexpected listing page address");
                let res = hub_get(app, &u).await?;
                match res.status().as_u16() {
                    200 => {}
                    // A prefix nothing was written to yet.
                    404 if listed.is_empty() => break,
                    s => bail!("Hugging Face answered {s} listing team bucket {}", cfg.bucket),
                }
                url = res.headers().get("link").and_then(|v| v.to_str().ok()).and_then(next_link);
                let page: Value = res.json().await.context("unexpected bucket listing")?;
                listed.extend(tree_files(&page));
                ensure!(listed.len() <= MAX_OBJECTS, "{repo}#{number} has more than {MAX_OBJECTS} team records");
            }
            for (path, uploaded) in listed {
                let res = hub_get(app, &format!("{base}/buckets/{}/resolve/{path}", cfg.bucket)).await?;
                ensure!(res.status().is_success(), "Hugging Face answered {} for {path}", res.status());
                files.push((path, uploaded, res.text().await?));
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = ItemRecords { records: vec![], uploaded: Default::default(), warnings: vec![] };
    for (path, uploaded, text) in files {
        match protocol::parse(&text, Some(&path)) {
            Ok(r) => {
                if let Some(u) = uploaded {
                    out.uploaded.insert(r.id.clone(), u);
                }
                out.records.push(r);
            }
            Err(e) => out.warnings.push(format!("{path}: {e}")),
        }
    }
    Ok(out)
}

/// A record as `launchpad notes` lists it.
pub fn readable(r: &Record) -> Value {
    use protocol::RecordData;
    let (body, reply_to) = match &r.data {
        RecordData::Note(n) => (Some(n.text.clone()), n.reply_to.clone()),
        RecordData::Suggest(s) => (s.team_context.clone(), s.supersedes.clone().or(s.note_id.clone())),
        _ => (None, None),
    };
    json!({
        "id": r.id,
        "team": true,
        "type": r.kind,
        "author": r.by.agent.clone().unwrap_or_else(|| r.by.hf.clone()),
        "by": r.by,
        "body": body,
        "data": r.data,
        "created_at": r.at,
        "reply_to": reply_to,
        "url": crate::notes::link(&r.item.repo, r.item.number, &r.id),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_ids_are_namespace_and_name() {
        for ok in ["alice/team-notes", "Example-Org/notes_v1.2"] {
            assert!(valid_bucket(ok), "{ok}");
        }
        for bad in ["notes", "a/b/c", "a/..", "/b", "a/", "a b/c", "a/b?x"] {
            assert!(!valid_bucket(bad), "{bad}");
        }
    }

    #[test]
    fn repositories_are_lowercase_once_and_required() {
        assert_eq!(normalize_repos(&["Example-Org/Repo".into(), " example-org/repo ".into(), "o/r".into()]).unwrap(), vec!["example-org/repo", "o/r"]);
        assert!(normalize_repos(&[" ".into()]).is_err());
        assert!(normalize_repos(&["not a repo".into()]).is_err());
        let cfg = TeamBucket { workspace_id: "w".into(), bucket: "a/b".into(), repos: vec!["o/r".into()], hf_account: "a".into(), github_login: "a".into(), connected_at: 0, checked_at: 0, error: None, dry_run: true };
        assert!(check_allowed(&cfg, "O/R").is_ok());
        assert!(check_allowed(&cfg, "o/other").unwrap_err().to_string().starts_with("not sent"));
    }

    #[test]
    fn agent_labels_name_the_tool_and_never_a_session() {
        assert_eq!(agent_label(Some("Reviewer")), "Reviewer (Launchpad)");
        assert_eq!(agent_label(None), "Launchpad agent (Launchpad)");
        assert_eq!(agent_label(Some(" \n")), "Launchpad agent (Launchpad)");
        assert!(agent_label(Some(&"x".repeat(300))).chars().count() <= 100);
    }

    #[test]
    fn listings_keep_files_and_follow_next_links() {
        let page = json!([{"type": "directory", "path": "v1/items/o/r/1"}, {"type": "file", "path": "v1/items/o/r/1/a.json", "uploadedAt": "2026-12-14T09:00:00.000Z"}]);
        assert_eq!(tree_files(&page), vec![("v1/items/o/r/1/a.json".to_string(), Some("2026-12-14T09:00:00.000Z".to_string()))]);
        assert_eq!(next_link("<https://huggingface.co/api/buckets/a/b/tree/x?cursor=2>; rel=\"next\""), Some("https://huggingface.co/api/buckets/a/b/tree/x?cursor=2".into()));
        assert_eq!(next_link("<https://x>; rel=\"prev\""), None);
    }
}
