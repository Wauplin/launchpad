//! `launchpad team …`: team notes without a Launchpad Home (`docs/team-notes.md#without-a-home`). Every command reads
//! and writes the team's private Hugging Face bucket directly, as the person running it: their own Hugging Face login
//! (`HF_TOKEN`, else `hf auth token`) gives the token and `by.hf`, and a local file pins the bucket, the allowed
//! repositories and their GitHub login (`team setup`). It never contacts Home. Records follow protocol v1
//! (`launchpad_github::team_protocol`, the same validator and reducer Home uses).
//!
//! Writes are journaled in a local outbox before the upload (`hf buckets cp`, which speaks Xet) and leave it once the
//! upload worked; `team retry` sends the same bytes again, and `--id` of an ID already written returns or resends that
//! very record. `team exec` runs a suggestion with the person's own `gh` login, only after a typed confirmation on a
//! terminal, with head checks; nothing else here writes to GitHub.
//!
//! `LAUNCHPAD_TEAM_NOTES_DIR` makes the folder `<dir>/<namespace>/<name>/` stand for the bucket (no call to the Hub),
//! like on Home: the dry run that checks use.
//!
//! Exit codes: 0 done, 2 invalid input, 3 denied or incomplete (no access, refused repository, sync or upload
//! failed: not sent), 4 blocked or stale (a moved head, a closed item, a suggestion that is not actionable), 5
//! uncertain (a GitHub write whose outcome is unknown: check GitHub, never repeat it blindly).

use std::collections::BTreeMap;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use launchpad_github::team::{next_link, tree_files, valid_bucket};
use launchpad_github::team_protocol::{self as protocol, Action, AckData, By, Item, Line, NoteData, Public, RawRecord, Record, RecordData, ResultData, SuggestData};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A failure with its exit code (see the module documentation).
#[derive(Debug)]
pub struct Exit(pub i32, pub String);
impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}
impl std::error::Error for Exit {}

const INVALID: i32 = 2;
const DENIED: i32 = 3;
const BLOCKED: i32 = 4;
const UNCERTAIN: i32 = 5;

fn exit<T>(code: i32, msg: impl Into<String>) -> Result<T> {
    Err(Exit(code, msg.into()).into())
}

#[derive(Subcommand, Debug)]
pub enum TeamCmd {
    /// Pin the team bucket, the repositories whose items take team notes and your GitHub login (checks that your
    /// Hugging Face login can read and write the private bucket). Run it once per machine.
    Setup {
        /// The bucket: `namespace/name` or its `https://huggingface.co/buckets/…` address.
        #[arg(long)]
        bucket: String,
        /// The repositories (`owner/name`, comma-separated or repeated).
        #[arg(long = "repo", required = true, value_delimiter = ',')]
        repos: Vec<String>,
        /// Your GitHub login (default: `gh api user`).
        #[arg(long)]
        github: Option<String>,
        /// Only with LAUNCHPAD_TEAM_NOTES_DIR (a local folder as the bucket): the Hugging Face account to sign as.
        #[arg(long, hide = true)]
        hf: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// The pinned settings, your Hugging Face account and the records waiting in the outbox.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Read one item's team timeline (every page of its listing, validated and reduced): notes, suggestions with
    /// their results, acknowledgments, warnings.
    Show {
        /// `owner/repo#123` or the item's GitHub URL.
        item: String,
        /// Accepted for symmetry: every read is fresh (the CLI keeps no cache).
        #[arg(long)]
        fresh: bool,
        #[arg(long)]
        json: bool,
    },
    /// The newest notes and suggestions of the allowed repositories, unread first (not acknowledged by you).
    Inbox {
        /// Only this repository.
        #[arg(long)]
        repo: Option<String>,
        #[arg(long, default_value_t = 40)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Add a team note (Markdown) to an item: visible to everyone who can read the bucket.
    Note {
        item: String,
        #[arg(long)]
        body_file: PathBuf,
        /// The note or suggestion it answers (full record ID).
        #[arg(long)]
        reply_to: Option<String>,
        /// Pull requests: the 40-character commit you inspected.
        #[arg(long)]
        head: Option<String>,
        #[command(flatten)]
        w: WriteArgs,
    },
    /// Propose a GitHub comment, review or action to the team (only a person posts it, on GitHub).
    Suggest {
        #[command(subcommand)]
        command: Box<SuggestCmd>,
    },
    /// Tell the team you saw these notes or suggestions (people only; it assigns nothing).
    Ack {
        item: String,
        /// The record IDs (comma-separated, 1 to 100).
        #[arg(long, value_delimiter = ',', required = true)]
        ids: Vec<String>,
        #[command(flatten)]
        w: WriteArgs,
    },
    /// Record one GitHub action of a suggestion that you did and checked (`public` or `action:0`, with its permalink).
    Result {
        item: String,
        #[arg(long)]
        suggestion: String,
        #[arg(long, value_parser = ["public", "action:0"])]
        step: String,
        /// The permalink of the posted comment or review, or the item's URL for a state change.
        #[arg(long)]
        url: String,
        #[command(flatten)]
        w: WriteArgs,
    },
    /// Send the outbox's records again (the same bytes and IDs): all of them, or one ID.
    Retry {
        id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Run a suggestion on GitHub with your own `gh` login, after showing it and a typed confirmation on a terminal
    /// (never automatic). Checks the item and the head first; records a result for each step done.
    Exec {
        /// The suggestion's ID (or its first 8 characters).
        id: String,
        /// `owner/repo#123`: where the suggestion is (default: searched in the allowed repositories' recent records).
        #[arg(long)]
        item: Option<String>,
        /// Show what would run, change nothing.
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum SuggestCmd {
    /// A comment (or a reply to one comment), optionally with one action (`--close`, `--reopen`, `--request-reviewers`).
    Comment(SuggestArgs),
    /// A pull request review at `--head` (`--event`, line comments, optionally `--merge` after an approval or
    /// `--request-reviewers`).
    Review(SuggestArgs),
    /// One action without text (`--close`, `--reopen`, `--request-reviewers`, `--ready-for-review`,
    /// `--convert-to-draft`, `--update-branch`, `--merge`, `--run-ci`).
    Action(SuggestArgs),
}

/// What every write takes.
#[derive(Args, Debug, Default)]
pub struct WriteArgs {
    /// The label of the agent writing for you, naming its tool (`Reviewer (Claude Code)`); absent when you write it.
    #[arg(long, env = "LAUNCHPAD_TEAM_AGENT")]
    pub agent: Option<String>,
    /// The record ID (a lowercase UUID v4): keep it to retry. A record already written with this ID is returned
    /// (or sent again, same bytes) instead of a new one.
    #[arg(long)]
    pub id: Option<String>,
    /// `pr` or `issue` (default: asked to GitHub with `gh`).
    #[arg(long, value_parser = ["pr", "issue"])]
    pub kind: Option<String>,
    /// Print the record and its path; send nothing.
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug, Default)]
pub struct SuggestArgs {
    pub item: String,
    /// The text that may reach GitHub (Markdown). Required for comments and reviews.
    #[arg(long)]
    pub body_file: Option<PathBuf>,
    /// Team-only Markdown: why you suggest it (never posted).
    #[arg(long)]
    pub team_context_file: Option<PathBuf>,
    /// Pull requests: the 40-character commit you inspected (required on pull requests).
    #[arg(long)]
    pub head: Option<String>,
    /// Reviews: comment, approve or request-changes.
    #[arg(long, default_value = "comment", value_parser = ["comment", "approve", "request-changes"])]
    pub event: String,
    /// Reviews: a JSON array of line comments `{"path", "line", "side": "RIGHT"|"LEFT", "start_line"?, "body"}`
    /// (a body may hold a ```suggestion block).
    #[arg(long)]
    pub comments_file: Option<PathBuf>,
    /// Comments: the comment it answers, `issuecomment-<n>`, `discussion_r<n>` or its URL.
    #[arg(long)]
    pub reply_to: Option<String>,
    /// The note this suggestion belongs to.
    #[arg(long)]
    pub note_id: Option<String>,
    /// An earlier suggestion of yours (same account and agent) that this one revises.
    #[arg(long)]
    pub supersedes: Option<String>,
    /// Close the item (an issue may take `completed` or `not-planned`).
    #[arg(long, num_args = 0..=1, value_name = "REASON", value_parser = ["completed", "not-planned"])]
    pub close: Option<Option<String>>,
    #[arg(long)]
    pub reopen: bool,
    /// Pull requests: request reviews (`login` or `org/team`, comma-separated).
    #[arg(long, value_delimiter = ',')]
    pub request_reviewers: Vec<String>,
    #[arg(long)]
    pub ready_for_review: bool,
    #[arg(long)]
    pub convert_to_draft: bool,
    #[arg(long)]
    pub update_branch: bool,
    /// Pull requests: merge at `--head` (alone, or after an approving review).
    #[arg(long, value_parser = ["squash", "merge", "rebase"])]
    pub merge: Option<String>,
    /// Pull requests: approve the waiting GitHub Actions runs (alone; a person does it in GitHub's UI).
    #[arg(long)]
    pub run_ci: bool,
    #[command(flatten)]
    pub w: WriteArgs,
}

// Settings.

/// The pinned settings (`team setup`): never read from the bucket.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub bucket: String,
    pub repos: Vec<String>,
    pub hf: String,
    pub github: String,
    pub checked_at: String,
}

/// The folder of the settings and the outbox: `LAUNCHPAD_TEAM_HOME`, else `$XDG_CONFIG_HOME/launchpad-team`, else
/// `~/.config/launchpad-team`.
fn home() -> Result<PathBuf> {
    if let Some(d) = std::env::var_os("LAUNCHPAD_TEAM_HOME").filter(|v| !v.is_empty()) {
        return Ok(d.into());
    }
    if let Some(d) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(d).join("launchpad-team"));
    }
    let h = std::env::var_os("HOME").filter(|v| !v.is_empty()).context("HOME is not set")?;
    Ok(PathBuf::from(h).join(".config/launchpad-team"))
}

fn load_config() -> Result<Config> {
    let file = home()?.join("config.json");
    match std::fs::read_to_string(&file) {
        Ok(t) => serde_json::from_str(&t).with_context(|| format!("{} is unreadable: run `launchpad team setup` again", file.display())),
        Err(_) => exit(DENIED, "no team bucket is set up on this machine: run `launchpad team setup --bucket <namespace/name> --repo <owner/name>`"),
    }
}

fn dry_dir() -> Option<PathBuf> {
    std::env::var_os("LAUNCHPAD_TEAM_NOTES_DIR").filter(|v| !v.is_empty()).map(Into::into)
}

// Items.

/// Pure: `owner/repo#123`, `owner/repo/123` or a github.com issue or pull request URL.
pub fn parse_item(s: &str) -> Option<(String, u64)> {
    let s = s.trim();
    let rest = s.strip_prefix("https://github.com/").or_else(|| s.strip_prefix("http://github.com/")).or_else(|| s.strip_prefix("github.com/"));
    let (repo, number) = match rest {
        Some(r) => {
            let r = r.split(['#', '?']).next().unwrap_or(r);
            let parts: Vec<&str> = r.split('/').collect();
            if parts.len() < 4 || !matches!(parts[2], "pull" | "issues") {
                return None;
            }
            (format!("{}/{}", parts[0], parts[1]), parts[3])
        }
        None => {
            let (repo, n) = s.rsplit_once('#').or_else(|| s.rsplit_once('/').filter(|(r, _)| r.contains('/')))?;
            (repo.to_string(), n)
        }
    };
    let n: u64 = number.parse().ok().filter(|n| *n > 0)?;
    launchpad_github::items::validate(&repo).ok()?;
    Some((repo, n))
}

fn item_arg(cfg: &Config, s: &str) -> Result<(String, u64)> {
    let Some((repo, number)) = parse_item(s) else { return exit(INVALID, format!("{s} is not an item: write owner/repo#123 or its GitHub URL")) };
    if !cfg.repos.iter().any(|r| r.eq_ignore_ascii_case(&repo)) {
        return exit(DENIED, format!("not sent: {repo} is not one of the team bucket's repositories ({}); run `launchpad team setup` to change them", cfg.repos.join(", ")));
    }
    Ok((repo, number))
}

fn item_url(repo: &str, number: u64, pr: bool) -> String {
    format!("https://github.com/{repo}/{}/{number}", if pr { "pull" } else { "issues" })
}

// Hugging Face.

fn endpoint() -> String {
    std::env::var("HF_ENDPOINT").unwrap_or_else(|_| "https://huggingface.co".into()).trim_end_matches('/').to_string()
}

static HTTP: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).user_agent("launchpad-team-cli").build().expect("HTTP client"));
static TOKEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Your Hugging Face token: `HF_TOKEN`, else `hf auth token` (the `hf` CLI's login).
fn token() -> Result<String> {
    if let Some(t) = TOKEN.get() {
        return Ok(t.clone());
    }
    let t = match std::env::var("HF_TOKEN").ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
        Some(t) => t,
        None => {
            let out = std::process::Command::new("hf").args(["auth", "token"]).output();
            match out {
                Ok(o) if o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty() => String::from_utf8_lossy(&o.stdout).trim().lines().last().unwrap_or_default().trim().to_string(),
                _ => return exit(DENIED, "no Hugging Face login: run `hf auth login` (or set HF_TOKEN)"),
            }
        }
    };
    Ok(TOKEN.get_or_init(|| t).clone())
}

