//! SQLite behind a small actor: one thread owns each connection, callers send closures.
//!
//! `state.db` holds your data. Schema changes are SQL statements applied in order with `PRAGMA user_version`.

use std::path::Path;
use std::sync::mpsc;

use anyhow::{Context, Result, anyhow};
use rusqlite::Connection;

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

#[derive(Clone)]
pub struct Db {
    tx: mpsc::Sender<Job>,
    /// A second, read-only connection on its own thread for slow reads (WAL lets it run
    /// beside the writer), so they never hold up the main thread.
    reader: Option<mpsc::Sender<Job>>,
}

fn thread(mut conn: Connection, name: &str) -> mpsc::Sender<Job> {
    let (tx, rx) = mpsc::channel::<Job>();
    std::thread::Builder::new()
        .name(format!("db-{name}"))
        .spawn(move || {
            for job in rx {
                job(&mut conn);
            }
        })
        .expect("spawn db thread");
    tx
}

impl Db {
    /// Runs a read-only `f` on the reader connection (the main one when there is none).
    /// Use it for slow scans; it may not see a write that is still queued on the main thread.
    pub async fn read<R, F>(&self, f: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<R> + Send + 'static,
    {
        let Some(reader) = &self.reader else { return self.call(f).await };
        let (tx, rx) = tokio::sync::oneshot::channel();
        reader
            .send(Box::new(move |conn| {
                let _ = tx.send(f(conn));
            }))
            .map_err(|_| anyhow!("database thread stopped"))?;
        rx.await.map_err(|_| anyhow!("database thread stopped"))?
    }

    /// Runs `f` on the database thread.
    pub async fn call<R, F>(&self, f: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<R> + Send + 'static,
    {
        self.enqueue(f).await
    }

    /// Queues immediately, before the returned future is polled. Call while holding the lock
    /// protecting a snapshot when database writes must follow the same mutation order.
    pub fn enqueue<R, F>(&self, f: F) -> impl std::future::Future<Output = Result<R>> + use<R, F>
    where
        R: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<R> + Send + 'static,
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let sent = self.tx.send(Box::new(move |conn| {
            let _ = tx.send(f(conn));
        }));
        async move {
            sent.map_err(|_| anyhow!("database thread stopped"))?;
            // A write refused while Home is frozen for an update says so (`maintenance::Paused`, HTTP 503).
            rx.await.map_err(|_| anyhow!("database thread stopped"))?.map_err(crate::maintenance::explain)
        }
    }
}

fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(conn)
}

/// `state.db` schema, one entry per version. Append only; never edit an entry that already ran.
const STATE_MIGRATIONS: &[&str] = &[
    // 1: projects, sessions, events, launch drafts
    "CREATE TABLE project (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        path TEXT NOT NULL UNIQUE,
        remote_url TEXT,
        gh_repo TEXT,
        description TEXT NOT NULL DEFAULT '',
        is_temp INTEGER NOT NULL DEFAULT 0,
        pinned INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL
    );
    CREATE TABLE session (
        id TEXT PRIMARY KEY,
        harness TEXT NOT NULL,
        harness_session_id TEXT,
        project_id TEXT,
        cwd TEXT NOT NULL,
        title TEXT NOT NULL,
        status TEXT NOT NULL,
        model TEXT,
        effort TEXT,
        launch_spec_json TEXT NOT NULL,
        prompt TEXT NOT NULL,
        predraft_id TEXT,
        cost_usd REAL,
        usage_json TEXT,
        started_at INTEGER NOT NULL,
        ended_at INTEGER
    );
    CREATE TABLE session_event (
        session_id TEXT NOT NULL,
        seq INTEGER NOT NULL,
        ts INTEGER NOT NULL,
        kind TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (session_id, seq)
    );
    CREATE TABLE session_raw (
        session_id TEXT NOT NULL,
        n INTEGER NOT NULL,
        ts INTEGER NOT NULL,
        dir TEXT NOT NULL,
        line TEXT NOT NULL,
        PRIMARY KEY (session_id, n)
    );
    CREATE TABLE launch_draft (
        id TEXT PRIMARY KEY,
        spec_json TEXT NOT NULL,
        updated_at INTEGER NOT NULL
    );",
    // 2: fork upstreams, session status details
    "ALTER TABLE project ADD COLUMN gh_upstream TEXT;
    ALTER TABLE session ADD COLUMN status_since INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE session ADD COLUMN open_question INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE session ADD COLUMN last_seq INTEGER NOT NULL DEFAULT 0;
    CREATE INDEX session_started ON session (started_at);",
    // 3 and 4: Inbox tables (removed with the Inbox; dropped at every start below).
    "",
    "",
    // 5: independently revocable browser devices (only credential hashes are persisted).
    "CREATE TABLE browser_device (
        id TEXT PRIMARY KEY, secret_hash TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
        created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL
    );",
    // 6: weekly quota baselines and observed usage drops, independent of reset predictions.
    "CREATE TABLE quota_weekly_reading (
        harness TEXT PRIMARY KEY, observed_at INTEGER NOT NULL,
        used_percent REAL NOT NULL, resets_at INTEGER
    );
    CREATE TABLE quota_weekly_reset (
        harness TEXT NOT NULL, observed_at INTEGER NOT NULL, previous_at INTEGER NOT NULL,
        previous_percent REAL NOT NULL, used_percent REAL NOT NULL,
        PRIMARY KEY (harness, observed_at)
    );
    CREATE INDEX quota_weekly_reset_time ON quota_weekly_reset (observed_at);",
    // 7: a weekly reset needs a large usage drop; remove earlier one-point reading noise.
    "DELETE FROM quota_weekly_reset
        WHERE previous_percent - used_percent < 10.0
          AND NOT (used_percent <= 1.0 AND previous_percent >= 5.0);",
    // 8: remove retired weekly reset analytics and its persisted baselines.
    "DROP TABLE quota_weekly_reset;
    DROP TABLE quota_weekly_reading;",
    "CREATE TABLE topic (id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE, UNIQUE(workspace_id, name));
    CREATE TABLE topic_session (topic_id TEXT NOT NULL, session_id TEXT NOT NULL, PRIMARY KEY(topic_id, session_id));
    CREATE INDEX topic_session_session ON topic_session(session_id);",
    // 10: a topic Home created for a launch keeps that session until its generated name arrives or the owner renames it.
    "ALTER TABLE topic ADD COLUMN auto_session TEXT;",
    // 11: Telegram is gone (the Android app notifies): its chat bindings and pending answers.
    "DROP TABLE IF EXISTS telegram_chat;
    DROP TABLE IF EXISTS telegram_answer;",
];

