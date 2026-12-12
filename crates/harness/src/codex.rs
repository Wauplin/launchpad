//! Codex adapter: threads on a `codex app-server`.
//!
//! Each contained session has its own app-server (its environment and jail are the session's), shut
//! down when the session's process is released (Stop's idle release, Archive, a move); the next
//! message starts it again. The router (one task per server) reads every app-server message and hands
//! those with a `threadId` to the session of that thread.

mod rpc;
mod pricing;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use launchpad_core::safe_fs;
use std::path::Path;
use async_trait::async_trait;
use serde_json::{Value, json};

use self::rpc::{CodexServer, Incoming};
use launchpad_core::App;
use launchpad_core::harness;
use launchpad_core::model::*;
use launchpad_core::sessions::{LiveSession, Sink, StartSpec, shorten, truncate_output};
use launchpad_core::util::now_ms;

pub struct CodexSession {
    server: CodexServer,
    /// The session's own app-server, shut down when the session is dropped.
    server_use: Option<ServerUse>,
    threads: Threads,
    thread_id: String,
    /// Model and effort for the next turns: (model, effort).
    model: Mutex<(Option<String>, Option<String>)>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    turn_id: Option<String>,
    /// Updated after turn/completed has finished applying its status and decision events.
    settled_turn: Option<String>,
    commands: HashSet<String>,
    /// Commands retained from ended turns cannot be stopped by interrupting the current turn.
    background_commands: HashSet<String>,
    /// Bounded recent output, only for outstanding commands.
    command_output: HashMap<String, String>,
    /// Commands blocked before execution: item ID → native approval request ID.
    awaiting_approval: HashMap<String, Value>,
    /// Items started and not completed: id → (type, start time, last output time).
    open: HashMap<String, (String, i64, i64)>,
    /// Pending `item/tool/requestUserInput`: our request id → (JSON-RPC id, question ids).
    requests: HashMap<String, (Value, Vec<String>)>,
    approvals: HashMap<String, Vec<(String, Value)>>,
    request_turns: HashMap<String, (Value, Value)>,
    approval_items: HashMap<String, Value>,
    completed: HashSet<String>,
    running: bool,
    cwd: String,
}

impl State {
    fn append_command_output(&mut self, id: &str, delta: &str) {
        if !self.commands.contains(id) { return; }
        let output = self.command_output.entry(id.into()).or_default();
        output.push_str(delta);
        if output.len() > 30_000 {
            *output = output[output.ceil_char_boundary(output.len() - 30_000)..].to_string();
        }
    }

    /// Some native requests omit turnId. Those still expire with the current turn.
    fn ended_requests(&self, turn: &Value) -> Vec<Value> {
        self.requests.iter().filter(|(key, _)| {
            self.request_turns.get(*key).is_none_or(|(_, id)| id.is_null() || id.as_str() == Some("") || id == turn)
        }).map(|(_, (id, _))| id.clone()).collect()
    }

    /// A turn ending does not end its commands. Keep their trace cards pending until
    /// Codex reports the actual result, including commands from earlier turns.
    fn end_turn(&mut self) -> Vec<String> {
        self.running = false;
        self.turn_id = None;
        // Codex can end an interrupted turn without completing a command that never
        // passed approval. These are not background processes. Accepted commands
        // leave this map before the response is sent, even when they produce no output.
        for id in self.awaiting_approval.keys() { self.commands.remove(id); }
        self.command_output.retain(|id, _| self.commands.contains(id));
        self.awaiting_approval.clear();
        self.background_commands.clone_from(&self.commands);
        let mut ended = Vec::new();
        self.open.retain(|id, (kind, _, _)| {
            if self.commands.contains(id) { return true; }
            if TOOL_ITEMS.contains(&kind.as_str()) { ended.push(id.clone()); }
            false
        });
        ended
    }

    fn approval_accepted(&mut self, rpc_id: &Value) {
        self.awaiting_approval.retain(|_, id| id != rpc_id);
    }
}

/// Live Codex sessions by thread id, for the router.
type ThreadSession = (Sink, Arc<Mutex<State>>);
type Threads = Arc<Mutex<HashMap<String, ThreadSession>>>;

fn permission_settings(mode: PermissionMode) -> (&'static str, &'static str, &'static str) {
    match mode {
        PermissionMode::Yolo => ("never", "user", "danger-full-access"),
        PermissionMode::Approvals => ("untrusted", "user", "workspace-write"),
        PermissionMode::Auto => ("on-request", "auto_review", "workspace-write"),
    }
}

fn permission_args(mode: PermissionMode) -> Vec<String> {
    let (approval, reviewer, sandbox) = permission_settings(mode);
    let mut args = if mode == PermissionMode::Yolo { vec!["--dangerously-bypass-approvals-and-sandbox".into()] }
        else { vec!["--ask-for-approval".into(), approval.into(), "--sandbox".into(), sandbox.into()] };
    args.extend(["-c".into(), format!("approvals_reviewer=\"{reviewer}\"")]);
    args
}

fn ensure_auto_reviewer(mode: PermissionMode, response: &Value) -> Result<()> {
    anyhow::ensure!(mode != PermissionMode::Auto || matches!(response["approvalsReviewer"].as_str(), Some("auto_review" | "guardian_subagent")),
        "Codex did not enable AI auto-review. Update Codex or check account and managed permission settings; Launchpad will not start an unreviewed turn.");
    Ok(())
}

async fn start(
    server: &CodexServer,
    threads: &Threads,
    spec: StartSpec,
    sink: Sink,
    server_use: Option<ServerUse>,
) -> Result<Arc<dyn LiveSession>> {
    let cwd = spec.cwd.to_string_lossy().to_string();
    let (approval, reviewer, sandbox) = permission_settings(spec.permission_mode);
    let thread_id = if spec.resume {
        let id = spec
            .harness_session_id
            .clone()
            .context("no Codex thread to resume")?;
        let res = server
            .request(
                "thread/resume",
                {
                    let mut params = json!({"threadId": id, "cwd": cwd, "excludeTurns": true, "approvalPolicy": approval, "approvalsReviewer": reviewer, "sandbox": sandbox});
                    if let Some(m) = &spec.model {
                        params["model"] = json!(m);
                    }
                    params
                },
            )
            .await
            .context("thread/resume")?;
        ensure_auto_reviewer(spec.permission_mode, &res)?;
        id
    } else {
        let mut params = json!({"cwd": cwd, "approvalPolicy": approval, "approvalsReviewer": reviewer, "sandbox": sandbox});
        if let Some(m) = &spec.model {
            params["model"] = json!(m);
        }
        let res = server
            .request("thread/start", params)
            .await
            .context("thread/start")?;
        ensure_auto_reviewer(spec.permission_mode, &res)?;
        let id = res["thread"]["id"]
            .as_str()
            .context("no thread id")?
            .to_string();
        sink.set_harness_id(&id).await;
        if let Some(m) = res["model"].as_str().or(res["thread"]["model"].as_str()) {
            sink.set_model(m).await;
        }
        id
    };
    let state = Arc::new(Mutex::new(State {
        cwd,
        ..Default::default()
    }));
    threads
        .lock()
        .unwrap()
        .insert(thread_id.clone(), (sink.clone(), state.clone()));
    if spec.resume {
        let mut children = HashMap::new();
        for event in sink.app().sessions.events(sink.app(), &sink.id, 0).await? {
            if let EventBody::Subagent { agent_id, parent_id, status, .. } = event.body {
                let child = children.entry(agent_id).or_insert((parent_id.clone(), "unknown".to_string()));
                if parent_id.is_some() { child.0 = parent_id; }
                if let Some(status) = status { child.1 = status; }
            }
        }
        for (id, (parent, status)) in children {
            let owner = parent.as_deref().map(|id| sink.child(id)).unwrap_or_else(|| sink.clone());
            let status = if status == "running" { "interrupted" } else { &status };
            register_child(server, threads, &owner, &id, None, None, status).await;
        }
    }
    Ok(Arc::new(CodexSession {
        server: server.clone(),
        server_use,
        threads: threads.clone(),
        thread_id,
        model: Mutex::new((spec.model, spec.effort)),
        state,
    }))
}

impl CodexSession {
    fn owned_threads(&self) -> Vec<(String, ThreadSession)> {
        let threads = self.threads.lock().unwrap();
        let root = threads.get(&self.thread_id).map(|(s, _)| s.id.as_str());
        threads.iter().filter(|(_, (s, _))| Some(s.id.as_str()) == root)
            .map(|(id, entry)| (id.clone(), entry.clone())).collect()
    }

    fn active_turns(&self) -> Vec<(String, String)> {
        let threads = self.threads.lock().unwrap();
        let root = threads.get(&self.thread_id).map(|(s, _)| s.id.as_str());
        threads.iter().filter(|(_, (s, _))| Some(s.id.as_str()) == root).filter_map(|(id, (_, state))| state.lock().unwrap().turn_id.clone().map(|turn| (id.clone(), turn))).collect()
    }
}
fn steer_turn_ended(error: &anyhow::Error) -> bool {
    error.downcast_ref::<rpc::RpcError>().is_some_and(|e| {
        e.0["code"].as_i64() == Some(-32600)
            && e.0["message"].as_str().is_some_and(|m| m.to_ascii_lowercase().starts_with("no active turn"))
    })
}

fn child_busy(state: &State) -> bool { state.running || state.turn_id.is_some() || !state.commands.is_empty() }
async fn settle_parent(threads: &Threads, owner: &Sink) {
    let state = {
        let threads = threads.lock().unwrap();
        let root = threads.values().find(|(s, _)| s.id == owner.id && s.agent_id.is_none());
        root.map(|(sink, state)| {
            let state = state.lock().unwrap();
            let busy = !state.commands.is_empty() || threads.values().any(|(s, st)| s.id == owner.id && s.agent_id.is_some() && child_busy(&st.lock().unwrap()));
            (sink.clone(), state.turn_id.is_none(), busy)
        })
    };
    if let Some((sink, idle, busy)) = state
        && idle && matches!(sink.status(), Some(SessionStatus::Waiting | SessionStatus::Background)) {
        sink.set_status(if busy { SessionStatus::Background } else if sink.stop_requested() { SessionStatus::Stopped } else { SessionStatus::Waiting }).await;
    }
}

