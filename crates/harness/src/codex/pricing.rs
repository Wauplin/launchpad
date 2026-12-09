//! Standard API-equivalent value from Codex rollout token counters.
use std::collections::{BTreeSet, HashMap};

use launchpad_core::{analytics::Estimate, model::Usage};
use serde_json::Value;

/// Cache the replay of immutable blobs while the catalog and session metadata match.
pub(super) struct CachedEstimate {
    pub hashes: Vec<String>,
    pub root: String,
    pub children: Vec<String>,
    pub usage: Usage,
    pub estimate: Estimate,
}

const PRICES: &str = include_str!("../codex_pricing.csv");

#[derive(Debug, Default, PartialEq, Eq)]
struct Tokens {
    input: u64,
    cached: u64,
    output: u64,
}

impl Tokens {
    fn read(value: &Value) -> Option<Self> {
        let input = value["input_tokens"].as_u64()?;
        let cached = value["cached_input_tokens"].as_u64()?;
        (cached <= input).then_some(Self {
            input,
            cached,
            output: value["output_tokens"].as_u64()?,
        })
    }

    fn delta(&self, prior: &Self) -> Option<Self> {
        Some(Self {
            input: self.input.checked_sub(prior.input)?,
            cached: self.cached.checked_sub(prior.cached)?,
            output: self.output.checked_sub(prior.output)?,
        })
    }

    fn cost(&self, model: &str) -> Option<f64> {
        let columns = PRICES.lines().find_map(|line| {
            let (id, rates) = line.split_once(',')?;
            (id == model).then_some(rates)
        })?;
        let mut rates = columns.split(',');
        if self.input > 272_000 && columns.split(',').count() == 6 {
            rates.nth(2)?;
        }
        let mut rate = || rates.next()?.parse::<f64>().ok();
        Some(
            ((self.input.checked_sub(self.cached)? as f64 * rate()?)
                + self.cached as f64 * rate()?
                + self.output as f64 * rate()?)
                / 1_000_000.0,
        )
    }
}

