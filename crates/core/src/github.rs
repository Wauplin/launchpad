//! GitHub REST and GraphQL client with rate limits. Nothing it reads is stored: every call goes to GitHub.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::RwLock;
use ts_rs::TS;

use crate::model::GitHubRef;
use crate::shellenv::UserEnv;

#[derive(Clone)]
pub struct GitHub {
    env: UserEnv,
    pub limits: Arc<RwLock<std::collections::HashMap<String, RateLimit>>>,
    http: reqwest::Client,
    api_origin: String,
    token: Arc<RwLock<Option<String>>>,
    /// The signed-in login, read once per process (`login`).
    login: Arc<RwLock<Option<String>>>,
}

/// An issue or a pull request, as shown in suggestions and context chips.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct GhItem {
    pub repo: String,
    pub number: u64,
    pub title: String,
    /// `issue` or `pr`.
    pub kind: String,
    /// `open`, `closed`, `merged` or `draft`.
    pub state: String,
    pub author: String,
    pub url: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, TS)]
pub struct RateLimit {
    pub remaining: i64,
    pub reset_at: i64,
    pub retry_at: Option<i64>,
}

/// The request may have reached GitHub; retrying a publication could duplicate it.
#[derive(Debug)]
pub struct DeliveryUncertain;
impl std::fmt::Display for DeliveryUncertain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GitHub delivery is uncertain; inspect GitHub before starting another attempt")
    }
}
impl std::error::Error for DeliveryUncertain {}

/// An owner or repository name as GitHub allows it: ASCII letters, digits, `-`, `_` and `.`, at most 100
/// characters, never `.` or `..` (so no `/`, `%` or empty name reaches a GitHub path).
pub fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// `owner/name` with both parts valid (`valid_name`).
pub fn valid_repo(full: &str) -> bool {
    full.split_once('/').is_some_and(|(o, r)| valid_name(o) && valid_name(r))
}

/// A GitHub API path with no dot segment (also percent-encoded, which URL parsers resolve too) and, under
/// `/repos/`, a valid owner and repository.
fn safe_path(path: &str) -> bool {
    let p = path.split(['?', '#']).next().unwrap_or("");
    let dots = |seg: &str| {
        let s = seg.to_ascii_lowercase().replace("%2e", ".");
        s == "." || s == ".."
    };
    if p.split('/').any(dots) || p.contains('\\') {
        return false;
    }
    match p.strip_prefix("/repos/") {
        Some(rest) => {
            let mut it = rest.split('/');
            matches!((it.next(), it.next()), (Some(o), Some(r)) if valid_name(o) && valid_name(r))
        }
        None => true,
    }
}

/// Home's GitHub client through exit routes (`status::http_client`'s settings).
static ROUTED: crate::egress::Clients = crate::egress::Clients::new(|b| b.user_agent(concat!("launchpad/", env!("CARGO_PKG_VERSION"))).timeout(Duration::from_secs(20)));

pub fn delivery_uncertain(e: &anyhow::Error) -> bool {
    e.downcast_ref::<DeliveryUncertain>().is_some()
}
fn send_error(e: reqwest::Error) -> anyhow::Error {
    if e.is_connect() || e.is_builder() { e.into() }
    else { anyhow::Error::new(e).context(DeliveryUncertain) }
}

