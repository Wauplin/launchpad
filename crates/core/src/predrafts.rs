//! Local pull requests, on Home: a Launchpad branch of Home Git under review. Diff and review read Home's
//! mirror, so they work while the runner that wrote the branch sleeps. Only `publish` writes to GitHub, and
//! it pushes exactly the reviewed commit. Local PRs opened by one session form a change set.
//!
//! On a runner, every request goes to Home (the server forwards them); `open_for_branch` and `get` do it for
//! core callers.
use crate::{App, model::SessionStatus};
use anyhow::{Context, Result, ensure};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use ts_rs::TS;

#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct Note {
    pub path: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub line: Option<u64>,
    #[serde(default)]
    #[ts(optional)]
    pub side: Option<String>,
    pub text: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct Predraft {
    pub id: String,
    pub project_id: String,
    /// The Launchpad branch on Home.
    pub branch: String,
    pub base_branch: String,
    pub initial_base: String,
    pub title: String,
    pub body: String,
    /// The session that works on it last.
    pub session_id: Option<String>,
    pub notes: Vec<Note>,
    pub archived: bool,
    pub published_url: Option<String>,
    pub published_number: Option<u64>,
    pub default_remote_branch: String,
    pub remote_branch: Option<String>,
    pub pushed_head: Option<String>,
    /// GitHub repository the branch is pushed to when it is not `origin` (the owner's fork).
    #[serde(default)]
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push_repo: Option<String>,
    pub created_at: i64,
    /// How the last merge or publication reached the remote.
    #[serde(default)]
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_sync_note: Option<String>,
    /// Merged into the base branch on Home; the push to the remote is best effort.
    #[serde(default)]
    pub merged: Option<LocalMerge>,
    /// Local PRs opened by the same session: reviewed and published together, linked to each other.
    #[serde(default)]
    pub change_set: Option<String>,
    /// When the owner linked a pull request opened outside Launchpad (`link_pr`): Home never pushes to it.
    #[serde(default)]
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked_at: Option<i64>,
    /// The branch tip on Home when it was discarded: `reopen` restores it from `refs/kept/`.
    #[serde(default)]
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discarded_head: Option<String>,
    /// Its pull request was closed on GitHub (merged or not) at the last read (`sync_github`): Home pushes nothing
    /// more to it, so the branch's next Local PR is a new one (`pick_for_branch`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub github_closed: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
pub struct LocalMerge {
    /// The merged commit: the tip of the base branch, or GitHub's merge commit (`github`).
    pub head: String,
    pub at: i64,
    /// Merged through its pull request on GitHub (merge, squash or rebase), read from GitHub.
    #[serde(default)]
    pub github: bool,
}
impl Predraft {
    /// Still a Local PR under review: not discarded, published or merged.
    pub fn is_open(&self) -> bool {
        !self.archived && self.published_url.is_none() && self.merged.is_none()
    }
    /// Agents may work on it: an open Local PR, or a published one (Home pushes their commits to the PR).
    pub fn agents_can_work(&self) -> bool {
        !self.archived && self.merged.is_none()
    }
    /// Published on GitHub and still open there: Home pushes the branch's commits to its pull request (unless it
    /// was linked, `linked_at`).
    pub fn published_open(&self) -> bool {
        self.agents_can_work() && self.published_url.is_some() && !self.github_closed
    }
}
/// Pure: the Local PR of a branch among older records, also old duplicates. `reuse`: the record `work finish` and
/// `pr create` continue (an open one, or a published one whose pull request is still open on GitHub); otherwise the
/// one `pr show|update` read, which may also be a published one whose pull request was closed. A published record
/// whose pull request is open wins, then an open one, then the newest.
pub fn pick_for_branch<'a>(list: &'a [Predraft], project_id: &str, branch: &str, reuse: bool) -> Option<&'a Predraft> {
    let rank = |p: &Predraft| if p.published_open() { 0 } else if p.is_open() { 1 } else { 2 };
    list.iter()
        .filter(|p| p.project_id == project_id && p.branch == branch && p.agents_can_work() && (!reuse || rank(p) < 2))
        .min_by_key(|p| (rank(p), std::cmp::Reverse(p.created_at)))
}
#[derive(Default, Deserialize, Serialize)]
pub struct Create {
    pub project_id: Option<String>,
    /// An agent's worktree (`launchpad pr create`): its branch is pushed to Home first.
    pub cwd: Option<String>,
    /// A Launchpad branch on Home.
    pub branch: Option<String>,
    pub base_branch: Option<String>,
    pub session_id: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
}
#[derive(Default, Deserialize)]
pub struct Patch {
    pub title: Option<String>,
    pub body: Option<String>,
    pub notes: Option<Vec<Note>>,
}
#[derive(Deserialize)]
pub struct Publish {
    pub remote_branch: String,
    pub draft: bool,
    pub head: String,
    /// Push to the signed-in user's fork of `origin` and open the PR from there.
    #[serde(default)]
    pub fork: bool,
}
/// Where a publication pushes: a remote name or URL, and the GitHub repository behind it.
pub(crate) struct PushTarget {
    pub(crate) remote: String,
    pub(crate) repo: String,
}
/// The URL of `fork` built from the origin URL, keeping its scheme (SSH or HTTPS).
pub fn fork_url(origin_url: &str, origin_repo: &str, fork: &str) -> Option<String> {
    let trimmed = origin_url.trim_end_matches('/');
    let suffix = if trimmed.ends_with(".git") { ".git" } else { "" };
    let base = trimmed.strip_suffix(suffix)?.strip_suffix(origin_repo)?;
    Some(format!("{base}{fork}{suffix}"))
}
/// The mirror's remote (`origin`, the folder's remote) or the owner's fork.
pub(crate) async fn push_target(mirror: &Path, fork: Option<&str>) -> Result<PushTarget> {
    let remotes = crate::git::remotes(mirror).await;
    let (origin_url, origin_repo) = remotes
        .iter()
        .find(|(n, _)| n == "origin")
        .and_then(|(_, u)| Some((u.clone(), crate::git::github_repo(u)?)))
        .context("the folder's remote must be a GitHub repository")?;
    let Some(fork) = fork.filter(|f| *f != origin_repo) else {
        return Ok(PushTarget { remote: "origin".into(), repo: origin_repo });
    };
    let url = fork_url(&origin_url, &origin_repo, fork).context("cannot derive the fork URL from origin")?;
    Ok(PushTarget { remote: url, repo: fork.to_string() })
}
/// The signed-in user's fork of `origin`, checked on GitHub.
async fn user_fork(app: &App, mirror: &Path) -> Result<String> {
    let origin = push_target(mirror, None).await?.repo;
    let login = app.github.get("/user").await?["login"].as_str().context("GitHub login missing")?.to_string();
    let name = origin.split('/').nth(1).context("repository name")?;
    let fork = format!("{login}/{name}");
    ensure!(fork != origin, "you own {origin}; publish without the fork option");
    let v = app.github.get(&format!("/repos/{fork}")).await.with_context(|| format!("fork {fork} not found; fork {origin} on GitHub first"))?;
    ensure!(v["fork"].as_bool() == Some(true), "{fork} is not a fork of {origin}");
    Ok(fork)
}
/// `link_pr`: the pull request (number, `#n`, `owner/repo#n` or its URL) and the commit the owner reviewed.
#[derive(Deserialize)]
pub struct LinkPr {
    pub pr: String,
    pub head: String,
}
#[derive(Deserialize)]
pub struct MergeLocal {
    /// The reviewed head; the merge refuses a branch that changed since.
    pub head: String,
}