#[async_trait]
impl LiveSession for CodexSession {
    async fn send(&self, text: &str, client_id: &str, images: &[ImageAttachment]) -> Result<()> {
        let mut input = vec![];
        if !text.is_empty() { input.push(json!({"type": "text", "text": text})); }
        input.extend(images.iter().map(|i| json!({"type": "image", "url": i.data_url})));
        let turn = self.state.lock().unwrap().turn_id.clone();
        if let Some(turn_id) = turn {
            match self.server.request(
                "turn/steer",
                json!({"threadId": self.thread_id, "expectedTurnId": turn_id, "input": input, "clientUserMessageId": client_id}),
            ).await {
                Ok(_) => return Ok(()),
                // The server explicitly rejected delivery because the turn ended between
                // reading our state and handling the request. It is safe to start a turn.
                Err(e) if steer_turn_ended(&e) => {
                    // Drain the old completion before turn/start writes the next turn ID.
                    // Otherwise a delayed old completion can clear the new turn's state.
                    tokio::time::timeout(std::time::Duration::from_secs(5), async {
                        while self.state.lock().unwrap().settled_turn.as_deref() != Some(&turn_id) {
                            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                        }
                    }).await.map_err(|_| launchpad_core::sessions::InputDeliveryError::Rejected(
                        "the Codex turn ended, but its completion has not reached the trace; wait for the trace to catch up before sending again"
                    ))?;
                    if !self.ready_for_turn() {
                        return Err(launchpad_core::sessions::InputDeliveryError::Rejected(
                            "the turn ended but background work is still running; wait for it to finish before sending again"
                        ).into());
                    }
                    let root = self.threads.lock().unwrap().get(&self.thread_id).cloned();
                    if let Some((sink, _)) = root { sink.set_status(SessionStatus::Working).await; }
                },
                Err(e) => return Err(launchpad_core::sessions::InputDeliveryError::Uncertain(e).into()),
            }
        }
        let mut params = json!({"threadId": self.thread_id, "input": input, "clientUserMessageId": client_id});
        let (model, effort) = self.model.lock().unwrap().clone();
        if let Some(m) = model {
            params["model"] = json!(m);
        }
        if let Some(e) = effort {
            params["effort"] = json!(e);
        }
        let res = self.server.request("turn/start", params).await?;
        if let Some(id) = res["turn"]["id"].as_str() {
            self.state.lock().unwrap().turn_id = Some(id.to_string());
        }
        Ok(())
    }

    fn turn_active(&self) -> bool { !self.active_turns().is_empty() }

    /// An idle session's own app-server is released; the next message resumes the thread on a new one.
    fn idle_release(&self) -> Option<std::time::Duration> {
        self.server_use.as_ref().map(|_| IDLE_RELEASE)
    }

    fn set_model(&self, model: Option<&str>, effort: Option<&str>) -> bool {
        *self.model.lock().unwrap() = (model.map(str::to_string), effort.map(str::to_string));
        true
    }

    fn has_background_work(&self) -> bool {
        if !self.state.lock().unwrap().background_commands.is_empty() { return true; }
        let threads = self.threads.lock().unwrap();
        let root = threads.get(&self.thread_id).map(|(sink, _)| sink.id.as_str());
        threads.values().any(|(sink, state)| sink.agent_id.is_some() && Some(sink.id.as_str()) == root
            && !state.lock().unwrap().background_commands.is_empty())
    }

    async fn processes(&self) -> Result<Vec<SessionProcess>> {
        let mut out = Vec::new();
        for (thread, (_, state)) in self.owned_threads() {
            if state.lock().unwrap().commands.is_empty() { continue; }
            let mut cursor = Value::Null;
            loop {
                let page = self.server.request("thread/backgroundTerminals/list",
                    json!({"threadId": thread, "cursor": cursor, "limit": 100})).await
                    .context("Could not list background commands. Update Codex if this method is unsupported; Archive can also stop the session's background commands")?;
                for process in page["data"].as_array().context("invalid Codex background command list")? {
                    out.push(SessionProcess {
                        thread_id: thread.clone(),
                        process_id: process["processId"].as_str().context("missing process ID")?.into(),
                        command: process["command"].as_str().unwrap_or("").into(),
                        cwd: process["cwd"].as_str().unwrap_or("").into(),
                        output: state.lock().unwrap().command_output.get(process["itemId"].as_str().unwrap_or("")).cloned().unwrap_or_default(),
                    });
                }
                cursor = page["nextCursor"].clone();
                if cursor.is_null() { break; }
            }
        }
        Ok(out)
    }

    async fn terminate_process(&self, thread: &str, process: &str) -> Result<()> {
        anyhow::ensure!(self.owned_threads().iter().any(|(id, _)| id == thread), "This thread does not belong to the session");
        // Native IDs are scoped to the verified thread. Never signal an OS PID supplied by a browser.
        let result = self.server.request("thread/backgroundTerminals/terminate",
            json!({"threadId": thread, "processId": process})).await?;
        anyhow::ensure!(result["terminated"] == true,
            "Codex did not confirm stopping this command. It may have already exited; refresh Processes before trying again.");
        // Completion notifications, not the RPC acknowledgement, release the folder guard.
        Ok(())
    }

    fn ready_for_turn(&self) -> bool {
        let s = self.state.lock().unwrap();
        if s.turn_id.is_some() || !s.commands.is_empty() || !s.requests.is_empty() { return false; }
        drop(s);
        let threads = self.threads.lock().unwrap();
        let root = threads.get(&self.thread_id).map(|(s, _)| s.id.as_str());
        !threads.values().any(|(sink, state)| sink.agent_id.is_some() && Some(sink.id.as_str()) == root && child_busy(&state.lock().unwrap()))
    }

    async fn interrupt(&self) -> Result<()> {
        let turns = self.active_turns();
        if turns.is_empty() {
            for (thread, (_, state)) in self.owned_threads() {
                if !state.lock().unwrap().commands.is_empty() {
                    self.server.request("thread/backgroundTerminals/clean", json!({"threadId": thread})).await?;
                }
            }
            return Ok(());
        }
        let mut interrupted = false;
        let mut error = None;
        for (thread, turn) in turns {
            match self.server.request("turn/interrupt", json!({"threadId":thread,"turnId":turn})).await {
                Ok(_) => {
                    interrupted = true;
                    let session = self.threads.lock().unwrap().get(&thread).cloned();
                    if let Some((sink, state)) = session { cancel_turn_requests(&sink, &state, &json!(turn)).await; }
                },
                Err(e) => error = Some(e),
            }
        }
        if !interrupted { return Err(error.context("no active turn could be interrupted")?); }
        Ok(())
    }

    fn has_open_questions(&self) -> bool { !self.state.lock().unwrap().requests.is_empty() }
    fn answer_stops_turn(&self, request_id: &str, answers: &[String]) -> bool {
        self.state.lock().unwrap().approvals.get(request_id)
            .and_then(|options| approval_answer(options, answers).ok())
            .is_some_and(|response| matches!(response["decision"].as_str(), Some("cancel" | "abort")))
    }
    async fn answer(&self, request_id: &str, answers: Vec<String>) -> Result<()> {
        let pending = self.state.lock().unwrap().requests.get(request_id).cloned().context("this question was already answered")?;
        let approval = self.state.lock().unwrap().approvals.get(request_id).cloned();
        if let Some(options) = approval {
            let response = approval_answer(&options, &answers)?;
            if matches!(response["decision"].as_str(), Some("accept" | "acceptForSession" | "approved" | "approved_for_session")) {
                // Child approval cards route through the parent, but execution state
                // stays on the native child thread. Mark acceptance before writing.
                for (_, state) in self.threads.lock().unwrap().values() {
                    state.lock().unwrap().approval_accepted(&pending.0);
                }
            }
            self.server.respond(pending.0, response).await?;
            let mut state = self.state.lock().unwrap();
            state.requests.remove(request_id);
            state.approvals.remove(request_id);
            state.request_turns.remove(request_id);
            return Ok(());
        }
        let (rpc_id, ids) = self.state.lock().unwrap().requests.remove(request_id).context("this question was already answered")?;
        self.state.lock().unwrap().request_turns.remove(request_id);
        let mut map = serde_json::Map::new();
        for (qid, a) in ids.iter().zip(answers) {
            map.insert(qid.clone(), json!({"answers": [a]}));
        }
        self.server.respond(rpc_id, json!({"answers": map})).await
    }

    async fn stop(&self) -> Result<()> {
        // Keep router state and the live attachment until both turns and commands have ended.
        // Unsubscribing alone is not evidence that Codex has stopped writing into the folder.
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            for (thread, turn) in self.active_turns() {
                self.server.request("turn/interrupt", json!({"threadId":thread,"turnId":turn})).await?;
            }
            let root = self.threads.lock().unwrap().get(&self.thread_id).cloned();
            let Some((sink, state)) = root else { return Ok(()); };
            cancel_requests(&sink, &state).await;
            // Archive/handoff must stop commands left behind by an ended or failed turn.
            // Interrupt alone does not terminate these; the server itself shuts down only once the
            // session is dropped (`ServerUse`).
            for (thread, (_, state)) in self.owned_threads() {
                if !state.lock().unwrap().commands.is_empty() {
                    self.server.request("thread/backgroundTerminals/clean", json!({"threadId": thread})).await?;
                }
            }
            while !self.ready_for_turn() {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            let ids: Vec<String> = self.threads.lock().unwrap().iter()
                .filter(|(_, (owner, _))| owner.id == sink.id).map(|(id, _)| id.clone()).collect();
            for id in &ids {
                self.server.request("thread/unsubscribe", json!({"threadId":id})).await?;
            }
            let mut threads = self.threads.lock().unwrap();
            for id in ids { threads.remove(&id); }
            Ok::<(), anyhow::Error>(())
        }).await.context("Codex is still stopping; its folder is kept until the turn and background commands finish. Try again after they exit")?
    }
}