impl GitHub {
    pub fn new(env: UserEnv) -> GitHub {
        GitHub {
            env,
            limits: Arc::new(RwLock::new(Default::default())),
            http: crate::status::http_client(),
            api_origin: "https://api.github.com".into(),
            token: Arc::new(RwLock::new(None)),
            login: Arc::new(RwLock::new(None)),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_test_origin(mut self, origin: String) -> Self {
        assert!(origin.starts_with("http://127.0.0.1:"));
        self.api_origin = origin;
        self.token = Arc::new(RwLock::new(Some("throwaway-test-token".into())));
        self
    }

    async fn token(&self, refresh: bool) -> Result<String> {
        if !refresh
            && let Some(t) = self.token.read().await.clone() {
            return Ok(t);
        }
        let t = crate::procs::output(&self.env, "gh", &["auth", "token"], None)
            .await
            .context("gh auth token")?;
        *self.token.write().await = Some(t.clone());
        Ok(t)
    }

    pub async fn request(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value> {
        anyhow::ensure!(
            path.starts_with('/') && !path.starts_with("//") && safe_path(path),
            "invalid GitHub path"
        );
        let resource = if path == "/graphql" { "graphql" } else { "core" };
        if let Some(limit) = self.limits.read().await.get(resource) {
            let until = limit.retry_at.unwrap_or(0).max(if limit.remaining == 0 { limit.reset_at } else { 0 });
            anyhow::ensure!(crate::util::now_ms()/1000 >= until, "GitHub {resource} rate limit; retry after {until}");
        }
        // Exit routes: an organization behind an IP allow list goes through its exit runner. An offline exit fails
        // here, before anything is sent (never DeliveryUncertain).
        let url = reqwest::Url::parse(&format!("{}{path}", self.api_origin)).context("invalid GitHub path")?;
        let (http, via) = ROUTED.pick(&self.http, &url).map_err(|m| anyhow::anyhow!("GitHub {path}: {m}"))?;
        for attempt in 0..2 {
            let token = self.token(attempt > 0).await?;
            let mut req = http
                .request(method.clone(), url.clone())
                .bearer_auth(&token)
                .header("Accept", "application/vnd.github+json")
                .header("User-Agent", "launchpad")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .timeout(Duration::from_secs(30));
            if let Some(body) = &body {
                req = req.json(body);
            }
            let res = match req.send().await {
                Ok(r) => r,
                // The exit refused or could not connect: nothing was sent, and the bridge says why.
                Err(e) if via.is_some() && let Some(m) = crate::egress::refusal(&e) => bail!("GitHub {path}: {m}"),
                Err(e) => return Err(send_error(e)),
            };
            if res.status() == reqwest::StatusCode::UNAUTHORIZED && attempt == 0 {
                continue;
            }
            let h = res.headers();
            let header = |name: &str| {
                h.get(name)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string)
            };
            let retry = header("retry-after")
                .and_then(|s| s.parse::<i64>().ok())
                .map(|s| crate::util::now_ms() / 1000 + s);
            if let (Some(resource), Some(remaining), Some(reset)) = (
                header("x-ratelimit-resource"),
                header("x-ratelimit-remaining"),
                header("x-ratelimit-reset"),
            ) {
                self.limits.write().await.insert(
                    resource,
                    RateLimit {
                        remaining: remaining.parse().unwrap_or(0),
                        reset_at: reset.parse().unwrap_or(0),
                        retry_at: retry,
                    },
                );
            }
            if !res.status().is_success() {
                let status = res.status();
                let error = anyhow::Error::new(res.error_for_status().unwrap_err())
                    .context(format!("GitHub {path}: {status}"));
                return Err(if status.is_server_error() || status == reqwest::StatusCode::REQUEST_TIMEOUT {
                    error.context(DeliveryUncertain)
                } else { error });
            }
            let bytes = res.bytes().await.context(DeliveryUncertain)?;
            return Ok(if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).context(DeliveryUncertain)?
            });
        }
        bail!("GitHub {path}: unauthorized")
    }

    /// Whether GitHub refuses `owner/name` to this daemon's address because its organization has an IP allow list
    /// (GitHub says so in the body of its 403, which git does not show). Read live, for the Clone offer.
    pub async fn ip_allow_listed(&self, repo: &str) -> bool {
        if !valid_repo(repo) {
            return false;
        }
        let Ok(url) = reqwest::Url::parse(&format!("{}/repos/{repo}", self.api_origin)) else { return false };
        let Ok((http, _)) = ROUTED.pick(&self.http, &url) else { return false };
        let Ok(token) = self.token(false).await else { return false };
        let res = http.get(url).bearer_auth(token).header("Accept", "application/vnd.github+json").header("User-Agent", "launchpad").timeout(Duration::from_secs(20)).send().await;
        let Ok(res) = res else { return false };
        res.status() == reqwest::StatusCode::FORBIDDEN && res.text().await.is_ok_and(|t| t.contains("IP allow list"))
    }

    pub async fn get(&self, path: &str) -> Result<Value> {
        self.request(reqwest::Method::GET, path, None).await
    }

    /// The signed-in GitHub login once `login` has read it, without a call.
    pub async fn known_login(&self) -> Option<String> {
        self.login.read().await.clone()
    }

    /// The signed-in GitHub login (`GET /user`), read once per process.
    pub async fn login(&self) -> Result<String> {
        if let Some(l) = self.login.read().await.clone() {
            return Ok(l);
        }
        let login = self.get("/user").await?["login"].as_str().context("GitHub /user without login")?.to_string();
        *self.login.write().await = Some(login.clone());
        Ok(login)
    }

