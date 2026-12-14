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
    /// The owner started the setup but Home's checks failed (`error` says why): every new note and suggestion of the
    /// workspace is refused as not sent until a connect succeeds or the owner disconnects. Never a return to Home
    /// notes.
    #[serde(default)]
    pub pending: bool,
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

/// Pure: the refusal of a workspace whose team setup did not finish (`pending`).
pub fn check_ready(cfg: &TeamBucket) -> Result<()> {
    ensure!(
        !cfg.pending,
        "not sent: the team bucket {} of this workspace is not set up yet ({}). Fix it and connect it again (Settings → GitHub → Team notes, or the extension), or disconnect it to keep new notes on Home",
        cfg.bucket,
        cfg.error.as_deref().unwrap_or("Home's checks failed")
    );
    Ok(())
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
    let before = get(app, &q.workspace).await?;
    let checked: Result<(String, String)> = async {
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
        Ok((hf_account, github_login))
    }
    .await;
    let now = now_ms();
    let (hf_account, github_login) = match checked {
        Ok(x) => x,
        Err(e) => {
            // The owner started the setup: from now on the workspace's notes go to the bucket or fail, never to Home.
            // A working team bucket stays as it was (its notes keep going there).
            if before.as_ref().is_none_or(|b| b.pending) {
                let cfg = TeamBucket { workspace_id: q.workspace.clone(), bucket, repos, hf_account: String::new(), github_login: String::new(), connected_at: now, checked_at: now, error: Some(format!("{e:#}")), dry_run: dry.is_some(), pending: true };
                save(app, &cfg).await?;
            }
            return Err(e);
        }
    };
    let connected_at = before.filter(|c| c.bucket == bucket && !c.pending).map_or(now, |c| c.connected_at);
    let cfg = TeamBucket { workspace_id: q.workspace.clone(), bucket, repos, hf_account, github_login, connected_at, checked_at: now, error: None, dry_run: dry.is_some(), pending: false };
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

/// Writes one record's bytes: a new object of the bucket (or of the dry-run folder, never overwriting another file;
/// the same bytes again are a retry that already went through).
async fn upload(app: &App, bucket: &str, path: &str, bytes: Vec<u8>) -> Result<()> {
    match dry_dir() {
        Some(dir) => {
            let file = dir.join(bucket).join(path);
            if std::fs::read(&file).is_ok_and(|b| b == bytes) {
                return Ok(());
            }
            std::fs::create_dir_all(file.parent().context("record path")?)?;
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&file).with_context(|| format!("write {}", file.display()))?;
            f.write_all(&bytes)?;
            Ok(())
        }
        None => launchpad_core::hf::bucket_put(&app.env, bucket, path, bytes).await,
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
    check_ready(cfg)?;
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
    if let Err(e) = upload(app, &cfg.bucket, &path, protocol::canonical(&record).into_bytes()).await {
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

/// Where a Home Suggestion went in the workspace's team bucket (`share_suggestion`): the extension shows the Home
/// Suggestion (with its one-click Post) and hides the bucket record of the same ID.
#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct TeamShare {
    /// The `suggest` record's ID.
    pub id: String,
    pub bucket: String,
    pub path: String,
    /// The item's kind in the record: `pr` or `issue`.
    pub kind: String,
    /// The `op` of the record's one action (close, merge…), if any: Post records it as done only when it ran it.
    pub action: Option<String>,
    /// The `result` records of Post: sent, or waiting with their error (`suggestion.team-sync` sends the same bytes).
    #[serde(default)]
    pub results: Vec<TeamResult>,
}

/// A `result` record Home wrote, or has yet to send, for one step of a shared Suggestion.
#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct TeamResult {
    /// `public` or `action:0`.
    pub step: String,
    pub url: String,
    pub path: String,
    /// The record's bytes, so a retry sends exactly them.
    #[ts(skip)]
    #[serde(default)]
    pub text: String,
    /// Why it is not in the bucket yet (None: sent).
    pub error: Option<String>,
}

/// Pure: the protocol's action of a Home Suggestion's follow-ups (at most one: the protocol's grammar), with team
/// slugs as `org/team` of the repository's owner. An error says what the bucket cannot hold.
pub fn record_action(kind: &crate::suggestions::SuggestionKind, merge: Option<&str>, run_ci: bool, actions: &[crate::suggestions::ItemAction], owner: &str) -> Result<Option<protocol::Action>> {
    use crate::suggestions::{CloseReason, ItemAction, SuggestionKind};
    use protocol::Action;
    let mut out: Vec<Action> = vec![];
    if let Some(m) = merge {
        out.push(Action::Merge { method: m.to_string() });
    }
    if run_ci {
        ensure!(*kind != SuggestionKind::Review, "a team suggestion cannot carry a review and a CI approval together (protocol v1): leave out --run-ci (approve CI with `launchpad ci approve`), or suggest the review alone");
        out.push(Action::Ci);
    }
    for a in actions {
        out.push(match a {
            ItemAction::Close { reason, .. } => Action::Close {
                reason: match reason {
                    Some(CloseReason::Completed) => Some("completed".into()),
                    Some(CloseReason::NotPlanned) => Some("not-planned".into()),
                    // The protocol has no duplicate reason: the comment's `Duplicate of #N` line tells GitHub.
                    Some(CloseReason::Duplicate) | None => None,
                },
            },
            ItemAction::Reopen => Action::Reopen,
            ItemAction::RequestReviewers { reviewers, team_reviewers } => Action::Reviewers { users: reviewers.clone(), teams: team_reviewers.iter().map(|t| if t.contains('/') { t.clone() } else { format!("{owner}/{t}") }).collect() },
            ItemAction::ReadyForReview => Action::Ready,
            ItemAction::ConvertToDraft => Action::Draft,
            ItemAction::UpdateBranch => Action::Update,
        });
    }
    ensure!(out.len() <= 1, "a team suggestion carries at most one action (protocol v1), and this one has {}: suggest them separately (one `launchpad suggest action` each)", out.len());
    Ok(out.pop())
}

/// Pure: the protocol's `op` of an action.
pub fn op(a: &protocol::Action) -> String {
    serde_json::to_value(a).ok().and_then(|v| v["op"].as_str().map(str::to_string)).unwrap_or_default()
}

/// Pure: a Home Suggestion as the `suggest` record's data: only what may reach GitHub (`public`) and its one action;
/// never the agent's prompt, session or private notes. `head` is the reviewed commit (required on pull requests).
pub fn suggest_data(s: &crate::suggestions::Suggestion, pr: bool, head: Option<String>, note_id: Option<String>) -> Result<protocol::SuggestData> {
    use crate::suggestions::{ReplyKind, SuggestionKind, SuggestionTarget};
    let SuggestionTarget::GitHub { repo, reply_to, .. } = &s.target else { bail!("only GitHub items have team suggestions") };
    let owner = repo.split('/').next().unwrap_or_default();
    let public = match s.kind {
        SuggestionKind::Comment => Some(protocol::Public::Comment {
            body: s.body.clone(),
            reply_to: reply_to.as_ref().map(|r| match r.kind {
                ReplyKind::IssueComment => format!("issuecomment-{}", r.id),
                ReplyKind::ReviewComment => format!("discussion_r{}", r.id),
            }),
        }),
        SuggestionKind::Review => Some(protocol::Public::Review {
            event: s.event.clone(),
            body: s.body.clone(),
            lines: s.comments.iter().map(|c| protocol::Line { path: c.path.clone(), line: c.line, side: c.side.clone(), body: c.body.clone(), start_line: c.start_line }).collect(),
        }),
        SuggestionKind::Action => None,
    };
    let action = record_action(&s.kind, s.merge.as_deref(), s.run_ci, &s.actions, owner)?;
    Ok(protocol::SuggestData { team_context: None, note_id, supersedes: None, head: if pr { head } else { None }, public, actions: action.into_iter().collect() })
}

/// The team bucket of the workspace a session belongs to (None: no session, no workspace or no team bucket).
pub async fn of_session(app: &App, session_id: Option<&str>) -> Result<Option<TeamBucket>> {
    let Some(sid) = session_id else { return Ok(None) };
    let Some(ws) = launchpad_core::kb::workspace_of_session(app, sid).await else { return Ok(None) };
    get(app, &ws).await
}

/// The agent label of a session's records (its bot's name, else "Launchpad agent").
pub fn session_label(app: &App, session_id: &str) -> String {
    agent_label(app.sessions.get(session_id).and_then(|s| s.launch_spec.bot.map(|b| b.name)).as_deref())
}

/// Shares an agent's Suggestion as a `suggest` record of the workspace's team bucket, before Home keeps it: refused
/// like a note (an unfinished setup, a repository outside the list, an action the protocol cannot hold), and a failed
/// upload is an error that says it was not sent (the caller keeps no Home Suggestion then).
pub async fn share_suggestion(app: &App, cfg: &TeamBucket, s: &crate::suggestions::Suggestion, note_id: Option<String>, note_head: Option<String>) -> Result<TeamShare> {
    use crate::suggestions::SuggestionTarget;
    let SuggestionTarget::GitHub { repo, number, .. } = &s.target else { bail!("only GitHub items have team suggestions") };
    check_ready(cfg)?;
    check_allowed(cfg, repo)?;
    let issue = crate::items::issue(app, repo, *number).await.map_err(|e| anyhow::anyhow!("not sent: could not read {repo}#{number} on GitHub to tell an issue from a pull request ({e:#})"))?;
    let pr = issue["pull_request"].is_object();
    // A pull request suggestion names the commit it is about: the reviewed head, the note's, else the head now.
    let head = match s.head.clone().or(note_head) {
        Some(h) => Some(h.to_ascii_lowercase()),
        None if pr => crate::items::pull(app, repo, *number).await.ok().and_then(|p| p["head"]["sha"].as_str().map(str::to_string)),
        None => None,
    };
    let data = suggest_data(s, pr, head, note_id).map_err(|e| anyhow::anyhow!("not sent: {e:#}"))?;
    let action = data.actions.first().map(op);
    let agent = s.session_id.as_deref().map(|sid| session_label(app, sid));
    let by = By { hf: cfg.hf_account.clone(), github: cfg.github_login.clone(), agent };
    let item = Item { repo: repo.clone(), number: *number, kind: if pr { "pr" } else { "issue" }.into() };
    let record = protocol::new_record(by, item, protocol::RecordData::Suggest(data), now_ms(), None).map_err(|e| anyhow::anyhow!("not sent: {e}"))?;
    let path = protocol::path_of(&record);
    if let Err(e) = upload(app, &cfg.bucket, &path, protocol::canonical(&record).into_bytes()).await {
        let msg = format!("not sent: the upload of the suggestion to team bucket {} failed ({e:#}); Home kept no Suggestion either", cfg.bucket);
        note_error(app, cfg, Some(msg.clone())).await;
        bail!(msg);
    }
    note_error(app, cfg, None).await;
    Ok(TeamShare { id: record.id, bucket: cfg.bucket.clone(), path, kind: record.item.kind, action, results: vec![] })
}

/// After Home posted a shared Suggestion: one `result` record per step that went through (the text, and its one
/// action when Post ran it), signed by Home's accounts, as the agent for an agent's `--post`. An upload that fails
/// stays on the Suggestion with its error (`sync_results` sends the same bytes again); the post itself stands.
pub async fn record_results(app: &App, s: &mut crate::suggestions::Suggestion, public_done: bool, action_done: bool, automatic: bool) {
    use crate::suggestions::SuggestionTarget;
    let (Some(share), SuggestionTarget::GitHub { repo, number, .. }) = (s.team.clone(), &s.target) else { return };
    let cfg = match of_session(app, s.session_id.as_deref()).await {
        Ok(Some(c)) if c.bucket == share.bucket && !c.pending => c,
        _ => return,
    };
    let pr = share.kind == "pr";
    let item_url = format!("https://github.com/{repo}/{}/{number}", if pr { "pull" } else { "issues" });
    let mut steps = vec![];
    if public_done && let Some(u) = s.url.clone().filter(|u| s.kind != crate::suggestions::SuggestionKind::Action && u.starts_with("https://github.com/")) {
        steps.push(("public", u));
    }
    let ran = share.action.is_some() && share.action == current_op(s);
    if action_done && ran {
        steps.push(("action:0", item_url));
    }
    let agent = if automatic { s.session_id.as_deref().map(|sid| session_label(app, sid)) } else { None };
    let mut share = share;
    for (step, url) in steps {
        if share.results.iter().any(|r| r.step == step) {
            continue;
        }
        let by = By { hf: cfg.hf_account.clone(), github: cfg.github_login.clone(), agent: agent.clone() };
        let item = Item { repo: repo.clone(), number: *number, kind: share.kind.clone() };
        let data = protocol::RecordData::Result(protocol::ResultData { suggestion: share.id.clone(), step: step.into(), url: url.clone() });
        let record = match protocol::new_record(by, item, data, now_ms(), None) {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!("Suggestion {}: result record: {e}", s.id);
                continue;
            }
        };
        let (path, text) = (protocol::path_of(&record), protocol::canonical(&record));
        let error = upload(app, &cfg.bucket, &path, text.clone().into_bytes()).await.err().map(|e| format!("Result not synced to team bucket {}: {e:#}", cfg.bucket));
        share.results.push(TeamResult { step: step.into(), url, path, text, error });
    }
    s.team = Some(share);
}

