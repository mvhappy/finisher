//! The timeout budget table (owner decision D4): `packages/contracts/budgets.json`, compiled in,
//! the one source finisherd reads too (`@finisher/contracts/budgets`). fin's waits default to
//! [`wait_default`] (≤ 90 s, under the agent tool timeout) and end with `WAIT_TIMEOUT`; a call
//! the server legitimately holds is read with that hold plus [`slack`] ([`held`], CLI-3).

use std::sync::LazyLock;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

/// The table's JSON, as committed.
pub const JSON: &str = include_str!("../../../packages/contracts/budgets.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerWaits {
    pub look: u64,
    pub probe_deep: u64,
    pub svg_check: u64,
    pub capabilities: u64,
    pub approval: u64,
    pub agent_wait: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Budgets {
    /// The agent tool timeout fin's waits must end before (read by the table's own test).
    #[cfg_attr(not(test), allow(dead_code))]
    pub agent_tool_timeout_ms: u64,
    /// Pinned to `client::TIMEOUT` by the table's test.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fin_call_timeout_ms: u64,
    pub fin_wait_slack_ms: u64,
    pub fin_wait_default_ms: u64,
    pub fin_wait_max_ms: u64,
    pub server_wait_ms: ServerWaits,
}

/// The table (a malformed one fails every test that reads it, so never a released binary).
pub static BUDGETS: LazyLock<Budgets> =
    LazyLock::new(|| serde_json::from_str(JSON).expect("packages/contracts/budgets.json"));

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// fin's ordinary read timeout for one call (`client::TIMEOUT`, which the table's test pins).
#[cfg_attr(not(test), allow(dead_code))]
pub fn call_timeout() -> Duration {
    ms(BUDGETS.fin_call_timeout_ms)
}

/// What a held answer gets beyond the server's wait to reach fin.
pub fn slack() -> Duration {
    ms(BUDGETS.fin_wait_slack_ms)
}

/// `fin wait`'s default; the most fin's other waiters wait before `WAIT_TIMEOUT`. Test hook:
/// `FIN_TEST_WAIT_MS` (test-hooks builds only) shortens it, so a test sees a wait run out.
pub fn wait_default() -> Duration {
    crate::backend::test_hook("FIN_TEST_WAIT_MS")
        .and_then(|v| v.to_str()?.parse::<u64>().ok())
        .map_or(ms(BUDGETS.fin_wait_default_ms), ms)
}

/// The longest `fin wait --timeout`.
pub fn wait_max() -> Duration {
    ms(BUDGETS.fin_wait_max_ms)
}

/// The longest `fin approval wait` and `fin agent wait` (the server's own cap).
pub fn approval_wait() -> Duration {
    ms(BUDGETS.server_wait_ms.approval)
}

pub fn agent_wait() -> Duration {
    ms(BUDGETS.server_wait_ms.agent_wait)
}

/// The read timeout of a call the server holds for its own wait (CLI-3): `media.look`,
/// `media.probeDeep`, `asset.reprobe` (`--deep`: the deep probe's wait; else a file over the
/// in-process sample limit is probed by a job), `asset.probe` (an SVG or a template is checked by a
/// job, and so is a media file over that limit; the server sniffs it, so every probe may be one), a `tx.commit` adding a template (the
/// commit gate checks its file first, 6D Decision 27) and `media.capabilities`: the server's wait
/// plus [`slack`]. Each server wait is one deadline over every phase of the call (the capability
/// answer a look or deep probe waits for first, a second SVG check run; finisherd's
/// `media/deadline.ts`), so a look with `wait: false` is held too: its capability answer.
/// Other calls: `None` (the ordinary timeout).
pub fn held(tag: &str, payload: &Value) -> Option<Duration> {
    let w = &BUDGETS.server_wait_ms;
    let hold = match tag {
        "media.look" => w.look,
        "media.probeDeep" => w.probe_deep,
        "asset.reprobe" if payload["deep"] == Value::Bool(true) => w.probe_deep,
        // A file over the in-process sample limit is probed by a job (MEDIAIO-2 part 2).
        "asset.reprobe" => w.svg_check,
        "asset.probe" => w.svg_check,
        "tx.commit" if adds_template(payload) => w.svg_check,
        "media.capabilities" => w.capabilities,
        _ => return None,
    };
    Some(ms(hold) + slack())
}

/// Whether a `tx.commit` payload's `tx.ops` carries an `asset.add` of kind `lottieTemplate`.
fn adds_template(payload: &Value) -> bool {
    payload["tx"]["ops"].as_array().is_some_and(|ops| {
        ops.iter()
            .any(|op| op["op"] == "asset.add" && op["kind"] == "lottieTemplate")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// D4's rule: every wait an agent's single fin call can meet ends, with its slack, before
    /// the agent tool timeout.
    #[test]
    fn every_agent_facing_wait_fits_under_the_tool_timeout() {
        let b = &*BUDGETS;
        let tool = ms(b.agent_tool_timeout_ms);
        let w = &b.server_wait_ms;
        assert!(wait_default() <= Duration::from_secs(90));
        for (name, wait) in [
            ("fin wait default", b.fin_wait_default_ms),
            ("look", w.look),
            ("probeDeep", w.probe_deep),
            ("svgCheck", w.svg_check),
            ("capabilities", w.capabilities),
            ("approval", w.approval),
            ("agentWait", w.agent_wait),
        ] {
            assert!(
                wait <= b.fin_wait_default_ms,
                "{name}: {wait} ms is over fin's wait"
            );
            assert!(
                ms(wait) + slack() < tool,
                "{name}: {wait} ms + slack reaches the tool timeout"
            );
        }
        assert!(call_timeout() < tool);
        assert_eq!(call_timeout(), crate::client::TIMEOUT);
        assert!(wait_max() >= wait_default());
    }

    #[test]
    fn held_calls_are_read_with_their_wait_plus_slack() {
        let w = &BUDGETS.server_wait_ms;
        assert_eq!(held("media.look", &json!({})), Some(ms(w.look) + slack()));
        // `--no-wait` still waits for the capability answer, within the same deadline.
        assert_eq!(
            held("media.look", &json!({ "wait": false })),
            Some(ms(w.look) + slack())
        );
        assert_eq!(
            held("media.probeDeep", &json!({})),
            Some(ms(w.probe_deep) + slack())
        );
        assert_eq!(
            held("asset.reprobe", &json!({ "deep": true })),
            Some(ms(w.probe_deep) + slack())
        );
        // Its file may be probed by a `media.probe` job (MEDIAIO-2 part 2).
        assert_eq!(
            held("asset.reprobe", &json!({})),
            Some(ms(w.svg_check) + slack())
        );
        assert_eq!(
            held("asset.probe", &json!({})),
            Some(ms(w.svg_check) + slack())
        );
        assert_eq!(
            held("media.capabilities", &json!({})),
            Some(ms(w.capabilities) + slack())
        );
        assert_eq!(held("tx.get", &json!({})), None);
        // A commit adding a template waits for its check; any other commit is not held.
        let add = |kind: &str| json!({ "tx": { "ops": [{ "op": "marker.add" }, { "op": "asset.add", "kind": kind }] } });
        assert_eq!(
            held("tx.commit", &add("lottieTemplate")),
            Some(ms(w.svg_check) + slack())
        );
        assert_eq!(held("tx.commit", &add("media")), None);
        assert_eq!(held("tx.commit", &json!({})), None);
    }
}