pub fn link_skill() -> Result<()> {
    let installed = std::env::current_exe()?
        .parent()
        .context("binary directory")?
        .join("skills/launchpad");
    let source = if installed.exists() {
        installed
    } else {
        Path::new(crate::source()).join("skills/launchpad")
    };
    if !source.exists() {
        return Ok(());
    }
    let dest = dirs::home_dir()
        .context("home directory")?
        .join(".agents/skills/launchpad");
    std::fs::create_dir_all(dest.parent().unwrap())?;
    if let Ok(meta) = std::fs::symlink_metadata(&dest) {
        if !meta.file_type().is_symlink() {
            #[cfg(windows)]
            if dest.join(".launchpad-managed").exists() {
                std::fs::copy(source.join("SKILL.md"), dest.join("SKILL.md"))?;
                return Ok(());
            }
            tracing::warn!("keeping existing launchpad skill directory");
            return Ok(());
        }
        if std::fs::read_link(&dest)? == source {
            return Ok(());
        }
        #[cfg(unix)]
        std::fs::remove_file(&dest)?;
        #[cfg(windows)]
        std::fs::remove_dir(&dest)?;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(source, dest)?;
    #[cfg(windows)]
    {
        std::fs::create_dir_all(&dest)?;
        std::fs::copy(source.join("SKILL.md"), dest.join("SKILL.md"))?;
        std::fs::write(dest.join(".launchpad-managed"), "")?;
    }
    Ok(())
}
async fn git(app: &App, dir: &Path, args: &[&str]) -> Result<String> {
    crate::home_git::git_in(app, dir, args, 120).await
}
fn ensure_home(app: &App) -> Result<()> {
    ensure!(crate::home_git::here(app), "Local PRs live on Home");
    Ok(())
}
pub async fn list(app: &App) -> Result<Vec<Predraft>> {
    if !crate::home_git::here(app) {
        return Ok(serde_json::from_value(crate::home_link::home_request("GET", "/api/predrafts", None).await?)?);
    }
    let mut rows: Vec<Predraft> = app
        .state_db
        .call(|c| {
            let mut st = c.prepare("SELECT json FROM predraft")?;
            let texts = st.query_map([], |r| r.get::<_, String>(0))?.collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(texts.into_iter().filter_map(|s| serde_json::from_str(&s).ok()).collect())
        })
        .await?;
    rows.sort_by_key(|p| std::cmp::Reverse(p.created_at));
    Ok(rows)
}
pub async fn get(app: &App, id: &str) -> Result<Predraft> {
    if !crate::home_git::here(app) {
        return Ok(serde_json::from_value(crate::home_link::home_request("GET", &format!("/api/predrafts/{id}/record"), None).await?)?);
    }
    list(app).await?.into_iter().find(|p| p.id == id).context("Local PR not found")
}
pub async fn save(app: &App, p: &Predraft) -> Result<()> {
    ensure_home(app)?;
    let id = p.id.clone();
    let text = serde_json::to_string(p)?;
    app.state_db.call(move |c| { c.execute("INSERT INTO predraft (id,json) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET json=excluded.json", rusqlite::params![id,text])?; Ok(()) }).await?;
    if let Some(session) = p.session_id.as_deref()
        && let Ok(Some(project)) = crate::projects::get(app, &p.project_id).await
        && let Some(repo) = project.gh_repo.as_deref()
    {
        for number in fixed_issues(&p.body) {
            if let Err(e) = crate::ref_use::link(app, session, repo, number, None).await {
                tracing::warn!("Local PR issue link: {e:#}");
            }
        }
    }
    app.bus.publish("predrafts", "updated", json!(p));
    Ok(())
}
/// The Local PR of a branch that is not discarded or merged (`pick_for_branch`, not only for reuse).
pub async fn for_branch(app: &App, project_id: &str, branch: &str) -> Result<Option<Predraft>> {
    Ok(pick_for_branch(&list(app).await?, project_id, branch, false).cloned())
}
/// `launchpad pr show|update|publish` in a worktree without `--id`: the Local PR of its branch, the published one
/// when older duplicates exist.
pub async fn resolve(app: &App, cwd: &str) -> Result<Predraft> {
    let w = crate::worktrees::find_by_path(app, cwd).await?.context("this folder is not a Launchpad worktree")?;
    for_branch(app, &w.project_id, &w.branch).await?.context("no Local PR for this branch yet; run launchpad pr create")
}
/// A Local PR of a Launchpad branch (Home, or forwarded there). The branch's Local PR, open or published with its
/// pull request still open on GitHub (`pick_for_branch`), is returned, now linked to `session_id`.
pub async fn open_for_branch(app: &App, project_id: &str, branch: &str, base: Option<&str>, session_id: Option<&str>, title: Option<String>) -> Result<Predraft> {
    let q = Create { project_id: Some(project_id.into()), branch: Some(branch.into()), base_branch: base.map(str::to_string), session_id: session_id.map(str::to_string), title, ..Default::default() };
    if !crate::home_git::here(app) {
        return Ok(serde_json::from_value(crate::home_link::home_request("POST", "/api/predrafts", Some(serde_json::to_value(&q)?)).await?)?);
    }
    create_record(app, q).await
}
pub async fn create(app: &App, q: Create) -> Result<Predraft> {
    if let Some(cwd) = q.cwd.clone() {
        // An agent's worktree: Home gets the branch first, then opens its Local PR.
        let mut w = crate::worktrees::find_by_path(app, &cwd).await?.context("run this in a Launchpad worktree")?;
        ensure!(w.pull_request.is_none(), "this worktree continues a pull request; push your commits to it instead of creating a Local PR");
        crate::worktrees::push_unlocked(app, &mut w).await.context("push the branch to Home")?;
        let session = q.session_id.clone().or_else(|| w.sessions.last().cloned());
        let p = open_for_branch(app, &w.project_id, &w.branch, w.base_branch.as_deref(), session.as_deref(), q.title.clone()).await?;
        crate::worktrees::mark_predraft(app, &w.id, &p.id).await?;
        if q.body.is_some() || q.title.is_some() {
            return update_anywhere(app, &p.id, Patch { title: q.title, body: q.body, notes: None }).await;
        }
        return Ok(p);
    }
    create_record(app, q).await
}
/// Home: the Local PR of a branch, created or found.
async fn create_record(app: &App, q: Create) -> Result<Predraft> {
    ensure_home(app)?;
    // A published Local PR of the branch is continued only while its pull request is open: read GitHub first (a
    // failed read keeps the last known state).
    if let (Some(project_id), Some(branch)) = (&q.project_id, &q.branch)
        && let Some(p) = pick_for_branch(&list(app).await?, project_id, branch, true).filter(|p| p.published_url.is_some())
        && let Err(e) = sync_github(app, &p.id).await
    {
        tracing::warn!("Local PR {}: GitHub state not read: {e:#}", p.id);
    }
    let _lock = app.predraft_lock.lock().await;
    let project_id = q.project_id.clone().context("project_id required")?;
    let project = crate::projects::get(app, &project_id).await?.context("folder not found")?;
    ensure!(project.home_git, "{} is not a Git folder of Home", project.name);
    let branch = q.branch.clone().context("branch required")?;
    ensure!(branch.starts_with("lp/"), "a Local PR needs a Launchpad branch (lp/…)");
    // Never a second Local PR of a branch: a retry, or a later `work finish` after it was published, continues it.
    if let Some(mut p) = pick_for_branch(&list(app).await?, &project_id, &branch, true).cloned() {
        if q.session_id.is_some() && p.session_id != q.session_id {
            p.session_id = q.session_id.clone();
            save(app, &p).await?;
        }
        return Ok(p);
    }
    let dir = crate::home_git::ensure(app, &project).await?;
    // A merged branch with no new commit stays merged: a new Local PR of it would be empty.
    if let Some(m) = list(app).await?.into_iter().find(|p| p.project_id == project_id && p.branch == branch && !p.archived && p.merged.is_some()) {
        let ahead = git(app, &dir, &["rev-list", "--count", &format!("refs/heads/{}..refs/heads/{branch}", m.base_branch), "--"]).await.ok().and_then(|n| n.parse::<u64>().ok());
        ensure!(ahead != Some(0), "{branch} is already merged into {} (Local PR {})", m.base_branch, m.id);
    }
    let base_branch = match q.base_branch.clone().filter(|b| !b.is_empty()) {
        Some(b) => b,
        None => crate::home_git::default_branch(app, &project_id).await?,
    };
    let initial_base = git(app, &dir, &["rev-parse", "--verify", &format!("refs/heads/{base_branch}^{{commit}}")]).await.with_context(|| format!("{base_branch} not found on Home"))?;
    let id = uuid::Uuid::new_v4().to_string();
    let slug = branch.trim_start_matches("lp/").to_string();
    let user = app.github.get("/user").await.ok().and_then(|u| u["login"].as_str().map(str::to_string));
    let p = Predraft {
        default_remote_branch: format!("{}/{}", user.unwrap_or_else(|| "local".into()), slug),
        id,
        project_id,
        branch,
        base_branch,
        initial_base,
        title: q.title.unwrap_or_else(|| "Local pull request".into()),
        body: q.body.unwrap_or_default(),
        change_set: q.session_id.clone(),
        session_id: q.session_id,
        notes: vec![],
        archived: false,
        published_url: None,
        published_number: None,
        remote_branch: None,
        pushed_head: None,
        push_repo: None,
        created_at: crate::util::now_ms(),
        remote_sync_note: None,
        merged: None,
        linked_at: None,
        discarded_head: None,
        github_closed: false,
    };
    save(app, &p).await?;
    Ok(p)
}
/// For `work finish` when the branch's Local PR is already published (`pick_for_branch` continues it): where the
/// commits go and how to change the pull request's text. None for an unpublished one.
pub fn published_words(app: &App, p: &Predraft) -> Option<String> {
    let url = p.published_url.as_ref()?;
    let cli = app.paths.cli_command();
    Some(match p.linked_at {
        Some(_) => format!("Branch `{}` already has Local PR {}, linked to {url}, a pull request opened outside Launchpad: no new Local PR. Home does not push your commits to it, and Launchpad never changes its text: tell the owner what is left to push.", p.branch, p.id),
        None => format!("Branch `{}` already has Local PR {}, published as {url}: no new Local PR. Home pushes your commits to that pull request on its own once they reach Home (`{cli} pr show --id {}` shows `github`: the commit GitHub has, and `behind` while Home still has newer ones). If the title or description should change, run `{cli} pr update --id {} --github --title \"…\" --body-file <file>` (a bot's own Local PR; else ask the owner).", p.branch, p.id, p.id, p.id),
    })
}
/// Launch instructions for an agent that works on a Local PR's branch.
pub fn instruction(app: &App, p: &Predraft) -> String {
    match &p.published_url {
        Some(url) if p.linked_at.is_some() => format!(
            "You are continuing Local PR {} (branch `{}`), linked to {url}, a pull request opened outside Launchpad. Commit your work on this branch; Launchpad pushes it to Home, but Home does not push it to that pull request. Do not open another pull request. Comments and reviews still go through `launchpad suggest`; never post them yourself.",
            p.id, p.branch
        ),
        Some(url) => format!(
            "You are continuing Local PR {} (branch `{}`), published as {url}. Commit your work on this branch; Launchpad pushes it to Home and Home pushes it to the pull request. Never force-push or rewrite commits that are already pushed. Do not open another pull request. Comments and reviews still go through `launchpad suggest`; never post them yourself.",
            p.id, p.branch
        ),
        None => format!(
            "You are working on Local PR {} (branch `{}`). Commit your work on this branch; Launchpad pushes it to Home. Do not open a pull request on GitHub. When done, set the title and description with `{} pr update --title \"…\" --body-file <file>`.",
            p.id, p.branch, app.paths.cli_command()
        ),
    }
}

fn editable(p: &Predraft) -> Result<()> {
    ensure!(p.is_open(), "this Local PR is archived, published or merged");
    Ok(())
}
/// Pure: why `update` (the record only) refuses a published Local PR, with what to do instead. Its text is the pull
/// request's on GitHub: it changes only together with it (`update_published`), never silently in the record alone.
fn published_refusal(p: &Predraft) -> Option<String> {
    let url = p.published_url.as_ref().filter(|_| p.agents_can_work())?;
    Some(match p.linked_at {
        Some(_) => format!("this Local PR is linked to {url}, a pull request opened outside Launchpad: Launchpad never changes it; edit it on GitHub"),
        None => format!("this Local PR is published as {url}: its title and description are the pull request's; change both with `pr update --github` (action local-pr.update-published)"),
    })
}
/// Pure: why the title and description of a Local PR's pull request may not change on GitHub (`update_published`).
fn published_text_refusal(p: &Predraft) -> Option<&'static str> {
    if p.archived {
        Some("this Local PR is discarded")
    } else if p.merged.is_some() {
        Some("this Local PR is merged")
    } else if p.published_url.is_none() {
        Some("this Local PR is not published yet: change its text without --github; Publish uses it")
    } else if p.linked_at.is_some() {
        Some("this Local PR is linked to a pull request opened outside Launchpad: Launchpad never changes it; edit it on GitHub")
    } else {
        None
    }
}
/// The agent of the Local PR is not running.
fn agents_idle(app: &App, p: &Predraft) -> Result<()> {
    ensure!(
        !p.session_id.as_ref().and_then(|id| app.sessions.get(id)).is_some_and(|s| app.sessions.is_busy(&s) || s.status == SessionStatus::InTerminal),
        "the agent of this Local PR is running; wait for it to finish"
    );
    Ok(())
}
pub async fn update(app: &App, id: &str, q: Patch) -> Result<Predraft> {
    ensure_home(app)?;
    let _lock = app.predraft_lock.lock().await;
    let mut p = get(app, id).await?;
    if let Some(why) = published_refusal(&p) {
        anyhow::bail!("{why}");
    }
    editable(&p)?;
    if let Some(t) = q.title {
        ensure!(!t.trim().is_empty(), "title is empty");
        p.title = t;
    }
    if let Some(b) = q.body {
        p.body = b;
    }
    if let Some(n) = q.notes {
        p.notes = n;
    }
    save(app, &p).await?;
    Ok(p)
}
/// `update` here or on Home.
pub async fn update_anywhere(app: &App, id: &str, q: Patch) -> Result<Predraft> {
    if crate::home_git::here(app) {
        return update(app, id, q).await;
    }
    let body = json!({"title": q.title, "body": q.body, "notes": q.notes});
    Ok(serde_json::from_value(crate::home_link::home_request("PATCH", &format!("/api/predrafts/{id}"), Some(body)).await?)?)
}
pub async fn detail(app: &App, id: &str, fetch: bool) -> Result<Value> {
    ensure_home(app)?;
    let mut p = get(app, id).await?;
    let mut github_error: Option<String> = None;
    if let Some(project) = crate::projects::get(app, &p.project_id).await? {
        if fetch {
            crate::home_git::ensure(app, &project).await?;
            crate::home_git::refresh(app, &project).await?;
        }
        if let Some(merged) = close_if_contained(app, id).await? {
            p = merged;
        }
        // A published Local PR follows its pull request: merged on GitHub, merged here. A failed read is shown.
        if p.published_url.is_some() && p.merged.is_none() && !p.archived && sync_due(id, fetch) {
            match sync_github(app, id).await {
                Ok(Some(changed)) => p = changed,
                Ok(None) => {}
                Err(e) => github_error = Some(format!("{e:#}")),
            }
        }
    }
    let status = p.session_id.as_ref().and_then(|id| app.sessions.get(id)).map(|s| s.status.as_str().to_string());
    // A removed folder leaves the record readable so it can be discarded.
    let Some(project) = crate::projects::get(app, &p.project_id).await? else {
        return Ok(json!({"predraft":p,"status":status,"files":[],"commits":[],"base_ahead":0,"project_missing":true}));
    };
    let set = change_set(app, &p).await?;
    let dir = crate::home_git::ensure(app, &project).await?;
    let head = crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.branch)).await?;
    let base = crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.base_branch)).await?;
    let (Some(head), Some(base)) = (head, base) else {
        return Ok(json!({"predraft":p,"status":status,"files":[],"commits":[],"base_ahead":0,"project_id":project.id,"change_set":set,"default_remote_branch":p.remote_branch.clone().unwrap_or_else(|| p.default_remote_branch.clone())}));
    };
    if p.archived {
        return Ok(json!({"predraft":p,"status":status,"files":[],"commits":[],"base_ahead":0,"change_set":set}));
    }
    let github_error = github_error.map(|e| format!("Could not read the pull request's state on GitHub: {e}"));
    let merge_base = git(app, &dir, &["merge-base", &base, &head]).await?;
    let patch = git(app, &dir, &["-c", "core.quotepath=false", "diff", "--no-ext-diff", "--no-textconv", "--no-color", "--find-renames", &format!("{base}...{head}"), "--"]).await?;
    let commits = git(app, &dir, &["log", "--format=%h %s", &format!("{base}..{head}"), "--"]).await?;
    let ahead = git(app, &dir, &["rev-list", "--count", &format!("{head}..{base}")]).await?.parse::<u64>()?;
    let remote = p.remote_branch.clone().unwrap_or_else(|| p.default_remote_branch.clone());
    // A published Local PR: whether GitHub has the branch's commit on Home yet.
    let github = if p.published_url.is_some() { crate::home_git::follow_status(app, &p.project_id, &p.branch).await? } else { None };
    let sync = sync_words(&p, github.as_ref());
    Ok(json!({"predraft":p,"status":status,"github":github,"sync":sync,"github_error":github_error,"head":head,"base":merge_base,"base_ahead":ahead,"commits":commits.lines().collect::<Vec<_>>(),"files":crate::diff::parse_diff(&patch),"project_id":project.id,"fallback":false,"default_remote_branch":remote,"change_set":set}))
}
/// Pure: whether the branch's commits reach a published Local PR's pull request, in words (`pr show`). `pushed_head`
/// is only the commit of the first publication; `follow` (`home_git::follow_status`) is Home's push of later ones.
pub(crate) fn sync_words(p: &Predraft, follow: Option<&crate::home_git::FollowStatus>) -> Option<String> {
    let url = p.published_url.as_ref()?;
    let short = |c: &Option<String>| c.as_deref().map(|c| short(c).to_string()).unwrap_or_else(|| "nothing".into());
    Some(if p.merged.is_some() {
        format!("Merged ({url}).")
    } else if p.linked_at.is_some() {
        format!("Linked to {url}, opened outside Launchpad: Home pushes nothing to it; new commits stay on Home.")
    } else if p.github_closed {
        format!("{url} is closed on GitHub: Home pushes nothing more to it; the branch's next `work finish` opens a new Local PR.")
    } else {
        match follow {
            None => format!("Published as {url}, but Home does not push this branch to it (no follow): new commits stay on Home."),
            Some(f) if f.error.is_some() => format!("Home could not push {} to {url}: {}", short(&f.head), f.error.as_deref().unwrap_or_default()),
            Some(f) if f.behind => format!("Home pushes new commits to {url} on its own; GitHub has {}, Home has {} (not on GitHub yet).", short(&f.forwarded), short(&f.head)),
            Some(f) => format!("Up to date: {url} has the branch's commit {} on Home; Home pushes new commits there on its own.", short(&f.head)),
        }
    })
}
/// The other Local PRs of the same change set, with their folders and the commit shown (`head`, the one Publish
/// all publishes).
async fn change_set(app: &App, p: &Predraft) -> Result<Vec<Value>> {
    let Some(set) = &p.change_set else { return Ok(vec![]) };
    let projects = crate::projects::list(app).await?;
    let mut out = vec![];
    for o in list(app).await?.into_iter().filter(|o| o.change_set.as_ref() == Some(set) && o.id != p.id && !o.archived) {
        let folder = projects.iter().find(|f| f.id == o.project_id).map(|f| f.name.clone()).unwrap_or_default();
        let head = crate::home_git::tip(app, &o.project_id, &format!("refs/heads/{}", o.branch)).await.ok().flatten();
        out.push(json!({"id": o.id, "title": o.title, "folder": folder, "branch": o.branch, "head": head, "published_url": o.published_url, "merged": o.merged.is_some()}));
    }
    Ok(out)
}
pub async fn feedback(app: &App, id: &str) -> Result<()> {
    ensure_home(app)?;
    let _lock = app.predraft_lock.lock().await;
    let mut p = get(app, id).await?;
    editable(&p)?;
    agents_idle(app, &p)?;
    let session = p.session_id.clone().context("this Local PR has no linked session")?;
    ensure!(!p.notes.is_empty(), "write review notes first");
    let message = format!(
        "Please address these Local PR review notes on branch `{}`, commit your changes, and update the title and description with launchpad pr update. Do not open a pull request on GitHub.\n\n{}",
        p.branch,
        p.notes.iter().map(|n| format!("{}:\n{}", n.path.as_deref().unwrap_or("General"), match n.line { Some(line) => format!("Line {line} ({}): {}", n.side.as_deref().unwrap_or("new"), n.text), None => n.text.clone() })).collect::<Vec<_>>().join("\n\n")
    );
    let sent_notes = p.notes.clone();
    drop(_lock);
    crate::runners::send_anywhere(app, &session, &message, vec![], None).await?;
    let _lock = app.predraft_lock.lock().await;
    p = get(app, id).await?;
    if p.notes == sent_notes {
        p.notes.clear();
        save(app, &p).await?;
    }
    Ok(())
}
/// Discard (`local-pr.discard`: the owner's click, or an admin session's direct action): archives the Local PR
/// and deletes its branch on Home; the tip stays restorable for 30 days, and `reopen` puts it back.
pub async fn discard(app: &App, id: &str) -> Result<Predraft> {
    ensure_home(app)?;
    let _lock = app.predraft_lock.lock().await;
    let mut p = get(app, id).await?;
    editable(&p)?;
    agents_idle(app, &p)?;
    ensure!(p.pushed_head.is_none(), "branch was pushed during publication; retry Publish before discarding");
    if crate::projects::get(app, &p.project_id).await?.is_some() {
        p.discarded_head = crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.branch)).await?;
        crate::home_git::delete(app, &p.project_id, &p.branch, None).await?;
    }
    p.archived = true;
    save(app, &p).await?;
    Ok(p)
}
/// Pure: whether a discarded Local PR can be reopened, and the kept tip to restore its branch at (None: the
/// branch is on Home again, `tip`, and stays as it is). `other_open`: another open Local PR of the same branch.
fn reopen_restores(p: &Predraft, tip: Option<&str>, other_open: bool) -> Result<Option<String>> {
    ensure!(p.archived, "this Local PR is not discarded");
    ensure!(p.published_url.is_none() && p.merged.is_none(), "this Local PR was published or merged");
    ensure!(!other_open, "another open Local PR has the branch {}: review that one instead", p.branch);
    match (tip, &p.discarded_head) {
        (Some(_), _) => Ok(None),
        (None, Some(head)) => Ok(Some(head.clone())),
        (None, None) => anyhow::bail!("the branch {} is gone from Home and its tip was not recorded: restore it from the folder page first", p.branch),
    }
}
/// Reopen (`local-pr.reopen`, the undo of `discard`): restores the branch on Home at the tip it had when it was
/// discarded (a kept tip, 30 days) and lists the Local PR again.
pub async fn reopen(app: &App, id: &str) -> Result<Predraft> {
    ensure_home(app)?;
    let _lock = app.predraft_lock.lock().await;
    let mut p = get(app, id).await?;
    ensure!(crate::projects::get(app, &p.project_id).await?.is_some(), "the folder of this Local PR is no longer in Launchpad");
    let tip = crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.branch)).await?;
    let other_open = list(app).await?.iter().any(|o| o.id != p.id && o.project_id == p.project_id && o.branch == p.branch && o.is_open());
    if let Some(head) = reopen_restores(&p, tip.as_deref(), other_open)? {
        crate::home_git::restore(app, &p.project_id, &p.branch, &head).await.context("the branch tip is no longer kept on Home (kept 30 days)")?;
    }
    p.archived = false;
    p.discarded_head = None;
    save(app, &p).await?;
    Ok(p)
}
/// Merge on Home: pushes the reviewed commit to the base branch on the folder's remote, then fast-forwards it on
/// Home (`home_git::merge`); a refused push merges nothing. A branch behind its base goes back to its agent.
pub async fn merge_local(app: &App, id: &str, q: MergeLocal) -> Result<Predraft> {
    ensure_home(app)?;
    let _lock = app.predraft_lock.lock().await;
    let mut p = get(app, id).await?;
    editable(&p)?;
    ensure!(p.pushed_head.is_none(), "publication has started; finish it with Publish instead");
    agents_idle(app, &p)?;
    let project = crate::projects::get(app, &p.project_id).await?.context("folder not found")?;
    match crate::home_git::merge(app, &project, &p.branch, &q.head, &p.base_branch).await? {
        crate::home_git::MergeOutcome::Merged { head, note } => {
            p.remote_sync_note = Some(note);
            p.merged = Some(LocalMerge { head, at: crate::util::now_ms(), github: false });
            save(app, &p).await?;
            Ok(p)
        }
        crate::home_git::MergeOutcome::NeedsRebase { reason, .. } => {
            anyhow::bail!("{reason}; nothing was merged. Ask the agent to rebase onto {} (review note and Send to agent), then merge again", p.base_branch)
        }
    }
}
/// Marks the open Local PRs of `branch` as merged at `head`; returns the changed records.
fn mark_merged(list: Vec<Predraft>, project_id: &str, branch: &str, head: &str, at: i64) -> Vec<Predraft> {
    list.into_iter()
        .filter(|p| p.project_id == project_id && p.branch == branch && p.is_open())
        .map(|mut p| {
            p.merged = Some(LocalMerge { head: head.to_string(), at, github: false });
            p
        })
        .collect()
}
/// An open Local PR whose branch moved past where it started and has no commit beyond its base: its work is
/// in the base branch already (a worktree merge, or a merge outside Launchpad).
fn is_contained(p: &Predraft, head: &str, ahead: u64) -> bool {
    p.is_open() && ahead == 0 && !p.initial_base.is_empty() && head != p.initial_base
}
/// Home, after a worktree merge of `branch` (`worktrees::merge_on_home`): its open Local PRs leave the
/// review lists as merged at `head`.
pub async fn close_merged(app: &App, project_id: &str, branch: &str, head: &str) -> Result<()> {
    ensure_home(app)?;
    let _lock = app.predraft_lock.lock().await;
    for p in mark_merged(list(app).await?, project_id, branch, head, crate::util::now_ms()) {
        tracing::info!("Local PR {} merged with its worktree ({branch})", p.id);
        save(app, &p).await?;
    }
    Ok(())
}
/// Home: whether an open Local PR's branch is fully part of its base. Returns the branch tip when it is.
async fn contained_head(app: &App, p: &Predraft) -> Option<String> {
    if !p.is_open() {
        return None;
    }
    let head = crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.branch)).await.ok().flatten()?;
    let base = crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.base_branch)).await.ok().flatten()?;
    let dir = crate::home_git::mirror(app, &p.project_id);
    let ahead = git(app, &dir, &["rev-list", "--count", &format!("{base}..{head}"), "--"]).await.ok()?.parse::<u64>().ok()?;
    is_contained(p, &head, ahead).then_some(head)
}
/// Home: marks one Local PR merged when its branch is fully part of its base.
async fn close_if_contained(app: &App, id: &str) -> Result<Option<Predraft>> {
    let _lock = app.predraft_lock.lock().await;
    let mut p = get(app, id).await?;
    let Some(head) = contained_head(app, &p).await else { return Ok(None) };
    tracing::info!("Local PR {} is part of {} already: marked merged", p.id, p.base_branch);
    p.merged = Some(LocalMerge { head, at: crate::util::now_ms(), github: false });
    save(app, &p).await?;
    Ok(Some(p))
}
/// Home, at start and every few hours: open Local PRs whose branches are part of their base become merged.
pub async fn close_contained(app: &App) -> Result<()> {
    ensure_home(app)?;
    for p in list(app).await?.into_iter().filter(Predraft::is_open) {
        if crate::projects::get(app, &p.project_id).await?.is_some() {
            close_if_contained(app, &p.id).await?;
        }
    }
    Ok(())
}
/// What Home reads of a pull request on GitHub (`GET /repos/{repo}/pulls/{n}`) to link and reconcile a Local PR.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PrFacts {
    pub(crate) number: u64,
    pub(crate) url: String,
    /// `owner/name` of the repository the pull request is in, and its base branch.
    pub(crate) base_repo: String,
    pub(crate) base_ref: String,
    pub(crate) head_sha: String,
    pub(crate) head_ref: String,
    /// `owner/name` of the head branch's repository; None when GitHub no longer has it (a deleted fork).
    pub(crate) head_repo: Option<String>,
    pub(crate) closed: bool,
    /// When GitHub merged it (merge, squash or rebase), in milliseconds, with its merge commit.
    pub(crate) merged_at: Option<i64>,
    pub(crate) merge_commit: Option<String>,
}
/// Pure: the facts of a pull request answer; a malformed answer is an error, never an unmerged pull request.
pub(crate) fn pr_facts(v: &Value) -> Result<PrFacts> {
    let text = |p: &str| v.pointer(p).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let need = |p: &str| text(p).with_context(|| format!("GitHub's answer has no {p}"));
    let merged_at = match v.get("merged_at") {
        Some(Value::String(t)) => Some(time::OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339).context("GitHub's merged_at is not a time")?.unix_timestamp() * 1000),
        Some(Value::Null) | None => None,
        Some(_) => anyhow::bail!("GitHub's merged_at is not a time"),
    };
    ensure!(merged_at.is_some() || v["merged"].as_bool() != Some(true), "GitHub says merged without merged_at");
    let state = need("/state")?;
    ensure!(state == "open" || state == "closed", "GitHub's pull request state {state:?} is unknown");
    let head_sha = need("/head/sha")?;
    ensure!(head_sha.len() == 40 && head_sha.bytes().all(|b| b.is_ascii_hexdigit()), "GitHub's head commit is not a commit ID");
    Ok(PrFacts {
        number: v["number"].as_u64().context("GitHub's answer has no number")?,
        url: need("/html_url")?,
        base_repo: need("/base/repo/full_name")?,
        base_ref: need("/base/ref")?,
        head_sha,
        head_ref: need("/head/ref")?,
        head_repo: text("/head/repo/full_name"),
        closed: state == "closed",
        merged_at,
        merge_commit: text("/merge_commit_sha"),
    })
}
/// Pure: the pull request number the owner gave (`5369`, `#5369`, `owner/repo#5369` or its GitHub URL), which must
/// be in the folder's repository `origin`.
pub(crate) fn parse_pr_ref(input: &str, origin: &str) -> Result<u64> {
    let s = input.trim();
    let (repo, number) = if let Some(rest) = s.strip_prefix("https://github.com/") {
        let parts: Vec<&str> = rest.split(['/', '#', '?']).collect();
        ensure!(parts.len() >= 4 && parts[2] == "pull", "not a pull request URL: {s}");
        (Some(format!("{}/{}", parts[0], parts[1])), parts[3])
    } else if let Some((repo, n)) = s.split_once('#').filter(|(r, _)| !r.is_empty()) {
        (Some(repo.to_string()), n)
    } else {
        (None, s.trim_start_matches('#'))
    };
    if let Some(repo) = repo {
        ensure!(repo.eq_ignore_ascii_case(origin), "{repo} is not this folder's repository ({origin})");
    }
    let n: u64 = number.parse().with_context(|| format!("not a pull request number: {s}"))?;
    ensure!(n > 0, "not a pull request number: {s}");
    Ok(n)
}
/// Pure: whether `p` may be linked to pull request `number` of `origin`. `Ok(true)`: it is linked to it already (the
/// same link again changes nothing).
pub(crate) fn link_state(p: &Predraft, origin: &str, number: u64) -> Result<bool> {
    ensure!(!p.archived, "this Local PR was discarded");
    if let Some(url) = &p.published_url {
        let same = p.published_number == Some(number) && published_repo(url).is_some_and(|r| r.eq_ignore_ascii_case(origin));
        ensure!(same, "this Local PR is already published as {url}; it cannot be linked to another pull request");
        return Ok(true);
    }
    ensure!(p.merged.is_none(), "this Local PR is already merged on Home");
    ensure!(p.pushed_head.is_none(), "a publication of this Local PR has started: retry Publish, or Unlock it, before linking a pull request");
    Ok(false)
}
/// Pure: the strict checks of a link. The pull request is `number` of the folder's repository, targets the Local PR's
/// base branch, and its head is exactly the commit the owner reviewed, which is the branch's tip on Home.
pub(crate) fn check_link(p: &Predraft, origin: &str, number: u64, pr: &PrFacts, reviewed: &str, tip: &str) -> Result<()> {
    ensure!(pr.number == number, "GitHub answered pull request #{} for #{number}", pr.number);
    ensure!(pr.base_repo.eq_ignore_ascii_case(origin), "#{number} is a pull request of {}, not of this folder's repository {origin}", pr.base_repo);
    ensure!(published_repo(&pr.url).is_some_and(|r| r.eq_ignore_ascii_case(origin)), "GitHub's URL {} is not in {origin}", pr.url);
    ensure!(pr.base_ref == p.base_branch, "#{number} targets {}, but this Local PR targets {}", pr.base_ref, p.base_branch);
    ensure!(reviewed == tip, "the branch changed since review; review again");
    ensure!(pr.head_sha == tip, "#{number}'s head is {}, but this Local PR's branch is at {} on Home: they must be the same commit", short(&pr.head_sha), short(tip));
    Ok(())
}
fn short(c: &str) -> &str {
    &c[..12.min(c.len())]
}
/// `owner/name` of a GitHub pull request URL.
fn published_repo(url: &str) -> Option<String> {
    crate::git::github_repo(url.split("/pull/").next()?)
}
/// Pure: the link fields `link_pr` writes. Home pushed nothing and follows nothing: `pushed_head` stays None.
pub(crate) fn apply_link(p: &mut Predraft, origin: &str, pr: &PrFacts, at: i64) {
    p.published_url = Some(pr.url.clone());
    p.published_number = Some(pr.number);
    p.remote_branch = Some(pr.head_ref.clone());
    p.push_repo = pr.head_repo.clone().filter(|r| !r.eq_ignore_ascii_case(origin));
    p.linked_at = Some(at);
    p.remote_sync_note = Some(format!("Linked to {} ({}), opened outside Launchpad: Home pushes nothing to it.", pr.url, pr.head_ref));
}
/// What GitHub's state of a published Local PR's pull request changes in the record.
#[derive(Debug, PartialEq)]
pub(crate) enum Sync {
    /// Open, or already recorded.
    Nothing,
    Merged(LocalMerge),
    /// Shown on the Local PR (closed without merging, or merged without the newer commits of the branch).
    Note(String),
}
/// Pure: the change for a published Local PR. `contained`: the branch on Home has no commit beyond the pull
/// request's head (else the merge on GitHub left newer work out, and the record stays published with a note).
pub(crate) fn github_sync(p: &Predraft, pr: &PrFacts, contained: bool) -> Sync {
    if p.archived || p.merged.is_some() || p.published_url.is_none() {
        return Sync::Nothing;
    }
    let note = match pr.merged_at {
        Some(at) if contained => return Sync::Merged(LocalMerge { head: pr.merge_commit.clone().unwrap_or_else(|| pr.head_sha.clone()), at, github: true }),
        Some(_) => format!("{} was merged on GitHub at {}, but {} has newer commits on Home that are not in it: open a new Local PR for them.", pr.url, short(&pr.head_sha), p.branch),
        None if pr.closed => format!("{} was closed on GitHub without merging.", pr.url),
        None => return Sync::Nothing,
    };
    if p.remote_sync_note.as_deref() == Some(note.as_str()) { Sync::Nothing } else { Sync::Note(note) }
}
/// GitHub's pull request `number` of `repo`, read live.
async fn read_pr(app: &App, repo: &str, number: u64) -> Result<PrFacts> {
    ensure!(crate::github::valid_repo(repo), "invalid repository {repo}");
    let v = app.github.get(&format!("/repos/{repo}/pulls/{number}")).await.with_context(|| format!("read {repo}#{number} on GitHub"))?;
    pr_facts(&v).with_context(|| format!("read {repo}#{number} on GitHub"))
}
/// Whether the branch's tip on Home is part of the pull request's head: the same commit, else GitHub's comparison
/// (a commit GitHub does not have is newer work, never part of it). Other errors are errors.
async fn tip_in_pr(app: &App, repo: &str, tip: Option<&str>, pr: &PrFacts) -> Result<bool> {
    let Some(tip) = tip else { return Ok(true) };
    if tip == pr.head_sha {
        return Ok(true);
    }
    match app.github.get(&format!("/repos/{repo}/compare/{tip}...{}", pr.head_sha)).await {
        Ok(v) => Ok(matches!(v["status"].as_str(), Some("ahead" | "identical"))),
        Err(e) if e.chain().filter_map(|c| c.downcast_ref::<reqwest::Error>()).any(|r| matches!(r.status(), Some(reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::UNPROCESSABLE_ENTITY))) => Ok(false),
        Err(e) => Err(e.context("compare the branch with the pull request on GitHub")),
    }
}
/// Stops Home's pushes of the branch to a merged pull request (any follow of the branch whose pull request it is),
/// after a push in flight.
async fn stop_follow(app: &App, p: &Predraft) -> Result<()> {
    let Some(url) = &p.published_url else { return Ok(()) };
    if crate::home_git::unfollow(app, &p.project_id, &p.branch, url).await? {
        tracing::info!("Local PR {}: {url} merged, Home stops pushing {}", p.id, p.branch);
    }
    Ok(())
}
/// Owner click (`local-pr.link-pr`): links a pull request opened outside Launchpad to an open Local PR, after the strict
/// checks of `check_link` against GitHub's live answer. Reads GitHub only: no push, no pull request, no follow. A
/// merged pull request marks the Local PR merged at once. Serialized with Publish and Unlock; the same link again
/// changes nothing; a Local PR published or linked elsewhere, or with an unfinished publication, is refused.
pub async fn link_pr(app: &App, id: &str, q: LinkPr) -> Result<Predraft> {
    ensure_home(app)?;
    let publication = app.suggestion_locks.get(&format!("predraft-publish:{id}"));
    let _publication = publication.lock().await;
    let p = get(app, id).await?;
    let project = crate::projects::get(app, &p.project_id).await?.context("folder not found")?;
    ensure!(project.home_git, "{} is not a Git folder of Home", project.name);
    let origin = push_target(&crate::home_git::mirror(app, &p.project_id), None).await?.repo;
    let number = parse_pr_ref(&q.pr, &origin)?;
    if link_state(&p, &origin, number)? {
        return Ok(sync_locked(app, id).await?.unwrap_or(p));
    }
    let tip = crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.branch)).await?.context("the branch is not on Home")?;
    ensure!(tip == q.head, "the branch changed since review; review again");
    let pr = read_pr(app, &origin, number).await?;
    check_link(&p, &origin, number, &pr, &q.head, &tip)?;
    let _lock = app.predraft_lock.lock().await;
    let mut p = get(app, id).await?;
    ensure!(!link_state(&p, &origin, number)?, "this Local PR changed while GitHub was read; try again");
    let tip = crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.branch)).await?.context("the branch is not on Home")?;
    check_link(&p, &origin, number, &pr, &q.head, &tip)?;
    apply_link(&mut p, &origin, &pr, crate::util::now_ms());
    // Its head is the branch's tip: a merged pull request holds all of the branch.
    match github_sync(&p, &pr, true) {
        Sync::Merged(m) => p.merged = Some(m),
        Sync::Note(n) => p.remote_sync_note = Some(n),
        Sync::Nothing => {}
    }
    save(app, &p).await?;
    drop(_lock);
    tracing::info!("Local PR {id} linked to {} by the owner", pr.url);
    if pr.merged_at.is_some() {
        stop_follow(app, &p).await?;
    }
    Ok(p)
}
/// Reconciles a published Local PR with its pull request on GitHub: merged there (merge, squash or rebase) marks it
/// merged, keeping its GitHub link, and stops Home's pushes to it. Returns the changed record. A failed read changes
/// nothing and is returned as an error, never taken as "not merged".
pub async fn sync_github(app: &App, id: &str) -> Result<Option<Predraft>> {
    ensure_home(app)?;
    let publication = app.suggestion_locks.get(&format!("predraft-publish:{id}"));
    let _publication = publication.lock().await;
    sync_locked(app, id).await
}
/// `sync_github` under the publication lock.
async fn sync_locked(app: &App, id: &str) -> Result<Option<Predraft>> {
    let p = get(app, id).await?;
    let (Some(url), false, None) = (&p.published_url, p.archived, &p.merged) else { return Ok(None) };
    let (repo, number) = pull_request(&p)?;
    let pr = read_pr(app, &repo, number).await?;
    ensure!(pr.number == number && pr.base_repo.eq_ignore_ascii_case(&repo), "GitHub answered {}#{} for {url}", pr.base_repo, pr.number);
    // Merged on GitHub: Home never pushes there again, whatever the record says next.
    if pr.merged_at.is_some() {
        stop_follow(app, &p).await?;
    }
    let tip = crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.branch)).await?;
    let contained = pr.merged_at.is_some() && tip_in_pr(app, &repo, tip.as_deref(), &pr).await?;
    let _lock = app.predraft_lock.lock().await;
    let mut p = get(app, id).await?;
    // The branch moved while GitHub was read: the next check decides.
    if crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.branch)).await? != tip || p.published_url.as_deref() != Some(url.as_str()) {
        return Ok(None);
    }
    // Closed on GitHub (merged or not): the branch's next `work finish` opens a new Local PR. Reopened: it continues.
    let closed = pr.closed || pr.merged_at.is_some();
    let flag = p.github_closed != closed;
    p.github_closed = closed;
    match github_sync(&p, &pr, contained) {
        Sync::Nothing if !flag => return Ok(None),
        Sync::Nothing => {}
        Sync::Merged(m) => {
            tracing::info!("Local PR {id}: {url} merged on GitHub");
            p.merged = Some(m);
        }
        Sync::Note(n) => p.remote_sync_note = Some(n),
    }
    save(app, &p).await?;
    Ok(Some(p))
}
/// `owner/name` and number of a published Local PR's pull request.
fn pull_request(p: &Predraft) -> Result<(String, u64)> {
    let url = p.published_url.as_deref().context("this Local PR is not published")?;
    let repo = published_repo(url).with_context(|| format!("{url} is not a GitHub pull request"))?;
    let number = match p.published_number {
        Some(n) => n,
        None => url.split("/pull/").nth(1).and_then(|n| n.split(['/', '#', '?']).next()).and_then(|n| n.parse().ok()).with_context(|| format!("no pull request number in {url}"))?,
    };
    Ok((repo, number))
}
#[derive(Deserialize)]
pub struct PublishedText {
    pub title: Option<String>,
    pub body: Option<String>,
}
/// Changes the title and description of a published Local PR's pull request on GitHub, then the record, so both
/// stay the same (`pr update --github`, action `local-pr.update-published`): the owner's click, or a bot for its
/// own Local PR (`agent_publish_refusal`). Only pull requests Launchpad published, never a linked one. The body is
/// signed like Publish's, for `origin`; the same text again writes the same pull request (safe to retry). Nothing
/// changes when GitHub refuses.
pub async fn update_published(app: &App, id: &str, q: PublishedText, origin: crate::attribution::Origin) -> Result<Predraft> {
    ensure_home(app)?;
    let publication = app.suggestion_locks.get(&format!("predraft-publish:{id}"));
    let _publication = publication.lock().await;
    let mut p = get(app, id).await?;
    if let Some(why) = published_text_refusal(&p) {
        anyhow::bail!("{why}");
    }
    ensure!(q.title.is_some() || q.body.is_some(), "nothing to change: give a title, a body or both");
    if let Some(t) = &q.title {
        ensure!(!t.trim().is_empty(), "title is empty");
        p.title = t.clone();
    }
    if let Some(b) = &q.body {
        p.body = b.clone();
    }
    let (repo, number) = pull_request(&p)?;
    let mut patch = json!({});
    if q.title.is_some() {
        patch["title"] = json!(p.title);
    }
    if q.body.is_some() {
        patch["body"] = json!(published_body(app, &p, &published_siblings(app, &p).await?, origin));
    }
    app.github.request(Method::PATCH, &format!("/repos/{repo}/pulls/{number}"), Some(patch)).await.with_context(|| format!("update {repo}#{number} on GitHub"))?;
    let _lock = app.predraft_lock.lock().await;
    let mut now = get(app, id).await?;
    now.title = p.title;
    now.body = p.body;
    save(app, &now).await?;
    tracing::info!("Local PR {id}: title and description of {repo}#{number} updated");
    Ok(now)
}
/// When Home last read a Local PR's pull request for a page read (`detail`), by Local PR ID.
static LAST_SYNC: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, i64>>> = std::sync::LazyLock::new(Default::default);
/// A page read reads GitHub at most every 2 minutes per Local PR; Refresh always does.
const READ_SYNC_MS: i64 = 2 * 60_000;
fn sync_due(id: &str, force: bool) -> bool {
    let now = crate::util::now_ms();
    let mut last = LAST_SYNC.lock().unwrap_or_else(|e| e.into_inner());
    if !force && last.get(id).is_some_and(|t| now - t < READ_SYNC_MS) {
        return false;
    }
    last.insert(id.to_string(), now);
    true
}
/// Home, every 30 minutes: reconciles every published Local PR that is not merged yet with GitHub. Failures are
/// logged and change nothing.
pub async fn sync_published(app: &App) -> Result<()> {
    ensure_home(app)?;
    for p in list(app).await?.into_iter().filter(|p| p.published_url.is_some() && !p.archived && p.merged.is_none()) {
        if crate::projects::get(app, &p.project_id).await?.is_none() {
            continue;
        }
        if let Err(e) = sync_github(app, &p.id).await {
            tracing::warn!("Local PR {}: GitHub state not read: {e:#}", p.id);
        }
    }
    Ok(())
}
pub fn spawn(app: &App) {
    if !crate::home_git::here(app) {
        return;
    }
    let app = app.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(30 * 60));
        loop {
            tick.tick().await;
            if let Err(e) = sync_published(&app).await {
                tracing::warn!("Local PRs on GitHub: {e:#}");
            }
        }
    });
}
/// `origin`: who triggered it (the owner's Publish, or an agent's `launchpad pr publish` and When done), for the
/// attribution line.
pub async fn publish(app: &App, id: &str, q: Publish, posted: crate::attribution::Origin) -> Result<Predraft> {
    ensure_home(app)?;
    // Serialize retries of this publication without holding any global gate during network I/O.
    let publication = app.suggestion_locks.get(&format!("predraft-publish:{id}"));
    let _publication = publication.lock().await;
    let first = get(app, id).await?;
    let mirror = crate::home_git::mirror(app, &first.project_id);
    // A retry keeps the target of the first attempt.
    let fork = match (&first.pushed_head, q.fork, first.published_url.is_some()) {
        (Some(_), _, _) | (_, _, true) => first.push_repo.clone(),
        (None, true, false) => Some(user_fork(app, &mirror).await?),
        (None, false, false) => None,
    };
    let _lock = app.predraft_lock.lock().await;
    let mut p = get(app, id).await?;
    if p.published_url.is_some() {
        return Ok(p);
    }
    editable(&p)?;
    ensure!(!p.title.trim().is_empty(), "title is empty");
    git(app, &mirror, &["check-ref-format", "--branch", &q.remote_branch]).await?;
    ensure!(!q.remote_branch.starts_with('-'), "invalid remote branch");
    let origin = push_target(&mirror, None).await?.repo;
    let target = push_target(&mirror, fork.as_deref()).await?;
    // Home pushes exactly the reviewed commit; a newer push asks for another review.
    let head = crate::home_git::tip(app, &p.project_id, &format!("refs/heads/{}", p.branch)).await?.context("the branch is not on Home")?;
    ensure!(head == q.head, "the branch changed since review; review again");
    if let Some(remote) = &p.remote_branch {
        ensure!(remote == &q.remote_branch, "retry with the same remote branch");
    }
    if let Some(pushed) = &p.pushed_head {
        ensure!(pushed == &head, "publication already started for a different head");
    }
    p.pushed_head = Some(head.clone());
    p.push_repo = fork.clone();
    save(app, &p).await?;
    drop(_lock);
    if p.remote_branch.is_none() {
        let available: Result<()> = async {
            let exists = crate::home_git::git_in(app, &mirror, &["ls-remote", "--heads", &target.remote, &format!("refs/heads/{}", q.remote_branch)], 60).await?;
            ensure!(exists.is_empty(), "remote branch already exists; choose a new name");
            Ok(())
        }.await;
        let _lock = app.predraft_lock.lock().await;
        // Nothing was pushed if this read-only check failed: release the claim.
        p = get(app, id).await?;
        if let Err(e) = available {
            p.pushed_head = None;
            p.push_repo = None;
            save(app, &p).await?;
            return Err(e);
        }
        p.remote_branch = Some(q.remote_branch.clone());
        save(app, &p).await?;
    }
    if let Err(e) = crate::home_git::push(app, &p.project_id, &target.remote, &head, &q.remote_branch).await {
        // Unlock only when the remote proves nothing arrived; otherwise the claim stays for Publish or Unlock.
        let _lock = app.predraft_lock.lock().await;
        if remote_branch_head(app, &mirror, &target.remote, &q.remote_branch).await.is_ok_and(|h| h.is_none()) {
            p = get(app, id).await?;
            release(&mut p);
            save(app, &p).await?;
            return Err(e.context(format!("push to {} failed; nothing was pushed and the Local PR is unlocked", target.repo)));
        }
        return Err(e.context(format!("push to {} failed; retry Publish or Unlock the Local PR", target.repo)));
    }
    let owner = target.repo.split('/').next().context("repository owner")?;
    let pr_head = if target.repo == origin { q.remote_branch.clone() } else { format!("{owner}:{}", q.remote_branch) };
    let repo = origin;
    let mut query = reqwest::Url::parse(&format!("https://api.github.com/repos/{repo}/pulls"))?;
    query.query_pairs_mut().append_pair("state", "all").append_pair("head", &format!("{owner}:{}", q.remote_branch));
    let candidates = app.github.get(&format!("{}?{}", query.path(), query.query().unwrap_or_default())).await?;
    let found = candidates
        .as_array()
        .and_then(|a| a.iter().find(|v| v["head"]["ref"] == q.remote_branch && v["head"]["sha"] == head && v["base"]["ref"] == p.base_branch))
        .cloned();
    let body = published_body(app, &p, &published_siblings(app, &p).await?, posted);
    let pr = if let Some(v) = found {
        v
    } else {
        app.github.request(Method::POST, &format!("/repos/{repo}/pulls"), Some(json!({"title":p.title,"body":body,"head":pr_head,"base":p.base_branch,"draft":q.draft}))).await?
    };
    let _lock = app.predraft_lock.lock().await;
    p = get(app, id).await?;
    p.published_url = Some(pr["html_url"].as_str().context("PR URL missing")?.to_string());
    p.published_number = pr["number"].as_u64();
    save(app, &p).await?;
    // Later commits of the branch reach the pull request through Home.
    let follow = crate::home_git::Follow { remote: target.remote.clone(), branch: q.remote_branch.clone(), url: p.published_url.clone().unwrap_or_default(), session_id: p.session_id.clone(), forwarded: Some(head.clone()), error: None };
    crate::home_git::set_follow(app, &p.project_id, &p.branch, &follow).await?;
    Ok(p)
}
/// Home: why an agent may not publish Local PR `id` with this `launchpad pr publish` request (`POST
/// /api/predrafts/{id}/publish`, checked by `agent_auth` before `publish`). A bot publishes a Local PR of one of its own
/// sessions as a draft from the folder's own remote when its instructions say so (whoever asked it). When the owner
/// wrote in the calling session (`senders::owner_wrote`: they asked it), any agent publishes its own Local PRs, ready
/// for review too (`pr publish --ready`). `publish` then checks the reviewed head like the owner's Publish.
/// `action` `update-published` (`pr update --github`) is checked the same way, without the draft rule.
pub async fn agent_publish_refusal(app: &App, session_id: &str, id: &str, action: &str, body: &Value) -> Result<()> {
    let s = app.sessions.get(session_id).context("Home has no record of this session")?;
    let bot = match &s.launch_spec.bot {
        Some(b) => crate::bots::get(app, &b.id).await.ok(),
        None => None,
    };
    let asked = crate::senders::owner_wrote(app, session_id).await;
    let p = get(app, id).await?;
    let author_bot = p.session_id.as_deref().and_then(|a| app.sessions.get(a)).and_then(|a| a.launch_spec.bot).map(|b| b.id);
    let own = match &bot {
        Some(b) => author_bot.as_deref() == Some(b.id.as_str()),
        None => p.session_id.as_deref() == Some(session_id),
    };
    if let Some(why) = publish_refusal(bot.is_some(), asked, own, (action == "publish").then_some(body)) {
        anyhow::bail!("{why}");
    }
    Ok(())
}

