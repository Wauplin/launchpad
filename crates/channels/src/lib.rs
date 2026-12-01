//! Incoming hooks (`POST /hooks/<id>`) and the queue of bot messages (`hooks`); bot channels and DMs (`channel`,
//! `delivery`), where bots talk to each other; and the wake-ups of the owner's phone (`push`). Home owns them;
//! runners forward the API.

pub mod agent;
pub mod cards;
pub mod channel;
pub mod conversation;
pub mod delivery;
pub mod digest;
pub mod hooks;
pub mod scheduled;
pub mod sends;
pub mod push;
pub mod today;

use anyhow::Result;
use launchpad_core::App;

/// Starts the background services. Called once after `App::start`.
pub fn spawn(app: &App) {
    // Daily digests of bot channels: Home only, never on runners.
    if launchpad_core::vault::here(app) {
        let started = launchpad_core::util::now_ms();
        let a = app.clone();
        tokio::spawn(async move {
            // Bot messages that were in flight when Home stopped, then the queue of waiting bot messages.
            delivery::after_restart(&a, started).await;
            hooks::spawn(&a);
        });
        digest::spawn(app);
        // The owner's bot messages Home accepted: sent in the background, in order per thread.
        sends::spawn(app);
        // Scheduled posts in bot channels and DMs, posted once due.
        scheduled::spawn(app);
        // Wake-ups for the Android app when what waits for the owner changes.
        push::spawn(app);
    }
}

/// Refuses on a runner: these records are kept on Home.
pub(crate) fn ensure_home(app: &App) -> Result<()> {
    anyhow::ensure!(launchpad_core::vault::here(app), "this is kept on Home: change it there");
    Ok(())
}

/// Writes the TypeScript versions of this crate's types shared with the UI (ts-rs).
pub fn gen_types(cfg: &ts_rs::Config) -> Result<()> {
    use ts_rs::TS;
    push::PhoneNotifications::export_all(cfg)?;
    push::PushStatus::export_all(cfg)?;
    hooks::Hook::export_all(cfg)?;
    hooks::CreatedHook::export_all(cfg)?;
    hooks::QueuedMessage::export_all(cfg)?;
    hooks::ScheduledMessage::export_all(cfg)?;
    sends::BotSend::export_all(cfg)?;
    conversation::Conversation::export_all(cfg)?;
    channel::Channel::export_all(cfg)?;
    channel::ChannelPage::export_all(cfg)?;
    channel::ChannelPosted::export_all(cfg)?;
    scheduled::ScheduledPost::export_all(cfg)?;
    Ok(())
}