/// The `op` of the action a Suggestion now carries (after the owner's choices at Post).
fn current_op(s: &crate::suggestions::Suggestion) -> Option<String> {
    let owner = match &s.target {
        crate::suggestions::SuggestionTarget::GitHub { repo, .. } => repo.split('/').next().unwrap_or_default().to_string(),
        _ => return None,
    };
    record_action(&s.kind, s.merge.as_deref(), s.run_ci, &s.actions, &owner).ok().flatten().map(|a| op(&a))
}

/// `suggestion.team-sync`: sends the result records of a posted Suggestion that did not reach the team bucket again,
/// with the same bytes and IDs.
pub async fn sync_results(app: &App, id: &str) -> Result<crate::suggestions::Suggestion> {
    let lock = app.suggestion_locks.get(id);
    let _guard = lock.lock().await;
    let mut s = crate::suggestions::get(app, id).await?;
    let Some(mut share) = s.team.clone() else { bail!("this suggestion is not in a team bucket") };
    ensure!(share.results.iter().any(|r| r.error.is_some()), "every result of this suggestion is in the team bucket");
    let mut failed = None;
    for r in share.results.iter_mut().filter(|r| r.error.is_some()) {
        match upload(app, &share.bucket, &r.path, r.text.clone().into_bytes()).await {
            Ok(()) => r.error = None,
            Err(e) => {
                let msg = format!("Result not synced to team bucket {}: {e:#}", share.bucket);
                r.error = Some(msg.clone());
                failed = Some(msg);
            }
        }
    }
    s.team = Some(share);
    crate::suggestions::save(app, &s).await?;
    match failed {
        Some(e) => bail!(e),
        None => Ok(s),
    }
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
        let cfg = TeamBucket { workspace_id: "w".into(), bucket: "a/b".into(), repos: vec!["o/r".into()], hf_account: "a".into(), github_login: "a".into(), connected_at: 0, checked_at: 0, error: None, dry_run: true, pending: false };
        assert!(check_allowed(&cfg, "O/R").is_ok());
        assert!(check_ready(&cfg).is_ok());
        let pending = TeamBucket { pending: true, error: Some("no write access".into()), ..cfg.clone() };
        assert!(check_ready(&pending).unwrap_err().to_string().contains("not set up yet (no write access)"));
        assert!(check_allowed(&cfg, "o/other").unwrap_err().to_string().starts_with("not sent"));
    }

    fn suggestion(v: Value) -> crate::suggestions::Suggestion {
        let mut base = json!({"id": "s", "target": {"kind": "git_hub", "repo": "Org/r", "number": 4}, "kind": "comment", "body": "Hi", "event": "COMMENT", "head": null, "author": "A", "session_id": null, "created_at": 0, "status": "draft", "url": null});
        for (k, x) in v.as_object().unwrap() {
            base[k] = x.clone();
        }
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn home_suggestions_map_to_the_protocol_or_are_refused() {
        use protocol::{Action, Public};
        let head = Some("c".repeat(40));
        // A reply in a review thread, with reviewers of the repository's organization.
        let s = suggestion(json!({"target": {"kind": "git_hub", "repo": "Org/r", "number": 4, "reply_to": {"kind": "review_comment", "id": 9, "author": null, "url": "u"}}, "actions": [{"kind": "request_reviewers", "reviewers": ["a"], "team_reviewers": ["core"]}]}));
        let d = suggest_data(&s, true, head.clone(), Some("n".into())).unwrap();
        assert_eq!(d.public, Some(Public::Comment { body: "Hi".into(), reply_to: Some("discussion_r9".into()) }));
        assert_eq!(d.actions, vec![Action::Reviewers { users: vec!["a".into()], teams: vec!["Org/core".into()] }]);
        assert_eq!((d.head.as_deref(), d.note_id.as_deref()), (head.as_deref(), Some("n")));
        // An approving review with lines and a merge.
        let s = suggestion(json!({"kind": "review", "event": "APPROVE", "body": "", "merge": "squash", "comments": [{"path": "a.rs", "line": 3, "side": "RIGHT", "start_line": 1, "body": "```suggestion\nx\n```"}]}));
        let d = suggest_data(&s, true, head.clone(), None).unwrap();
        assert!(matches!(&d.public, Some(Public::Review { event, lines, .. }) if event == "APPROVE" && lines[0].start_line == Some(1)));
        assert_eq!(d.actions, vec![Action::Merge { method: "squash".into() }]);
        // A duplicate closes without a protocol reason (its comment names the original); issues carry no head.
        let s = suggestion(json!({"actions": [{"kind": "close", "reason": "duplicate", "duplicate_of": 2}]}));
        let d = suggest_data(&s, false, head.clone(), None).unwrap();
        assert_eq!((d.actions.clone(), d.head), (vec![Action::Close { reason: None }], None));
        // What protocol v1 cannot hold is refused before anything is sent.
        let s = suggestion(json!({"kind": "review", "event": "COMMENT", "run_ci": true}));
        assert!(suggest_data(&s, true, head.clone(), None).unwrap_err().to_string().contains("--run-ci"));
        let s = suggestion(json!({"kind": "action", "body": "", "actions": [{"kind": "reopen"}, {"kind": "update_branch"}]}));
        assert!(suggest_data(&s, true, head, None).unwrap_err().to_string().contains("at most one action"));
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