/// Pure: `agent_publish_refusal`'s decision. `bot`: a bot's session; `asked`: the owner wrote in it; `own`: the Local
/// PR is the bot's (else the session's) own; `publish`: the publication's body (None: a text update).
fn publish_refusal(bot: bool, asked: bool, own: bool, publish: Option<&Value>) -> Option<&'static str> {
    if !bot && !asked {
        Some("an agent publishes its Local PRs or changes their pull requests only when the owner asked it in this session (bots: when their instructions say so); else prepare a ready card (actions local-pr.publish and local-pr.update-published)")
    } else if !own {
        Some("an agent publishes and changes only its own Local PRs (a bot: those of its own sessions)")
    } else if let Some(body) = publish
        && body["fork"] == Value::Bool(true)
    {
        Some("an agent publishes only from the folder's own remote (no fork); the owner publishes from a fork")
    } else if let Some(body) = publish
        && body["draft"] != Value::Bool(true)
        && !asked
    {
        Some("without the owner's request in this session, a bot publishes only draft pull requests (draft: true); the owner marks it ready for review, or asks you to publish it ready (`pr publish --ready`)")
    } else {
        None
    }
}

/// Published pull requests of the other Local PRs of the change set.
async fn published_siblings(app: &App, p: &Predraft) -> Result<Vec<String>> {
    let Some(set) = &p.change_set else { return Ok(vec![]) };
    Ok(list(app).await?.into_iter().filter(|o| o.change_set.as_ref() == Some(set) && o.id != p.id).filter_map(|o| o.published_url).collect())
}
/// The pull request's description: the Local PR's text, its change set's links, then the attribution line of
/// the agent that wrote it.
fn published_body(app: &App, p: &Predraft, links: &[String], origin: crate::attribution::Origin) -> String {
    let body = with_links(crate::attribution::unsigned(&p.body), links);
    match crate::attribution::github_line(app, p.session_id.as_deref(), origin) {
        Some(line) => crate::attribution::sign(&body, &line, crate::attribution::Separator::Blank),
        None => body,
    }
}
const LINKS: &str = "\n\n---\nPart of a change set: ";
fn with_links(body: &str, links: &[String]) -> String {
    let body = body.split(LINKS).next().unwrap_or(body);
    if links.is_empty() { body.to_string() } else { format!("{body}{LINKS}{}", links.join(", ")) }
}
#[derive(Deserialize)]
pub struct PublishSet {
    pub draft: bool,
    /// The reviewed commit of each open Local PR of the set, by Local PR ID.
    pub heads: std::collections::HashMap<String, String>,
}