pub fn open_state(path: &Path) -> Result<Db> {
    let mut conn = open(path)?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in STATE_MIGRATIONS.iter().enumerate().skip(version as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql).with_context(|| format!("state.db migration {}", i + 1))?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
        tracing::info!("state.db: applied migration {}", i + 1);
    }
    // Connections (outgoing webhooks, their Outbox and incoming hooks) were removed: drop their tables, also the
    // `channel (id, json)` layout outgoing webhooks had before the name went to bot channels (dropped before the bot
    // channel tables are created), and the webhook URLs in the vault (`channel-<id>`; `channel-push-fcm` is the phone
    // notifications' Firebase key and stays). Idempotent: a restored older backup is cleaned again.
    let table = |name: &str| conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [name], |r| r.get::<_, i64>(0)).map(|n| n > 0);
    let old_channel = conn.prepare("PRAGMA table_info(channel)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?.iter().any(|c| c == "json");
    if old_channel {
        conn.execute_batch("DROP TABLE channel;")?;
    }
    conn.execute_batch("DROP TABLE IF EXISTS connection; DROP TABLE IF EXISTS outbox_message; DROP TABLE IF EXISTS incoming_hook;")?;
    if table("vault")? {
        conn.execute("DELETE FROM vault WHERE substr(id, 1, 8) = 'channel-' AND id != 'channel-push-fcm'", [])?;
    }
    // Tasks became a shared todo list (`launchpad_automation::tasks`): the earlier records stay as a backup under
    // `task_v1*`, and Home folds the kept tasks into the new tables at start (`tasks::migrate_v1`).
    let old_task = conn.prepare("PRAGMA table_info(task)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?.iter().any(|c| c == "waiting_on");
    if old_task && !table("task_v1")? {
        conn.execute_batch(
            "BEGIN; ALTER TABLE task RENAME TO task_v1; DROP INDEX IF EXISTS task_number;
             ALTER TABLE task_key RENAME TO task_v1_key; ALTER TABLE task_resource RENAME TO task_v1_resource;
             ALTER TABLE task_event RENAME TO task_v1_event; ALTER TABLE task_coverage RENAME TO task_v1_coverage; COMMIT;",
        )?;
    }
    conn.execute_batch(
        "DROP TABLE IF EXISTS browser_action;
DROP TABLE IF EXISTS browser_grant;
DROP TABLE IF EXISTS browser_site;
DROP TABLE IF EXISTS inbox_override;
DROP TABLE IF EXISTS inbox_active;
DROP TABLE IF EXISTS inbox_observed;
CREATE TABLE IF NOT EXISTS scheduled_launch (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS draft_comment (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS item_note (id TEXT PRIMARY KEY, item TEXT NOT NULL, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS item_note_item ON item_note (item);
CREATE TABLE IF NOT EXISTS team_bucket (workspace TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS team_note (id TEXT PRIMARY KEY, workspace TEXT NOT NULL, item TEXT NOT NULL, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS team_note_item ON team_note (item);
CREATE TABLE IF NOT EXISTS suggestion_ledger (suggestion_id TEXT NOT NULL, part TEXT NOT NULL, repo TEXT, number INTEGER, pending INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL, json TEXT NOT NULL, PRIMARY KEY (suggestion_id, part));
CREATE INDEX IF NOT EXISTS suggestion_ledger_pending ON suggestion_ledger (repo, number) WHERE pending = 1;
CREATE TABLE IF NOT EXISTS predraft (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS cron_agent (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS workspace (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS task_worktree (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS browser_operation (id TEXT PRIMARY KEY, path TEXT NOT NULL, request_hash TEXT NOT NULL, status INTEGER, response TEXT);
CREATE TABLE IF NOT EXISTS review_state (key TEXT PRIMARY KEY, json TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS launch_proposal (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS browser_device (id TEXT PRIMARY KEY, secret_hash TEXT NOT NULL UNIQUE, name TEXT NOT NULL, created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS device_push (device_id TEXT PRIMARY KEY, token TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS host (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS runner (id TEXT PRIMARY KEY, secret_hash TEXT NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS vault (id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, detail TEXT NOT NULL, secret TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS tool (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS tool_defaults (scope TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS slack_profile (handle TEXT PRIMARY KEY, json TEXT NOT NULL);
DELETE FROM tool WHERE id IN ('slack-read', 'slack-write');
DELETE FROM vault WHERE id IN ('slack-read', 'slack-write');
CREATE TABLE IF NOT EXISTS vault_lease (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, created_at INTEGER NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS access_log (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, at INTEGER NOT NULL, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS access_log_session ON access_log (session_id, at);
CREATE INDEX IF NOT EXISTS session_event_message ON session_event (kind) WHERE kind IN ('user_message', 'assistant_message');
CREATE TABLE IF NOT EXISTS runner_ack (runner_id TEXT PRIMARY KEY, n INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS runner_worktree (id TEXT PRIMARY KEY, runner_id TEXT NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS branch_merge (project_id TEXT NOT NULL, branch TEXT NOT NULL, json TEXT NOT NULL, PRIMARY KEY (project_id, branch));
CREATE TABLE IF NOT EXISTS scratch_push (project_id TEXT NOT NULL, branch TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (project_id, branch));
CREATE TABLE IF NOT EXISTS runner_delivery (runner_id TEXT NOT NULL, session_id TEXT NOT NULL, kind TEXT NOT NULL, generation INTEGER, PRIMARY KEY (runner_id, session_id, kind));
CREATE TABLE IF NOT EXISTS session_handoff (session_id TEXT PRIMARY KEY, generation INTEGER NOT NULL, runner_id TEXT NOT NULL, at INTEGER NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS mcp_server (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS burst_run (runner_id TEXT PRIMARY KEY, created_at INTEGER NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS home_outbox (n INTEGER PRIMARY KEY AUTOINCREMENT, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS git_follow (project_id TEXT NOT NULL, branch TEXT NOT NULL, json TEXT NOT NULL, PRIMARY KEY (project_id, branch));
CREATE TABLE IF NOT EXISTS plain_file (store TEXT NOT NULL, path TEXT NOT NULL, sha256 TEXT NOT NULL, size INTEGER NOT NULL, executable INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (store, path));
CREATE TABLE IF NOT EXISTS plain_history (id INTEGER PRIMARY KEY AUTOINCREMENT, store TEXT NOT NULL, path TEXT NOT NULL, sha256 TEXT, new_sha256 TEXT, at INTEGER NOT NULL, session_id TEXT);
CREATE TABLE IF NOT EXISTS plain_state (store TEXT PRIMARY KEY, version INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS plain_lock (store TEXT PRIMARY KEY, session_id TEXT NOT NULL, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS plain_asset (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS bot (id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, slug TEXT NOT NULL, created_at INTEGER NOT NULL, own_folder TEXT);
CREATE TABLE IF NOT EXISTS kb_seen (workspace_id TEXT PRIMARY KEY, change_id INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS profile_cost (profile TEXT NOT NULL, at INTEGER NOT NULL, usd REAL NOT NULL, id TEXT);
CREATE TABLE IF NOT EXISTS onboarding (id INTEGER PRIMARY KEY CHECK (id = 1), json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS home_update (id INTEGER PRIMARY KEY CHECK (id = 1), json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS home_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS replica_orphan (runner_id TEXT NOT NULL, session_id TEXT NOT NULL, at INTEGER NOT NULL, json TEXT NOT NULL, PRIMARY KEY (runner_id, session_id));
CREATE TABLE IF NOT EXISTS cli_update (id TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS bot_thread (bot_id TEXT NOT NULL, id TEXT NOT NULL, key TEXT, title TEXT NOT NULL, created_at INTEGER NOT NULL, archived_at INTEGER, PRIMARY KEY (bot_id, id));
CREATE INDEX IF NOT EXISTS bot_thread_key ON bot_thread (bot_id, key);
CREATE TABLE IF NOT EXISTS chat_pin (target TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS conversation_reply (session_id TEXT NOT NULL, seq INTEGER NOT NULL, at INTEGER NOT NULL, outcome TEXT NOT NULL, PRIMARY KEY (session_id, seq));
CREATE TABLE IF NOT EXISTS queued_message (n INTEGER PRIMARY KEY AUTOINCREMENT, target TEXT NOT NULL, at INTEGER NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS bot_send (id TEXT PRIMARY KEY, bot_id TEXT NOT NULL, thread TEXT NOT NULL, asked_thread TEXT NOT NULL, state TEXT NOT NULL, error TEXT, session_id TEXT, json TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS bot_send_thread ON bot_send (bot_id, thread, state, created_at);
CREATE TABLE IF NOT EXISTS seeded (key TEXT PRIMARY KEY, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS task_archive (session_id TEXT PRIMARY KEY, at INTEGER NOT NULL, outcome TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS today_cleanup (id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, at INTEGER NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS activity (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, created_at INTEGER NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS daemon_start (at INTEGER PRIMARY KEY, commit_id TEXT NOT NULL, role TEXT NOT NULL, stopped_at INTEGER);
CREATE TABLE IF NOT EXISTS channel (id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL, purpose TEXT NOT NULL DEFAULT '', paused INTEGER NOT NULL DEFAULT 0, blocked INTEGER NOT NULL DEFAULT 0, hop_limit INTEGER NOT NULL DEFAULT 3, hourly_limit INTEGER NOT NULL DEFAULT 30, allowance INTEGER NOT NULL DEFAULT 0, reset_at INTEGER NOT NULL DEFAULT 0, archived INTEGER NOT NULL DEFAULT 0, created_by TEXT NOT NULL, created_at INTEGER NOT NULL, owner_read INTEGER NOT NULL DEFAULT 0, owner_muted INTEGER NOT NULL DEFAULT 0);
CREATE UNIQUE INDEX IF NOT EXISTS channel_name ON channel (workspace_id, name);
CREATE TABLE IF NOT EXISTS channel_member (channel_id TEXT NOT NULL, bot_id TEXT NOT NULL, mode TEXT NOT NULL, last_read INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (channel_id, bot_id));
CREATE INDEX IF NOT EXISTS channel_member_bot ON channel_member (bot_id);
CREATE TABLE IF NOT EXISTS channel_message (id INTEGER PRIMARY KEY AUTOINCREMENT, channel_id TEXT NOT NULL, author_kind TEXT NOT NULL, author_id TEXT NOT NULL, author_name TEXT NOT NULL, session_id TEXT, turn INTEGER, text TEXT NOT NULL, mentions TEXT NOT NULL DEFAULT '[]', reply_to INTEGER, hops INTEGER NOT NULL DEFAULT 0, ask_owner INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, files TEXT NOT NULL DEFAULT '[]');
CREATE INDEX IF NOT EXISTS channel_message_channel ON channel_message (channel_id, id);
CREATE INDEX IF NOT EXISTS channel_message_time ON channel_message (channel_id, created_at);
CREATE TABLE IF NOT EXISTS channel_delivery (id INTEGER PRIMARY KEY AUTOINCREMENT, message_id INTEGER NOT NULL, channel_id TEXT NOT NULL, bot_id TEXT NOT NULL, state TEXT NOT NULL, reason TEXT, session_id TEXT, joined INTEGER, at INTEGER NOT NULL, kind TEXT NOT NULL DEFAULT 'message', first_message INTEGER, count INTEGER);
CREATE TABLE IF NOT EXISTS channel_digest_run (day TEXT PRIMARY KEY, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS channel_scheduled (n INTEGER PRIMARY KEY AUTOINCREMENT, channel_id TEXT NOT NULL, bot_id TEXT NOT NULL, session_id TEXT NOT NULL, hops INTEGER NOT NULL, turn INTEGER, due_at INTEGER NOT NULL, created_at INTEGER NOT NULL, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS channel_scheduled_due ON channel_scheduled (due_at);
CREATE INDEX IF NOT EXISTS channel_delivery_message ON channel_delivery (message_id);
CREATE INDEX IF NOT EXISTS channel_delivery_channel ON channel_delivery (channel_id, bot_id, state);
CREATE TABLE IF NOT EXISTS github_ref_use (repo TEXT NOT NULL, number INTEGER NOT NULL, session_id TEXT NOT NULL, bot_id TEXT, at INTEGER NOT NULL, PRIMARY KEY (repo, number, session_id));
CREATE INDEX IF NOT EXISTS github_ref_use_bot ON github_ref_use (repo, at) WHERE bot_id IS NOT NULL;
CREATE TABLE IF NOT EXISTS repo_choice (repo TEXT NOT NULL, what TEXT NOT NULL, json TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (repo, what));
CREATE TABLE IF NOT EXISTS oracle (workspace_id TEXT NOT NULL, slug TEXT NOT NULL, created_by TEXT NOT NULL, created_at INTEGER NOT NULL, changed_by TEXT NOT NULL, changed_at INTEGER NOT NULL, paused INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (workspace_id, slug));
CREATE TABLE IF NOT EXISTS oracle_eval (id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, oracle TEXT NOT NULL, file_sha TEXT NOT NULL, flight_key TEXT NOT NULL, outcome TEXT NOT NULL, created_at INTEGER NOT NULL, consequence TEXT, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS oracle_eval_oracle ON oracle_eval (workspace_id, oracle, created_at);
CREATE INDEX IF NOT EXISTS oracle_eval_flight ON oracle_eval (flight_key, created_at);
CREATE TABLE IF NOT EXISTS oracle_cursor (consumer TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, oracle TEXT NOT NULL, cursor TEXT NOT NULL, evaluation_id TEXT, committed_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS oracle_streak (workspace_id TEXT NOT NULL, oracle TEXT NOT NULL, json TEXT NOT NULL, PRIMARY KEY (workspace_id, oracle));
CREATE TABLE IF NOT EXISTS folio (id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, slug TEXT NOT NULL, title TEXT NOT NULL, kind TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'active', created_by TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, rev INTEGER NOT NULL DEFAULT 0, topic_id TEXT, thread_bot TEXT, thread_id TEXT, archived_at INTEGER, problems TEXT NOT NULL DEFAULT '[]');
CREATE UNIQUE INDEX IF NOT EXISTS folio_slug ON folio (workspace_id, slug);
CREATE TABLE IF NOT EXISTS folio_link (folio_id TEXT NOT NULL, session_id TEXT NOT NULL, role TEXT NOT NULL, first_rev INTEGER NOT NULL, last_rev INTEGER NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (folio_id, session_id));
CREATE TABLE IF NOT EXISTS folio_rev (folio_id TEXT NOT NULL, rev INTEGER NOT NULL, at INTEGER NOT NULL, author TEXT NOT NULL, session_id TEXT, label TEXT, files TEXT NOT NULL, errors INTEGER NOT NULL DEFAULT 0, warnings INTEGER NOT NULL DEFAULT 0, sealed INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (folio_id, rev));
CREATE INDEX IF NOT EXISTS folio_rev_session ON folio_rev (session_id);
CREATE TABLE IF NOT EXISTS folio_mark (id INTEGER PRIMARY KEY AUTOINCREMENT, folio_id TEXT NOT NULL, seq INTEGER NOT NULL, kind TEXT NOT NULL, author TEXT NOT NULL, session_id TEXT, page TEXT, target TEXT, quote TEXT, prefix TEXT, suffix TEXT, value TEXT, text TEXT, parent INTEGER, rev INTEGER NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, sent_at INTEGER, resolved_at INTEGER, resolved_rev INTEGER, deleted INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS folio_mark_folio ON folio_mark (folio_id, seq);
CREATE TABLE IF NOT EXISTS folio_data (folio_id TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, size INTEGER NOT NULL, author TEXT NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY (folio_id, key));
CREATE TABLE IF NOT EXISTS folio_render (folio_id TEXT NOT NULL, rev INTEGER NOT NULL, page TEXT NOT NULL, json TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (folio_id, rev, page));
CREATE TABLE IF NOT EXISTS folio_version (folio_id TEXT NOT NULL, rev INTEGER NOT NULL, name TEXT NOT NULL, files TEXT NOT NULL, author TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (folio_id, rev));
CREATE TABLE IF NOT EXISTS folio_share (folio_id TEXT PRIMARY KEY, space TEXT NOT NULL, rev INTEGER NOT NULL, visibility TEXT NOT NULL, expires_at INTEGER, decisions INTEGER NOT NULL DEFAULT 0, at INTEGER NOT NULL, state TEXT NOT NULL, error TEXT);
CREATE TABLE IF NOT EXISTS folio_block_use (folio_id TEXT NOT NULL, name TEXT NOT NULL, count INTEGER NOT NULL, PRIMARY KEY (folio_id, name));
CREATE TABLE IF NOT EXISTS task (id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, number INTEGER NOT NULL, title TEXT NOT NULL, notes TEXT NOT NULL DEFAULT '', done INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, done_at INTEGER);
CREATE UNIQUE INDEX IF NOT EXISTS task_number ON task (workspace_id, number);
CREATE TABLE IF NOT EXISTS task_link (task_id TEXT NOT NULL, key TEXT NOT NULL, url TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (task_id, key));
CREATE INDEX IF NOT EXISTS task_link_key ON task_link (key);
CREATE TABLE IF NOT EXISTS task_seq (workspace_id TEXT PRIMARY KEY, last INTEGER NOT NULL);",
    )?;
    // Some development databases retain schema numbers from reverted work. Check these
    // additive columns directly, like the unversioned tables above.
    let columns = conn.prepare("PRAGMA table_info(session)")?
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has = |name: &str| columns.iter().any(|c| c == name);
    let project_columns = conn.prepare("PRAGMA table_info(project)")?
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let plain_columns = conn.prepare("PRAGMA table_info(plain_history)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !plain_columns.iter().any(|c| c == "meta") { conn.execute_batch("ALTER TABLE plain_history ADD COLUMN meta TEXT;")?; }
    if !project_columns.iter().any(|c| c == "worktree_setup") { conn.execute_batch("ALTER TABLE project ADD COLUMN worktree_setup TEXT;")?; }
    if !project_columns.iter().any(|c| c == "merge_when_done") { conn.execute_batch("ALTER TABLE project ADD COLUMN merge_when_done INTEGER NOT NULL DEFAULT 0;")?; }
    if !project_columns.iter().any(|c| c == "when_done") { conn.execute_batch("ALTER TABLE project ADD COLUMN when_done TEXT NOT NULL DEFAULT 'keep'; UPDATE project SET when_done = 'merge' WHERE merge_when_done = 1;")?; }
    // Folders used to join any number of workspaces. A folder of exactly one keeps it; the others become
    // Unassigned until the owner picks one.
    if !project_columns.iter().any(|c| c == "runner_id") { conn.execute_batch("ALTER TABLE project ADD COLUMN runner_id TEXT;")?; }
    if !project_columns.iter().any(|c| c == "home_git") { conn.execute_batch("ALTER TABLE project ADD COLUMN home_git INTEGER NOT NULL DEFAULT 0;")?; }
    if !project_columns.iter().any(|c| c == "plain") { conn.execute_batch("ALTER TABLE project ADD COLUMN plain INTEGER NOT NULL DEFAULT 0;")?; }
    if !project_columns.iter().any(|c| c == "bot") { conn.execute_batch("ALTER TABLE project ADD COLUMN bot TEXT;")?; }
    let ref_use_columns = conn.prepare("PRAGMA table_info(github_ref_use)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !ref_use_columns.iter().any(|c| c == "comment") { conn.execute_batch("ALTER TABLE github_ref_use ADD COLUMN comment TEXT;")?; }
    if !project_columns.iter().any(|c| c == "workspace_id") {
        conn.execute_batch(
            "ALTER TABLE project ADD COLUMN workspace_id TEXT;
             UPDATE project SET workspace_id = (SELECT w.id FROM workspace w, json_each(w.json, '$.project_ids') j WHERE j.value = project.id)
             WHERE (SELECT count(*) FROM workspace w, json_each(w.json, '$.project_ids') j WHERE j.value = project.id) = 1;",
        )?;
    }
    let device_columns = conn.prepare("PRAGMA table_info(browser_device)")?
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let bot_columns = conn.prepare("PRAGMA table_info(bot)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    // Cost entries carry an ID so Home counts each runner's increase once (`spend.rs`).
    let cost_columns = conn.prepare("PRAGMA table_info(profile_cost)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !cost_columns.iter().any(|c| c == "id") { conn.execute_batch("ALTER TABLE profile_cost ADD COLUMN id TEXT;")?; }
    conn.execute_batch("CREATE UNIQUE INDEX IF NOT EXISTS profile_cost_id ON profile_cost (id);")?;
    // Digest deliveries (`launchpad_channels::digest`): a kind and the message range they list.
    let delivery_columns = conn.prepare("PRAGMA table_info(channel_delivery)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !delivery_columns.iter().any(|c| c == "kind") { conn.execute_batch("ALTER TABLE channel_delivery ADD COLUMN kind TEXT NOT NULL DEFAULT 'message'; ALTER TABLE channel_delivery ADD COLUMN first_message INTEGER; ALTER TABLE channel_delivery ADD COLUMN count INTEGER;")?; }
    // Multi-bot conversations (`bot_threads`): the conversation a thread belongs to, None for its own.
    let thread_columns = conn.prepare("PRAGMA table_info(bot_thread)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !thread_columns.iter().any(|c| c == "conversation") { conn.execute_batch("ALTER TABLE bot_thread ADD COLUMN conversation TEXT;")?; }
    if !thread_columns.iter().any(|c| c == "renamed") { conn.execute_batch("ALTER TABLE bot_thread ADD COLUMN renamed INTEGER NOT NULL DEFAULT 0;")?; }
    // Run provenance (`bot_threads::note_run`): the routine run a thread belongs to, '' for none, NULL undecided.
    if !thread_columns.iter().any(|c| c == "run") { conn.execute_batch("ALTER TABLE bot_thread ADD COLUMN run TEXT; CREATE INDEX IF NOT EXISTS bot_thread_run ON bot_thread (run);")?; }
    // Files of bot channel messages (`launchpad_channels::channel::ChannelFile`, references to Home's uploads).
    let message_columns = conn.prepare("PRAGMA table_info(channel_message)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !message_columns.iter().any(|c| c == "files") { conn.execute_batch("ALTER TABLE channel_message ADD COLUMN files TEXT NOT NULL DEFAULT '[]';")?; }
    // The owner's mute of a channel (`channel::mute`): no unread marks or counts for them; deliveries unchanged.
    let channel_columns = conn.prepare("PRAGMA table_info(channel)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !channel_columns.iter().any(|c| c == "owner_muted") { conn.execute_batch("ALTER TABLE channel ADD COLUMN owner_muted INTEGER NOT NULL DEFAULT 0;")?; }
    // Folio revs an agent closed with `launchpad folio done` (`folios::done`): the next done squashes only later ones.
    let folio_rev_columns = conn.prepare("PRAGMA table_info(folio_rev)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !folio_rev_columns.iter().any(|c| c == "sealed") { conn.execute_batch("ALTER TABLE folio_rev ADD COLUMN sealed INTEGER NOT NULL DEFAULT 0;")?; }
    if !bot_columns.iter().any(|c| c == "paused") { conn.execute_batch("ALTER TABLE bot ADD COLUMN paused INTEGER NOT NULL DEFAULT 0;")?; }
    if !device_columns.iter().any(|c| c == "last_seen_at") { conn.execute_batch("ALTER TABLE browser_device ADD COLUMN last_seen_at INTEGER;")?; }
    // browser (cookie), extension or desktop (`auth::DeviceKind`); older devices read as browsers.
    if !device_columns.iter().any(|c| c == "kind") { conn.execute_batch("ALTER TABLE browser_device ADD COLUMN kind TEXT NOT NULL DEFAULT 'browser';")?; }
    // When a browser operation completed, so completed claims can be pruned (`operations::prune`).
    let operation_columns = conn.prepare("PRAGMA table_info(browser_operation)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !operation_columns.iter().any(|c| c == "done_at") {
        // Claims completed before the column existed count from now, so a retry across this restart still gets its
        // saved response.
        conn.execute_batch("ALTER TABLE browser_operation ADD COLUMN done_at INTEGER;")?;
        conn.execute("UPDATE browser_operation SET done_at = ?1 WHERE status IS NOT NULL", [crate::util::now_ms()])?;
    }
    // The vault SSH key (removed): agents push to Home Git and clones use the GitHub sign-in.
    conn.execute_batch("DELETE FROM vault WHERE kind = 'ssh_key';")?;
    // The Telegram bot tokens (removed with Telegram: the Android app notifies).
    conn.execute_batch("DELETE FROM vault WHERE id = 'channel-telegram' OR id LIKE 'channel-telegram-%';")?;
    // Traces imported from other instances (peer trace sync, removed): Home is the only source now.
    if has("imported_from") {
        conn.execute_batch("DELETE FROM session_event WHERE session_id IN (SELECT id FROM session WHERE imported_from IS NOT NULL);
            DELETE FROM session WHERE imported_from IS NOT NULL; ALTER TABLE session DROP COLUMN imported_from; DROP TABLE IF EXISTS trace_import_cursor;")?;
    }
    if !has("capacity_retry_count") { conn.execute_batch("ALTER TABLE session ADD COLUMN capacity_retry_count INTEGER NOT NULL DEFAULT 0;")?; }
    if !has("capacity_retry_at") { conn.execute_batch("ALTER TABLE session ADD COLUMN capacity_retry_at INTEGER;")?; }
    if !has("quota_pause_json") { conn.execute_batch("ALTER TABLE session ADD COLUMN quota_pause_json TEXT;")?; }
    if !has("runner_id") { conn.execute_batch("ALTER TABLE session ADD COLUMN runner_id TEXT;")?; }
    // The machine that ran each turn: Home records the runner's name with every replicated turn end (NULL: this
    // daemon). Earlier turns get the session's current runner, the best guess left.
    let event_columns = conn.prepare("PRAGMA table_info(session_event)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !event_columns.iter().any(|c| c == "machine") {
        conn.execute_batch("ALTER TABLE session_event ADD COLUMN machine TEXT;
            UPDATE session_event SET machine = (SELECT json_extract(r.json, '$.name') FROM session s JOIN runner r ON r.id = s.runner_id
                WHERE s.id = session_event.session_id) WHERE kind = 'turn_end';")?;
    }
    if !has("generation") { conn.execute_batch("ALTER TABLE session ADD COLUMN generation INTEGER NOT NULL DEFAULT 1;")?; }
    if !has("unsaved_json") { conn.execute_batch("ALTER TABLE session ADD COLUMN unsaved_json TEXT;")?; }
    if !has("sleep_json") { conn.execute_batch("ALTER TABLE session ADD COLUMN sleep_json TEXT;")?; }
    if !has("failure") { conn.execute_batch("ALTER TABLE session ADD COLUMN failure TEXT;")?; }
    if !has("title_pending") { conn.execute_batch("ALTER TABLE session ADD COLUMN title_pending INTEGER;")?; }
    // Existing sessions with a finished turn already had their conversation title.
    if !has("title_refreshed") {
        conn.execute_batch("ALTER TABLE session ADD COLUMN title_refreshed INTEGER NOT NULL DEFAULT 0;
            UPDATE session SET title_refreshed = EXISTS (SELECT 1 FROM session_event e WHERE e.session_id = session.id AND e.kind = 'turn_end');")?;
    }
    // Existing sessions start as seen, so old Done sessions do not all need you at once.
    if !has("seen_at") { conn.execute_batch("ALTER TABLE session ADD COLUMN seen_at INTEGER NOT NULL DEFAULT 0; UPDATE session SET seen_at = status_since;")?; }
    if !has("last_message") {
        conn.execute_batch(
            "ALTER TABLE session ADD COLUMN last_message TEXT;
             UPDATE session SET last_message = (SELECT substr(json_extract(e.json, '$.text'), 1, 400) FROM session_event e
                 WHERE e.session_id = session.id AND e.kind = 'assistant_message' ORDER BY e.seq DESC LIMIT 1);",
        )?;
    }
    if !has("archived_done") {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE session ADD COLUMN archived_done INTEGER NOT NULL DEFAULT 0;
             UPDATE session SET archived_done = coalesce((
                 SELECT json_extract(e.json, '$.status') = 'waiting' FROM session_event e
                 WHERE e.session_id = session.id AND e.kind = 'status'
                   AND json_extract(e.json, '$.status') != 'closed'
                 ORDER BY e.seq DESC LIMIT 1), 0)
             WHERE status = 'closed';",
        )?;
        tx.commit()?;
    }
    let reader = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .with_context(|| format!("open {} for reading", path.display()))?;
    reader.execute_batch("PRAGMA busy_timeout = 5000;")?;
    Ok(Db { tx: thread(conn, "state"), reader: Some(thread(reader, "state-read")) })
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn removes_weekly_quota_history_from_existing_databases() {
        let path = std::env::temp_dir().join(format!("launchpad-quota-removal-{}.db", uuid::Uuid::new_v4()));
        {
            let conn = super::open(&path).unwrap();
            for sql in &super::STATE_MIGRATIONS[..7] {
                conn.execute_batch(sql).unwrap();
            }
            conn.execute_batch("INSERT INTO quota_weekly_reading VALUES ('codex', 1, 50, 100);
                INSERT INTO quota_weekly_reset VALUES ('codex', 2, 1, 50, 0);").unwrap();
            conn.pragma_update(None, "user_version", 7).unwrap();
        }
        for _ in 0..2 {
            let db = super::open_state(&path).unwrap();
            db.call(|conn| {
                let tables: i64 = conn.query_row(
                    "SELECT count(*) FROM sqlite_master WHERE name IN ('quota_weekly_reading', 'quota_weekly_reset', 'quota_weekly_reset_time')",
                    [], |r| r.get(0),
                )?;
                assert_eq!(tables, 0);
                let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
                assert_eq!(version, super::STATE_MIGRATIONS.len() as i64);
                Ok(())
            }).await.unwrap();
        }
        // Windows keeps the file locked until the connection thread exits.
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn connections_data_is_dropped_and_bot_channels_stay() {
        let path = std::env::temp_dir().join(format!("launchpad-connections-{}.db", uuid::Uuid::new_v4()));
        let db = super::open_state(&path).unwrap();
        // A Home from before the removal: the three tables with rows, the legacy `channel (id, json)` layout, and
        // vault entries of webhooks next to the phone notifications' key.
        db.call(|c| Ok(c.execute_batch(
            "DROP TABLE channel_message; DROP TABLE channel_member; DROP TABLE channel;
             CREATE TABLE channel (id TEXT PRIMARY KEY, json TEXT NOT NULL); INSERT INTO channel VALUES ('c1', '{}');
             CREATE TABLE connection (id TEXT PRIMARY KEY, json TEXT NOT NULL); INSERT INTO connection VALUES ('c2', '{}');
             CREATE TABLE outbox_message (id TEXT PRIMARY KEY, json TEXT NOT NULL); INSERT INTO outbox_message VALUES ('m1', '{}');
             CREATE TABLE incoming_hook (id TEXT PRIMARY KEY, secret_hash TEXT NOT NULL, json TEXT NOT NULL); INSERT INTO incoming_hook VALUES ('h1', 'x', '{}');
             INSERT INTO vault VALUES ('channel-c2', 'token', 'team-chat', '', 's', 0), ('channel-push-fcm', 'token', 'FCM', '', 's', 0), ('github', 'token', 'GitHub', '', 's', 0);",
        )?)).await.unwrap();
        drop(db);
        for _ in 0..2 {
            let db = super::open_state(&path).unwrap();
            db.call(|c| {
                let tables: i64 = c.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('connection', 'outbox_message', 'incoming_hook')", [], |r| r.get(0))?;
                let bot_channel: i64 = c.query_row("SELECT count(*) FROM pragma_table_info('channel') WHERE name = 'workspace_id'", [], |r| r.get(0))?;
                let members: i64 = c.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('channel_member', 'channel_message')", [], |r| r.get(0))?;
                let ids: Vec<String> = c.prepare("SELECT id FROM vault ORDER BY id")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
                assert_eq!((tables, bot_channel, members), (0, 1, 2));
                assert_eq!(ids, ["channel-push-fcm", "github"]);
                Ok(())
            }).await.unwrap();
        }
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn folders_of_exactly_one_workspace_keep_it() {
        let path = std::env::temp_dir().join(format!("launchpad-workspace-{}.db", uuid::Uuid::new_v4()));
        let db = super::open_state(&path).unwrap();
        db.call(|c| {
            c.execute_batch("ALTER TABLE project DROP COLUMN workspace_id;")?;
            for id in ["one", "two", "none"] {
                c.execute("INSERT INTO project (id, name, path, description, is_temp, pinned, created_at) VALUES (?1, ?1, ?1, '', 0, 0, 0)", [id])?;
            }
            c.execute_batch(r#"INSERT INTO workspace VALUES ('w1', '{"id":"w1","name":"A","project_ids":["one","two"],"created_at":0}');
                INSERT INTO workspace VALUES ('w2', '{"id":"w2","name":"B","project_ids":["two"],"created_at":0}');"#)?;
            Ok(())
        }).await.unwrap();
        drop(db);
        let db = super::open_state(&path).unwrap();
        db.call(|c| {
            for (id, want) in [("one", Some("w1")), ("two", None), ("none", None)] {
                let got: Option<String> = c.query_row("SELECT workspace_id FROM project WHERE id = ?1", [id], |r| r.get(0))?;
                assert_eq!(got.as_deref(), want, "{id}");
            }
            Ok(())
        }).await.unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn archived_completion_backfill_uses_the_latest_turn_and_survives_reopen() {
        let path = std::env::temp_dir().join(format!("launchpad-archive-{}.db", uuid::Uuid::new_v4()));
        let db = super::open_state(&path).unwrap();
        db.call(|c| {
            c.execute_batch("ALTER TABLE session DROP COLUMN archived_done;")?;
            for (id, status) in [("done", "closed"), ("stopped", "closed"),
                ("resumed", "closed"), ("unknown", "closed"), ("active", "working")] {
                c.execute("INSERT INTO session (id, harness, cwd, title, status, launch_spec_json, prompt, started_at)
                    VALUES (?1, 'codex', '/tmp', 'task', ?2, '{}', 'task', 0)", [id, status])?;
            }
            for (id, states) in [("done", vec!["waiting", "closed"]),
                ("stopped", vec!["stopped", "closed"]),
                ("resumed", vec!["waiting", "closed", "working", "closed"]),
                ("active", vec!["waiting", "working"])] {
                for (seq, status) in states.iter().enumerate() {
                    c.execute("INSERT INTO session_event (session_id, seq, ts, kind, json) VALUES (?1, ?2, 0, 'status', ?3)",
                        rusqlite::params![id, seq as i64, serde_json::json!({"kind": "status", "status": status}).to_string()])?;
                }
            }
            Ok(())
        }).await.unwrap();
        drop(db);
        for _ in 0..2 {
            let db = super::open_state(&path).unwrap();
            db.call(|c| {
                for id in ["done", "stopped", "resumed", "unknown", "active"] {
                    let done: bool = c.query_row("SELECT archived_done FROM session WHERE id = ?1", [id], |r| r.get(0))?;
                    assert_eq!(done, id == "done", "{id}");
                }
                Ok(())
            }).await.unwrap();
        }
        // Windows keeps the file locked until the connection thread exits.
        let _ = std::fs::remove_file(path);
    }
}
