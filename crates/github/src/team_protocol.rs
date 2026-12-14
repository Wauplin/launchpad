//! Team notes protocol v1 (`protocol/team-notes/v1/README.md`): Home's own parser, validator, paths and canonical
//! writer. Pure: no network, no database. The extension's TypeScript module (`extension/src/team/protocol.ts`) follows
//! the same rules; both run the fixtures of `protocol/team-notes/v1/fixtures`. Home writes notes with it (`team.rs`)
//! and refuses every record it reads that does not pass it.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const VERSION: u64 = 1;
pub const MAX_BYTES: usize = 65_536;
const MAX_SAFE: u64 = 9_007_199_254_740_991;

/// The class of a refused record, shared with the TypeScript validator and the fixtures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorClass {
    Size,
    Json,
    Version,
    Envelope,
    Data,
    Path,
}

impl ErrorClass {
    pub fn code(self) -> &'static str {
        match self {
            Self::Size => "size",
            Self::Json => "json",
            Self::Version => "version",
            Self::Envelope => "envelope",
            Self::Data => "data",
            Self::Path => "path",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolError {
    pub class: ErrorClass,
    pub message: String,
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid team record ({}): {}", self.class.code(), self.message)
    }
}
impl std::error::Error for ProtocolError {}

type Checked<T = ()> = Result<T, ProtocolError>;
fn fail<T>(class: ErrorClass, message: impl Into<String>) -> Checked<T> {
    Err(ProtocolError { class, message: message.into() })
}
use ErrorClass::{Data, Envelope};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct By {
    pub hf: String,
    pub github: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub repo: String,
    pub number: u64,
    /// `pr` or `issue`.
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoteData {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Line {
    pub path: String,
    pub line: u64,
    pub side: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_line: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Public {
    Comment {
        body: String,
        #[serde(default, rename = "replyTo", skip_serializing_if = "Option::is_none")]
        reply_to: Option<String>,
    },
    Review {
        event: String,
        body: String,
        lines: Vec<Line>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Action {
    Close {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Reopen,
    Reviewers {
        users: Vec<String>,
        teams: Vec<String>,
    },
    Ready,
    Draft,
    Update,
    Merge {
        method: String,
    },
    Ci,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SuggestData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_context: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public: Option<Public>,
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckData {
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultData {
    pub suggestion: String,
    pub step: String,
    pub url: String,
}

/// The type's data; which one is decided by the record's `type` (`validate` checked they agree).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RecordData {
    Note(NoteData),
    Suggest(SuggestData),
    Ack(AckData),
    Result(ResultData),
}

/// One record, in canonical key order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub v: u64,
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub at: String,
    pub by: By,
    pub item: Item,
    pub data: RecordData,
}

/// Pure: whether a JSON text repeats a key in one object (serde_json keeps only one). Assumes valid JSON.
pub fn has_duplicate_keys(text: &str) -> bool {
    struct Frame {
        object: bool,
        keys: std::collections::HashSet<String>,
        expect_key: bool,
    }
    let b = text.as_bytes();
    let mut stack: Vec<Frame> = vec![];
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' => stack.push(Frame { object: true, keys: Default::default(), expect_key: true }),
            b'[' => stack.push(Frame { object: false, keys: Default::default(), expect_key: false }),
            b'}' | b']' => {
                stack.pop();
            }
            b',' => {
                if let Some(top) = stack.last_mut().filter(|t| t.object) {
                    top.expect_key = true;
                }
            }
            b'"' => {
                let mut j = i + 1;
                while j < b.len() && b[j] != b'"' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                if let Some(top) = stack.last_mut().filter(|t| t.object && t.expect_key) {
                    let key: String = serde_json::from_str(&text[i..=j.min(b.len() - 1)]).unwrap_or_default();
                    if !top.keys.insert(key) {
                        return true;
                    }
                    top.expect_key = false;
                }
                i = j;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn is_uuid4(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { *c == b'-' } else { c.is_ascii_digit() || (b'a'..=b'f').contains(c) })
        && b[14] == b'4'
        && matches!(b[19], b'8' | b'9' | b'a' | b'b')
}
fn chars_in(s: &str, max: usize, ok: impl Fn(char) -> bool) -> bool {
    !s.is_empty() && s.len() <= max && s.chars().all(ok)
}
fn is_hf(s: &str) -> bool {
    chars_in(s, 96, |c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}
fn is_login(s: &str) -> bool {
    chars_in(s, 39, |c| c.is_ascii_alphanumeric() || c == '-') && s.as_bytes()[0] != b'-'
}
/// Pure: a GitHub login as `by.github` takes it.
pub fn valid_login(s: &str) -> bool {
    is_login(s)
}
fn is_owner(s: &str) -> bool {
    chars_in(s, 39, |c| c.is_ascii_alphanumeric() || c == '-')
}
fn is_name(s: &str) -> bool {
    chars_in(s, 100, |c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) && s != "." && s != ".."
}
fn is_team(s: &str) -> bool {
    s.split_once('/').is_some_and(|(o, n)| is_owner(o) && chars_in(n, 100, |c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')))
}
fn is_head(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn non_empty(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())
}
fn positive(v: Option<&Value>) -> Option<u64> {
    v.and_then(Value::as_u64).filter(|n| (1..=MAX_SAFE).contains(n))
}
fn control(s: &str) -> bool {
    s.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f)
}

/// Pure: a valid `at`: `YYYY-MM-DDTHH:MM:SS.sssZ`, a real UTC date.
pub fn valid_at(at: &str) -> bool {
    let b = at.as_bytes();
    let digits = |r: std::ops::Range<usize>| r.clone().all(|i| b[i].is_ascii_digit());
    if b.len() != 24 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'.' || b[23] != b'Z' || !(digits(0..4) && digits(5..7) && digits(8..10) && digits(11..13) && digits(14..16) && digits(17..19) && digits(20..23)) {
        return false;
    }
    let n = |r: std::ops::Range<usize>| at[r].parse::<u32>().unwrap_or(u32::MAX);
    chrono::NaiveDate::from_ymd_opt(n(0..4) as i32, n(5..7), n(8..10)).is_some() && chrono::NaiveTime::from_hms_milli_opt(n(11..13), n(14..16), n(17..19), n(20..23)).is_some()
}

fn keys(o: &Map<String, Value>, required: &[&str], optional: &[&str], class: ErrorClass, what: &str) -> Checked {
    for k in required {
        if !o.contains_key(*k) {
            return fail(class, format!("{what}: missing {k}"));
        }
    }
    for k in o.keys() {
        if !required.contains(&k.as_str()) && !optional.contains(&k.as_str()) {
            return fail(class, format!("{what}: unknown key {k}"));
        }
    }
    Ok(())
}

fn uuid(v: Option<&Value>, what: &str) -> Checked {
    if v.and_then(Value::as_str).is_some_and(is_uuid4) { Ok(()) } else { fail(Data, format!("{what} must be a lowercase UUID v4")) }
}

fn check_line(l: &Value) -> Checked {
    let Some(l) = l.as_object() else { return fail(Data, "a review line must be an object") };
    keys(l, &["path", "line", "side", "body"], &["startLine"], Data, "review line")?;
    let p = l["path"].as_str().unwrap_or("");
    if p.is_empty() || p.len() > 1000 || p.starts_with('/') || p.contains('\\') || control(p) || p.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
        return fail(Data, "a review line needs a relative path");
    }
    let Some(line) = positive(l.get("line")) else { return fail(Data, "a review line needs a positive line") };
    if !matches!(l["side"].as_str(), Some("LEFT" | "RIGHT")) {
        return fail(Data, "a review line side is LEFT or RIGHT");
    }
    if !non_empty(l.get("body")) {
        return fail(Data, "a review line needs a body");
    }
    if l.contains_key("startLine") && positive(l.get("startLine")).is_none_or(|s| s > line) {
        return fail(Data, "startLine must be positive and not after line");
    }
    Ok(())
}

/// What `public` is, for the action rules: `Some((is_review, event))`.
fn check_public(p: &Value, pr: bool) -> Checked<(bool, String)> {
    let Some(p) = p.as_object() else { return fail(Data, "public must be an object") };
    match p.get("kind").and_then(Value::as_str) {
        Some("comment") => {
            keys(p, &["kind", "body"], &["replyTo"], Data, "public comment")?;
            if !non_empty(p.get("body")) {
                return fail(Data, "a public comment needs a body");
            }
            if let Some(r) = p.get("replyTo") {
                let r = r.as_str().unwrap_or("");
                let num = |rest: &str| !rest.is_empty() && rest.len() <= 16 && !rest.starts_with('0') && rest.bytes().all(|c| c.is_ascii_digit());
                let ok = r.strip_prefix("issuecomment-").is_some_and(num) || (pr && r.strip_prefix("discussion_r").is_some_and(num));
                if !ok {
                    return fail(Data, "public.replyTo must be issuecomment-<n>, or discussion_r<n> on a pull request");
                }
            }
            Ok((false, String::new()))
        }
        Some("review") => {
            if !pr {
                return fail(Data, "a review is only for pull requests");
            }
            keys(p, &["kind", "event", "body", "lines"], &[], Data, "public review")?;
            let event = p["event"].as_str().unwrap_or("");
            if !matches!(event, "COMMENT" | "APPROVE" | "REQUEST_CHANGES") {
                return fail(Data, "public.event must be COMMENT, APPROVE or REQUEST_CHANGES");
            }
            let Some(body) = p["body"].as_str() else { return fail(Data, "public.body must be a string") };
            let Some(lines) = p["lines"].as_array() else { return fail(Data, "public.lines must be an array") };
            for l in lines {
                check_line(l)?;
            }
            if body.trim().is_empty() && lines.is_empty() && event != "APPROVE" {
                return fail(Data, "an empty review body needs lines or APPROVE");
            }
            Ok((true, event.to_string()))
        }
        _ => fail(Data, "public.kind must be comment or review"),
    }
}

fn check_action(a: &Value, pr: bool, public: Option<&(bool, String)>) -> Checked {
    let Some(a) = a.as_object() else { return fail(Data, "an action must be an object") };
    let op = a.get("op").and_then(Value::as_str).unwrap_or("");
    let pr_only = || if pr { Ok(()) } else { fail(Data, format!("{op} is only for pull requests")) };
    match op {
        "close" | "reopen" => {
            keys(a, &["op"], if op == "close" && !pr { &["reason"] } else { &[] }, Data, op)?;
            if a.contains_key("reason") && !matches!(a["reason"].as_str(), Some("completed" | "not-planned")) {
                return fail(Data, "close.reason is completed or not-planned");
            }
            if public.is_some_and(|p| p.0) {
                return fail(Data, format!("{op} goes alone or with a comment"));
            }
        }
        "reviewers" => {
            pr_only()?;
            keys(a, &["op", "users", "teams"], &[], Data, op)?;
            let (Some(users), Some(teams)) = (a["users"].as_array(), a["teams"].as_array()) else { return fail(Data, "reviewers needs users and teams arrays") };
            if users.is_empty() && teams.is_empty() {
                return fail(Data, "reviewers needs at least one user or team");
            }
            if !users.iter().all(|u| u.as_str().is_some_and(is_login)) || !teams.iter().all(|t| t.as_str().is_some_and(is_team)) {
                return fail(Data, "reviewers takes GitHub logins and org/team slugs");
            }
            let distinct = |l: &Vec<Value>| l.iter().collect::<std::collections::HashSet<_>>().len() == l.len();
            if !distinct(users) || !distinct(teams) {
                return fail(Data, "reviewers lists each one once");
            }
        }
        "ready" | "draft" | "update" | "ci" => {
            pr_only()?;
            keys(a, &["op"], &[], Data, op)?;
            if public.is_some() {
                return fail(Data, format!("{op} goes alone"));
            }
        }
        "merge" => {
            pr_only()?;
            keys(a, &["op", "method"], &[], Data, op)?;
            if !matches!(a["method"].as_str(), Some("squash" | "merge" | "rebase")) {
                return fail(Data, "merge.method is squash, merge or rebase");
            }
            if public.is_some_and(|p| !(p.0 && p.1 == "APPROVE")) {
                return fail(Data, "merge goes alone or after an APPROVE review");
            }
        }
        _ => return fail(Data, "unknown action"),
    }
    Ok(())
}

fn check_data(kind: &str, data: &Value, agent: bool, repo: &str, number: u64, pr: bool) -> Checked {
    let Some(d) = data.as_object() else { return fail(Data, "data must be an object") };
    let head = |required: bool| -> Checked {
        match (pr, d.get("head")) {
            (false, Some(_)) => fail(Data, "head is only for pull requests"),
            (true, None) if required => fail(Data, "a pull request suggestion needs head"),
            (true, Some(h)) if !h.as_str().is_some_and(is_head) => fail(Data, "head must be 40 lowercase hex digits"),
            _ => Ok(()),
        }
    };
    match kind {
        "note" => {
            keys(d, &["text"], &["replyTo", "head"], Data, "note")?;
            if !non_empty(d.get("text")) {
                return fail(Data, "a note needs text");
            }
            if d.contains_key("replyTo") {
                uuid(d.get("replyTo"), "replyTo")?;
            }
            head(false)
        }
        "suggest" => {
            keys(d, &["actions"], &["teamContext", "noteId", "supersedes", "head", "public"], Data, "suggest")?;
            if d.contains_key("teamContext") && !non_empty(d.get("teamContext")) {
                return fail(Data, "teamContext must not be empty");
            }
            for k in ["noteId", "supersedes"] {
                if d.contains_key(k) {
                    uuid(d.get(k), k)?;
                }
            }
            head(true)?;
            let public = d.get("public").map(|p| check_public(p, pr)).transpose()?;
            let Some(actions) = d["actions"].as_array() else { return fail(Data, "actions must be an array") };
            if actions.len() > 1 {
                return fail(Data, "at most one action");
            }
            if actions.is_empty() && public.is_none() {
                return fail(Data, "a suggestion needs public text or an action");
            }
            for a in actions {
                check_action(a, pr, public.as_ref())?;
            }
            Ok(())
        }
        "ack" => {
            keys(d, &["ids"], &[], Data, "ack")?;
            if agent {
                return fail(Data, "only people acknowledge");
            }
            let Some(ids) = d["ids"].as_array().filter(|l| (1..=100).contains(&l.len())) else { return fail(Data, "ack.ids holds 1 to 100 ids") };
            for id in ids {
                uuid(Some(id), "ack.ids")?;
            }
            if ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len() {
                return fail(Data, "ack.ids are distinct");
            }
            Ok(())
        }
        "result" => {
            keys(d, &["suggestion", "step", "url"], &[], Data, "result")?;
            uuid(d.get("suggestion"), "result.suggestion")?;
            if !matches!(d["step"].as_str(), Some("public" | "action:0")) {
                return fail(Data, "result.step is public or action:0");
            }
            let url = d["url"].as_str().unwrap_or("").to_lowercase();
            let base = format!("https://github.com/{}/", repo.to_lowercase());
            let ok = url.strip_prefix(&base).is_some_and(|rest| {
                let (path, fragment) = rest.split_once('#').map_or((rest, None), |(p, f)| (p, Some(f)));
                let target = path.strip_prefix("pull/").or_else(|| path.strip_prefix("issues/"));
                target == Some(number.to_string().as_str()) && fragment.is_none_or(|f| chars_in(f, 200, |c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))
            });
            if !ok {
                return fail(Data, "result.url must link this item on github.com");
            }
            Ok(())
        }
        _ => fail(Envelope, "type must be note, suggest, ack or result"),
    }
}

/// Validates a parsed record (no path check): version, envelope, then the type's data.
pub fn validate(value: &Value) -> Checked {
    let Some(o) = value.as_object() else { return fail(ErrorClass::Json, "a record is a JSON object") };
    let Some(v) = o.get("v") else { return fail(Envelope, "missing v") };
    if v.as_u64() != Some(VERSION) || !v.is_u64() {
        return fail(ErrorClass::Version, format!("unsupported version {v}"));
    }
    keys(o, &["v", "id", "type", "at", "by", "item", "data"], &[], Envelope, "record")?;
    if !o["id"].as_str().is_some_and(is_uuid4) {
        return fail(Envelope, "id must be a lowercase UUID v4");
    }
    let kind = o["type"].as_str().unwrap_or("");
    if !matches!(kind, "note" | "suggest" | "ack" | "result") {
        return fail(Envelope, "type must be note, suggest, ack or result");
    }
    if !o["at"].as_str().is_some_and(valid_at) {
        return fail(Envelope, "at must be UTC with three fractional digits");
    }
    let Some(by) = o["by"].as_object() else { return fail(Envelope, "by must be an object") };
    keys(by, &["hf", "github"], &["agent"], Envelope, "by")?;
    if !by["hf"].as_str().is_some_and(is_hf) {
        return fail(Envelope, "by.hf must be a Hugging Face account name");
    }
    if !by["github"].as_str().is_some_and(is_login) {
        return fail(Envelope, "by.github must be a GitHub login");
    }
    if let Some(a) = by.get("agent")
        && !a.as_str().is_some_and(|a| !a.trim().is_empty() && a.chars().count() <= 100 && !control(a))
    {
        return fail(Envelope, "by.agent must be a short label");
    }
    let Some(item) = o["item"].as_object() else { return fail(Envelope, "item must be an object") };
    keys(item, &["repo", "number", "kind"], &[], Envelope, "item")?;
    let repo = item["repo"].as_str().unwrap_or("");
    if !repo.split_once('/').is_some_and(|(owner, name)| is_owner(owner) && is_name(name)) {
        return fail(Envelope, "item.repo must be owner/name on github.com");
    }
    let Some(number) = positive(item.get("number")) else { return fail(Envelope, "item.number must be a positive safe integer") };
    let pr = match item["kind"].as_str() {
        Some("pr") => true,
        Some("issue") => false,
        _ => return fail(Envelope, "item.kind must be pr or issue"),
    };
    check_data(kind, &o["data"], by.contains_key("agent"), repo, number, pr)
}

/// Pure: `at` without `-`, `:` and `.` (`20261214T090000000Z`).
pub fn compact_at(at: &str) -> String {
    at.chars().filter(|c| !matches!(c, '-' | ':' | '.')).collect()
}

/// Pure: the prefix of an item's records (with a final slash).
pub fn item_prefix(repo: &str, number: u64) -> String {
    format!("v1/items/{}/{number}/", repo.to_lowercase())
}

/// Pure: where a record goes in the bucket.
pub fn path_of(r: &Record) -> String {
    format!("{}{}.{}.{}.{}.json", item_prefix(&r.item.repo, r.item.number), compact_at(&r.at), r.by.hf, r.kind, r.id)
}

/// Pure: numbers written with a fraction or an exponent that are whole (`1.0`, `1e3`) become integers, as JavaScript
/// reads them, so both validators accept and refuse the same bytes.
fn whole_numbers(v: &mut Value) {
    match v {
        Value::Number(n) if !n.is_u64() && !n.is_i64() => {
            if let Some(f) = n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() <= MAX_SAFE as f64) {
                *v = if f >= 0.0 { Value::from(f as u64) } else { Value::from(f as i64) };
            }
        }
        Value::Array(l) => l.iter_mut().for_each(whole_numbers),
        Value::Object(o) => o.values_mut().for_each(whole_numbers),
        _ => {}
    }
}

/// Parses and validates a record's bytes, and checks them against their path when given.
pub fn parse(text: &str, path: Option<&str>) -> Checked<Record> {
    if text.len() > MAX_BYTES {
        return fail(ErrorClass::Size, "a record holds at most 64 KiB");
    }
    let Ok(mut value) = serde_json::from_str::<Value>(text) else { return fail(ErrorClass::Json, "not JSON") };
    if has_duplicate_keys(text) {
        return fail(ErrorClass::Json, "a key is repeated");
    }
    whole_numbers(&mut value);
    validate(&value)?;
    let record: Record = serde_json::from_value(value).map_err(|e| ProtocolError { class: Data, message: format!("{e}") })?;
    if let Some(p) = path
        && path_of(&record) != p
    {
        return fail(ErrorClass::Path, "the path does not match the record");
    }
    Ok(record)
}

/// Pure: the record in canonical form (keys in protocol order, two spaces, LF, final newline).
pub fn canonical(r: &Record) -> String {
    let mut out = serde_json::to_string_pretty(r).expect("a record serializes");
    out.push('\n');
    out
}

/// Pure: `at` of a time in milliseconds (`2026-12-14T09:00:00.000Z`).
pub fn format_at(now_ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(now_ms).map(|t| t.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()).unwrap_or_default()
}

impl RecordData {
    /// The record type of this data.
    pub fn kind(&self) -> &'static str {
        match self {
            RecordData::Note(_) => "note",
            RecordData::Suggest(_) => "suggest",
            RecordData::Ack(_) => "ack",
            RecordData::Result(_) => "result",
        }
    }
}

/// A new record (a fresh UUID v4 unless `id` is given, `at` from `now_ms`), validated like any record a reader takes,
/// so a writer never uploads what readers refuse; the 64 KiB limit counts its written bytes.
pub fn new_record(by: By, item: Item, data: RecordData, now_ms: i64, id: Option<String>) -> Checked<Record> {
    let record = Record { v: VERSION, id: id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()), kind: data.kind().into(), at: format_at(now_ms), by, item, data };
    if canonical(&record).len() > MAX_BYTES {
        return fail(ErrorClass::Size, "a record holds at most 64 KiB once written");
    }
    validate(&serde_json::to_value(&record).expect("a record serializes"))?;
    Ok(record)
}

/// A new note (fresh UUID v4), validated like any record Home reads, so Home never uploads what readers refuse.
pub fn new_note(by: By, item: Item, data: NoteData, now_ms: i64) -> Checked<Record> {
    new_record(by, item, RecordData::Note(data), now_ms, None)
}

// Reduction: the state of one item from the objects of its prefix (the same rules as `reduce` of
// `extension/src/team/protocol.ts`, checked by `fixtures/reduce.json`).

/// Records whose `at` and upload time differ by more than this get a clock warning.
pub const SKEW_MS: i64 = 5 * 60_000;

/// One object of an item's prefix as the bucket lists it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawRecord {
    pub path: String,
    pub text: String,
    #[serde(default)]
    pub uploaded_at: Option<String>,
    #[serde(default)]
    pub hash: Option<String>,
}

/// A record left out or worth a look: `code` is invalid, version, duplicate, cross-item, principal, reference, cycle,
/// skew, changed or vanished.
#[derive(Clone, Debug, Serialize)]
pub struct Warning {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// A note or suggestion of the item's timeline.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub record: Record,
    pub path: String,
    pub uploaded_at: Option<String>,
    /// A reference names no record of the item yet: shown as waiting, never acted on.
    pub pending: bool,
    /// Suggestions that revise this one (`supersedes`), in display order.
    pub revised_by: Vec<String>,
    /// Confirmed GitHub actions of a suggestion, one per (step, url).
    pub results: Vec<Record>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ItemState {
    pub entries: Vec<Entry>,
    /// Per Hugging Face account: the IDs that person acknowledged (sorted).
    pub seen: std::collections::BTreeMap<String, Vec<String>>,
    pub pending: Vec<String>,
    pub quarantined: Vec<String>,
    pub warnings: Vec<Warning>,
}

/// The records a record refers to: (id, the types it may be, whether it is a revision).
fn refs_of(r: &Record) -> Vec<(String, &'static [&'static str], bool)> {
    match &r.data {
        RecordData::Note(n) => n.reply_to.iter().map(|id| (id.clone(), &["note", "suggest"][..], false)).collect(),
        RecordData::Suggest(s) => s.note_id.iter().map(|id| (id.clone(), &["note"][..], false)).chain(s.supersedes.iter().map(|id| (id.clone(), &["suggest"][..], true))).collect(),
        RecordData::Ack(a) => a.ids.iter().map(|id| (id.clone(), &["note", "suggest"][..], false)).collect(),
        RecordData::Result(x) => vec![(x.suggestion.clone(), &["suggest"][..], false)],
    }
}

fn principal(b: &By) -> (String, String) {
    (b.hf.clone(), b.agent.clone().unwrap_or_default())
}

fn millis(at: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(at).ok().map(|t| t.timestamp_millis())
}

/// Pure: the state of one item from the objects of its prefix, the same whatever their order. `previous` maps the
/// paths this client saw before to their content hash (a change or a disappearance is a warning).
pub fn reduce(raw: &[RawRecord], repo: &str, number: u64, previous: &std::collections::BTreeMap<String, String>) -> ItemState {
    use std::collections::{BTreeMap, BTreeSet, HashMap};
    let warn = |code: &'static str, message: &str, path: Option<&str>, id: Option<&str>| Warning { code, message: message.into(), path: path.map(str::to_string), id: id.map(str::to_string) };
    let mut warnings = vec![];
    let mut quarantined: BTreeSet<String> = BTreeSet::new();
    let prefix = item_prefix(repo, number);
    let paths: BTreeSet<&str> = raw.iter().map(|x| x.path.as_str()).collect();
    for path in previous.keys() {
        if path.starts_with(&prefix) && !paths.contains(path.as_str()) {
            warnings.push(warn("vanished", "a record this client saw before is gone from the bucket", Some(path), None));
        }
    }
    let mut sorted: Vec<&RawRecord> = raw.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.text.cmp(&b.text)));
    let mut by_id: BTreeMap<String, Vec<(Record, &RawRecord)>> = BTreeMap::new();
    for x in sorted {
        let record = match parse(&x.text, Some(&x.path)) {
            Ok(r) => r,
            Err(e) => {
                warnings.push(warn(if e.class == ErrorClass::Version { "version" } else { "invalid" }, &e.message, Some(&x.path), None));
                continue;
            }
        };
        if !x.path.starts_with(&prefix) {
            warnings.push(warn("cross-item", "a record of another item", Some(&x.path), Some(&record.id)));
            quarantined.insert(record.id);
            continue;
        }
        if let (Some(prev), Some(hash)) = (previous.get(&x.path), &x.hash)
            && prev != hash
        {
            warnings.push(warn("changed", "this record changed in the bucket after it was read", Some(&x.path), Some(&record.id)));
            quarantined.insert(record.id);
            continue;
        }
        by_id.entry(record.id.clone()).or_default().push((record, x));
    }
    let mut live: BTreeMap<String, (Record, &RawRecord)> = BTreeMap::new();
    for (id, list) in by_id {
        if quarantined.contains(&id) {
            continue;
        }
        if list.iter().any(|(_, r)| r.text != list[0].1.text) {
            warnings.push(warn("duplicate", "two different records share this id", None, Some(&id)));
            quarantined.insert(id);
            continue;
        }
        let first = list.into_iter().next().expect("one record");
        live.insert(id, first);
    }
    // Cycles among references: every member is quarantined.
    fn visit(id: &str, live: &BTreeMap<String, (Record, &RawRecord)>, state: &mut HashMap<String, u8>, stack: &mut Vec<String>, cyc: &mut Vec<String>) {
        state.insert(id.to_string(), 1);
        stack.push(id.to_string());
        for (r, _, _) in refs_of(&live[id].0) {
            if !live.contains_key(&r) {
                continue;
            }
            match state.get(&r) {
                Some(1) => {
                    let at = stack.iter().position(|s| *s == r).unwrap_or(0);
                    cyc.extend(stack[at..].iter().cloned());
                }
                None => visit(&r, live, state, stack, cyc),
                _ => {}
            }
        }
        stack.pop();
        state.insert(id.to_string(), 2);
    }
    let (mut state, mut stack, mut cyc) = (HashMap::new(), vec![], vec![]);
    for id in live.keys() {
        if !state.contains_key(id) {
            visit(id, &live, &mut state, &mut stack, &mut cyc);
        }
    }
    for m in cyc {
        if quarantined.insert(m.clone()) {
            warnings.push(warn("cycle", "its references form a cycle", None, Some(&m)));
        }
    }
    live.retain(|id, _| !quarantined.contains(id));
    // Wrong targets: a revision of another principal's suggestion, a reference to the wrong type.
    loop {
        let bad = live.iter().find_map(|(id, (r, _))| {
            refs_of(r).into_iter().find_map(|(target, want, revision)| {
                let t = &live.get(&target)?.0;
                if !want.contains(&t.kind.as_str()) {
                    Some((id.clone(), "reference"))
                } else if revision && principal(&t.by) != principal(&r.by) {
                    Some((id.clone(), "principal"))
                } else {
                    None
                }
            })
        });
        let Some((id, code)) = bad else { break };
        live.remove(&id);
        warnings.push(warn(code, if code == "principal" { "it revises a suggestion of someone else" } else { "a reference names a record of the wrong type" }, None, Some(&id)));
        quarantined.insert(id);
    }
    let pending: BTreeSet<String> = live.iter().filter(|(_, (r, _))| refs_of(r).iter().any(|(t, _, _)| !live.contains_key(t))).map(|(id, _)| id.clone()).collect();
    for (id, (r, x)) in &live {
        if let (Some(up), Some(at)) = (x.uploaded_at.as_deref().and_then(millis), millis(&r.at))
            && (up - at).abs() > SKEW_MS
        {
            warnings.push(warn("skew", "its time differs from the upload time by more than five minutes", None, Some(id)));
        }
    }
    let time_of = |r: &Record, x: &RawRecord| x.uploaded_at.as_deref().and_then(millis).or_else(|| millis(&r.at)).unwrap_or(0);
    let mut shown: Vec<(&Record, &RawRecord)> = live.values().filter(|(r, _)| matches!(r.kind.as_str(), "note" | "suggest")).map(|(r, x)| (r, *x)).collect();
    shown.sort_by(|a, b| time_of(a.0, a.1).cmp(&time_of(b.0, b.1)).then_with(|| a.0.id.cmp(&b.0.id)));
    let shown_ids: BTreeSet<&str> = shown.iter().map(|(r, _)| r.id.as_str()).collect();
    let mut done: BTreeSet<String> = BTreeSet::new();
    let mut entries: Vec<Entry> = vec![];
    while entries.len() < shown.len() {
        let (r, x) = *shown.iter().find(|(r, _)| !done.contains(&r.id) && refs_of(r).iter().all(|(t, _, _)| !shown_ids.contains(t.as_str()) || done.contains(t))).expect("references form no cycle");
        done.insert(r.id.clone());
        entries.push(Entry { record: r.clone(), path: x.path.clone(), uploaded_at: x.uploaded_at.clone(), pending: pending.contains(&r.id), revised_by: vec![], results: vec![] });
    }
    let index: HashMap<String, usize> = entries.iter().enumerate().map(|(i, e)| (e.record.id.clone(), i)).collect();
    for i in 0..entries.len() {
        if let RecordData::Suggest(SuggestData { supersedes: Some(old), .. }) = &entries[i].record.data
            && let Some(&j) = index.get(old)
        {
            let id = entries[i].record.id.clone();
            entries[j].revised_by.push(id);
        }
    }
    let mut results: Vec<(&Record, &RawRecord)> = live.values().filter(|(r, _)| r.kind == "result").map(|(r, x)| (r, *x)).collect();
    results.sort_by(|a, b| time_of(a.0, a.1).cmp(&time_of(b.0, b.1)).then_with(|| a.0.id.cmp(&b.0.id)));
    for (r, _) in results {
        let RecordData::Result(d) = &r.data else { continue };
        let Some(&i) = index.get(&d.suggestion) else { continue };
        let dup = entries[i].results.iter().any(|x| matches!(&x.data, RecordData::Result(y) if y.step == d.step && y.url == d.url));
        if !dup {
            entries[i].results.push(r.clone());
        }
    }
    let mut seen: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (r, _) in live.values() {
        if let RecordData::Ack(a) = &r.data {
            let set = seen.entry(r.by.hf.clone()).or_default();
            set.extend(a.ids.iter().filter(|id| index.contains_key(*id)).cloned());
        }
    }
    ItemState {
        entries,
        seen: seen.into_iter().filter(|(_, s)| !s.is_empty()).map(|(k, s)| (k, s.into_iter().collect())).collect(),
        pending: pending.into_iter().collect(),
        quarantined: quarantined.into_iter().collect(),
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Fixture {
        name: String,
        path: String,
        text: String,
        #[serde(default)]
        error: Option<String>,
    }

    fn fixtures(text: &str) -> Vec<Fixture> {
        serde_json::from_str(text).expect("fixtures")
    }

    #[test]
    fn valid_fixtures_parse_and_stay_canonical() {
        for f in fixtures(include_str!("../../../protocol/team-notes/v1/fixtures/valid.json")) {
            let r = parse(&f.text, Some(&f.path)).unwrap_or_else(|e| panic!("{}: {e}", f.name));
            assert_eq!(canonical(&r), f.text, "{}", f.name);
            assert_eq!(path_of(&r), f.path, "{}", f.name);
        }
    }

    #[test]
    fn invalid_fixtures_are_refused_with_their_class() {
        for f in fixtures(include_str!("../../../protocol/team-notes/v1/fixtures/invalid.json")) {
            match parse(&f.text, Some(&f.path)) {
                Ok(_) => panic!("{}: accepted", f.name),
                Err(e) => assert_eq!(Some(e.class.code()), f.error.as_deref(), "{}: {}", f.name, e.message),
            }
        }
    }

    #[test]
    fn new_notes_are_valid_and_placed_by_their_path() {
        let by = By { hf: "alice".into(), github: "alice".into(), agent: Some("Reviewer (Launchpad)".into()) };
        let item = Item { repo: "Example-Org/Repo".into(), number: 3, kind: "issue".into() };
        let r = new_note(by.clone(), item.clone(), NoteData { text: "Hello".into(), reply_to: None, head: None }, 1_797_238_800_000).unwrap();
        assert_eq!(r.at, "2026-12-14T09:00:00.000Z");
        assert!(path_of(&r).starts_with("v1/items/example-org/repo/3/20261214T090000000Z.alice.note."));
        assert_eq!(parse(&canonical(&r), Some(&path_of(&r))).unwrap(), r);
        assert!(new_note(by.clone(), item.clone(), NoteData { text: " ".into(), reply_to: None, head: None }, 0).is_err());
        assert!(new_note(by, item, NoteData { text: "x".into(), reply_to: None, head: Some("0".repeat(40)) }, 0).is_err(), "a head on an issue");
    }

    #[derive(Deserialize)]
    struct Scenario {
        name: String,
        item: ScenarioItem,
        records: Vec<RawRecord>,
        #[serde(default)]
        previous: std::collections::BTreeMap<String, String>,
        expect: Value,
    }
    #[derive(Deserialize)]
    struct ScenarioItem {
        repo: String,
        number: u64,
    }

    fn summary(s: &ItemState) -> Value {
        let mut codes: Vec<&str> = s.warnings.iter().map(|w| w.code).collect();
        codes.sort();
        let revised: Map<String, Value> = s.entries.iter().filter(|e| !e.revised_by.is_empty()).map(|e| (e.record.id.clone(), serde_json::json!(e.revised_by))).collect();
        let results: Map<String, Value> = s
            .entries
            .iter()
            .filter(|e| !e.results.is_empty())
            .map(|e| (e.record.id.clone(), e.results.iter().map(|r| match &r.data { RecordData::Result(d) => serde_json::json!({"step": d.step, "url": d.url}), _ => Value::Null }).collect::<Vec<_>>().into()))
            .collect();
        serde_json::json!({"order": s.entries.iter().map(|e| &e.record.id).collect::<Vec<_>>(), "pending": s.pending, "quarantined": s.quarantined, "seen": s.seen, "revisedBy": revised, "results": results, "warnings": codes})
    }

    #[test]
    fn reductions_reach_the_fixture_state_in_any_order() {
        let scenarios: Vec<Scenario> = serde_json::from_str(include_str!("../../../protocol/team-notes/v1/fixtures/reduce.json")).unwrap();
        for s in scenarios {
            let mut records = s.records.clone();
            for seed in 0..20u64 {
                // A deterministic shuffle (xorshift).
                let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
                for i in (1..records.len()).rev() {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    records.swap(i, (x % (i as u64 + 1)) as usize);
                }
                assert_eq!(summary(&reduce(&records, &s.item.repo, s.item.number, &s.previous)), s.expect, "{} (order {seed})", s.name);
            }
        }
    }

    #[test]
    fn new_records_keep_a_given_id_and_refuse_what_readers_refuse() {
        let by = By { hf: "alice".into(), github: "alice".into(), agent: None };
        let item = Item { repo: "o/r".into(), number: 1, kind: "pr".into() };
        let id = "11111111-1111-4111-8111-111111111111".to_string();
        let data = RecordData::Suggest(SuggestData { team_context: None, note_id: None, supersedes: None, head: Some("a".repeat(40)), public: None, actions: vec![Action::Merge { method: "squash".into() }] });
        let r = new_record(by.clone(), item.clone(), data, 1_797_238_800_000, Some(id.clone())).unwrap();
        assert_eq!((r.id.as_str(), r.kind.as_str()), (id.as_str(), "suggest"));
        assert_eq!(new_record(by.clone(), item.clone(), r.data.clone(), 1_797_238_800_000, Some(id.clone())).map(|x| canonical(&x)).unwrap(), canonical(&r), "same input, same bytes");
        let ack = RecordData::Ack(AckData { ids: vec![id] });
        assert!(new_record(By { agent: Some("Bot".into()), ..by }, item, ack, 0, None).is_err(), "agents never acknowledge");
    }

    #[test]
    fn whole_numbers_read_like_javascript() {
        let f = &fixtures(include_str!("../../../protocol/team-notes/v1/fixtures/valid.json"))[0];
        let r = parse(&f.text, Some(&f.path)).unwrap();
        let n = r.item.number;
        let number = format!("\"number\": {n}");
        assert!(f.text.contains(&number) && f.text.contains("\"v\": 1,"));
        let same = f.text.replace("\"v\": 1,", "\"v\": 1.0,").replace(&number, &format!("\"number\": {n}.0"));
        assert_eq!(parse(&same, Some(&f.path)).unwrap(), r);
        assert_eq!(parse(&f.text.replace(&number, &format!("\"number\": {n}.5")), Some(&f.path)).unwrap_err().class, Envelope);
        assert_eq!(parse(&f.text.replace("\"v\": 1,", "\"v\": 1.5,"), Some(&f.path)).unwrap_err().class, ErrorClass::Version);
    }

    #[test]
    fn duplicate_keys_are_found_at_any_depth_not_inside_strings() {
        assert!(!has_duplicate_keys(r#"{"a": 1, "b": {"a": 2}}"#));
        assert!(!has_duplicate_keys(r#"{"a": "\"a\": 1", "b": [{"c": 1}, {"c": 2}]}"#));
        assert!(has_duplicate_keys(r#"{"a": 1, "b": {"c": 2, "c": 3}}"#));
        assert!(has_duplicate_keys(r#"{"a": 1, "a": 2}"#));
    }
}
