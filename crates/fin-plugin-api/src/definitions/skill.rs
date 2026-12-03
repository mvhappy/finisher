//! A skill file (`fin guide` topic; 8J Task 8; plan 7G Decision 16): Markdown with a front matter
//! of exactly `slug`, `title`, `summary` (one line, at most 120 characters) and `version` (a
//! positive integer), then the text, at most 1,200 tokens (characters / 4, rounded up) for the
//! whole file, counted as `apps/finisherd/src/agent/guide.ts` counts them.

use schemars::JsonSchema;
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::check::{Check, SAFE_INT, SLUG_PATTERN, fail, is_slug, js_len};
use super::{Parsed, Problem};

/// The most tokens one skill file holds (`guide.ts` `TOPIC_MAX_TOKENS`).
pub const SKILL_MAX_TOKENS: usize = 1200;
/// The longest summary, in characters (`guide.ts` `SUMMARY_MAX`).
pub const SKILL_SUMMARY_MAX: usize = 120;

const KEYS: [&str; 4] = ["slug", "title", "summary", "version"];

/// A pack's skill, a `fin guide` topic its roles and `fin guide` name by `@publisher/pack:slug`:
/// a Markdown file whose front matter holds exactly `slug`, `title`, `summary` and `version`, the
/// whole file at most 1,200 tokens. Agent-facing content: medium risk, never auto-updated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Skill {
    /// The local name, a lower-case slug; the file is named `<slug>.md`.
    pub slug: String,
    /// The topic's title.
    pub title: String,
    /// One line, at most 120 characters: what `fin guide` lists and a role's prompt names.
    pub summary: String,
    /// The topic's revision, a positive integer.
    pub version: u64,
    /// The Markdown after the front matter, trimmed.
    pub text: String,
}

/// The repo's token estimate (`guide.ts` `tokensOf`): characters as JavaScript counts them, / 4.
pub fn skill_tokens(text: &str) -> usize {
    js_len(text).div_ceil(4)
}

/// A skill file's text, checked: the skill and the SHA-256 (hex) of the file's bytes, or the
/// first problem. A file's own name is the caller's to compare with `slug`.
pub fn parse_skill(raw: &str) -> Result<Parsed<Skill>, Problem> {
    let text = raw.replace("\r\n", "\n");
    let Some(rest) = text.strip_prefix("---\n") else {
        return fail("", "missing", "has no front matter (--- … ---)");
    };
    let Some((front, body)) = split_front(rest) else {
        return fail("", "missing", "has no front matter (--- … ---)");
    };
    let mut fields: Vec<(&str, &str)> = Vec::new();
    for line in front.split('\n') {
        let Some((k, v)) = key_value(line) else {
            return fail("", "pattern", format!("not a \"key: value\" line: {line}"));
        };
        if !KEYS.contains(&k) {
            return fail(
                k,
                "unknownField",
                format!("is not a front matter key ({})", KEYS.join(", ")),
            );
        }
        if fields.iter().any(|(x, _)| *x == k) {
            return fail(k, "duplicate", "is given twice");
        }
        fields.push((k, v.trim()));
    }
    let get = |k: &str| fields.iter().find(|(x, _)| *x == k).map(|(_, v)| *v);
    for k in KEYS {
        if get(k).is_none() {
            return fail(k, "missing", "is required");
        }
    }
    let slug = get("slug").unwrap_or_default();
    if !is_slug(slug) || js_len(slug) > 64 {
        return fail(
            "slug",
            "pattern",
            format!("{slug:?} is not a lower-case name ({SLUG_PATTERN})"),
        );
    }
    let summary = get("summary").unwrap_or_default();
    if js_len(summary) > SKILL_SUMMARY_MAX {
        return fail(
            "summary",
            "tooLong",
            format!(
                "is {} characters, at most {SKILL_SUMMARY_MAX}",
                js_len(summary)
            ),
        );
    }
    let version = get("version").unwrap_or_default();
    let version = version_of(version)?;
    let tokens = skill_tokens(raw);
    if tokens > SKILL_MAX_TOKENS {
        return fail(
            "",
            "tooLong",
            format!("is {tokens} tokens, at most {SKILL_MAX_TOKENS}"),
        );
    }
    let body = body.trim();
    if body.is_empty() {
        return fail("", "empty", "has no text after the front matter");
    }
    let sha256 = Sha256::digest(raw.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(Parsed {
        definition: Skill {
            slug: slug.to_owned(),
            title: get("title").unwrap_or_default().to_owned(),
            summary: summary.to_owned(),
            version,
            text: body.to_owned(),
        },
        sha256,
    })
}

/// The front matter and the text after its closing `---` line, as `guide.ts` splits them.
fn split_front(rest: &str) -> Option<(&str, &str)> {
    rest.split_once("\n---\n")
}

/// `^([a-z]+): (.+)$`.
fn key_value(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split_once(": ")?;
    // JavaScript's `.` refuses a line break (`\r`, U+2028, U+2029) and its `trim` strips U+FEFF,
    // which Rust's does not: refuse them in a value, so both sides read the same file.
    let plain = !v.contains(['\r', '\u{2028}', '\u{2029}', '\u{feff}']);
    (!k.is_empty() && k.bytes().all(|b| b.is_ascii_lowercase()) && !v.is_empty() && plain)
        .then_some((k, v))
}

/// A positive integer written in digits (stricter than `guide.ts`'s `Number`, which also reads
/// `1.0`, `1e2` and `0x1`), within what JSON carries.
fn version_of(s: &str) -> Check<u64> {
    let Ok(n) = s.parse::<i64>() else {
        return fail("version", "notInt", "must be a positive whole number");
    };
    if !(1..=SAFE_INT).contains(&n) {
        return fail(
            "version",
            "range",
            format!("must be between 1 and {SAFE_INT}"),
        );
    }
    u64::try_from(n).or_else(|_| fail("version", "range", "must be positive"))
}