    pub async fn graphql(&self, query: String) -> Result<Value> {
        let v = self
            .request(
                reqwest::Method::POST,
                "/graphql",
                Some(serde_json::json!({"query":query})),
            )
            .await?;
        // Keep partial data for inaccessible/deleted subjects; report errors if nothing succeeded.
        if v["data"].is_null() {
            bail!("GitHub GraphQL: {}", v["errors"]);
        }
        Ok(v["data"].clone())
    }

    /// Resolves a pasted link (issue, PR, comment) to a context reference with its title.
    pub async fn resolve_link(&self, url: &str) -> Result<GitHubRef> {
        let parsed = parse_link(url).context("not a GitHub issue, pull request or comment link")?;
        let item = self
            .get(&format!("/repos/{}/issues/{}", parsed.repo, parsed.number))
            .await?;
        let is_pr = item.get("pull_request").is_some();
        let kind = match parsed.anchor {
            Anchor::IssueComment => "comment",
            Anchor::ReviewComment => "review_comment",
            Anchor::None => {
                if is_pr {
                    "pr"
                } else {
                    "issue"
                }
            }
        };
        Ok(GitHubRef {
            url: parsed.canonical,
            kind: kind.into(),
            repo: parsed.repo,
            number: Some(parsed.number),
            title: item["title"].as_str().map(str::to_string),
        })
    }

    /// Issues and pull requests of a repository matching `q` (a number, or words of the title), read live
    /// from GitHub's search: the most recently updated ones when `q` is empty.
    pub async fn suggest(&self, repo: &str, q: &str) -> Result<Vec<GhItem>> {
        anyhow::ensure!(valid_repo(repo), "invalid repository");
        let q = q.trim().trim_start_matches('#').trim();
        if let Ok(n) = q.parse::<u64>() {
            return Ok(match self.get(&format!("/repos/{repo}/issues/{n}")).await {
                Ok(v) => item_from_rest(repo, &v).into_iter().collect(),
                Err(_) => Vec::new(),
            });
        }
        let path = if q.is_empty() {
            format!("/repos/{repo}/issues?state=all&sort=updated&direction=desc&per_page=12")
        } else {
            let query: String = format!("repo:{repo} {q} in:title").bytes()
                .map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { (b as char).to_string() } else { format!("%{b:02X}") })
                .collect();
            format!("/search/issues?q={query}&sort=updated&order=desc&per_page=12")
        };
        let v = self.get(&path).await?;
        let list = if q.is_empty() { &v } else { &v["items"] };
        Ok(list.as_array().map(|a| a.iter().filter_map(|i| item_from_rest(repo, i)).take(12).collect()).unwrap_or_default())
    }
}

fn item_from_rest(repo: &str, i: &Value) -> Option<GhItem> {
    let is_pr = i.get("pull_request").is_some();
    let state = if is_pr && i["pull_request"]["merged_at"].is_string() {
        "merged"
    } else if is_pr && i["draft"].as_bool() == Some(true) && i["state"] == "open" {
        "draft"
    } else {
        i["state"].as_str().unwrap_or("open")
    };
    Some(GhItem {
        repo: repo.to_string(),
        number: i["number"].as_u64()?,
        title: i["title"].as_str()?.to_string(),
        kind: if is_pr { "pr" } else { "issue" }.into(),
        state: state.into(),
        author: i["user"]["login"].as_str().unwrap_or("").to_string(),
        url: i["html_url"].as_str()?.to_string(),
        updated_at: i["updated_at"].as_str().unwrap_or("").to_string(),
    })
}

#[derive(Debug, PartialEq)]
enum Anchor {
    None,
    IssueComment,
    ReviewComment,
}

#[derive(Debug)]
struct ParsedLink {
    repo: String,
    number: u64,
    anchor: Anchor,
    canonical: String,
}