/// Routes app-server messages and settles sessions from explicit turn/command state.
fn spawn_router(_app: &App, server: &CodexServer, threads: &Threads) {
    let server = server.clone();
    let router_threads = threads.clone();
    let mut rx = server.subscribe();
    tokio::spawn(async move {
        // Ends when the server shuts down (its subscriptions close).
        while let Some(msg) = rx.recv().await {
            match msg {
                Incoming::Notification { method, params } => {
                    // Native thread ancestry catches nested agents, including calls inside code mode.
                    if method == "thread/started" {
                        let thread = &params["thread"];
                        let parent = thread["parentThreadId"].as_str().or_else(|| thread["source"]["subAgent"]["thread_spawn"]["parent_thread_id"].as_str());
                        let owner = parent.and_then(|id| router_threads.lock().unwrap().get(id).cloned());
                        if let (Some((sink, _)), Some(id)) = (owner, thread["id"].as_str()) {
                            register_child(&server, &router_threads, &sink, id, thread["agentNickname"].as_str().or(thread["name"].as_str()).map(str::to_string), thread["model"].as_str().map(str::to_string), "running").await;
                        }
                    }
                    let Some(entry) = params["threadId"]
                        .as_str()
                        .and_then(|t| router_threads.lock().unwrap().get(t).cloned())
                    else {
                        continue;
                    };
                    entry
                        .0
                        .raw(
                            "out",
                            &json!({"method": method, "params": params}).to_string(),
                        )
                        .await;
                    if method == "serverRequest/resolved" {
                        let root = router_threads.lock().unwrap().values().find(|(root, _)| root.id == entry.0.id && root.agent_id.is_none()).cloned();
                        if let Some((sink, state)) = root {
                            resolve_request(&sink, &state, &params["requestId"]).await;
                            let open = !state.lock().unwrap().requests.is_empty();
                            let active = router_threads.lock().unwrap().values().any(|(owner, state)| owner.id == sink.id && state.lock().unwrap().turn_id.is_some());
                            if !open && active { sink.set_status(SessionStatus::Working).await; }
                        }
                    }
                    discover_children(&server, &router_threads, &entry.0, &params["item"]).await;
                    notification(&entry.0, &entry.1, &method, &params, &router_threads).await;
                    settle_parent(&router_threads, &entry.0).await;
                }
                Incoming::Request { id, method, mut params } => {
                    let entry = params["threadId"]
                        .as_str()
                        .and_then(|t| router_threads.lock().unwrap().get(t).cloned());
                    if let Some((_, state)) = &entry {
                        if method == "item/commandExecution/requestApproval" && let Some(item_id) = params["itemId"].as_str() {
                            state.lock().unwrap().awaiting_approval.insert(item_id.to_string(), id.clone());
                        }
                        let item = state.lock().unwrap().approval_items.get(params["itemId"].as_str().unwrap_or("")).cloned();
                        if let Some(item) = item { params["proposedChanges"] = item["changes"].clone(); }
                    }
                    let entry = if method == "item/tool/requestUserInput" || method.ends_with("requestApproval") || method == "execCommandApproval" || method == "applyPatchApproval" {
                        if let Some((child, _)) = &entry && child.agent_id.is_some() {
                            child.emit(EventBody::Notice { text: "Waiting for your answer in the parent session.".into() }).await;
                            router_threads.lock().unwrap().values().find(|(root, _)| root.id == child.id && root.agent_id.is_none()).cloned()
                        } else { entry }
                    } else { entry };
                    request(&server, entry, id, &method, &params).await;
                }
                Incoming::Exited => {
                    // Every live thread is lost. Done sessions resume when you send a message.
                    let all: Vec<(String, ThreadSession)> =
                        router_threads.lock().unwrap().drain().collect();
                    for (_, (sink, state)) in all {
                        cancel_requests(&sink, &state).await;
                        if sink.agent_id.is_some() { sink.set_status(SessionStatus::Interrupted).await; continue; }
                        sink.exited(Some("codex app-server exited".into())).await;
                    }
                }
            }
        }
    });

}

/// Join a child as an observer, preserving its native configuration. Never start a child turn.
async fn register_child(server: &CodexServer, threads: &Threads, owner: &Sink, id: &str, name: Option<String>, model: Option<String>, initial_status: &str) {
    let child = owner.child(id);
    let added = {
        let mut threads = threads.lock().unwrap();
        if threads.contains_key(id) { false } else {
            threads.insert(id.into(), (child.clone(), Arc::new(Mutex::new(State { running: initial_status == "running", cwd: owner.app().sessions.get(&owner.id).map(|s| s.cwd).unwrap_or_default(), ..Default::default() }))));
            true
        }
    };
    if !added { return; }
    owner.subagent(id, name, Some(initial_status.into()), model).await;
    let server = server.clone();
    let threads = threads.clone();
    let id = id.to_string();
    tokio::spawn(async move {
        match server.request("thread/resume", json!({"threadId":id,"excludeTurns":true})).await {
            Ok(response) => {
                let status = response["thread"]["status"]["type"].as_str();
                let state = threads.lock().unwrap().get(&id).map(|(_, st)| st.clone());
                if let Some(state) = state { state.lock().unwrap().running = status == Some("active"); }
                if status == Some("active") { child.set_status(SessionStatus::Working).await; }
                else if status == Some("systemError") { child.set_status(SessionStatus::Error).await; }
                settle_parent(&threads, &child).await;
            }
            Err(error) => { child.emit(EventBody::Notice { text: format!("Could not attach the live trace: {error:#}") }).await; }
        }
    });
}
async fn discover_children(server: &CodexServer, threads: &Threads, owner: &Sink, item: &Value) {
    if item["type"] == "subAgentActivity" {
        if let Some(id) = item["agentThreadId"].as_str() {
            register_child(server, threads, owner, id, item["agentPath"].as_str().map(str::to_string), item["model"].as_str().map(str::to_string), "running").await;
            let status = match item["kind"].as_str() {
                Some("completed") => Some("completed"), Some("interrupted") => Some("interrupted"),
                Some("started") => Some("running"), _ => None,
            };
            if let Some(status) = status {
                let state = threads.lock().unwrap().get(id).map(|(_, st)| st.clone());
                if let Some(state) = state { state.lock().unwrap().running = status == "running"; }
                owner.subagent(id, None, Some(status.into()), None).await;
            }
        }
    } else if item["type"] == "collabAgentToolCall" {
        for id in item["receiverThreadIds"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            register_child(server, threads, owner, id, None, item["model"].as_str().map(str::to_string), "running").await;
        }
        for (id, state) in item["agentsStates"].as_object().into_iter().flatten() {
            register_child(server, threads, owner, id, None, None, "running").await;
            let status = match state["status"].as_str() {
                Some("pendingInit" | "running") => "running", Some("completed") => "completed",
                Some("errored") => "failed", Some("interrupted") => "interrupted", Some("shutdown") => "stopped", _ => "unknown",
            };
            // These statuses describe receivers; wait/message calls are not ancestry evidence.
            let child = threads.lock().unwrap().get(id).map(|(sink, _)| sink.clone());
            let state = threads.lock().unwrap().get(id).map(|(_, st)| st.clone());
            if let Some(state) = state { state.lock().unwrap().running = status == "running"; }
            if let Some(child) = child {
                if status == "unknown" { child.root().subagent(id, None, Some("unknown".into()), None).await; }
                else { child.set_status(match status { "running" => SessionStatus::Working, "completed" => SessionStatus::Waiting, "failed" => SessionStatus::Error, "interrupted" => SessionStatus::Interrupted, _ => SessionStatus::Stopped }).await; }
            }
        }
    }
}