/// Publish all: publishes every open Local PR of a change set (each with its default remote branch, at the
/// commit the owner reviewed), then links the pull requests to each other. Nothing is published when one
/// branch changed since review; a later failure stops there, and publishing again resumes.
pub async fn publish_set(app: &App, id: &str, q: PublishSet, origin: crate::attribution::Origin) -> Result<Vec<Predraft>> {
    ensure_home(app)?;
    let p = get(app, id).await?;
    let set = p.change_set.clone().context("this Local PR is not part of a change set")?;
    let members: Vec<Predraft> = list(app).await?.into_iter().filter(|o| o.change_set.as_ref() == Some(&set) && !o.archived && o.merged.is_none() && o.published_url.is_none()).collect();
    for m in &members {
        let reviewed = q.heads.get(&m.id).with_context(|| format!("{} was not reviewed: reload and review it again", m.title))?;
        let head = crate::home_git::tip(app, &m.project_id, &format!("refs/heads/{}", m.branch)).await?.with_context(|| format!("{} is not on Home", m.branch))?;
        ensure!(&head == reviewed, "{} changed since review: reload and review it again", m.title);
    }
    for m in &members {
        let remote_branch = m.remote_branch.clone().unwrap_or_else(|| m.default_remote_branch.clone());
        publish(app, &m.id, Publish { remote_branch, draft: q.draft, head: q.heads[&m.id].clone(), fork: false }, origin).await.with_context(|| format!("publish {}", m.title))?;
    }
    let published: Vec<Predraft> = list(app).await?.into_iter().filter(|o| o.change_set.as_ref() == Some(&set) && o.published_url.is_some()).collect();
    for m in &published {
        let others: Vec<String> = published.iter().filter(|o| o.id != m.id).filter_map(|o| o.published_url.clone()).collect();
        let (Some(url), Some(number)) = (&m.published_url, m.published_number) else { continue };
        let Some(repo) = crate::git::github_repo(url.split("/pull/").next().unwrap_or_default()) else { continue };
        if let Err(e) = app.github.request(Method::PATCH, &format!("/repos/{repo}/pulls/{number}"), Some(json!({"body": published_body(app, m, &others, origin)}))).await {
            tracing::warn!("link {url} to its change set: {e:#}");
        }
    }
    Ok(published)
}