async fn hub_get(url: &str) -> Result<reqwest::Response> {
    match HTTP.get(url).bearer_auth(token()?).send().await {
        Ok(r) => Ok(r),
        Err(e) => exit(DENIED, format!("could not reach Hugging Face: {e}")),
    }
}

/// Your Hugging Face account (`by.hf`).
async fn whoami(cfg: Option<&Config>) -> Result<String> {
    if dry_dir().is_some() {
        return cfg.map(|c| c.hf.clone()).context("no account");
    }
    let res = hub_get(&format!("{}/api/whoami-v2", endpoint())).await?;
    if !res.status().is_success() {
        return exit(DENIED, format!("Hugging Face refused your login ({}): run `hf auth login`", res.status()));
    }
    let me: Value = res.json().await.context("unexpected Hugging Face account")?;
    let name = me["name"].as_str().unwrap_or_default().to_string();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) {
        return exit(DENIED, format!("Hugging Face sent an account name team notes cannot use: {name}"));
    }
    Ok(name)
}

/// Read and write access to the private bucket (its info, then a Xet write token: nothing changes).
async fn check_access(bucket: &str) -> Result<()> {
    if let Some(dir) = dry_dir() {
        return if dir.join(bucket).is_dir() { Ok(()) } else { exit(DENIED, format!("{} does not exist (LAUNCHPAD_TEAM_NOTES_DIR)", dir.join(bucket).display())) };
    }
    let base = endpoint();
    let info = hub_get(&format!("{base}/api/buckets/{bucket}")).await?;
    match info.status().as_u16() {
        200 => {}
        401 | 403 | 404 => return exit(DENIED, format!("your Hugging Face login cannot read bucket {bucket} (or it does not exist): ask a member of its organization for access")),
        s => return exit(DENIED, format!("Hugging Face answered {s} for bucket {bucket}")),
    }
    let info: Value = info.json().await.context("unexpected bucket information")?;
    if info["private"].as_bool() != Some(true) {
        return exit(DENIED, format!("bucket {bucket} is public: team notes need a private bucket, since everyone who can read it reads every note"));
    }
    let write = hub_get(&format!("{base}/api/buckets/{bucket}/xet-write-token")).await?;
    if !write.status().is_success() {
        return exit(DENIED, format!("your Hugging Face login can read bucket {bucket} but not write it ({}): ask for write access", write.status()));
    }
    Ok(())
}

/// One listed object: its path, upload time and content hash.
type Listed = (String, Option<String>, Option<String>);