async fn request(
    server: &CodexServer,
    entry: Option<(Sink, Arc<Mutex<State>>)>,
    id: Value,
    method: &str,
    params: &Value,
) {
    match (method, entry) {
        ("item/tool/requestUserInput", Some((sink, st))) => {
            let request_id = uuid::Uuid::new_v4().to_string();
            let qs = params["questions"].as_array().cloned().unwrap_or_default();
            let questions: Vec<Question> = qs
                .iter()
                .map(|q| Question {
                    permission: false,
                    id: q["id"].as_str().unwrap_or("").into(),
                    header: q["header"].as_str().unwrap_or("").into(),
                    question: q["question"].as_str().unwrap_or("").into(),
                    options: q["options"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .map(|o| QuestionOption { label: o["label"].as_str().unwrap_or("").into(), description: o["description"].as_str().unwrap_or("").into() })
                        .collect(),
                    multi_select: false,
                })
                .collect();
            st.lock().unwrap().requests.insert(request_id.clone(), (id, questions.iter().map(|q| q.id.clone()).collect()));
            st.lock().unwrap().request_turns.insert(request_id.clone(), (params["threadId"].clone(), params["turnId"].clone()));
            sink.emit(EventBody::AskUser { request_id, questions }).await;
            sink.set_open_question(true).await;
            sink.set_status(SessionStatus::Waiting).await;
        }
        (m, Some((sink, st))) if matches!(m, "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" | "item/permissions/requestApproval" | "applyPatchApproval" | "execCommandApproval") => {
            let request_id = uuid::Uuid::new_v4().to_string();
            let options = approval_decisions(m, params);
            let item = st.lock().unwrap().approval_items.get(params["itemId"].as_str().unwrap_or("")).cloned();
            {
                let mut state = st.lock().unwrap();
                state.requests.insert(request_id.clone(), (id, vec![]));
                state.approvals.insert(request_id.clone(), options.clone());
                state.request_turns.insert(request_id.clone(), (params["threadId"].clone(), params["turnId"].clone()));
            }
            sink.emit(EventBody::AskUser { request_id: request_id.clone(), questions: vec![Question {
                permission: true, id: request_id, header: "Approval required".into(),
                question: approval_preview(m, params, item.as_ref()),
                options: options.iter().map(|(label, _)| QuestionOption { label: label.clone(), description: String::new() }).collect(), multi_select: false,
            }] }).await;
            sink.set_open_question(true).await;
            sink.set_status(SessionStatus::Waiting).await;
        }
        (m, entry) if m.ends_with("requestApproval") || matches!(m, "applyPatchApproval" | "execCommandApproval") => {
            if let Some((sink, _)) = entry {
                sink.emit(EventBody::Notice { text: format!("Unsupported approval request ({m}) was denied.") }).await;
            }
            let response = if m == "item/permissions/requestApproval" { json!({"permissions":{}}) }
                else { json!({"decision":if matches!(m, "applyPatchApproval" | "execCommandApproval") { "denied" } else { "decline" }}) };
            let _ = server.respond(id, response).await;
        }
        (m, _) => {
            tracing::warn!("codex server request not supported: {m}");
            let _ = server.respond(id, json!({})).await;
        }
    }
}

fn approval_answer(options: &[(String, Value)], answers: &[String]) -> Result<Value> {
    anyhow::ensure!(answers.len() == 1, "Select one approval decision");
    options.iter().find(|(label, _)| label == &answers[0]).map(|(_, response)| response.clone()).context("Choose an available decision on the approval card")
}

fn approval_decisions(method: &str, params: &Value) -> Vec<(String, Value)> {
    if method == "item/permissions/requestApproval" {
        return vec![("Allow once".into(), json!({"permissions":params["permissions"],"scope":"turn"})), ("Deny".into(), json!({"permissions":{}}))];
    }
    let legacy = matches!(method, "applyPatchApproval" | "execCommandApproval");
    [("Allow once", "accept", "approved"), ("Allow for session", "acceptForSession", "approved_for_session"), ("Deny", "decline", "denied"), ("Cancel turn", "cancel", "abort")].into_iter()
        .filter(|(_, decision, _)| params["availableDecisions"].as_array().is_none_or(|available| available.contains(&json!(decision))))
        .map(|(label, decision, old)| (label.into(), json!({"decision":if legacy { old } else { decision }}))).collect()
}

fn approval_preview(method: &str, params: &Value, item: Option<&Value>) -> String {
    let title = if params.get("networkApprovalContext").is_some_and(|v| !v.is_null()) { "Network access" }
        else if method.contains("fileChange") || method == "applyPatchApproval" { "File changes" }
        else if method.contains("permissions") { "Additional permissions" } else { "Run command" };
    let mut detail = params.clone();
    if let Some(item) = item { detail["proposedChanges"] = item["changes"].clone(); }
    if let Some(object) = detail.as_object_mut() {
        for key in ["threadId", "turnId", "itemId", "availableDecisions", "proposedExecpolicyAmendment"] { object.remove(key); }
    }
    format!("{title}\n{}", serde_json::to_string_pretty(&detail).unwrap_or_default())
}

fn item_summary(item: &Value) -> (String, String) {
    match item["type"].as_str().unwrap_or("") {
        "commandExecution" => {
            let cmd = item["commandActions"][0]["command"].as_str().or(item["command"].as_str()).unwrap_or("");
            ("Shell".into(), shorten(cmd, 160))
        }
        "mcpToolCall" => (format!("{}.{}", item["server"].as_str().unwrap_or("mcp"), item["tool"].as_str().unwrap_or("")), shorten(&item["arguments"].to_string(), 120)),
        "dynamicToolCall" => (item["tool"].as_str().unwrap_or("tool").into(), shorten(&item["arguments"].to_string(), 120)),
        "webSearch" => ("Web search".into(), item["query"].as_str().unwrap_or("").into()),
        "imageView" => ("View image".into(), item["path"].as_str().unwrap_or("").into()),
        "collabAgentToolCall" => ("Agent".into(), shorten(item["prompt"].as_str().unwrap_or(""), 120)),
        t => (t.to_string(), String::new()),
    }
}

const TOOL_ITEMS: &[&str] = &["commandExecution", "mcpToolCall", "dynamicToolCall", "webSearch", "imageView", "collabAgentToolCall", "autoApprovalReview"];

async fn cancel_turn_requests(sink: &Sink, st: &Mutex<State>, turn: &Value) {
    let pending = st.lock().unwrap().ended_requests(turn);
    for id in pending { resolve_request(sink, st, &id).await; }
}

async fn cancel_requests(sink: &Sink, st: &Mutex<State>) {
    let pending = st.lock().unwrap().requests.values().map(|(id, _)| id.clone()).collect::<Vec<_>>();
    for id in pending { resolve_request(sink, st, &id).await; }
}

async fn resolve_request(sink: &Sink, st: &Mutex<State>, rpc_id: &Value) {
    let request_id = {
        let state = st.lock().unwrap();
        state.requests.iter().find(|(_, (id, _))| id == rpc_id).map(|(key, _)| key.clone())
    };
    if let Some(request_id) = request_id {
        {
            let mut state = st.lock().unwrap();
            state.requests.remove(&request_id);
            state.approvals.remove(&request_id);
            state.request_turns.remove(&request_id);
        }
        sink.emit(EventBody::AskAnswered { request_id, answers: vec!["Request ended".into()] }).await;
        let open = !st.lock().unwrap().requests.is_empty();
        sink.set_open_question(open).await;
    }
}

fn auto_review_output(p: &Value) -> String {
    let review = &p["review"];
    let mut text: String = match review["status"].as_str() {
        Some("approved") => "AI review approved this action".into(),
        Some("denied") => "AI review denied this action".into(),
        Some("timedOut") => "AI review timed out".into(),
        Some("aborted") => "AI review was cancelled".into(),
        _ => "AI review ended without a reported decision".into(),
    };
    if let Some(risk) = review["riskLevel"].as_str() { text.push_str(&format!("\nRisk: {risk}")); }
    if let Some(reason) = review["rationale"].as_str() { text.push_str(&format!("\n{reason}")); }
    text
}

async fn notification(sink: &Sink, st: &Arc<Mutex<State>>, method: &str, p: &Value, threads: &Threads) {
    match method {
        "item/autoApprovalReview/started" => {
            let id = format!("auto-review:{}", p["reviewId"].as_str().unwrap_or("unknown"));
            let started = p["startedAtMs"].as_i64().unwrap_or_else(now_ms);
            st.lock().unwrap().open.insert(id.clone(), ("autoApprovalReview".into(), started, started));
            sink.emit(EventBody::ToolCall {
                item_id: id, name: "AI approval review".into(),
                summary: shorten(p["action"]["command"].as_str().unwrap_or(p["action"]["type"].as_str().unwrap_or("Permission request")), 160),
                input: p["action"].clone(),
            }).await;
        }
        "item/autoApprovalReview/completed" => {
            let id = format!("auto-review:{}", p["reviewId"].as_str().unwrap_or("unknown"));
            st.lock().unwrap().open.remove(&id);
            sink.emit(EventBody::ToolResult { item_id: id, output: auto_review_output(p), is_error: p["review"]["status"] != "approved", exit_code: None,
                duration_ms: p["completedAtMs"].as_i64().zip(p["startedAtMs"].as_i64()).map(|(end, start)| end.saturating_sub(start)),
            }).await;
        }
        "guardianWarning" => {
            if let Some(message) = p["message"].as_str() {
                let reviewing = st.lock().unwrap().open.values().any(|(kind, _, _)| kind == "autoApprovalReview");
                let duplicate_outcome = message.starts_with("Automatic approval review approved") || message.starts_with("Automatic approval review denied");
                if !reviewing || !duplicate_outcome { sink.emit(EventBody::Notice { text: format!("AI approval review: {message}") }).await; }
            }
        }
        "thread/status/changed" if sink.agent_id.is_some() => {
            st.lock().unwrap().running = p["status"]["type"] == "active";
            match p["status"]["type"].as_str() {
                Some("active") => sink.set_status(SessionStatus::Working).await,
                Some("systemError") => sink.set_status(SessionStatus::Error).await,
                _ => {},
            }
        }
        "turn/started" => {
            st.lock().unwrap().running = true;
            st.lock().unwrap().turn_id = p["turn"]["id"].as_str().map(str::to_string);
            if sink.status() != Some(SessionStatus::Working) {
                sink.set_status(SessionStatus::Working).await;
            }
        }
        "item/started" => {
            let item = &p["item"];
            if item["type"] == "fileChange" {
                st.lock().unwrap().approval_items.insert(item["id"].as_str().unwrap_or("").into(), item.clone());
            }
            let (t, id) = (item["type"].as_str().unwrap_or(""), item["id"].as_str().unwrap_or("").to_string());
            match t {
                "userMessage" => {
                    if sink.agent_id.is_some() {
                        let text = item["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n");
                        if !text.is_empty() { sink.emit(EventBody::UserMessage { text, client_id: id.clone(), queued: false, images: vec![], from: None }).await; }
                    }
                    if let Some(c) = item["clientId"].as_str() {
                        sink.emit(EventBody::MessageDelivered { client_id: c.into() }).await;
                    }
                }
                t if TOOL_ITEMS.contains(&t) => {
                    if t == "commandExecution" { st.lock().unwrap().commands.insert(id.clone()); }
                    st.lock().unwrap().open.insert(id.clone(), (t.to_string(), now_ms(), now_ms()));
                    let (name, summary) = item_summary(item);
                    sink.emit(EventBody::ToolCall { item_id: id, name, summary, input: item.clone() }).await;
                }
                _ => {}
            }
        }
        "item/agentMessage/delta" => {
            sink.emit(EventBody::AssistantDelta { item_id: p["itemId"].as_str().unwrap_or("").into(), text: p["delta"].as_str().unwrap_or("").into() }).await;
        }
        "item/commandExecution/outputDelta" => {
            let id = p["itemId"].as_str().unwrap_or("").to_string();
            if let Some(e) = st.lock().unwrap().open.get_mut(&id) {
                e.2 = now_ms();
            }
            st.lock().unwrap().append_command_output(&id, p["delta"].as_str().unwrap_or(""));
            // Output is not a new turn: a background command stays Background.
            sink.emit(EventBody::ToolOutput { item_id: id, text: p["delta"].as_str().unwrap_or("").into() }).await;
        }
        "item/completed" => {
            let item = &p["item"];
            if item["type"] == "fileChange" {
                st.lock().unwrap().approval_items.remove(item["id"].as_str().unwrap_or(""));
            }
            let (t, id) = (item["type"].as_str().unwrap_or(""), item["id"].as_str().unwrap_or("").to_string());
            if !st.lock().unwrap().completed.insert(id.clone()) { return; }
            st.lock().unwrap().open.remove(&id);
            st.lock().unwrap().commands.remove(&id);
            st.lock().unwrap().background_commands.remove(&id);
            st.lock().unwrap().command_output.remove(&id);
            st.lock().unwrap().awaiting_approval.remove(&id);
            match t {
                "agentMessage" => {
                    let text = item["text"].as_str().unwrap_or("").to_string();
                    if !text.trim().is_empty() {
                        sink.emit(EventBody::AssistantMessage { item_id: id, text }).await;
                    }
                }
                "reasoning" => {
                    let text = item["summary"].as_array().map(|a| a.iter().filter_map(|s| s.as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
                    if !text.trim().is_empty() {
                        sink.emit(EventBody::Reasoning { item_id: id, text }).await;
                    }
                }
                "plan" => {
                    let text = item["text"].as_str().unwrap_or("");
                    if !text.trim().is_empty() {
                        sink.emit(EventBody::AssistantMessage { item_id: id, text: text.into() }).await;
                    }
                }
                "fileChange" => {
                    let cwd = st.lock().unwrap().cwd.clone();
                    for (i, c) in item["changes"].as_array().cloned().unwrap_or_default().iter().enumerate() {
                        let path = c["path"].as_str().unwrap_or("");
                        let path = path.strip_prefix(&cwd).map(|p| p.trim_start_matches('/')).unwrap_or(path).to_string();
                        let change = c["kind"]["type"].as_str().unwrap_or("update").to_string();
                        let raw = c["diff"].as_str().unwrap_or("");
                        let diff = if change == "add" { raw.lines().map(|l| format!("+{l}")).collect::<Vec<_>>().join("\n") } else { raw.to_string() };
                        sink.emit(EventBody::FileChange { item_id: format!("{id}:{i}"), path, change, diff }).await;
                    }
                }
                "commandExecution" => {
                    let exit = item["exitCode"].as_i64().map(|c| c as i32);
                    sink.emit(EventBody::ToolResult {
                        item_id: id,
                        output: truncate_output(item["aggregatedOutput"].as_str().unwrap_or(""), 30_000),
                        is_error: item["status"] != "completed" || exit.is_some_and(|c| c != 0),
                        exit_code: exit,
                        duration_ms: item["durationMs"].as_i64(),
                    })
                    .await;
                }
                t if TOOL_ITEMS.contains(&t) => {
                    let output = if t == "mcpToolCall" {
                        if item["error"].is_null() { item["result"].to_string() } else { item["error"].to_string() }
                    } else if t == "webSearch" {
                        item["results"].to_string()
                    } else {
                        item["contentItems"].to_string()
                    };
                    sink.emit(EventBody::ToolResult {
                        item_id: id,
                        output: truncate_output(&output, 30_000),
                        is_error: item["status"] == "failed",
                        exit_code: None,
                        duration_ms: item["durationMs"].as_i64(),
                    })
                    .await;
                }
                _ => {}
            }
        }
        "turn/plan/updated" => {
            let items = p["plan"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|s| PlanItem {
                    text: s["step"].as_str().unwrap_or("").into(),
                    status: match s["status"].as_str().unwrap_or("") {
                        "inProgress" => "in_progress".into(),
                        other => other.to_string(),
                    },
                })
                .collect();
            sink.emit(EventBody::Plan { items }).await;
        }
        "thread/tokenUsage/updated" => {
            let u = &p["tokenUsage"];
            let (total, last) = (&u["total"], &u["last"]);
            let cached = total["cachedInputTokens"].as_u64().unwrap_or(0);
            sink.update_usage(|us| {
                us.context_tokens = last["totalTokens"].as_u64();
                us.context_window = u["modelContextWindow"].as_u64();
                us.input_tokens = total["inputTokens"].as_u64().unwrap_or(0).saturating_sub(cached);
                us.cached_tokens = cached;
                us.output_tokens = total["outputTokens"].as_u64().unwrap_or(0);
            })
            .await;
        }
        "turn/completed" => {
            let turn = &p["turn"];
            let interrupted = turn["status"] == "interrupted";
            let error = turn["error"]["message"].as_str().map(str::to_string);
            cancel_turn_requests(sink, st, &turn["id"]).await;
            let ended = st.lock().unwrap().end_turn();
            for id in ended {
                sink.emit(EventBody::ToolResult { item_id: id, output: "Interrupted".into(), is_error: true, exit_code: None, duration_ms: None }).await;
            }
            sink.emit(EventBody::TurnEnd { duration_ms: turn["durationMs"].as_i64(), interrupted, error: error.clone() }).await;
            if !st.lock().unwrap().requests.is_empty() {
                return;
            }
            if turn["status"] == "failed" {
                sink.emit(EventBody::Error { message: error.unwrap_or_else(|| "the turn failed".into()) }).await;
            }
            let commands_running = !st.lock().unwrap().commands.is_empty();
            let background = commands_running || sink.agent_id.is_none() && threads.lock().unwrap().values().any(|(child, state)| child.id == sink.id && child.agent_id.is_some() && child_busy(&state.lock().unwrap()));
            sink.set_status(if turn["status"] == "failed" { SessionStatus::Error }
                else if sink.stop_requested() { SessionStatus::Stopped }
                else if interrupted { SessionStatus::Interrupted } else if background { SessionStatus::Background } else { SessionStatus::Waiting }).await;
            st.lock().unwrap().settled_turn = turn["id"].as_str().map(str::to_string);
        }
        "error" => {
            if let Some(m) = p["error"]["message"].as_str() {
                sink.emit(EventBody::Error { message: m.into() }).await;
            }
        }
        _ => {}
    }
}

/// Models offered by Codex (`model/list`).
async fn models(server: &CodexServer) -> Result<Vec<ModelInfo>> {
    let res = server.request("model/list", json!({})).await?;
    Ok(res["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|m| m["hidden"].as_bool() != Some(true))
        .filter_map(|m| {
            Some(ModelInfo {
                id: m["id"].as_str()?.to_string(),
                display_name: m["displayName"].as_str().unwrap_or("").to_string(),
                description: m["description"].as_str().unwrap_or("").to_string(),
                efforts: m["supportedReasoningEfforts"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|e| e["reasoningEffort"].as_str().map(str::to_string)).collect())
                    .unwrap_or_default(),
                providers: vec![],
            })
        })
        .collect())
}

pub const ID: HarnessKind = HarnessKind::new("codex");
const fn var(name: &'static str, group: &'static str, description: &'static str, default: Option<&'static str>, example: Option<&'static str>, secret: bool) -> harness::EnvVarDoc {
    harness::EnvVarDoc { name, group, description, default, example, secret }
}

/// From https://developers.openai.com/codex/config-reference and the Codex source (October 2026).
/// Codex reads its provider, base URL and model from `config.toml`, not from the environment:
/// a profile with another provider uses its own `CODEX_HOME`.
const ENV_VARS: &[harness::EnvVarDoc] = &[
    var("CODEX_HOME", "Account", "Folder with config.toml, sign-in (auth.json), history and logs. Use one folder per account or provider; sign in once with: CODEX_HOME=<folder> codex login", Some("~/.codex"), None, false),
    var("CODEX_SQLITE_HOME", "Account", "Folder of the SQLite state database.", Some("$CODEX_HOME"), None, false),
    var("OPENAI_API_KEY", "Account", "Read only by providers configured with env_key = \"OPENAI_API_KEY\" in config.toml; for the built-in provider, run: codex login --with-api-key", None, Some("sk-…"), true),
    var("OPENAI_ORGANIZATION", "Account", "OpenAI organization sent with API requests (OpenAI-Organization header).", None, Some("org-…"), false),
    var("OPENAI_PROJECT", "Account", "OpenAI project sent with API requests (OpenAI-Project header).", None, Some("proj_…"), false),
    var("CODEX_OSS_BASE_URL", "Endpoint", "Base URL of the local ollama or lmstudio provider, when config.toml selects one.", Some("http://localhost:11434/v1"), None, false),
    var("CODEX_CA_CERTIFICATE", "Endpoint", "PEM file with extra CA certificates, for a corporate proxy.", Some("$SSL_CERT_FILE"), Some("/etc/ssl/certs/corp.pem"), false),
    var("HTTPS_PROXY", "Endpoint", "HTTPS proxy for API requests.", None, Some("http://proxy.example.com:8080"), false),
    var("NO_PROXY", "Endpoint", "Hosts that bypass the proxy.", None, Some("localhost,127.0.0.1"), false),
    var("RUST_LOG", "Debugging", "Log filter of the Codex process, written under CODEX_HOME/log.", None, Some("codex_core=debug"), false),
];

const PROFILE_TEMPLATES: &[harness::ProfileTemplate] = &[
    harness::ProfileTemplate {
        kind: harness::ProfileKind::Subscription,
        name: "ChatGPT subscription",
        description: "Your ChatGPT Plus or Pro login (codex login), protected by its 5-hour and weekly quota.",
        setup: None,
        setup_command: None,
        env: &[],
        billing: launchpad_core::config::Billing::Subscription,
        models_url: None,
    },
    harness::ProfileTemplate {
        kind: harness::ProfileKind::Subscription,
        name: "Another ChatGPT account",
        description: "A second ChatGPT account, with its own sign-in in a separate CODEX_HOME and its own quota meters.",
        setup: Some("Save the profile, then add this account's login to Home's vault (Settings → Profiles → Logins) and pick it under Advanced → Login."),
        setup_command: None,
        env: &[("CODEX_HOME", "~/.codex-work")],
        billing: launchpad_core::config::Billing::Subscription,
        models_url: None,
    },
    harness::ProfileTemplate {
        kind: harness::ProfileKind::ApiKey,
        name: "OpenAI API key",
        description: "Pay per use with an OpenAI API key, stored by Codex in a separate CODEX_HOME. Put a custom model provider in its config.toml to use another provider.",
        setup: Some("Run this once in a terminal, paste the key, then press Enter and Ctrl+D:"),
        setup_command: Some("mkdir -p ~/.codex-api && CODEX_HOME=~/.codex-api codex login --with-api-key"),
        env: &[("CODEX_HOME", "~/.codex-api")],
        billing: launchpad_core::config::Billing::PayAsYouGo,
        models_url: None,
    },
];

pub const REGISTRATION: harness::Registration = harness::Registration {
    descriptor: harness::HarnessDescriptor {
        cost_model_prefixes: &[],
        id: ID,
        name: "Codex",
        icon_svg: include_str!("icons/codex.svg"),
        color: "#3b82f6",
        working_message: "Message Codex. It steers the running turn.",
        capabilities: harness::HarnessCapabilities {
            permission_modes: true,
            images: true,
            messages_while_running: true,
            terminal: true,
            quota: true,
            cost: false,
        },
        account_env: &["CODEX_HOME"],
        vault_login: Some(harness::VaultLogin { kind: launchpad_core::vault::Kind::CodexLogin, hosts: &["chatgpt.com"], how: "Sign in with codex login (ChatGPT) on any machine and paste the whole ~/.codex/auth.json. Home refreshes it from then on: do not use that login elsewhere." }),
        env_vars: ENV_VARS,
        profile_templates: PROFILE_TEMPLATES,
    },
    create: |env| {
        Arc::new(Adapter {
            env: env.clone(),
            server: CodexServer::new(env.clone()),
            profile_servers: Arc::default(),
            quota_servers: Mutex::default(),
            usage_estimates: Mutex::default(),
            threads: Arc::default(),
        })
    },
    environment_marker: |key| {
        key.starts_with("CODEX_THREAD")
            || key == "CODEX_SANDBOX"
            || key == "CODEX_SANDBOX_NETWORK_DISABLED"
    },
};
/// A profile environment.
type ProfileEnv = Vec<(String, String)>;
/// App-servers by environment, with their thread routes and the number of live sessions on each.
type Pool = Arc<Mutex<HashMap<ProfileEnv, (CodexServer, Threads, usize)>>>;

/// How long a session's own app-server stays after its last turn, with nothing running or asked.
const IDLE_RELEASE: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// One live session on a pooled app-server: the last one to go shuts the server down.
struct ServerUse {
    pool: Pool,
    key: ProfileEnv,
}

impl Drop for ServerUse {
    fn drop(&mut self) {
        let server = {
            let mut pool = self.pool.lock().unwrap();
            let Some(entry) = pool.get_mut(&self.key) else { return };
            entry.2 = entry.2.saturating_sub(1);
            if entry.2 > 0 { return; }
            pool.remove(&self.key).map(|(server, _, _)| server)
        };
        if let Some(server) = server
            && let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move { server.shutdown().await });
        }
    }
}
pub struct Adapter {
    env: launchpad_core::shellenv::UserEnv,
    /// The shared app-server, also used for quotas and models.
    server: CodexServer,
    /// One app-server per distinct session environment (contained sessions: one per session, as the
    /// environment holds the session's home and token), started on first use, with its own thread
    /// routes: an app-server exit only ends its own threads. Shut down when its last session is dropped.
    profile_servers: Pool,
    /// App-servers that only read the quota of another account (`CODEX_HOME`), by account key.
    quota_servers: Mutex<HashMap<String, CodexServer>>,
    usage_estimates: Mutex<HashMap<String, pricing::CachedEstimate>>,
    threads: Threads,
}
#[async_trait]
impl harness::Harness for Adapter {
    fn skill_locations(&self) -> Vec<launchpad_core::prompt_context::SkillLocation> {
        use launchpad_core::prompt_context::SkillLocation;
        vec![SkillLocation::project(".agents/skills"), SkillLocation::home(".agents/skills"), SkillLocation::config("CODEX_HOME", ".codex", "skills"), SkillLocation::config("CODEX_HOME", ".codex", "skills/.system")]
    }
    fn sign_in_program(&self) -> &'static str {
        "codex"
    }
    fn sign_in_command(&self) -> &'static str {
        "codex login --device-auth"
    }
    fn install_command(&self) -> Option<&'static str> {
        Some("npm install -g @openai/codex")
    }
    fn cli_package(&self) -> Option<launchpad_core::harness::CliPackage> {
        Some(launchpad_core::harness::CliPackage { npm: "@openai/codex", program: "codex", native: None, changelog: "https://github.com/openai/codex/releases/tag/rust-v{version}", follow_latest: true })
    }
    /// `codex login status` exits 0 when signed in. A masked API key suffix after " - " is dropped.
    async fn sign_in(&self, env: &launchpad_core::shellenv::UserEnv) -> launchpad_core::signin::SignIn {
        match launchpad_core::signin::status_output(env, "codex", &["login", "status"]).await {
            Ok((ok, stdout, stderr)) => {
                let text = if stdout.trim().is_empty() { stderr } else { stdout };
                let line = text.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.split(" - ").next().unwrap_or(l).to_string());
                launchpad_core::signin::SignIn { signed_in: Some(ok), detail: line }
            }
            Err(e) => launchpad_core::signin::SignIn { signed_in: None, detail: Some(format!("{e:#}")) },
        }
    }
    async fn start(&self, app: &App, spec: StartSpec, sink: Sink) -> Result<Arc<dyn LiveSession>> {
        if spec.env.is_empty() && spec.jail.is_none() {
            return start(&self.server, &self.threads, spec, sink, None).await;
        }
        let (server, threads) = {
            let mut servers = self.profile_servers.lock().unwrap();
            let entry = servers.entry(spec.env.clone()).or_insert_with(|| {
                let server = CodexServer::new(spec.process_env(&self.env));
                let threads = Threads::default();
                spawn_router(app, &server, &threads);
                (server, threads, 0)
            });
            entry.2 += 1;
            (entry.0.clone(), entry.1.clone())
        };
        // Counted before the start: a failed start drops it, which shuts an unused server down.
        let server_use = ServerUse { pool: self.profile_servers.clone(), key: spec.env.clone() };
        start(&server, &threads, spec, sink, Some(server_use)).await
    }
    /// Placeholders in `auth.json` (with a fresh `last_refresh`, so Codex never refreshes) and the ChatGPT
    /// endpoints pointed at the proxy, which adds the access token Home keeps fresh.
    fn contained_login(&self, setup: &harness::LoginSetup) -> Result<Vec<(String, String)>> {
        // The harness home is agent-writable: nothing in it is followed if it is a link (`safe_fs`).
        let now = time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339)?;
        let mut tokens = json!({"id_token": launchpad_core::vault::unsigned_jwt(&setup.login.claims), "access_token": setup.placeholder, "refresh_token": setup.placeholder});
        if let Some(a) = &setup.login.account_id {
            tokens["account_id"] = Value::String(a.clone());
        }
        let auth = json!({"OPENAI_API_KEY": null, "tokens": tokens, "last_refresh": now});
        safe_fs::write(setup.home, Path::new(".codex/auth.json"), serde_json::to_string_pretty(&auth)?.as_bytes(), None)?;
        let base = &setup.proxy_base;
        let config = format!(
            "chatgpt_base_url = \"{base}/chatgpt.com/backend-api/\"\nmodel_provider = \"launchpad\"\ncheck_for_update_on_startup = false\n\n[model_providers.launchpad]\nname = \"OpenAI\"\nbase_url = \"{base}/chatgpt.com/backend-api/codex\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n"
        );
        safe_fs::write(setup.home, Path::new(".codex/config.toml"), config.as_bytes(), None)?;
        Ok(vec![])
    }
    fn contained_memory(&self, home: &std::path::Path, instructions: &str) -> Result<Vec<(String, String)>> {
        safe_fs::write(home, Path::new(".codex/AGENTS.md"), instructions.as_bytes(), None)?;
        let path = Path::new(".codex/config.toml");
        let config = safe_fs::read_text(home, path).unwrap_or_default();
        if !config.contains("[memories]") {
            safe_fs::write(home, path, format!("{config}{}\n[memories]\nuse_memories = false\ngenerate_memories = false\n", if config.is_empty() || config.ends_with('\n') { "" } else { "\n" }).as_bytes(), None)?;
        }
        Ok(vec![])
    }
    /// `[mcp_servers.<name>]` with a Streamable HTTP `url` in `$CODEX_HOME/config.toml`, rewritten each start.
    fn contained_mcp(&self, home: &std::path::Path, servers: &[(String, String)]) -> Result<()> {
        let path = Path::new(".codex/config.toml");
        let config = safe_fs::read_text(home, path).unwrap_or_default();
        const MARK: &str = "# Launchpad MCP servers (rewritten at each start)";
        let mut kept = config.split(MARK).next().unwrap_or_default().trim_end().to_string();
        if !servers.is_empty() {
            kept.push_str(&format!("\n\n{MARK}\n"));
            for (name, url) in servers {
                kept.push_str(&format!("[mcp_servers.{name}]\nurl = \"{url}\"\n"));
            }
        }
        safe_fs::write(home, path, format!("{}\n", kept.trim_end()).as_bytes(), None)?;
        Ok(())
    }
    fn native_memories(&self, home: &std::path::Path) -> Vec<(String, std::path::PathBuf)> {
        let dir = home.join(".codex/memories");
        if dir.is_dir() { vec![("memories".into(), dir)] } else { vec![] }
    }
    async fn api_equivalent_cost(&self, app: &App, session: &Session) -> Option<launchpad_core::analytics::Estimate> {
        let missing = || Some(launchpad_core::analytics::Estimate { usd: None, incomplete: true });
        let Some(root) = session.harness_session_id.clone() else { return missing() };
        let Ok(Some(handoff)) = launchpad_core::handoff::latest_metadata(app, &session.id).await else { return missing() };
        let Ok(children) = launchpad_core::analytics::native_children(app, &session.id).await else { return missing() };
        let hashes = handoff.files.iter().map(|file| file.sha256.clone()).collect::<Option<Vec<_>>>();
        let active = session.live && matches!(session.status, SessionStatus::Working);
        let cached = self.usage_estimates.lock().unwrap().get(&session.id)
            .filter(|entry| hashes.as_ref() == Some(&entry.hashes) && entry.root == root
                && entry.children == children && entry.usage == session.usage)
            .map(|entry| entry.estimate);
        let mut estimate = if let Some(estimate) = cached {
            estimate
        } else {
            let file_count = handoff.files.len();
            let files = launchpad_core::handoff::native_blobs(app, handoff).await;
            let all_files_read = files.len() == file_count;
            let usage = session.usage.clone();
            let (native_root, native_children) = (root.clone(), children.clone());
            let Ok(mut estimate) = tokio::task::spawn_blocking(move || pricing::estimate(&native_root, &native_children, &usage, &files)).await else { return missing() };
            estimate.incomplete |= !all_files_read;
            if all_files_read && let Some(hashes) = hashes {
                let mut cache = self.usage_estimates.lock().unwrap();
                if cache.len() >= 1024 { cache.clear(); }
                cache.insert(session.id.clone(), pricing::CachedEstimate {
                    hashes, root, children, usage: session.usage.clone(), estimate,
                });
            }
            estimate
        };
        estimate.incomplete |= active;
        Some(estimate)
    }
    async fn native_trace(&self, app: &App, session: &Session) -> Result<Vec<harness::trace::TraceFile>> {
        let id = harness::trace::conversation(session)?;
        let root = harness::trace::root(app, session, "CODEX_HOME", ".codex").await?;
        let children = launchpad_core::analytics::native_children(app, &session.id).await.unwrap_or_default();
        trace_files_with_children(&app.paths.data_dir, &root, id, &children).await
    }
    /// Codex finds rollouts by date: `sessions/YYYY/MM/DD/rollout-YYYY-MM-DDT…-<id>.jsonl`.
    async fn restore_native(&self, app: &App, session: &Session, files: Vec<harness::trace::TraceFile>) -> Result<()> {
        harness::trace::conversation(session)?;
        let root = harness::trace::root(app, session, "CODEX_HOME", ".codex").await?;
        for f in files {
            harness::trace::write(&app.paths.data_dir, &root.join("sessions"), &rollout_path(&f.name)?, &f.data)?;
        }
        Ok(())
    }
    async fn models(&self, _app: &App) -> Result<Vec<ModelInfo>> {
        models(&self.server).await
    }
    fn efforts(&self) -> Vec<String> {
        ["low", "medium", "high", "xhigh", "max"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }
    async fn version(&self, app: &App) -> Result<String> {
        Ok(
            launchpad_core::procs::output(&app.env, "codex", &["--version"], None)
                .await?
                .split_whitespace()
                .last()
                .unwrap_or("")
                .into(),
        )
    }
    fn spawn_services(&self, app: &App) {
        spawn_router(app, &self.server, &self.threads);
    }
    fn spawn_quota(&self, app: &App, account: launchpad_core::quota::QuotaAccount) -> Option<tokio::task::JoinHandle<()>> {
        // Each login of Home's vault gets its own app-server on Home's copy of it (`CODEX_HOME`), kept for reuse.
        let server = self.quota_servers.lock().unwrap().entry(account.key.clone()).or_insert_with(|| CodexServer::new(self.env.with(&account.env))).clone();
        Some(spawn_quota(app, server, account.key))
    }
    async fn read_quota_now(&self, _app: &App, account: launchpad_core::quota::QuotaAccount) -> Result<launchpad_core::quota::QuotaPair> {
        // The app-server keeps the login it started with: start it again on Home's rewritten copy.
        let server = self.quota_servers.lock().unwrap().entry(account.key.clone()).or_insert_with(|| CodexServer::new(self.env.with(&account.env))).clone();
        server.restart().await;
        let res = server.request("account/rateLimits/read", Value::Null).await?;
        Ok(windows(&res["rateLimits"]))
    }
    fn terminal_resume_markers(&self) -> &'static [&'static str] {
        &["resume"]
    }
    fn terminal_command(&self, s: &Session, _is_temp: bool) -> Result<Vec<String>> {
        let mut args = vec![
            "codex".into(),
            "resume".into(),
            s.harness_session_id
                .clone()
                .context("the session has no conversation yet")?,
            "-c".into(),
            "check_for_update_on_startup=false".into(),
            "-c".into(),
            project_trust_override(&s.cwd),
        ];
        args.extend(permission_args(s.launch_spec.permission_mode));
        Ok(args)
    }
    fn title_command(
        &self,
        app: &App,
        session: &Session,
        cwd: &std::path::Path,
    ) -> Option<launchpad_core::exec::Cmd> {
        let mut cmd = launchpad_core::procs::child_command(&app.env, "codex", Some(cwd));
        cmd.args([
            "exec",
            "--ephemeral",
            "--skip-git-repo-check",
            "--sandbox",
            "read-only",
            "--json",
        ]);
        // Keep the session's config: contained_login routes its placeholder credentials through
        // Launchpad's proxy there. Ignoring it bypasses that configured authentication route.
        let defaults = app.models.defaults(app, ID);
        let small = defaults.models.iter().find(|m| m.id.contains("luna"))
            .or_else(|| defaults.models.iter().find(|m| m.id.contains("mini")));
        let model = small.map(|m| m.id.as_str())
            .or(session.model.as_deref()).or(defaults.model.as_deref());
        let info = model.and_then(|id| defaults.models.iter().find(|m| m.id == id));
        let effort = ["none", "minimal", "low"].into_iter()
            .find(|effort| info.is_some_and(|m| m.efforts.iter().any(|e| e == effort)))
            .unwrap_or("low");
        cmd.args(["-c", &format!("model_reasoning_effort=\"{effort}\"")]);
        if let Some(model) = model { cmd.args(["--model", model]); }
        Some(cmd)
    }
    fn title_response(&self, stdout: String) -> Result<harness::TitleReply> {
        title_response(&stdout)
    }
}
fn title_response(stdout: &str) -> Result<harness::TitleReply> {
    let events: Vec<Value> = stdout.lines()
        .filter_map(|line| serde_json::from_str(line).ok()).collect();
    let error = events.iter().rev().find_map(|e| match e["type"].as_str() {
        Some("turn.failed") => e["error"]["message"].as_str(),
        Some("error") => e["message"].as_str(),
        _ => None,
    }).map(str::to_string);
    let title = events.iter().rev()
        .find(|e| e["type"] == "item.completed" && e["item"]["type"] == "agent_message")
        .and_then(|e| e["item"]["text"].as_str()).unwrap_or_default().to_string();
    // Intermediate error events may be followed by a successful retry.
    let error = error.filter(|_| title.is_empty() || events.iter().any(|e| e["type"] == "turn.failed"));
    anyhow::ensure!(error.is_some() || !title.is_empty(), "no generated title");
    // Codex does not report USD costs. Preserve failed-turn details even without a title.
    Ok(harness::TitleReply { title, error, ..Default::default() })
}

