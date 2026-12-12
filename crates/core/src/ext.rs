//! Extension points: the few calls the core makes to the crates above it (connections, GitHub features,
//! automation), and the state those crates keep per daemon. The binary installs one `Extensions` at startup;
//! until then, and in unit tests, every call does nothing.
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::Result;
use async_trait::async_trait;

use crate::App;
use crate::model::Session;

#[async_trait]
pub trait Extensions: Send + Sync {
    /// A session notification for the owner's phone (`notify::session`, `launchpad_channels::push`). `event`: the event's name.
    fn notify_phone(&self, _app: &App, _session: &Session, _event: &'static str) {}
    /// A turn ended: routine run records and `session_done` triggers (`crons::turn_ended`).
    fn turn_ended(&self, _app: &App, _session: &Session) {}
    /// Home: the work of a session's last turn reached Home (its `unsaved` mark cleared after the turn ended).
    fn turn_saved(&self, _app: &App, _session: &Session) {}
    /// Home: a sleeping session started a turn before its wake-up (a message woke it): its wake-up `schedule_id` goes
    /// (`schedules::woken`).
    fn woken(&self, _app: &App, _session_id: &str, _schedule_id: &str) {}
    /// Home restored an older backup and a runner replays a wake-up Home had accepted (`replica::Item::Sleep`):
    /// record it again unless Home still knows it (`schedules::replay_sleep`).
    async fn replay_sleep(&self, _app: &App, _session_id: &str, _schedule: serde_json::Value) -> Result<()> {
        Ok(())
    }
    /// A planned update's continuation: the wake-up of the agent that asked for it, recorded before the final
    /// checkpoint so the new Home sends it once the agent's turn ended (`schedules::update_wake`). Returns its ID.
    async fn update_wake(&self, _app: &App, _session_id: &str, _text: String) -> Result<String> {
        anyhow::bail!("no scheduler")
    }
    /// Home: files of the crates above the core that a backup carries (Recall's indexes,
    /// `launchpad_recall::snapshot`). Each inner list is one consistent set, listed whole or left out; each file is
    /// restored at `<data>/<name>` after the rest of a backup. `fresh`: the backup takes a new copy of `state.db`;
    /// `in_destination`: the SHA-256 of every object the destination holds. Never fails a backup.
    async fn backup_files(&self, _app: &App, _when: crate::home_backup::When, _fresh: bool, _in_destination: &std::collections::HashSet<String>) -> Vec<Vec<crate::home_backup::ExtraFile>> {
        vec![]
    }
    /// Instructions added to a session's initial prompt about agent-written GitHub text and connections.
    fn suggestion_instruction(&self, _app: &App, _session_id: &str) -> Option<String> {
        None
    }
    /// A bot was paused or resumed: its routines follow.
    async fn bot_paused(&self, _app: &App, _bot_id: &str, _paused: bool) -> Result<()> {
        Ok(())
    }
    /// Home: a bot's files changed (an owner save, Restore, an accepted card): its routines follow
    /// `routines/*.toml`.
    async fn bot_files_changed(&self, _app: &App, _bot_id: &str) -> Result<()> {
        Ok(())
    }
    /// A bot was deleted: its routines go with it.
    async fn bot_deleted(&self, _app: &App, _bot_id: &str) -> Result<()> {
        Ok(())
    }
    /// A bot channel card (`ProposalBody::Channel` or `ChannelJoin` as JSON, with its `kind`) of `workspace`: checked
    /// when it is filed (`apply` false: the card with IDs and names filled in) or applied when it is accepted
    /// (creates the channel or adds the member: `{"id": <channel ID>}`). `bot`: the author's bot, which a join card
    /// always names. `by`: who created it (`channel.created_by`).
    async fn channel_card(&self, _app: &App, _workspace: &str, _card: serde_json::Value, _bot: Option<&str>, _apply: bool, _by: &str) -> Result<serde_json::Value> {
        anyhow::bail!("bot channels are not available here")
    }
    /// Home: the lines of a pull request's diff a selection names (`DiffSelection::lines`), read from GitHub at
    /// delivery, with a note when the pull request moved since; None when they cannot be read.
    async fn selection_lines(&self, _app: &App, _selection: &crate::model::DiffSelection) -> Option<String> {
        None
    }
    /// The Today items of the crates above the core (proposals, bot channel asks, suggestions, failed
    /// routines), waiting and handled (`today::Item::handled`).
    async fn today(&self, _app: &App) -> Vec<crate::today::Item> {
        vec![]
    }
    /// Home: what an agent left for the owner in the crates above the core (Suggestions not posted), in words; None when nothing waits. An automatic archive (`task_archive`) needs
    /// `Ok(None)`: an error, or no crates installed, keeps the session.
    async fn waiting_on_owner(&self, _app: &App, _session_id: &str) -> Result<Option<String>> {
        anyhow::bail!("Suggestions are not available here")
    }
    /// Home: a GET of Home's own API (`path` with its query) as a read-level principal of workspace `ws`, in process
    /// (an oracle's `tools.launchpad`): the same routes and checks as a read-level session of that workspace
    /// (`agent_auth::authorize_oracle`), no token, nothing over the network. The status and the body.
    async fn oracle_read(&self, _app: &App, _ws: &str, _path: &str) -> Result<(u16, String)> {
        anyhow::bail!("Home's API is not available here")
    }
    /// A runner, before it starts a harness process: brings a CLI that follows npm's `latest` up to date
    /// (`launchpad_setup::cli_update::at_start`). Returns a notice for the session (updated, or why not); never
    /// fails the start.
    async fn before_harness_start(&self, _app: &App, _harness: crate::model::HarnessKind) -> Option<String> {
        None
    }
}

struct None_;
impl Extensions for None_ {}

static EXTENSIONS: OnceLock<Box<dyn Extensions>> = OnceLock::new();

/// Called once by the binary at startup, before `App::start`.
pub fn install(extensions: Box<dyn Extensions>) {
    let _ = EXTENSIONS.set(extensions);
}

pub fn extensions() -> &'static dyn Extensions {
    EXTENSIONS.get().map_or(&None_, |e| e.as_ref())
}

/// Per-daemon state of the crates above the core, one value per type, created on first use.
#[derive(Clone, Default)]
pub struct Extras(Arc<Mutex<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>>);

impl Extras {
    pub fn get<T: Default + Send + Sync + 'static>(&self) -> Arc<T> {
        let mut map = self.0.lock().unwrap();
        let value = map.entry(TypeId::of::<T>()).or_insert_with(|| Arc::new(T::default())).clone();
        value.downcast().expect("extra state keyed by its type")
    }
}
