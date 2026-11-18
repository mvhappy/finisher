//! A schema's `pattern`: compiled by `regex-automata`'s meta engine, with the compile budget
//! where a schema is admitted and none at replay (audit PLUG-8).

use regex_automata::meta::Regex;
use regex_automata::util::syntax;
use serde_json::Value;

use crate::{
    MAX_COMPILED_BYTES, MAX_PATTERN_BYTES, MAX_PATTERNS, PATTERN_NFA_BYTES, SchemaError, err,
};

/// What a schema's patterns have used of their budget, when it has one.
pub(crate) struct Budget {
    pub(crate) limited: bool,
    pub(crate) patterns: usize,
    pub(crate) bytes: usize,
}

/// A shorthand class or assertion that is Unicode in regex-automata but ASCII in ECMA-262,
/// or a Unicode property: the first one in `p`, outside an escaped backslash.
fn unicode_shorthand(p: &str) -> Option<char> {
    let mut chars = p.chars();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(e @ ('d' | 'D' | 'w' | 'W' | 's' | 'S' | 'b' | 'B' | 'p' | 'P')) =
                chars.next()
        {
            return Some(e);
        }
    }
    None
}

pub(crate) fn pattern(p: &Value, at: &str, b: &mut Budget) -> Result<(String, Regex), SchemaError> {
    let Some(s) = p.as_str() else {
        return Err(err(at, "pattern", "pattern is a string"));
    };
    if s.len() > MAX_PATTERN_BYTES {
        return Err(err(
            at,
            "pattern",
            format!("a pattern is at most {MAX_PATTERN_BYTES} bytes"),
        ));
    }
    if let Some(e) = unicode_shorthand(s) {
        return Err(err(
            at,
            "pattern",
            format!(
                "\\{e} is Unicode here, not ECMA-262: spell the class out in ASCII, such as [0-9], [A-Za-z0-9_] or [ \\t\\n\\r]"
            ),
        ));
    }
    if b.limited && b.patterns >= MAX_PATTERNS {
        return Err(err(
            at,
            "budget",
            format!("a schema has at most {MAX_PATTERNS} patterns"),
        ));
    }
    b.patterns += 1;
    let re = Regex::builder()
        .syntax(syntax::Config::new().nest_limit(64))
        .configure(
            Regex::config()
                .nfa_size_limit(b.limited.then_some(PATTERN_NFA_BYTES))
                .onepass_size_limit(Some(0))
                .hybrid(false),
        )
        .build(s)
        .map_err(|e| {
            err(
                at,
                "pattern",
                format!("{s:?} is not a supported pattern: {e}"),
            )
        })?;
    b.bytes += re.memory_usage();
    if b.limited && b.bytes > MAX_COMPILED_BYTES {
        return Err(err(
            at,
            "budget",
            format!("a schema's patterns compile to at most {MAX_COMPILED_BYTES} bytes in all"),
        ));
    }
    Ok((s.to_string(), re))
}