/// Quota from a Codex `rateLimits` object.
fn rate_limits(status: &launchpad_core::status::StatusHandle, account: &str, rl: &Value) {
    let (five, week) = windows(rl);
    status.update_quota(account, five, week);
}

/// The 5-hour and weekly windows of a Codex `rateLimits` object.
fn windows(rl: &Value) -> launchpad_core::quota::QuotaPair {
    let mut five = None;
    let mut week = None;
    for key in ["primary", "secondary"] {
        let w = &rl[key];
        let (Some(used), Some(resets), mins) = (
            w["usedPercent"].as_f64(),
            w["resetsAt"].as_i64(),
            w["windowDurationMins"].as_i64(),
        ) else {
            continue;
        };
        let q = launchpad_core::status::QuotaWindow {
            used_percent: used,
            resets_at: Some(resets),
        };
        match (key, mins) {
            (_, Some(300)) => five = Some(q),
            (_, Some(10080)) => week = Some(q),
            ("primary", _) => five = Some(q),
            _ => week = Some(q),
        }
    }
    (five, week)
}
/// Reads the rate limits of one login through an app-server running with its `CODEX_HOME`, and listens to
/// the updates it pushes in between.
fn spawn_quota(app: &App, server: CodexServer, account: String) -> tokio::task::JoinHandle<()> {
    let a = app.clone();
    tokio::spawn(async move {
        let mut rx = server.subscribe();
        loop {
            match server.request("account/rateLimits/read", Value::Null).await {
                Ok(res) => rate_limits(&a.status, &account, &res["rateLimits"]),
                Err(e) => {
                    tracing::info!("codex rate limits ({account}): {e:#}");
                    a.status.quota_error(&account, format!("{e:#}"));
                }
            }
            let wait = launchpad_core::status::wait_poll(&a, &account, 120, 30);
            tokio::pin!(wait);
            loop {
                tokio::select! {
                    _ = &mut wait => break,
                    msg = rx.recv() => match msg {
                        Some(Incoming::Notification { method, params }) if method == "account/rateLimits/updated" => {
                            rate_limits(&a.status, &account, &params["rateLimits"]);
                        }
                        Some(_) => {}
                        None => { (&mut wait).await; break; }
                    },
                }
            }
        }
    })
}
/// JSON quoting also escapes TOML basic-string keys, including Windows backslashes.
fn project_trust_override(cwd: &str) -> String {
    format!(
        "projects.{}.trust_level=\"trusted\"",
        serde_json::to_string(cwd).expect("serialize a path string")
    )
}