/// `https://github.com/o/r/issues/12`, `/pull/12`, `/pull/12/files`, with `#issuecomment-…` or `#discussion_r…`.
fn parse_link(url: &str) -> Option<ParsedLink> {
    let url = url.trim();
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))?;
    let (path, fragment) = match rest.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (rest, None),
    };
    let path = path.split('?').next().unwrap_or(path);
    let mut it = path.split('/');
    let (owner, repo, kind, number) = (it.next()?, it.next()?, it.next()?, it.next()?);
    if kind != "issues" && kind != "pull" {
        return None;
    }
    let number: u64 = number.parse().ok()?;
    let anchor = match fragment {
        Some(f) if f.starts_with("issuecomment-") => Anchor::IssueComment,
        Some(f)
            if f.starts_with("discussion_r")
                || f.starts_with("r") && f[1..].chars().all(|c| c.is_ascii_digit()) =>
        {
            Anchor::ReviewComment
        }
        _ => Anchor::None,
    };
    let base = format!("https://github.com/{owner}/{repo}/{kind}/{number}");
    let canonical = match (&anchor, fragment) {
        (Anchor::None, _) | (_, None) => base,
        (_, Some(f)) => format!("{base}#{f}"),
    };
    Some(ParsedLink {
        repo: format!("{owner}/{repo}"),
        number,
        anchor,
        canonical,
    })
}