/// Every object under `prefix` (every page of the listing; an unfinished listing is an error, never an absence).
async fn list(bucket: &str, prefix: &str) -> Result<Vec<Listed>> {
    if let Some(dir) = dry_dir() {
        let root = dir.join(bucket);
        let mut out = vec![];
        fn walk(root: &Path, dir: &Path, out: &mut Vec<Listed>) -> std::io::Result<()> {
            if !dir.is_dir() {
                return Ok(());
            }
            for e in std::fs::read_dir(dir)? {
                let p = e?.path();
                if p.is_dir() {
                    walk(root, &p, out)?;
                } else if let Ok(rel) = p.strip_prefix(root) {
                    out.push((rel.to_string_lossy().replace('\\', "/"), None, None));
                }
            }
            Ok(())
        }
        walk(&root, &root.join(prefix), &mut out)?;
        out.sort();
        return Ok(out);
    }
    let base = endpoint();
    let mut url = Some(format!("{base}/api/buckets/{bucket}/tree/{}?recursive=true", prefix.trim_end_matches('/')));
    let mut out: Vec<Listed> = vec![];
    while let Some(u) = url.take() {
        if !u.starts_with(&format!("{base}/")) {
            return exit(DENIED, "unexpected listing page address");
        }
        let res = hub_get(&u).await?;
        match res.status().as_u16() {
            200 => {}
            404 if out.is_empty() => break,
            s => return exit(DENIED, format!("Hugging Face answered {s} listing team bucket {bucket}: the read is incomplete")),
        }
        url = res.headers().get("link").and_then(|v| v.to_str().ok()).and_then(next_link);
        let page: Value = res.json().await.context("unexpected bucket listing")?;
        let hashes: BTreeMap<String, String> = page.as_array().into_iter().flatten().filter_map(|e| Some((e["path"].as_str()?.to_string(), e["xetHash"].as_str()?.to_string()))).collect();
        out.extend(tree_files(&page).into_iter().map(|(p, up)| {
            let h = hashes.get(&p).cloned();
            (p, up, h)
        }));
    }
    Ok(out)
}

async fn read_object(bucket: &str, path: &str) -> Result<Option<String>> {
    if let Some(dir) = dry_dir() {
        return Ok(std::fs::read_to_string(dir.join(bucket).join(path)).ok());
    }
    let res = hub_get(&format!("{}/buckets/{bucket}/resolve/{path}", endpoint())).await?;
    match res.status().as_u16() {
        200 => Ok(Some(res.text().await?)),
        404 => Ok(None),
        s => exit(DENIED, format!("Hugging Face answered {s} for {path}")),
    }
}

/// Reads every record of an item, at most four objects at a time.
async fn read_item(cfg: &Config, repo: &str, number: u64) -> Result<Vec<RawRecord>> {
    let listed = list(&cfg.bucket, &protocol::item_prefix(repo, number)).await?;
    let mut out = vec![];
    for chunk in listed.chunks(4) {
        let tasks: Vec<_> = chunk.iter().map(|(p, _, _)| {
            let (bucket, path) = (cfg.bucket.clone(), p.clone());
            tokio::spawn(async move { read_object(&bucket, &path).await })
        }).collect();
        for ((path, uploaded_at, hash), task) in chunk.iter().zip(tasks) {
            let Some(text) = task.await?? else { return exit(DENIED, format!("{path} was listed but could not be read: the read is incomplete")) };
            out.push(RawRecord { path: path.clone(), text, uploaded_at: uploaded_at.clone(), hash: hash.clone() });
        }
    }
    Ok(out)
}