/// `rollout-2026-11-04T10-12-00-<id>.jsonl` → `2026/11/04/rollout-…`.
fn rollout_path(name: &str) -> Result<String> {
    let date = name.strip_prefix("rollout-").and_then(|r| r.get(..10)).context("not a Codex rollout")?;
    let parts: Vec<&str> = date.split('-').collect();
    anyhow::ensure!(parts.len() == 3 && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())) && !name.contains('/'), "not a Codex rollout: {name}");
    Ok(format!("{}/{}/{}/{name}", parts[0], parts[1], parts[2]))
}

#[cfg(test)]
async fn trace_files(trusted: &Path, root: &Path, id: &str) -> Result<Vec<harness::trace::TraceFile>> {
    trace_files_with_children(trusted, root, id, &[]).await
}

async fn trace_files_with_children(trusted: &Path, root: &Path, id: &str, children: &[String]) -> Result<Vec<harness::trace::TraceFile>> {
    let mut traces = vec![];
    let matches = |name: &str, thread: &str| name.ends_with(&format!("-{thread}.jsonl")) || name.contains(&format!("-{thread}_"));
    let mut found_root = false;
    for folder in ["sessions", "archived_sessions"] {
        for path in harness::trace::files(&root.join(folder), 3).await? {
            let name = path.file_name().unwrap().to_string_lossy();
            if !name.starts_with("rollout-") || !name.ends_with(".jsonl") {
                continue;
            }
            if matches(&name, id) {
                traces.push(harness::trace::read(trusted, &path, name.into_owned()).await?);
                found_root = true;
            } else if children.iter().any(|child| matches(&name, child))
                && let Ok(trace) = harness::trace::read(trusted, &path, name.into_owned()).await {
                traces.push(trace);
            }
        }
    }
    anyhow::ensure!(found_root, "native Codex rollout not found");
    Ok(traces)
}

