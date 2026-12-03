//! Child processes started by the daemon: harnesses and git (`exec.rs`). Integrated terminals use a PTY
//! (`terminals.rs`).

use std::path::Path;

use anyhow::{Context, Result};

use crate::exec::{Cmd, Io};
use crate::shellenv::UserEnv;

/// A command with the user environment.
pub fn command(env: &UserEnv, program: &str, cwd: Option<&Path>) -> Cmd {
    Cmd::new(env, program, cwd)
}

/// Like [`command`]; the child gets SIGTERM when the daemon exits, so a restarted dev daemon never leaves
/// orphan agents behind.
pub fn child_command(env: &UserEnv, program: &str, cwd: Option<&Path>) -> Cmd {
    Cmd::new(env, program, cwd).child()
}

/// How long [`output`] lets a short command run before it kills it: a command that hangs (a lock, a prompt, a
/// stalled network) would otherwise keep its process handle and pipes in the daemon for good.
const SHORT_COMMAND: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Runs a short command and returns its trimmed stdout; kills it after ten minutes.
pub async fn output(env: &UserEnv, program: &str, args: &[&str], cwd: Option<&Path>) -> Result<String> {
    let mut cmd = command(env, program, cwd);
    cmd.args(args).stdin(Io::Null);
    let out = tokio::time::timeout(SHORT_COMMAND, cmd.output())
        .await
        .map_err(|_| anyhow::anyhow!("{program} {} did not finish within {} minutes", args.first().copied().unwrap_or_default(), SHORT_COMMAND.as_secs() / 60))?
        .with_context(|| format!("run {program}"))?;
    if !out.status.success() {
        anyhow::bail!(
            "{program} {} failed ({}): {}",
            args.join(" "),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