/// The commit of a remote branch, `None` when the branch does not exist.
async fn remote_branch_head(app: &App, mirror: &Path, remote: &str, branch: &str) -> Result<Option<String>> {
    let out = crate::home_git::git_in(app, mirror, &["ls-remote", "--heads", remote, &format!("refs/heads/{branch}")], 60).await?;
    Ok(out.split_whitespace().next().map(str::to_string))
}
/// Ends an unfinished publication.
fn release(p: &mut Predraft) {
    p.pushed_head = None;
    p.remote_branch = None;
    p.push_repo = None;
}
/// Owner click: unlock a Local PR whose publication did not finish. A branch that already reached the
/// remote keeps its name and target, so the next Publish updates it.
pub async fn unlock(app: &App, id: &str) -> Result<Predraft> {
    ensure_home(app)?;
    let publication = app.suggestion_locks.get(&format!("predraft-publish:{id}"));
    let _publication = publication.lock().await;
    let p = get(app, id).await?;
    editable(&p)?;
    ensure!(p.pushed_head.is_some(), "publication has not started");
    let mirror = crate::home_git::mirror(app, &p.project_id);
    let remote = match &p.remote_branch {
        Some(branch) => {
            let target = push_target(&mirror, p.push_repo.as_deref()).await?;
            remote_branch_head(app, &mirror, &target.remote, branch).await.context("could not read the remote branch; try again")?
        }
        None => None,
    };
    let _lock = app.predraft_lock.lock().await;
    let mut p = get(app, id).await?;
    editable(&p)?;
    if remote.is_some() {
        p.pushed_head = None;
    } else {
        release(&mut p);
    }
    save(app, &p).await?;
    Ok(p)
}