/// Uploads one record unless the bucket already holds these very bytes; refuses to overwrite other bytes.
async fn upload(cfg: &Config, path: &str, text: &str) -> Result<()> {
    if let Some(existing) = read_object(&cfg.bucket, path).await? {
        if existing == text {
            return Ok(());
        }
        return exit(DENIED, format!("{path} already holds another record: nothing was overwritten"));
    }
    if let Some(dir) = dry_dir() {
        let file = dir.join(&cfg.bucket).join(path);
        std::fs::create_dir_all(file.parent().context("record path")?)?;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&file).with_context(|| format!("write {}", file.display()))?;
        f.write_all(text.as_bytes())?;
        return Ok(());
    }
    let mut child = std::process::Command::new("hf")
        .args(["buckets", "cp", "-", &format!("hf://buckets/{}/{path}", cfg.bucket), "--quiet"])
        .env("HF_TOKEN", token()?)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| Exit(DENIED, format!("could not run `hf` ({e}): install the Hugging Face CLI (https://huggingface.co/docs/huggingface_hub/guides/cli)")))?;
    child.stdin.take().context("hf stdin")?.write_all(text.as_bytes())?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return exit(DENIED, format!("hf buckets cp failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

// The outbox.

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Journaled {
    bucket: String,
    path: String,
    text: String,
    error: Option<String>,
}

fn journal_dir(which: &str) -> Result<PathBuf> {
    let d = home()?.join(which);
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

fn journaled(id: &str) -> Result<Option<(&'static str, Journaled)>> {
    for which in ["outbox", "sent"] {
        let f = journal_dir(which)?.join(format!("{id}.json"));
        if let Ok(t) = std::fs::read_to_string(&f) {
            return Ok(Some((which, serde_json::from_str(&t)?)));
        }
    }
    Ok(None)
}

fn save_journal(which: &str, id: &str, j: &Journaled) -> Result<()> {
    std::fs::write(journal_dir(which)?.join(format!("{id}.json")), serde_json::to_string_pretty(j)?)?;
    Ok(())
}

/// Sends a journaled record; on success it moves from the outbox to the sent log.
async fn deliver(cfg: &Config, id: &str, mut j: Journaled) -> Result<()> {
    match upload(cfg, &j.path, &j.text).await {
        Ok(()) => {
            save_journal("sent", id, &Journaled { error: None, ..j })?;
            let _ = std::fs::remove_file(journal_dir("outbox")?.join(format!("{id}.json")));
            Ok(())
        }
        Err(e) => {
            j.error = Some(format!("{e:#}"));
            save_journal("outbox", id, &j)?;
            exit(DENIED, format!("not sent to {}: {e:#}. It waits in the outbox: `launchpad team retry {id}` sends the same bytes again", cfg.bucket))
        }
    }
}

// GitHub, through the person's own `gh`.

fn gh(args: &[&str], input: Option<&Value>) -> Result<std::result::Result<Value, String>> {
    let mut cmd = std::process::Command::new("gh");
    cmd.args(args).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    if input.is_some() {
        cmd.arg("--input").arg("-").stdin(std::process::Stdio::piped());
    }
    let mut child = cmd.spawn().map_err(|e| Exit(DENIED, format!("could not run `gh` ({e}): install the GitHub CLI and run `gh auth login`, or pass --kind")))?;
    if let Some(v) = input {
        child.stdin.take().context("gh stdin")?.write_all(v.to_string().as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Ok(Err(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(Ok(if text.trim().is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::String(text.trim().to_string())) }))
}

fn gh_read(path: &str) -> Result<Value> {
    match gh(&["api", path], None)? {
        Ok(v) => Ok(v),
        Err(e) => exit(DENIED, format!("GitHub refused {path}: {e}")),
    }
}

fn gh_login() -> Result<String> {
    Ok(gh_read("user")?["login"].as_str().unwrap_or_default().to_string())
}

/// Whether the item is a pull request: `--kind`, else GitHub.
fn kind_of(repo: &str, number: u64, kind: Option<&str>) -> Result<bool> {
    match kind {
        Some(k) => Ok(k == "pr"),
        None => Ok(gh_read(&format!("repos/{repo}/issues/{number}"))?["pull_request"].is_object()),
    }
}

// Reading.

#[derive(Serialize)]
struct Shown {
    v: u64,
    item: Value,
    bucket: String,
    me: Value,
    events: Vec<Value>,
    state: Value,
    warnings: Vec<protocol::Warning>,
    complete: bool,
}

fn event_json(e: &protocol::Entry, me: &str, seen: &[String]) -> Value {
    let r = &e.record;
    let results: Vec<Value> = e.results.iter().filter_map(|x| match &x.data { RecordData::Result(d) => Some(json!({"step": d.step, "url": d.url, "by": x.by, "at": x.at})), _ => None }).collect();
    let mine = r.by.hf == me && r.by.agent.is_none();
    json!({"id": r.id, "type": r.kind, "at": r.at, "by": r.by, "data": r.data, "path": e.path, "uploaded_at": e.uploaded_at, "pending": e.pending, "revised_by": e.revised_by, "results": results, "unread": !mine && !seen.contains(&r.id)})
}

async fn show(cfg: &Config, repo: &str, number: u64) -> Result<(Shown, protocol::ItemState)> {
    let raw = read_item(cfg, repo, number).await?;
    let state = protocol::reduce(&raw, repo, number, &BTreeMap::new());
    let seen = state.seen.get(&cfg.hf).cloned().unwrap_or_default();
    let events = state.entries.iter().map(|e| event_json(e, &cfg.hf, &seen)).collect();
    let shown = Shown {
        v: 1,
        item: json!({"repo": repo, "number": number}),
        bucket: cfg.bucket.clone(),
        me: json!({"hf": cfg.hf, "github": cfg.github}),
        events,
        state: json!({"seen": state.seen, "pending": state.pending, "quarantined": state.quarantined}),
        warnings: state.warnings.clone(),
        complete: true,
    };
    Ok((shown, state))
}

fn print_show(s: &Shown) {
    println!("{} · team bucket {} · {} record(s)", s.item["repo"].as_str().unwrap_or_default().to_string() + "#" + &s.item["number"].to_string(), s.bucket, s.events.len());
    for e in &s.events {
        let by = &e["by"];
        let who = match by["agent"].as_str() {
            Some(a) => format!("{a} for {}", by["github"].as_str().unwrap_or_default()),
            None => by["github"].as_str().unwrap_or_default().to_string(),
        };
        let flags = [(e["unread"] == true, "new"), (e["pending"] == true, "waiting for its target")].iter().filter(|x| x.0).map(|x| x.1).collect::<Vec<_>>().join(", ");
        println!("\n— {} {} by {} at {}{}", e["type"].as_str().unwrap_or_default(), e["id"].as_str().unwrap_or_default(), who, e["at"].as_str().unwrap_or_default(), if flags.is_empty() { String::new() } else { format!(" ({flags})") });
        let d = &e["data"];
        if let Some(t) = d["text"].as_str() {
            println!("{t}");
        }
        if let Some(t) = d["teamContext"].as_str() {
            println!("Team context: {t}");
        }
        if let Some(p) = d.get("public").filter(|p| p.is_object()) {
            println!("Public {}{}: {}", p["kind"].as_str().unwrap_or_default(), p["event"].as_str().map(|e| format!(" ({e})")).unwrap_or_default(), p["body"].as_str().unwrap_or_default());
            for l in p["lines"].as_array().into_iter().flatten() {
                println!("  {}:{} {}: {}", l["path"].as_str().unwrap_or_default(), l["line"], l["side"].as_str().unwrap_or_default(), l["body"].as_str().unwrap_or_default());
            }
        }
        for a in d["actions"].as_array().into_iter().flatten() {
            println!("Action: {a}");
        }
        for r in e["results"].as_array().into_iter().flatten() {
            println!("Done ({}) by {}: {}", r["step"].as_str().unwrap_or_default(), r["by"]["github"].as_str().unwrap_or_default(), r["url"].as_str().unwrap_or_default());
        }
    }
    for w in &s.warnings {
        println!("\nWarning ({}): {}{}", w.code, w.message, w.path.as_ref().map(|p| format!(" [{p}]")).unwrap_or_default());
    }
}

async fn inbox(cfg: &Config, repo: Option<&str>, limit: usize) -> Result<Value> {
    let prefix = match repo {
        Some(r) => format!("v1/items/{}/", r.to_lowercase()),
        None => "v1/items/".to_string(),
    };
    let listed = list(&cfg.bucket, &prefix).await?;
    let mut acked: Vec<String> = vec![];
    let mut shown: Vec<(String, Option<String>)> = vec![];
    for (path, up, _) in &listed {
        let Some(p) = parse_path(path) else { continue };
        if !cfg.repos.contains(&p.repo) {
            continue;
        }
        if p.kind == "ack" && p.hf == cfg.hf {
            if let Some(t) = read_object(&cfg.bucket, path).await?
                && let Ok(r) = protocol::parse(&t, Some(path))
                && let RecordData::Ack(a) = r.data
                && r.by.agent.is_none()
            {
                acked.extend(a.ids);
            }
        } else if matches!(p.kind.as_str(), "note" | "suggest") {
            shown.push((path.clone(), up.clone()));
        }
    }
    shown.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    let mut out = vec![];
    for (path, up) in shown.into_iter().take(limit.max(1) * 2) {
        let Some(t) = read_object(&cfg.bucket, &path).await? else { continue };
        let Ok(r) = protocol::parse(&t, Some(&path)) else { continue };
        let mine = r.by.hf == cfg.hf && r.by.agent.is_none();
        let excerpt: String = match &r.data {
            RecordData::Note(n) => n.text.clone(),
            RecordData::Suggest(s) => s.public.as_ref().map(|p| match p { Public::Comment { body, .. } | Public::Review { body, .. } => body.clone() }).or(s.team_context.clone()).unwrap_or_else(|| format!("{} action", s.actions.len())),
            _ => String::new(),
        };
        out.push(json!({"item": format!("{}#{}", r.item.repo, r.item.number), "id": r.id, "type": r.kind, "at": r.at, "uploaded_at": up, "by": r.by, "excerpt": excerpt.chars().take(200).collect::<String>(), "unread": !mine && !acked.contains(&r.id), "url": format!("{}#lp-note-{}", item_url(&r.item.repo, r.item.number, r.item.kind == "pr"), r.id)}));
    }
    out.sort_by_key(|e| e["unread"] != true);
    out.truncate(limit);
    let unread = out.iter().filter(|e| e["unread"] == true).count();
    Ok(json!({"bucket": cfg.bucket, "entries": out, "unread": unread, "complete": true}))
}

struct PathParts {
    repo: String,
    hf: String,
    kind: String,
}

/// Pure: the parts of a record path (`v1/items/{owner}/{repo}/{number}/{at}.{hf}.{type}.{id}.json`).
fn parse_path(path: &str) -> Option<PathParts> {
    let rest = path.strip_prefix("v1/items/")?;
    let parts: Vec<&str> = rest.split('/').collect();
    let [owner, repo, _number, file] = parts.as_slice() else { return None };
    let name: Vec<&str> = file.strip_suffix(".json")?.split('.').collect();
    let [_, hf, kind, _] = name.as_slice() else { return None };
    Some(PathParts { repo: format!("{owner}/{repo}"), hf: hf.to_string(), kind: kind.to_string() })
}

// Writing.

/// Builds, journals and uploads one record (or prints it with `--dry-run`). With `--id` of a record already written,
/// returns that record: sent again from the outbox when it waits there, refused when the content differs.
async fn write(cfg: &Config, repo: &str, number: u64, pr: bool, data: RecordData, w: &WriteArgs) -> Result<()> {
    let label = w.agent.as_deref().map(str::trim).filter(|a| !a.is_empty()).map(str::to_string);
    let by = By { hf: cfg.hf.clone(), github: cfg.github.clone(), agent: label };
    let item = Item { repo: repo.to_string(), number, kind: if pr { "pr" } else { "issue" }.into() };
    if let Some(id) = &w.id
        && let Some((where_, j)) = journaled(id)?
    {
        let old = protocol::parse(&j.text, Some(&j.path)).context("journaled record")?;
        if old.by != by || old.item != item || old.data != data || j.bucket != cfg.bucket {
            return exit(INVALID, format!("ID {id} was already used for another record: use a fresh ID for new content"));
        }
        if w.dry_run {
            return report(&old, &j.path, cfg, w, "dry run (already written)");
        }
        if where_ == "outbox" {
            deliver(cfg, id, j.clone()).await?;
        }
        return report(&old, &j.path, cfg, w, "sent");
    }
    let record = match protocol::new_record(by, item, data, launchpad_core::util::now_ms(), w.id.clone()) {
        Ok(r) => r,
        Err(e) => return exit(INVALID, format!("not sent: {e}")),
    };
    let path = protocol::path_of(&record);
    if w.dry_run {
        return report(&record, &path, cfg, w, "dry run: nothing sent");
    }
    check_access(&cfg.bucket).await?;
    let j = Journaled { bucket: cfg.bucket.clone(), path: path.clone(), text: protocol::canonical(&record), error: Some("sending".into()) };
    save_journal("outbox", &record.id, &j)?;
    deliver(cfg, &record.id, j).await?;
    report(&record, &path, cfg, w, "sent")
}

fn report(r: &Record, path: &str, cfg: &Config, w: &WriteArgs, status: &str) -> Result<()> {
    let url = format!("{}#lp-note-{}", item_url(&r.item.repo, r.item.number, r.item.kind == "pr"), r.id);
    if w.json {
        println!("{}", json!({"status": status, "id": r.id, "type": r.kind, "bucket": cfg.bucket, "path": path, "url": url, "visible_to": "every member of the team bucket", "record": r}));
    } else {
        println!("{status}: {} {} in {} ({path})", r.kind, r.id, cfg.bucket);
        if w.dry_run {
            print!("{}", protocol::canonical(r));
        }
    }
    Ok(())
}

fn read_file(p: &Path) -> Result<String> {
    std::fs::read_to_string(p).map_err(|e| Exit(INVALID, format!("cannot read {}: {e}", p.display())).into())
}

fn head_arg(head: Option<&str>, pr: bool) -> Result<Option<String>> {
    let h = head.map(|h| h.trim().to_ascii_lowercase()).filter(|h| !h.is_empty());
    match (&h, pr) {
        (Some(_), false) => exit(INVALID, "--head is only for pull requests"),
        (Some(x), true) if x.len() != 40 || !x.bytes().all(|b| b.is_ascii_hexdigit()) => exit(INVALID, "--head is the 40-character commit you inspected"),
        _ => Ok(h),
    }
}

/// Pure: `issuecomment-<n>` or `discussion_r<n>` of a `--reply-to` (an anchor or a comment URL).
pub fn reply_anchor(raw: &str) -> Option<String> {
    let s = raw.trim();
    let anchor = s.rsplit_once('#').map_or(s, |(_, a)| a);
    let num = |r: &str| !r.is_empty() && !r.starts_with('0') && r.bytes().all(|c| c.is_ascii_digit());
    (anchor.strip_prefix("issuecomment-").is_some_and(num) || anchor.strip_prefix("discussion_r").is_some_and(num)).then(|| anchor.to_string())
}

/// Pure: the protocol's suggestion data of `team suggest` flags (the protocol's validator checks the combination).
pub fn suggest_data(which: &str, a: &SuggestArgs, body: Option<String>, team_context: Option<String>, lines: Vec<Line>, head: Option<String>, pr: bool) -> Result<SuggestData> {
    let mut actions = vec![];
    if let Some(reason) = &a.close {
        actions.push(Action::Close { reason: reason.clone().filter(|_| !pr) });
    }
    if a.reopen {
        actions.push(Action::Reopen);
    }
    if !a.request_reviewers.is_empty() {
        let (mut users, mut teams) = (vec![], vec![]);
        for r in a.request_reviewers.iter().map(|r| r.trim().trim_start_matches('@')).filter(|r| !r.is_empty()) {
            if r.contains('/') { teams.push(r.to_string()) } else { users.push(r.to_string()) }
        }
        actions.push(Action::Reviewers { users, teams });
    }
    if a.ready_for_review {
        actions.push(Action::Ready);
    }
    if a.convert_to_draft {
        actions.push(Action::Draft);
    }
    if a.update_branch {
        actions.push(Action::Update);
    }
    if let Some(m) = &a.merge {
        actions.push(Action::Merge { method: m.clone() });
    }
    if a.run_ci {
        actions.push(Action::Ci);
    }
    let public = match which {
        "comment" => {
            let Some(body) = body else { return exit(INVALID, "a suggested comment needs --body-file") };
            let reply_to = match &a.reply_to {
                Some(r) => Some(reply_anchor(r).ok_or_else(|| Exit(INVALID, "--reply-to is issuecomment-<n>, discussion_r<n> or the comment's URL".into()))?),
                None => None,
            };
            Some(Public::Comment { body, reply_to })
        }
        "review" => {
            let event = match a.event.as_str() {
                "approve" => "APPROVE",
                "request-changes" => "REQUEST_CHANGES",
                _ => "COMMENT",
            };
            Some(Public::Review { event: event.into(), body: body.unwrap_or_default(), lines })
        }
        _ => {
            if body.is_some() {
                return exit(INVALID, "an action has no text: use `team suggest comment` for a comment");
            }
            None
        }
    };
    if which != "review" && a.comments_file.is_some() {
        return exit(INVALID, "--comments-file is for reviews");
    }
    if which != "comment" && a.reply_to.is_some() {
        return exit(INVALID, "--reply-to is for comments");
    }
    if actions.len() > 1 {
        return exit(INVALID, "a team suggestion carries at most one action (protocol v1): suggest the others separately");
    }
    Ok(SuggestData { team_context, note_id: a.note_id.clone(), supersedes: a.supersedes.clone(), head, public, actions })
}

/// Pure: review line comments of `--comments-file` (`start_line` or `startLine`; `side` RIGHT by default).
pub fn parse_lines(v: &Value) -> Result<Vec<Line>> {
    let Some(list) = v.as_array() else { return exit(INVALID, "--comments-file holds a JSON array of line comments") };
    list.iter()
        .map(|c| {
            let path = c["path"].as_str().unwrap_or_default().to_string();
            let line = c["line"].as_u64().unwrap_or(0);
            let body = c["body"].as_str().unwrap_or_default().to_string();
            let side = c["side"].as_str().unwrap_or("RIGHT").to_uppercase();
            let start_line = c.get("start_line").or_else(|| c.get("startLine")).and_then(Value::as_u64);
            if path.is_empty() || line == 0 || body.trim().is_empty() {
                return exit(INVALID, "each line comment needs path, line and body");
            }
            Ok(Line { path, line, side, body, start_line: start_line.filter(|s| *s != line) })
        })
        .collect()
}

/// A reference must name a record of the item, of the right type (and of the same principal for a revision).
fn check_ref(state: &protocol::ItemState, id: &str, want: &[&str], principal: Option<(&str, Option<&str>)>) -> Result<()> {
    let found = state.entries.iter().find(|e| e.record.id == id);
    match found {
        Some(e) if want.contains(&e.record.kind.as_str()) => {
            if let Some((hf, agent)) = principal
                && (e.record.by.hf != hf || e.record.by.agent.as_deref() != agent)
            {
                return exit(INVALID, format!("not sent: {id} is someone else's suggestion: --supersedes revises only your own (same account and agent)"));
            }
            Ok(())
        }
        _ => exit(INVALID, format!("not sent: no {} {id} on this item in the team bucket", want.join(" or "))),
    }
}

// Exec.

/// Pure: the GitHub request of a suggestion's public step: (method, API path, body).
pub fn public_request(repo: &str, number: u64, p: &Public, head: Option<&str>) -> (String, String, Value) {
    match p {
        Public::Comment { body, reply_to: Some(r) } if r.starts_with("discussion_r") => ("POST".into(), format!("repos/{repo}/pulls/{number}/comments/{}/replies", r.trim_start_matches("discussion_r")), json!({"body": body})),
        Public::Comment { body, reply_to } => {
            let text = match reply_to {
                Some(r) => format!("> In reply to https://github.com/{repo}/issues/{number}#{r}\n\n{body}"),
                None => body.clone(),
            };
            ("POST".into(), format!("repos/{repo}/issues/{number}/comments"), json!({"body": text}))
        }
        Public::Review { event, body, lines } => {
            let comments: Vec<Value> = lines
                .iter()
                .map(|l| {
                    let mut c = json!({"path": l.path, "line": l.line, "side": l.side, "body": l.body});
                    if let Some(s) = l.start_line {
                        c["start_line"] = json!(s);
                        c["start_side"] = json!(l.side);
                    }
                    c
                })
                .collect();
            ("POST".into(), format!("repos/{repo}/pulls/{number}/reviews"), json!({"commit_id": head, "event": event, "body": body, "comments": comments}))
        }
    }
}

/// Pure: the GitHub request of an action (None: done another way, `gh pr ready`, or never by exec: CI runs).
pub fn action_request(repo: &str, number: u64, a: &Action, head: Option<&str>) -> Option<(String, String, Value)> {
    Some(match a {
        Action::Close { reason } => {
            let mut b = json!({"state": "closed"});
            if let Some(r) = reason {
                b["state_reason"] = json!(r.replace('-', "_"));
            }
            ("PATCH".into(), format!("repos/{repo}/issues/{number}"), b)
        }
        Action::Reopen => ("PATCH".into(), format!("repos/{repo}/issues/{number}"), json!({"state": "open"})),
        Action::Reviewers { users, teams } => ("POST".into(), format!("repos/{repo}/pulls/{number}/requested_reviewers"), json!({"reviewers": users, "team_reviewers": teams.iter().map(|t| t.split_once('/').map_or(t.as_str(), |x| x.1)).collect::<Vec<_>>()})),
        Action::Update => ("PUT".into(), format!("repos/{repo}/pulls/{number}/update-branch"), json!({"expected_head_sha": head})),
        Action::Merge { method } => ("PUT".into(), format!("repos/{repo}/pulls/{number}/merge"), json!({"sha": head, "merge_method": method})),
        Action::Ready | Action::Draft | Action::Ci => return None,
    })
}

fn describe(a: &Action, pr: bool) -> String {
    match a {
        Action::Close { reason: Some(r) } => format!("close as {}", r.replace('-', " ")),
        Action::Close { reason: None } => (if pr { "close without merging" } else { "close" }).into(),
        Action::Reopen => "reopen".into(),
        Action::Reviewers { users, teams } => format!("request reviews from {}", users.iter().chain(teams).cloned().collect::<Vec<_>>().join(", ")),
        Action::Ready => "mark ready for review".into(),
        Action::Draft => "convert to draft".into(),
        Action::Update => "update the branch".into(),
        Action::Merge { method } => format!("merge ({method})"),
        Action::Ci => "approve the waiting CI runs".into(),
    }
}

/// Pure: whether a failed `gh` call surely changed nothing (GitHub answered with a client error).
fn refused(stderr: &str) -> bool {
    stderr.contains("HTTP 4")
}

async fn exec(cfg: &Config, id: &str, item: Option<&str>, dry_run: bool, json_out: bool) -> Result<()> {
    // Find the suggestion: in the given item, else in the recent records of the allowed repositories.
    let (repo, number) = match item {
        Some(s) => item_arg(cfg, s)?,
        None => {
            let listed = list(&cfg.bucket, "v1/items/").await?;
            let found = listed.iter().find(|(p, _, _)| p.split('/').next_back().is_some_and(|f| f.split('.').nth(3).is_some_and(|i| i.starts_with(id)) && f.contains(".suggest.")));
            let Some((p, _, _)) = found else { return exit(INVALID, format!("no suggestion {id} in team bucket {}: pass --item owner/repo#n", cfg.bucket)) };
            let parts: Vec<&str> = p.split('/').collect();
            item_arg(cfg, &format!("{}/{}#{}", parts[2], parts[3], parts[4]))?
        }
    };
    let (_, state) = show(cfg, &repo, number).await?;
    let matches: Vec<&protocol::Entry> = state.entries.iter().filter(|e| e.record.id == id || (id.len() >= 8 && e.record.id.starts_with(id))).collect();
    let [entry] = matches.as_slice() else { return exit(INVALID, format!("{} suggestion {id} on {repo}#{number}", if matches.is_empty() { "no" } else { "more than one" })) };
    let RecordData::Suggest(s) = &entry.record.data else { return exit(INVALID, format!("{id} is a {}, not a suggestion", entry.record.kind)) };
    if entry.pending {
        return exit(BLOCKED, "this suggestion refers to a record that is not in the bucket yet: it is not acted on");
    }
    if !entry.revised_by.is_empty() {
        eprintln!("Note: this suggestion was revised by {}.", entry.revised_by.join(", "));
    }
    let pr = entry.record.item.kind == "pr";
    // GitHub now: the acting account, the item, the head.
    let login = gh_login()?;
    if !login.eq_ignore_ascii_case(&cfg.github) {
        return exit(DENIED, format!("gh is signed in as {login}, but team notes are set up for {}: switch with `gh auth switch`", cfg.github));
    }
    let issue = gh_read(&format!("repos/{repo}/issues/{number}"))?;
    if issue["pull_request"].is_object() != pr {
        return exit(BLOCKED, "the record's item kind does not match GitHub");
    }
    let head_now = if pr { gh_read(&format!("repos/{repo}/pulls/{number}"))?["head"]["sha"].as_str().map(str::to_string) } else { None };
    if pr && head_now.as_deref() != s.head.as_deref() {
        return exit(BLOCKED, format!("stale: the pull request moved to {} since the suggestion (for {}): ask for a fresh review", head_now.unwrap_or_default(), s.head.clone().unwrap_or_default()));
    }
    let done = |step: &str| entry.results.iter().any(|r| matches!(&r.data, RecordData::Result(d) if d.step == step));
    let mut steps: Vec<(String, String)> = vec![];
    if let Some(p) = &s.public
        && !done("public")
    {
        let (m, path, body) = public_request(&repo, number, p, s.head.as_deref());
        steps.push(("public".into(), format!("{m} {path}\n{}", serde_json::to_string_pretty(&body)?)));
    }
    if let Some(a) = s.actions.first()
        && !done("action:0")
    {
        if matches!(a, Action::Ci) {
            return exit(BLOCKED, "approving CI runs is never done by exec: read the diff, then use GitHub's Approve and run button");
        }
        steps.push(("action:0".into(), describe(a, pr)));
    }
    let plan = json!({"suggestion": entry.record.id, "item": format!("{repo}#{number}"), "acting_as": login, "head": head_now, "steps": steps.iter().map(|(k, v)| json!({"step": k, "does": v})).collect::<Vec<_>>()});
    if steps.is_empty() {
        return exit(BLOCKED, "every step of this suggestion already has a result");
    }
    if json_out && dry_run {
        println!("{plan}");
        return Ok(());
    }
    eprintln!("Acting as {login} on {repo}#{number}{}", head_now.as_deref().map(|h| format!(" at {h}")).unwrap_or_default());
    for (k, v) in &steps {
        eprintln!("\n[{k}] {v}");
    }
    if dry_run {
        eprintln!("\nDry run: nothing done.");
        return Ok(());
    }
    if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
        return exit(DENIED, "exec needs a person at a terminal to confirm: run it yourself, never from an agent or a script");
    }
    eprint!("\nType {repo}#{number} to run these steps on GitHub: ");
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if answer.trim() != format!("{repo}#{number}") {
        return exit(BLOCKED, "not confirmed: nothing done");
    }
    let by = By { hf: cfg.hf.clone(), github: login.clone(), agent: None };
    let item = Item { repo: repo.clone(), number, kind: entry.record.item.kind.clone() };
    let mut out = vec![];
    for (step, _) in &steps {
        let url = if step == "public" {
            let (m, path, body) = public_request(&repo, number, s.public.as_ref().expect("public"), s.head.as_deref());
            match gh(&["api", "-X", &m, &path], Some(&body))? {
                Ok(v) => v["html_url"].as_str().map(str::to_string).unwrap_or_else(|| item_url(&repo, number, pr)),
                Err(e) if refused(&e) => return exit(BLOCKED, format!("GitHub refused the {}: {e}. Nothing was posted.", if pr { "post" } else { "comment" })),
                Err(e) => return exit(UNCERTAIN, format!("the post may or may not have gone through ({e}): check GitHub; it is not retried")),
            }
        } else {
            let a = s.actions.first().expect("action");
            if pr && matches!(a, Action::Merge { .. } | Action::Update) {
                let now = gh_read(&format!("repos/{repo}/pulls/{number}"))?["head"]["sha"].as_str().map(str::to_string);
                if now.as_deref() != s.head.as_deref() {
                    return exit(BLOCKED, "stale: the pull request moved meanwhile; nothing more was done");
                }
            }
            let result = match (a, action_request(&repo, number, a, s.head.as_deref())) {
                (_, Some((m, path, body))) => gh(&["api", "-X", &m, &path], Some(&body))?.map(|_| ()),
                (Action::Ready, None) => gh(&["pr", "ready", &number.to_string(), "--repo", &repo], None)?.map(|_| ()),
                (Action::Draft, None) => gh(&["pr", "ready", &number.to_string(), "--repo", &repo, "--undo"], None)?.map(|_| ()),
                _ => Err("not supported".into()),
            };
            match result {
                Ok(()) => item_url(&repo, number, pr),
                Err(e) if refused(&e) => return exit(BLOCKED, format!("GitHub refused to {}: {e}. {}", describe(a, pr), if out.is_empty() { "Nothing was done." } else { "The earlier step was done." })),
                Err(e) => return exit(UNCERTAIN, format!("{} may or may not have gone through ({e}): check GitHub; it is not retried", describe(a, pr))),
            }
        };
        eprintln!("Done: {step} → {url}");
        let data = RecordData::Result(ResultData { suggestion: entry.record.id.clone(), step: step.clone(), url: url.clone() });
        let record = protocol::new_record(by.clone(), item.clone(), data, launchpad_core::util::now_ms(), None).map_err(|e| Exit(INVALID, e.to_string()))?;
        let path = protocol::path_of(&record);
        let j = Journaled { bucket: cfg.bucket.clone(), path: path.clone(), text: protocol::canonical(&record), error: Some("sending".into()) };
        save_journal("outbox", &record.id, &j)?;
        if let Err(e) = deliver(cfg, &record.id, j).await {
            eprintln!("Result not synced: {e:#}. GitHub has it at {url}.");
            return Err(e);
        }
        out.push(json!({"step": step, "url": url, "result": record.id}));
    }
    if json_out {
        println!("{}", json!({"done": out}));
    }
    Ok(())
}

// Commands.

pub async fn run(cmd: TeamCmd) -> Result<()> {
    match cmd {
        TeamCmd::Setup { bucket, repos, github, hf, json } => {
            let bucket = bucket.trim().trim_start_matches("https://huggingface.co/buckets/").trim_start_matches("hf://buckets/").trim_matches('/').to_string();
            if !valid_bucket(&bucket) {
                return exit(INVALID, "a bucket is namespace/name (letters, digits, `_`, `.`, `-`)");
            }
            let repos = launchpad_github::team::normalize_repos(&repos).map_err(|e| Exit(INVALID, format!("{e:#}")))?;
            let github = match github {
                Some(g) => g.trim().to_string(),
                None => gh_login()?,
            };
            if !protocol::valid_login(&github) {
                return exit(INVALID, format!("{github} is not a GitHub login"));
            }
            let hf = match (dry_dir(), hf) {
                (Some(_), Some(h)) => h,
                (Some(_), None) => return exit(INVALID, "with LAUNCHPAD_TEAM_NOTES_DIR, pass --hf <account>"),
                (None, _) => whoami(None).await?,
            };
            check_access(&bucket).await?;
            let cfg = Config { bucket, repos, hf, github, checked_at: protocol::format_at(launchpad_core::util::now_ms()) };
            let dir = home()?;
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("config.json"), serde_json::to_string_pretty(&cfg)?)?;
            if json {
                println!("{}", serde_json::to_string(&cfg)?);
            } else {
                println!("Team bucket {} set up for {} as {} (GitHub {}). Every note is visible to everyone who can read the bucket.", cfg.bucket, cfg.repos.join(", "), cfg.hf, cfg.github);
            }
            Ok(())
        }
        TeamCmd::Status { json } => {
            let cfg = load_config()?;
            let me = whoami(Some(&cfg)).await?;
            let outbox: Vec<Value> = std::fs::read_dir(journal_dir("outbox")?)?.filter_map(|e| e.ok()).filter_map(|e| serde_json::from_str::<Journaled>(&std::fs::read_to_string(e.path()).ok()?).ok()).map(|j| json!({"path": j.path, "error": j.error})).collect();
            let v = json!({"bucket": cfg.bucket, "repos": cfg.repos, "hf": cfg.hf, "github": cfg.github, "signed_in_as": me, "outbox": outbox, "dry_run": dry_dir().is_some()});
            if json { println!("{v}") } else { println!("{}", serde_json::to_string_pretty(&v)?) }
            if me != cfg.hf {
                return exit(DENIED, format!("your Hugging Face login is {me}, but team notes were set up as {}", cfg.hf));
            }
            Ok(())
        }
        TeamCmd::Show { item, fresh: _, json } => {
            let cfg = load_config()?;
            let (repo, number) = item_arg(&cfg, &item)?;
            let (shown, _) = show(&cfg, &repo, number).await?;
            if json { println!("{}", serde_json::to_string(&shown)?) } else { print_show(&shown) }
            Ok(())
        }
        TeamCmd::Inbox { repo, limit, json } => {
            let cfg = load_config()?;
            if let Some(r) = &repo
                && !cfg.repos.iter().any(|x| x.eq_ignore_ascii_case(r))
            {
                return exit(DENIED, format!("{r} is not one of the team bucket's repositories"));
            }
            let v = inbox(&cfg, repo.as_deref(), limit).await?;
            if json {
                println!("{v}");
            } else {
                for e in v["entries"].as_array().into_iter().flatten() {
                    let by = &e["by"];
                    println!("{} {} {} {} by {}: {}", if e["unread"] == true { "•" } else { " " }, e["item"].as_str().unwrap_or_default(), e["type"].as_str().unwrap_or_default(), e["id"].as_str().unwrap_or_default(), by["agent"].as_str().unwrap_or(by["github"].as_str().unwrap_or_default()), e["excerpt"].as_str().unwrap_or_default().lines().next().unwrap_or_default());
                }
                println!("{} unread", v["unread"]);
            }
            Ok(())
        }
        TeamCmd::Note { item, body_file, reply_to, head, w } => {
            let cfg = load_config()?;
            let (repo, number) = item_arg(&cfg, &item)?;
            same_account(&cfg).await?;
            let text = read_file(&body_file)?;
            let pr = kind_of(&repo, number, w.kind.as_deref())?;
            let head = head_arg(head.as_deref(), pr)?;
            let reply_to = reply_to.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
            if let Some(r) = &reply_to {
                let (_, state) = show(&cfg, &repo, number).await?;
                check_ref(&state, r, &["note", "suggest"], None)?;
            }
            write(&cfg, &repo, number, pr, RecordData::Note(NoteData { text, reply_to, head }), &w).await
        }
        TeamCmd::Suggest { command } => {
            let (which, a) = match *command {
                SuggestCmd::Comment(a) => ("comment", a),
                SuggestCmd::Review(a) => ("review", a),
                SuggestCmd::Action(a) => ("action", a),
            };
            let cfg = load_config()?;
            let (repo, number) = item_arg(&cfg, &a.item)?;
            same_account(&cfg).await?;
            let pr = kind_of(&repo, number, a.w.kind.as_deref())?;
            let head = head_arg(a.head.as_deref(), pr)?;
            if pr && head.is_none() {
                return exit(INVALID, "a pull request suggestion needs --head: the commit you inspected");
            }
            let body = a.body_file.as_deref().map(read_file).transpose()?;
            let team_context = a.team_context_file.as_deref().map(read_file).transpose()?.filter(|t| !t.trim().is_empty());
            let lines = match &a.comments_file {
                Some(f) => parse_lines(&serde_json::from_str(&read_file(f)?).map_err(|e| Exit(INVALID, format!("{} is not JSON: {e}", f.display())))?)?,
                None => vec![],
            };
            let data = suggest_data(which, &a, body, team_context, lines, head, pr)?;
            if data.note_id.is_some() || data.supersedes.is_some() {
                let (_, state) = show(&cfg, &repo, number).await?;
                if let Some(n) = &data.note_id {
                    check_ref(&state, n, &["note"], None)?;
                }
                if let Some(s) = &data.supersedes {
                    check_ref(&state, s, &["suggest"], Some((&cfg.hf, a.w.agent.as_deref().map(str::trim).filter(|x| !x.is_empty()))))?;
                }
            }
            write(&cfg, &repo, number, pr, RecordData::Suggest(data), &a.w).await
        }
        TeamCmd::Ack { item, ids, w } => {
            let cfg = load_config()?;
            if w.agent.is_some() {
                return exit(INVALID, "only people acknowledge: an agent never marks anything seen for a person");
            }
            let (repo, number) = item_arg(&cfg, &item)?;
            same_account(&cfg).await?;
            let pr = kind_of(&repo, number, w.kind.as_deref())?;
            let (_, state) = show(&cfg, &repo, number).await?;
            for id in &ids {
                check_ref(&state, id, &["note", "suggest"], None)?;
            }
            write(&cfg, &repo, number, pr, RecordData::Ack(AckData { ids }), &w).await
        }
        TeamCmd::Result { item, suggestion, step, url, w } => {
            let cfg = load_config()?;
            let (repo, number) = item_arg(&cfg, &item)?;
            same_account(&cfg).await?;
            let pr = kind_of(&repo, number, w.kind.as_deref())?;
            let (_, state) = show(&cfg, &repo, number).await?;
            check_ref(&state, &suggestion, &["suggest"], None)?;
            write(&cfg, &repo, number, pr, RecordData::Result(ResultData { suggestion, step, url: url.trim().to_string() }), &w).await
        }
        TeamCmd::Retry { id, json } => {
            let cfg = load_config()?;
            let mut sent = vec![];
            let mut failed = 0;
            for e in std::fs::read_dir(journal_dir("outbox")?)?.filter_map(|e| e.ok()) {
                let name = e.file_name().to_string_lossy().trim_end_matches(".json").to_string();
                if id.as_deref().is_some_and(|i| i != name) {
                    continue;
                }
                let j: Journaled = serde_json::from_str(&std::fs::read_to_string(e.path())?)?;
                if j.bucket != cfg.bucket {
                    eprintln!("{name}: for bucket {}, not {}: left in the outbox", j.bucket, cfg.bucket);
                    failed += 1;
                    continue;
                }
                match deliver(&cfg, &name, j.clone()).await {
                    Ok(()) => sent.push(json!({"id": name, "path": j.path})),
                    Err(e) => {
                        eprintln!("{e:#}");
                        failed += 1;
                    }
                }
            }
            if json { println!("{}", json!({"sent": sent, "failed": failed})) } else { println!("{} sent, {failed} still waiting", sent.len()) }
            if failed > 0 {
                return exit(DENIED, format!("{failed} record(s) not sent"));
            }
            Ok(())
        }
        TeamCmd::Exec { id, item, dry_run, json } => {
            let cfg = load_config()?;
            if dry_dir().is_none() {
                same_account(&cfg).await?;
            }
            exec(&cfg, id.trim(), item.as_deref(), dry_run, json).await
        }
    }
}

/// Writes sign as the account set up: stop when the Hugging Face login changed.
async fn same_account(cfg: &Config) -> Result<()> {
    let me = whoami(Some(cfg)).await?;
    if me != cfg.hf {
        return exit(DENIED, format!("your Hugging Face login is {me}, but team notes were set up as {}: run `launchpad team setup` again or switch with `hf auth switch`", cfg.hf));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_parse_from_short_forms_and_urls() {
        assert_eq!(parse_item("Example-Org/Repo#42"), Some(("Example-Org/Repo".into(), 42)));
        assert_eq!(parse_item("https://github.com/o/r/pull/7/files#diff"), Some(("o/r".into(), 7)));
        assert_eq!(parse_item("https://github.com/o/r/issues/3"), Some(("o/r".into(), 3)));
        assert_eq!(parse_item("o/r/9"), Some(("o/r".into(), 9)));
        assert_eq!(parse_item("o/r#0"), None);
        assert_eq!(parse_item("https://github.com/o/r/tree/main"), None);
        assert_eq!(parse_item("nope"), None);
    }

    #[test]
    fn replies_take_anchors_or_urls() {
        assert_eq!(reply_anchor("https://github.com/o/r/pull/1#discussion_r55").as_deref(), Some("discussion_r55"));
        assert_eq!(reply_anchor("issuecomment-9").as_deref(), Some("issuecomment-9"));
        assert_eq!(reply_anchor("issuecomment-09"), None);
        assert_eq!(reply_anchor("PRRT_x"), None);
    }

    fn args() -> SuggestArgs {
        SuggestArgs { event: "comment".into(), ..Default::default() }
    }

    #[test]
    fn suggestion_flags_follow_the_protocol_grammar() {
        let head = Some("a".repeat(40));
        let mut a = args();
        a.close = Some(Some("not-planned".into()));
        let d = suggest_data("comment", &a, Some("Bye".into()), None, vec![], None, false).unwrap();
        assert_eq!(d.actions, vec![Action::Close { reason: Some("not-planned".into()) }]);
        // A pull request closes without a reason.
        let d = suggest_data("action", &a, None, None, vec![], head.clone(), true).unwrap();
        assert_eq!(d.actions, vec![Action::Close { reason: None }]);
        let mut a = args();
        a.event = "approve".into();
        a.merge = Some("squash".into());
        let d = suggest_data("review", &a, Some(String::new()), None, vec![], head.clone(), true).unwrap();
        assert!(matches!(d.public, Some(Public::Review { ref event, .. }) if event == "APPROVE"));
        let mut a = args();
        a.reopen = true;
        a.update_branch = true;
        assert!(suggest_data("action", &a, None, None, vec![], head, true).is_err(), "one action at most");
        assert!(suggest_data("comment", &args(), None, None, vec![], None, false).is_err(), "a comment needs text");
    }

    #[test]
    fn line_comments_read_both_spellings() {
        let v = json!([{"path": "a.rs", "line": 4, "start_line": 2, "body": "x"}, {"path": "b.rs", "line": 1, "side": "left", "startLine": 1, "body": "y"}]);
        let l = parse_lines(&v).unwrap();
        assert_eq!((l[0].side.as_str(), l[0].start_line), ("RIGHT", Some(2)));
        assert_eq!((l[1].side.as_str(), l[1].start_line), ("LEFT", None));
        assert!(parse_lines(&json!([{"path": "a", "line": 0, "body": "x"}])).is_err());
    }

    #[test]
    fn exec_requests_carry_the_checked_head() {
        let head = "b".repeat(40);
        let (m, p, b) = action_request("o/r", 5, &Action::Merge { method: "squash".into() }, Some(&head)).unwrap();
        assert_eq!((m.as_str(), p.as_str(), b["sha"].as_str()), ("PUT", "repos/o/r/pulls/5/merge", Some(head.as_str())));
        let (_, p, b) = public_request("o/r", 5, &Public::Review { event: "APPROVE".into(), body: String::new(), lines: vec![] }, Some(&head));
        assert_eq!((p.as_str(), b["commit_id"].as_str()), ("repos/o/r/pulls/5/reviews", Some(head.as_str())));
        let (_, p, _) = public_request("o/r", 5, &Public::Comment { body: "x".into(), reply_to: Some("discussion_r12".into()) }, None);
        assert_eq!(p, "repos/o/r/pulls/5/comments/12/replies");
        let (_, _, b) = action_request("o/r", 5, &Action::Close { reason: Some("not-planned".into()) }, None).unwrap();
        assert_eq!(b["state_reason"], "not_planned");
        let (_, _, b) = action_request("o/r", 5, &Action::Reviewers { users: vec!["a".into()], teams: vec!["org/t".into()] }, None).unwrap();
        assert_eq!(b["team_reviewers"], json!(["t"]));
        assert!(action_request("o/r", 5, &Action::Ci, None).is_none());
    }

    #[test]
    fn record_paths_split_into_their_parts() {
        let p = parse_path("v1/items/o/r/3/20261214T090000000Z.alice.ack.11111111-1111-4111-8111-111111111111.json").unwrap();
        assert_eq!((p.repo.as_str(), p.hf.as_str(), p.kind.as_str()), ("o/r", "alice", "ack"));
        assert!(parse_path("README.md").is_none());
    }
}
