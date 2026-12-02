//! The app-wide resolver rules (fc §5.8 item 4; decided 2026-11-28, Gitea #244 and #833): the
//! desktop app starts with Chromium's `host-resolver-rules` set to exactly this, so Chromium
//! resolves no name in any session while the loopback literals and `localhost` still reach the
//! loopback interface. A panel's `<link rel=dns-prefetch>` makes no system lookup; nothing else
//! closes that channel. Sub-project 9's shell reads it from the export (its acceptance test,
//! `resolver_rule_acceptance`, runs on this constant).

/// The rule string, exactly.
pub const APP_RESOLVER_RULES: &str =
    "MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE ::1, EXCLUDE localhost";

/// The rule's `EXCLUDE` entries, loopback only, in its order.
pub const RESOLVER_EXCLUDES: &[&str] = &["127.0.0.1", "::1", "localhost"];

/// One rule of a `host-resolver-rules` string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule<'a> {
    Map { pattern: &'a str, target: &'a str },
    Exclude(&'a str),
}

/// The rules of a `host-resolver-rules` string (comma-separated), or `None` for one that is
/// neither `MAP <pattern> <target>` nor `EXCLUDE <pattern>`.
pub fn parse(rules: &str) -> Option<Vec<Rule<'_>>> {
    rules
        .split(',')
        .map(|r| {
            let words: Vec<&str> = r.split_whitespace().collect();
            match words.as_slice() {
                ["MAP", pattern, target] => Some(Rule::Map { pattern, target }),
                ["EXCLUDE", pattern] => Some(Rule::Exclude(pattern)),
                _ => None,
            }
        })
        .collect()
}