#[cfg(test)]
#[path = "predrafts_tests.rs"]
mod tests;

/// Closing references to issues in the folder's repository. The body is the stored association.
pub fn fixed_issues(body: &str) -> Vec<u64> {
    let words: Vec<&str> = body.split_whitespace().collect();
    let mut out = Vec::new();
    for pair in words.windows(2) {
        if !matches!(
            pair[0].to_ascii_lowercase().as_str(),
            "fix"
                | "fixes"
                | "fixed"
                | "close"
                | "closes"
                | "closed"
                | "resolve"
                | "resolves"
                | "resolved"
        ) {
            continue;
        }
        let Some(raw) = pair[1].strip_prefix('#') else {
            continue;
        };
        let digits = raw.trim_end_matches(['.', ',', ';', ':', ')']);
        if let Ok(n) = digits.parse::<u64>()
            && n > 0
            && !out.contains(&n)
        {
            out.push(n);
        }
    }
    out
}
#[cfg(test)]
mod issue_links_tests {
    #[test]
    fn closing_references_are_local_positive_and_unique() {
        assert_eq!(
            super::fixed_issues("Fixes #12. Closes #34; resolves #12"),
            vec![12, 34]
        );
        assert!(
            super::fixed_issues("See #12 fixes other/repo#2 closes #0 fixes #2oops").is_empty()
        );
    }
}
