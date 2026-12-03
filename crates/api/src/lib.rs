//! The JSON API routes that need only the App and the front door's state. `launchpad-server` serves them behind
//! its authentication, relay and forwarding layers.

mod activity;
mod api;
mod avatars;
mod bots;
mod channels;
mod chats;
mod code;
mod phone;
mod diagnostics;
mod egress;
mod ext;
mod folios;
mod items;
mod kb_http;
mod mcp;
mod oracles;
mod recall;
mod predrafts;
mod prompt_context;
mod proposals;
mod refs;
mod review_state;
mod setup;
mod slack;
mod suggestions;
mod tasks;
mod today;
mod today_cleanup;
mod topics;
mod vault;

use axum::Router;
use launchpad_http::{ApiError, Ctx, agent_auth, error};

/// Every route of this crate.
pub fn router() -> Router<Ctx> {
    Router::new()
        .merge(api::router())
        .merge(avatars::router())
        .merge(code::router())
        .merge(items::router())
        .merge(predrafts::router())
        .merge(review_state::router())
        .merge(suggestions::router())
        .merge(proposals::router())
        .merge(bots::router())
        .merge(channels::router())
        .merge(chats::router())
        .merge(phone::router())
        .merge(prompt_context::router())
        .merge(setup::router())
        .merge(mcp::router())
        .merge(vault::router())
        .merge(kb_http::router())
        .merge(today::router())
        .merge(today_cleanup::router())
        .merge(topics::router())
        .merge(activity::router())
        .merge(diagnostics::router())
        .merge(ext::router())
        .merge(oracles::router())
        .merge(recall::router())
        .merge(folios::router())
        .merge(tasks::router())
        .merge(egress::router())
        .merge(slack::router())
        .merge(refs::router())
}
