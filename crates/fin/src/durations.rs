//! Duration flags (readiness audit CLI-8): every one takes the time grammar at rate 1 (`90s`,
//! `1:30`, `01:00:12.4`, `62/5`; a bare number is seconds; no frames), and every `--timeout`
//! has the same range check: from 1 s to its command's most, else `USAGE {flag, value, minMs,
//! maxMs}` (none is clamped any more).

use std::time::Duration;

use fin_core::{CoreError, Rational, parse_time};
use serde_json::json;

use crate::output::usage;

/// A duration flag as whole milliseconds.
pub fn duration_ms(flag: &str, text: &str) -> Result<u64, CoreError> {
    let bad = || {
        usage(
            format!("{flag} {text:?} is not a duration"),
            json!({ "flag": flag.trim_start_matches('-'), "value": text }),
            "use seconds (12.4), 12.4s, 1:30 or 01:00:12.4",
        )
    };
    let t = text.trim();
    let spelled = if t.parse::<f64>().is_ok() {
        format!("{t}s")
    } else {
        t.to_string()
    };
    let secs = parse_time(&spelled, Rational::from_int(0))
        .map_err(|_| bad())?
        .to_f64();
    let ms = (secs * 1000.0).round();
    if !ms.is_finite() || !(0.0..=9.0e15).contains(&ms) {
        return Err(bad());
    }
    Ok(ms as u64)
}

/// A `--timeout`: `default` when absent; from 1 s to `max`, else `USAGE`.
pub fn timeout(
    text: Option<&str>,
    default: Duration,
    max: Duration,
) -> Result<Duration, CoreError> {
    let Some(text) = text else {
        return Ok(default);
    };
    let ms = duration_ms("--timeout", text)?;
    let max_ms = u64::try_from(max.as_millis()).unwrap_or(u64::MAX);
    if !(1000..=max_ms).contains(&ms) {
        return Err(usage(
            format!("--timeout {text} is outside 1s to {}s", max.as_secs()),
            json!({ "flag": "timeout", "value": text, "minMs": 1000, "maxMs": max_ms }),
            format!(
                "wait at most {}s, then run the command again",
                max.as_secs()
            ),
        ));
    }
    Ok(Duration::from_millis(ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_of_the_grammar_and_one_range_check() {
        let max = Duration::from_secs(90);
        let d = Duration::from_secs(30);
        for (text, ms) in [
            ("5", 5000),
            ("5s", 5000),
            ("1:30", 90_000),
            ("2.5s", 2500),
            ("3/2", 1500),
        ] {
            assert_eq!(
                timeout(Some(text), d, max).unwrap(),
                Duration::from_millis(ms),
                "{text}"
            );
        }
        assert_eq!(timeout(None, d, max).unwrap(), d);
        for text in ["0", "0.5s", "91", "2:00", "f30", "soon", "-1s"] {
            let e = timeout(Some(text), d, max).unwrap_err();
            assert_eq!(e.code, "USAGE", "{text}");
            assert_eq!(e.details["flag"], "timeout", "{text}");
        }
    }
}
