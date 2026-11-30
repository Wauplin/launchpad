//! Recall: a search index over the past sessions of each workspace, built on Home with the `funes` program
//! (huggingface/funes). It is derived evidence beside the knowledge base, bot memory, BOT.md and repository
//! instructions, which stay authoritative: everything here can be deleted and built again from `state.db`. Home's
//! backups carry it anyway (`snapshot`), so a restored Home indexes only what is new.
//!
//! - `convert`: normalized session events → Funes turns.
//! - `ledger`: what each workspace's memory holds (cursors, turn map, omissions).
//! - `funes`: the helper program, its environment and its output.
//! - `index`: the indexer after turns, the backfill and the rebuild.
//! - `query`: `launchpad recall`, `recall get`, `recall status`.
//! - `snapshot`: each workspace's memory and ledger in Home's backups, and brought back after a restore.
//!
//! Always on, for every agent and bot; unavailable (never an error for anything else) on a Home without the
//! `funes` program or its weights. Rules: docs/invariants/recall.md.
pub mod convert;
pub mod funes;
pub mod index;
pub mod ledger;
pub mod query;
pub mod snapshot;

use launchpad_core::App;
use launchpad_core::model::Session;

/// A turn ended, or its work reached Home (`ext::Extensions::turn_ended`, `turn_saved`).
pub fn turn_finished(app: &App, session: &Session) {
    index::mark(app, session);
}

/// Home: starts the indexer. It never blocks or fails Home's start.
pub fn spawn(app: &App) {
    index::spawn(app);
}