/// The issues and pull requests a Markdown text names, first named first, without repeats (at most 20): links
/// (`https://github.com/o/r/pull/12`, `/issues/12`, with a comment anchor) and short references (`o/r#12`, GitHub's
/// owner and repository characters, a word boundary before the owner). Code blocks and code spans are skipped, and a
/// short reference inside a URL (`…/o/r#12`) is not one.
pub fn items_in_text(text: &str) -> Vec<GitHubRef> {
    let mut out: Vec<GitHubRef> = Vec::new();
    let mut add = |repo: String, number: u64, kind: &str, url: String| {
        if out.len() < 20 && !out.iter().any(|r| r.number == Some(number) && r.repo.eq_ignore_ascii_case(&repo)) {
            out.push(GitHubRef { url, kind: kind.into(), repo, number: Some(number), title: None });
        }
    };
    let mut fence: Option<(u8, usize)> = None;
    for line in text.lines() {
        let t = line.trim_start();
        let run = |c: u8| t.bytes().take_while(|b| *b == c).count();
        if let Some((c, n)) = fence {
            if run(c) >= n && t.trim_start_matches(c as char).trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some(c) = b"`~".iter().copied().find(|c| run(*c) >= 3) {
            fence = Some((c, run(c)));
            continue;
        }
        // Even segments between backticks are prose, odd ones code spans (an unclosed backtick stays prose).
        let parts: Vec<&str> = line.split('`').collect();
        let closed = if parts.len().is_multiple_of(2) { parts.len() - 1 } else { parts.len() };
        for (i, part) in parts.iter().enumerate() {
            if i % 2 == 1 && i < closed {
                continue;
            }
            for (repo, number, kind, url) in items_in_prose(part) {
                add(repo, number, kind, url);
            }
        }
    }
    out
}

/// One item found: repository, number, kind and canonical URL.
type Found = (String, u64, &'static str, String);

/// GitHub links and `owner/repo#N` references of prose without code, in order.
fn items_in_prose(s: &str) -> Vec<Found> {
    let b = s.as_bytes();
    let mut found: Vec<(usize, Found)> = Vec::new();
    // Links: up to a space or a closing bracket or quote, without trailing punctuation.
    for scheme in ["https://github.com/", "http://github.com/"] {
        for (at, _) in s.match_indices(scheme) {
            let end = s[at..].find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '<' | '"' | '\'' | '`')).map_or(s.len(), |e| at + e);
            let url = s[at..end].trim_end_matches(['.', ',', ';', ':', '!', '?']);
            if let Some(p) = parse_link(url).filter(|p| valid_repo(&p.repo)) {
                let pr = url[scheme.len()..].split('/').nth(2) == Some("pull");
                found.push((at, (p.repo, p.number, if pr { "pr" } else { "issue" }, p.canonical)));
            }
        }
    }
    let name = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.');
    for (hash, _) in s.match_indices('#') {
        let digits = b[hash + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        let after = b.get(hash + 1 + digits);
        if digits == 0 || digits > 10 || b[hash + 1] == b'0' || after.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')) {
            continue;
        }
        let repo_start = b[..hash].iter().rposition(|c| !name(*c)).map_or(0, |i| i + 1);
        if repo_start == 0 || b[repo_start - 1] != b'/' {
            continue;
        }
        let slash = repo_start - 1;
        let owner_start = b[..slash].iter().rposition(|c| !(c.is_ascii_alphanumeric() || *c == b'-')).map_or(0, |i| i + 1);
        let owner = &s[owner_start..slash];
        let repo = &s[repo_start..hash];
        let bounded = owner_start == 0 || !matches!(b[owner_start - 1], b'_' | b'.' | b'/' | b'@' | b'#' | b':' | b'\\');
        if !bounded || owner.is_empty() || owner.len() > 39 || owner.starts_with('-') || !valid_name(repo) {
            continue;
        }
        let Ok(number) = s[hash + 1..hash + 1 + digits].parse::<u64>() else { continue };
        let full = format!("{owner}/{repo}");
        found.push((owner_start, (full.clone(), number, "issue", format!("https://github.com/{full}/issues/{number}"))));
    }
    found.sort_by_key(|(at, _)| *at);
    found.into_iter().map(|(_, f)| f).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_in_text_finds_links_and_short_references_outside_code() {
        let names = |t: &str| items_in_text(t).into_iter().map(|r| format!("{}#{} {}", r.repo, r.number.unwrap(), r.url)).collect::<Vec<_>>();
        assert_eq!(
            names("See huggingface/huggingface_hub#5516, and (https://github.com/o/r/pull/7#issuecomment-1). Also huggingface/huggingface_hub#5516 again."),
            ["huggingface/huggingface_hub#5516 https://github.com/huggingface/huggingface_hub/issues/5516", "o/r#7 https://github.com/o/r/pull/7#issuecomment-1"]
        );
        assert_eq!(names("[the PR](https://github.com/a/b.js/pull/12): a/b.js#3"), ["a/b.js#12 https://github.com/a/b.js/pull/12", "a/b.js#3 https://github.com/a/b.js/issues/3"]);
        for none in [
            "`o/r#1` is code",
            "```\no/r#1\n```",
            "~~~md\nhttps://github.com/o/r/pull/2\n~~~",
            "https://example.com/o/r#3",
            "x.y/o/r#4",
            "mail@o/r#5",
            "o/r#6abc o/r#0 o/r#07 o/r#",
            "-o/r#8 o/..#9 _o/r#10",
            "https://github.com/o/r/commit/abc",
        ] {
            assert!(items_in_text(none).is_empty(), "{none}");
        }
        assert_eq!(names("start `code` o/r#11 `unclosed o/r#12").len(), 2);
        assert_eq!(names("```\ncode\n```\nafter o/r#13"), ["o/r#13 https://github.com/o/r/issues/13"]);
    }

    #[test]
    fn github_paths_stay_in_their_repository() {
        assert!(valid_repo("huggingface/huggingface_hub") && valid_repo("a-b/c.d_e"));
        for bad in ["a", "a/", "/b", "a/b/c", "a/..", "../b", "a/b%2Fc", "a/b c", "a/é"] {
            assert!(!valid_repo(bad), "{bad}");
        }
        assert!(safe_path("/repos/o/r/issues?state=all&q=a/../b") && safe_path("/notifications") && safe_path("/repos/o/r.js/pulls/1"));
        for bad in ["/repos/../../user/issues", "/repos/o/r/../../../user", "/repos/o/%2e%2E/x", "/repos/o/.%2e/x", "/repos/o", "/repos/o%2Fx/r", "/user/./x", "/repos/o/r\\..\\x"] {
            assert!(!safe_path(bad), "{bad}");
        }
    }

    #[test]
    fn links() {
        let p = parse_link("https://github.com/huggingface/huggingface_hub/pull/3420/files?w=1")
            .unwrap();
        assert_eq!(
            (p.repo.as_str(), p.number, p.anchor, p.canonical.as_str()),
            (
                "huggingface/huggingface_hub",
                3420,
                Anchor::None,
                "https://github.com/huggingface/huggingface_hub/pull/3420"
            )
        );
        let p = parse_link("https://github.com/a/b/issues/7#issuecomment-123").unwrap();
        assert_eq!(
            (p.anchor, p.canonical.as_str()),
            (
                Anchor::IssueComment,
                "https://github.com/a/b/issues/7#issuecomment-123"
            )
        );
        assert_eq!(
            parse_link("https://github.com/a/b/pull/7#discussion_r99")
                .unwrap()
                .anchor,
            Anchor::ReviewComment
        );
        assert!(parse_link("https://github.com/a/b/commit/abc").is_none());
        assert!(parse_link("https://example.com/a/b/issues/1").is_none());
    }
}

#[cfg(test)]
#[path = "github_publication_tests.rs"]
pub(crate) mod publication_tests;
