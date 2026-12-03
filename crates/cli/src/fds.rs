//! Open files of the daemon. At start its soft limit goes up to the hard limit (at most `TARGET`), so a burst of
//! work does not hit a distribution's 1024 default. A monitor then counts them every minute and warns in the log
//! when they run high, with what they are (pipes, process handles, sockets) and the daemon's child processes by
//! command: a leak shows long before Git and TLS fail with "Too many open files".

/// The soft limit the daemon asks for (the hard limit when lower), the same as the systemd units' `LimitNOFILE`.
#[cfg(unix)]
const TARGET: u64 = 65536;

/// Raises the soft limit of open files towards the hard limit. Children inherit it.
pub fn raise_limit() {
    #[cfg(unix)]
    {
        let mut r = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: getrlimit and setrlimit read and write this process's limit through a valid struct.
        unsafe {
            if libc::getrlimit(libc::RLIMIT_NOFILE, &mut r) != 0 {
                return;
            }
            let before = r.rlim_cur;
            let want = r.rlim_max.min(TARGET);
            if before >= want {
                return;
            }
            r.rlim_cur = want;
            if libc::setrlimit(libc::RLIMIT_NOFILE, &r) == 0 {
                tracing::info!("open files: limit raised from {before} to {want}");
            }
        }
    }
}

/// Counts the daemon's open files every minute and warns when they run high.
pub fn spawn_monitor() {
    #[cfg(target_os = "linux")]
    tokio::spawn(async {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last: Option<(std::time::Instant, usize)> = None;
        loop {
            tick.tick().await;
            // A few hundred directory entries; the scan of `/proc` runs only when the count is high.
            if let Some(text) = linux::check(&mut last) {
                tracing::warn!("{text}");
            }
        }
    });
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    /// Warn from this many open files, or half the limit when that is lower.
    const HIGH: usize = 2048;
    /// At most one warning this often, unless the count grew by a tenth of the limit since.
    const EVERY: Duration = Duration::from_secs(15 * 60);

    /// The warning to log now, if any. `last`: when the last one was logged, at which count.
    pub(super) fn check(last: &mut Option<(Instant, usize)>) -> Option<String> {
        let open = std::fs::read_dir("/proc/self/fd").ok()?.count().saturating_sub(1);
        let limit = soft_limit()?;
        if open < HIGH.min(limit / 2) {
            *last = None;
            return None;
        }
        if let Some((at, n)) = *last
            && at.elapsed() < EVERY
            && open < n + limit / 10
        {
            return None;
        }
        *last = Some((Instant::now(), open));
        Some(format!("open files: {open} of {limit} ({}); child processes: {}", kinds(), children()))
    }

    fn soft_limit() -> Option<usize> {
        let mut r = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: getrlimit writes this process's limit into a valid struct.
        (unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut r) } == 0).then_some(r.rlim_cur as usize)
    }

    /// What one descriptor is, from its `/proc/self/fd` link.
    pub(super) fn kind(link: &str) -> &'static str {
        if link.starts_with("pipe:") {
            "pipes"
        } else if link == "anon_inode:[pidfd]" {
            "process handles"
        } else if link.starts_with("socket:") {
            "sockets"
        } else if link.starts_with("anon_inode:") {
            "other handles"
        } else {
            "files"
        }
    }

    fn kinds() -> String {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for e in std::fs::read_dir("/proc/self/fd").into_iter().flatten().flatten() {
            if let Ok(link) = std::fs::read_link(e.path()) {
                *counts.entry(kind(&link.to_string_lossy())).or_default() += 1;
            }
        }
        let mut v: Vec<_> = counts.into_iter().collect();
        v.sort_by_key(|e| std::cmp::Reverse(e.1));
        v.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")
    }

    /// A child process by its program and subcommand (`git http-backend`), never its other arguments: command
    /// lines can hold keys.
    pub(super) fn label(argv: &[&str]) -> String {
        let program = argv.first().map(|p| p.rsplit('/').next().unwrap_or(p)).unwrap_or("?");
        match argv.get(1) {
            Some(sub) if !sub.is_empty() && sub.len() <= 30 && sub.chars().all(|c| c.is_ascii_lowercase() || c == '-') && !sub.starts_with('-') => format!("{program} {sub}"),
            _ => program.to_string(),
        }
    }

    /// The daemon's children grouped by command, the largest groups first, each with the age of its oldest.
    fn children() -> String {
        let me = std::process::id().to_string();
        let uptime: f64 = std::fs::read_to_string("/proc/uptime").ok().and_then(|s| s.split_whitespace().next()?.parse().ok()).unwrap_or(0.0);
        // SAFETY: sysconf has no preconditions.
        let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
        let mut groups: BTreeMap<String, (usize, u64)> = BTreeMap::new();
        let mut total = 0;
        for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Ok(stat) = std::fs::read_to_string(e.path().join("stat")) else { continue };
            // `pid (comm) state ppid … starttime` (field 22): the name can hold spaces and parentheses.
            let Some(rest) = stat.rsplit_once(") ").map(|(_, r)| r) else { continue };
            let fields: Vec<&str> = rest.split_whitespace().collect();
            if fields.get(1) != Some(&me.as_str()) {
                continue;
            }
            total += 1;
            let start = fields.get(19).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0) / ticks;
            let age = (uptime - start).max(0.0) as u64;
            let cmdline = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
            let text = String::from_utf8_lossy(&cmdline);
            let argv: Vec<&str> = text.split('\0').take(2).collect();
            let g = groups.entry(label(&argv)).or_default();
            g.0 += 1;
            g.1 = g.1.max(age);
        }
        let mut v: Vec<_> = groups.into_iter().collect();
        v.sort_by_key(|e| std::cmp::Reverse(e.1.0));
        let shown: Vec<String> = v.iter().take(8).map(|(cmd, (n, age))| format!("{cmd} ×{n} (oldest {})", ago(*age))).collect();
        if total == 0 { "none".into() } else { format!("{total}: {}", shown.join(", ")) }
    }

    fn ago(secs: u64) -> String {
        match secs {
            s if s < 3600 => format!("{} min", s / 60),
            s if s < 172_800 => format!("{} h", s / 3600),
            s => format!("{} days", s / 86_400),
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::linux::{kind, label};

    #[test]
    fn kinds_and_labels() {
        assert_eq!(kind("pipe:[123]"), "pipes");
        assert_eq!(kind("anon_inode:[pidfd]"), "process handles");
        assert_eq!(kind("socket:[9]"), "sockets");
        assert_eq!(kind("anon_inode:[eventpoll]"), "other handles");
        assert_eq!(kind("/tmp/x"), "files");
        assert_eq!(label(&["/usr/bin/git", "http-backend"]), "git http-backend");
        // Never an argument that is not a plain subcommand (keys, paths, flags).
        assert_eq!(label(&["/x/launchpad", "--key"]), "launchpad");
        assert_eq!(label(&["bwrap", "0f3a9c"]), "bwrap");
        assert_eq!(label(&[]), "?");
    }
}