fn rollout(
    lines: impl Iterator<Item = Value>,
    meta: &Value,
    child: bool,
    expected: &BTreeSet<&str>,
) -> (Estimate, Tokens) {
    let mut estimate = Estimate::default();
    let mut previous = Tokens::default();
    let mut model = None;
    let fork = child || meta["forked_from_id"].is_string();
    let mut local = !fork;
    let mut have_total = false;
    let cutoff = meta["forked_from_ordinal_exclusive"].as_u64();
    for line in lines {
        let payload = &line["payload"];
        // Codex can reserialize an inherited prefix with new timestamps. Only a
        // native ownership marker or the fork's ordinal establishes a boundary.
        local |= cutoff
            .zip(line["ordinal"].as_u64())
            .is_some_and(|(cutoff, ordinal)| ordinal >= cutoff)
            || (line["type"] == "event_msg"
                && payload["type"] == "thread_settings_applied"
                && payload["thread_id"].is_string()
                && payload["thread_id"] == meta["id"]);
        let inherited = !local;
        match line["type"].as_str() {
            Some("turn_context") if !inherited => {
                model = payload["model"].as_str().map(str::to_owned)
            }
            Some("event_msg") => match payload["type"].as_str() {
                Some("task_started" | "turn_started") => model = None,
                Some("model_reroute") if !inherited => {
                    model = payload["to_model"].as_str().map(str::to_owned)
                }
                Some("collab_agent_spawn_end") if !inherited => {
                    estimate.incomplete |= payload["new_thread_id"]
                        .as_str()
                        .is_some_and(|id| !expected.contains(id));
                }
                Some("sub_agent_activity" | "subagent_activity") if !inherited => {
                    estimate.incomplete |= payload["agent_thread_id"]
                        .as_str()
                        .is_some_and(|id| !expected.contains(id));
                }
                Some("token_count") if !payload["info"].is_null() => {
                    let info = &payload["info"];
                    let Some(total) = Tokens::read(&info["total_token_usage"]) else {
                        estimate.incomplete = true;
                        continue;
                    };
                    let last = Tokens::read(&info["last_token_usage"]);
                    let delta = if fork && local && !have_total && model.is_some() {
                        // A referenced fork can inherit cumulative counters without
                        // copying the preceding token records into its own file.
                        last.filter(|last| total.delta(last).is_some())
                    } else {
                        total.delta(&previous)
                    };
                    previous = total;
                    have_total = true;
                    if inherited || delta.as_ref() == Some(&Tokens::default()) {
                        continue;
                    }
                    // Repeated cumulative notifications add zero. A jump spanning several
                    // calls cannot safely use the last call's context tier or model.
                    let cost = delta
                        .filter(|d| Some(d) == Tokens::read(&info["last_token_usage"]).as_ref())
                        .filter(|_| {
                            info["last_token_usage"]["cache_write_input_tokens"]
                                .as_u64()
                                .unwrap_or(0)
                                == 0
                        })
                        .and_then(|d| d.cost(model.as_deref()?));
                    if let Some(cost) = cost {
                        estimate.usd = Some(estimate.usd.unwrap_or(0.0) + cost);
                    } else {
                        estimate.incomplete = true;
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    estimate.incomplete |= !local;
    (estimate, previous)
}

pub(super) fn estimate(
    root: &str,
    children: &[String],
    usage: &Usage,
    files: &[Vec<u8>],
) -> Estimate {
    let mut result = Estimate::default();
    let mut expected: BTreeSet<_> = children.iter().map(String::as_str).collect();
    expected.insert(root);
    let mut rollouts = HashMap::new();
    for file in files {
        let Ok(text) = std::str::from_utf8(file) else {
            result.incomplete = true;
            continue;
        };
        let Some((header, body)) = text.split_once('\n') else {
            continue;
        };
        let Ok(header) = serde_json::from_str::<Value>(header) else {
            continue;
        };
        let meta = &header["payload"];
        let Some(id) = meta["id"].as_str() else {
            continue;
        };
        if header["type"] != "session_meta" || !expected.contains(id) {
            continue;
        }
        // Never add two files for the same native thread. Prefer the longest copy
        // only when it extends the same history, otherwise flag the conflict.
        match rollouts.entry(id.to_owned()) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert((meta.clone(), body));
            }
            std::collections::hash_map::Entry::Occupied(mut entry) => {
                let (_, old) = entry.get();
                if body.starts_with(old) {
                    entry.insert((meta.clone(), body));
                } else if !old.starts_with(body) {
                    result.incomplete = true;
                    // The earliest copy can still establish a useful subtotal.
                    let (old_meta, old_body) = entry.get();
                    if (meta["timestamp"].as_str(), body)
                        < (old_meta["timestamp"].as_str(), *old_body)
                    {
                        entry.insert((meta.clone(), body));
                    }
                }
            }
        }
    }
    for &id in &expected {
        let Some((meta, body)) = rollouts.remove(id) else {
            result.incomplete = true;
            continue;
        };
        let mut malformed = false;
        let lines = body
            .lines()
            .filter_map(|line| match serde_json::from_str(line) {
                Ok(value) => Some(value),
                Err(_) => {
                    malformed = true;
                    None
                }
            });
        let (estimate, total) = rollout(lines, &meta, id != root, &expected);
        if let Some(usd) = estimate.usd {
            result.usd = Some(result.usd.unwrap_or(0.0) + usd);
        }
        result.incomplete |= malformed
            || estimate.incomplete
            || estimate.usd.is_none()
            || (id == root
                && (
                    total.input.saturating_sub(total.cached),
                    total.cached,
                    total.output,
                ) != (usage.input_tokens, usage.cached_tokens, usage.output_tokens));
    }
    result.incomplete |= result.usd.is_none();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn counters(input: u64, cached: u64, output: u64) -> Value {
        json!({"input_tokens": input, "cached_input_tokens": cached, "output_tokens": output, "reasoning_output_tokens": output})
    }

    fn count(at: &str, total: Value, last: Value) -> Value {
        json!({"type": "event_msg", "timestamp": at, "payload": {
            "type": "token_count", "info": {"total_token_usage": total, "last_token_usage": last}
        }})
    }

    fn context(model: &str, at: &str) -> Value {
        json!({"type": "turn_context", "timestamp": at, "payload": {"model": model}})
    }

    fn file(id: &str, created: &str, records: &[Value]) -> Vec<u8> {
        std::iter::once(
            json!({"type": "session_meta", "payload": {"id": id, "timestamp": created}}),
        )
        .chain(records.iter().cloned())
        .map(|record| format!("{record}\n"))
        .collect::<String>()
        .into_bytes()
    }

    #[test]
    fn prices_mixed_turns_and_children_without_repeated_or_inherited_usage() {
        let before = "2026-10-10T00:00:00Z";
        let child_created = "2026-10-10T00:00:01Z";
        let after = "2026-10-10T00:00:02Z";
        let first = count(
            before,
            counters(100_000, 80_000, 10_000),
            counters(100_000, 80_000, 10_000),
        );
        let second = count(
            after,
            counters(400_000, 180_000, 20_000),
            counters(300_000, 100_000, 10_000),
        );
        let root = file(
            "root",
            before,
            &[
                context("gpt-5.2", before),
                first.clone(),
                first.clone(),
                context("gpt-5.5", after),
                second,
            ],
        );
        let mut copied = first;
        copied["timestamp"] = json!(after);
        let child = file(
            "child",
            child_created,
            &[
                context("gpt-5.2", after),
                copied,
                json!({"type": "event_msg", "payload": {"type": "thread_settings_applied", "thread_id": "child"}}),
                context("gpt-6-luna", after),
                count(
                    after,
                    counters(200_000, 130_000, 20_000),
                    counters(100_000, 50_000, 10_000),
                ),
            ],
        );
        let usage = Usage {
            input_tokens: 220_000,
            cached_tokens: 180_000,
            output_tokens: 20_000,
            ..Usage::default()
        };
        let result = estimate(
            "root",
            &["child".into()],
            &usage,
            &[root.clone(), child, root],
        );
        assert!(!result.incomplete);
        // Uncached input + cache reads + output, with the long-context rate on turn two.
        let expected = 0.189 + 2.55 + 0.0105;
        assert!((result.usd.unwrap() - expected).abs() < 1e-10);
    }

    #[test]
    fn requires_native_ownership_before_pricing_a_fork() {
        let at = "2026-10-10T00:00:00Z";
        let root = file(
            "root",
            at,
            &[
                context("gpt-5-codex", at),
                count(at, counters(0, 0, 100_000), counters(0, 0, 100_000)),
            ],
        );
        let records = [
            context("gpt-5-codex", at),
            count(at, counters(0, 0, 200_000), counters(0, 0, 100_000)),
        ];
        let unmarked = file("child", at, &records);
        let own_settings = json!({"type": "event_msg", "payload": {
            "type": "thread_settings_applied", "thread_id": "child"
        }});
        let referenced = file(
            "child",
            at,
            &[own_settings, records[0].clone(), records[1].clone()],
        );
        let usage = Usage {
            output_tokens: 100_000,
            ..Usage::default()
        };
        let children = ["child".to_owned()];
        let ambiguous = estimate("root", &children, &usage, &[root.clone(), unmarked]);
        assert!(ambiguous.incomplete);
        assert_eq!(ambiguous.usd, Some(1.0));
        let attributed = estimate("root", &children, &usage, &[root, referenced]);
        assert!(!attributed.incomplete);
        assert_eq!(attributed.usd, Some(2.0));
    }

    #[test]
    fn historical_gaps_keep_known_subtotal_and_do_not_guess_a_model() {
        let at = "2026-10-10T00:00:00Z";
        let root = file(
            "root",
            at,
            &[
                context("gpt-5-codex", at),
                count(at, counters(0, 0, 100_000), counters(0, 0, 100_000)),
                context("unpublished-model", at),
                count(at, counters(0, 0, 200_000), counters(0, 0, 100_000)),
                context("gpt-5-codex", at),
                count(at, counters(0, 0, 400_000), counters(0, 0, 100_000)),
            ],
        );
        let usage = Usage {
            output_tokens: 450_000,
            ..Usage::default()
        };
        let result = estimate("root", &["missing-child".into()], &usage, &[root]);
        assert!(result.incomplete);
        assert_eq!(result.usd, Some(1.0));
        let aggregate_only = estimate("root", &[], &usage, &[]);
        assert!(aggregate_only.incomplete);
        assert_eq!(aggregate_only.usd, None);
    }
}