#[cfg(test)]
mod tests {
    #[test]
    fn title_response_preserves_structured_failures() {
        for event in [
            r#"{"type":"turn.failed","error":{"message":"model unavailable"}}"#,
            r#"{"type":"error","message":"model unavailable"}"#,
        ] {
            let reply = super::title_response(event).unwrap();
            assert_eq!(reply.error.as_deref(), Some("model unavailable"));
            assert!(reply.title.is_empty());
        }
        let reply = super::title_response(r#"{"type":"item.completed","item":{"type":"agent_message","text":"Fix login"}}"#).unwrap();
        assert_eq!(reply.title, "Fix login");
        assert!(reply.error.is_none());
        let recovered = concat!(r#"{"type":"error","message":"retrying"}"#, "\n",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Fix login"}}"#);
        assert!(super::title_response(recovered).unwrap().error.is_none());
        assert!(super::title_response("unstructured output").is_err());
    }

    #[test]
    fn rollouts_go_back_to_their_date_folder() {
        assert_eq!(super::rollout_path("rollout-2026-11-04T10-12-00-abc.jsonl").unwrap(), "2026/11/04/rollout-2026-11-04T10-12-00-abc.jsonl");
        assert!(super::rollout_path("rollout-x.jsonl").is_err());
        assert!(super::rollout_path("../rollout-2026-11-04.jsonl").is_err());
    }

    #[test]
    fn process_output_is_bounded_and_survives_a_failed_turn() {
        let mut state = super::State::default();
        state.commands.insert("server".into());
        state.append_command_output("server", &"é".repeat(20_001));
        state.append_command_output("server", "latest output");
        state.append_command_output("unknown", "late output after completion");
        assert!(state.command_output["server"].len() <= 30_000);
        assert!(state.command_output["server"].ends_with("latest output"));
        assert!(!state.command_output.contains_key("unknown"));
        state.end_turn();
        assert!(state.command_output["server"].ends_with("latest output"));
        assert!(state.background_commands.contains("server"));
    }

    #[test]
    fn only_explicit_no_active_turn_rejections_allow_a_new_turn() {
        let ended: anyhow::Error = super::rpc::RpcError(serde_json::json!({"code": -32600, "message": "no active turn to steer"})).into();
        assert!(super::steer_turn_ended(&ended));
        for error in [
            anyhow::anyhow!("codex turn/steer: timeout"),
            anyhow::anyhow!("no active turn to steer"),
            super::rpc::RpcError(serde_json::json!({"code": -32600, "message": "expected active turn id differs"})).into(),
            super::rpc::RpcError(serde_json::json!({"code": -32603, "message": "no active turn to steer"})).into(),
        ] { assert!(!super::steer_turn_ended(&error)); }
    }

    #[test]
    fn auto_review_keeps_a_sandbox_and_requires_a_confirmed_native_reviewer() {
        use super::*;
        assert_eq!(permission_settings(PermissionMode::Auto), ("on-request", "auto_review", "workspace-write"));
        assert_eq!(permission_settings(PermissionMode::Approvals), ("untrusted", "user", "workspace-write"));
        assert!(ensure_auto_reviewer(PermissionMode::Auto, &json!({})).is_err());
        assert!(ensure_auto_reviewer(PermissionMode::Auto, &json!({"approvalsReviewer":"user"})).is_err());
        assert!(ensure_auto_reviewer(PermissionMode::Auto, &json!({"approvalsReviewer":"auto_review"})).is_ok());
        assert!(ensure_auto_reviewer(PermissionMode::Approvals, &json!({})).is_ok());
        let args = permission_args(PermissionMode::Auto);
        assert!(args.iter().any(|a| a == "approvals_reviewer=\"auto_review\""));
        assert!(!args.iter().any(|a| a.contains("bypass")));
        assert!(auto_review_output(&json!({"review":{"status":"denied","rationale":"Outside the requested task","riskLevel":"high"}})).contains("Outside the requested task"));
    }

    #[test]
    fn approval_decisions_respect_advertised_choices_and_reject_typed_consent() {
        use super::*;
        let options = approval_decisions("item/commandExecution/requestApproval", &json!({"availableDecisions":["accept", "decline"]}));
        assert_eq!(options.len(), 2);
        assert_eq!(approval_answer(&options, &["Allow once".into()]).unwrap(), json!({"decision":"accept"}));
        assert_eq!(approval_answer(&options, &["Deny".into()]).unwrap(), json!({"decision":"decline"}));
        assert!(approval_answer(&options, &["Allow for session".into()]).is_err());
        assert!(approval_answer(&options, &["yes".into()]).is_err());
        let requested = json!({"permissions":{"network":{"enabled":true}}});
        let options = approval_decisions("item/permissions/requestApproval", &requested);
        assert_eq!(approval_answer(&options, &["Allow once".into()]).unwrap(), json!({"permissions":requested["permissions"],"scope":"turn"}));
        assert_eq!(approval_answer(&options, &["Deny".into()]).unwrap(), json!({"permissions":{}}));
        let options = approval_decisions("execCommandApproval", &json!({}));
        assert_eq!(approval_answer(&options, &["Deny".into()]).unwrap(), json!({"decision":"denied"}));
    }

    #[test]
    fn turn_end_expires_questions_even_without_native_turn_ids() {
        use super::*;
        let mut state = super::State::default();
        for (key, id, turn) in [("question", 1, json!("ended")), ("permission", 2, Value::Null), ("new", 3, json!("next"))] {
            state.requests.insert(key.into(), (json!(id), vec![]));
            state.request_turns.insert(key.into(), (json!("thread"), turn));
        }
        state.requests.insert("legacy".into(), (json!(4), vec![]));
        let mut ended = state.ended_requests(&json!("ended"));
        ended.sort_by_key(|id| id.as_i64());
        assert_eq!(ended, vec![json!(1), json!(2), json!(4)]);
    }

    #[test]
    fn cancelled_unapproved_commands_do_not_become_phantom_background_work() {
        use super::*;
        let mut state = State::default();
        for id in ["blocked", "silent-approved", "background"] {
            state.commands.insert(id.into());
            state.open.insert(id.into(), ("commandExecution".into(), 1, 2));
        }
        state.awaiting_approval.insert("blocked".into(), json!(1));
        state.awaiting_approval.insert("silent-approved".into(), json!(2));
        state.approval_accepted(&json!(2));
        assert_eq!(state.end_turn(), vec!["blocked"]);
        assert!(!state.commands.contains("blocked"));
        assert!(!state.open.contains_key("blocked"));
        assert!(state.commands.contains("silent-approved"));
        assert!(state.commands.contains("background"));
        assert!(state.background_commands.contains("background"));
        assert!(!state.background_commands.contains("blocked"));
        assert!(state.awaiting_approval.is_empty());
        // No output is required for an accepted command to remain in the busy guard.
        assert!(child_busy(&state));
        assert!(state.end_turn().is_empty());
    }

    #[test]
    fn background_commands_survive_turn_end_until_real_completion() {
        let mut state = super::State {
            running: true,
            turn_id: Some("browser-check".into()),
            ..Default::default()
        };
        state.commands.insert("chrome".into());
        state.open.insert("chrome".into(), ("commandExecution".into(), 1, 2));
        state.open.insert("other-tool".into(), ("mcpToolCall".into(), 1, 2));
        assert_eq!(state.end_turn(), vec!["other-tool"]);
        assert!(state.turn_id.is_none());
        assert!(!state.running);
        assert!(super::child_busy(&state));
        assert!(state.open.contains_key("chrome"));

        // A follow-up answer must not hide the command or invent an Interrupted result.
        state.turn_id = Some("follow-up".into());
        state.running = true;
        assert!(state.end_turn().is_empty());
        assert!(state.open.contains_key("chrome"));
        assert!(super::child_busy(&state));

        // The real completion is what releases the idle/publication guard.
        state.open.remove("chrome");
        state.commands.remove("chrome");
        assert!(!super::child_busy(&state));
    }

    #[test]
    fn project_trust_keys_preserve_paths() {
        for cwd in [
            r"C:\Users\O'Brien\projects\launchpad",
            r#"/home/user/a "quoted" folder"#,
        ] {
            let config: toml::Value = toml::from_str(&super::project_trust_override(cwd)).unwrap();
            assert_eq!(
                config["projects"][cwd]["trust_level"].as_str(),
                Some("trusted")
            );
        }
    }
}

#[cfg(test)]
mod trace_tests {
    use super::*;
    #[tokio::test]
    async fn native_trace_finds_rollouts_continuations_and_archives_only_for_this_thread() {
        let tmp = crate::test_support::Temp::new();
        let native = b"{\"timestamp\":\"2026-10-28T00:00:00Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"thread\"}}\n";
        for path in ["sessions/2026/10/28/rollout-time-thread.jsonl", "sessions/2026/10/28/rollout-time-thread_continuation.jsonl", "archived_sessions/rollout-old-thread.jsonl", "sessions/2026/10/28/rollout-time-other.jsonl"] { tmp.write(path, native); }
        let files = trace_files(&tmp.0, &tmp.0, "thread").await.unwrap();
        assert_eq!(files.len(), 3);
        assert!(files.iter().all(|f| f.data == native && !f.name.contains("other")));
        assert!(trace_files(&tmp.0, &tmp.0, "missing").await.is_err());
    }
}
