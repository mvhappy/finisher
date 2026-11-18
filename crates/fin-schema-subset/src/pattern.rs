//! A schema's `pattern`: compiled by `regex-automata`'s meta engine, with the compile budget
//! where a schema is admitted and none at replay (audit PLUG-8).
//!
//! What bounds a pattern at replay is read from its syntax alone, so it does not move with the
//! engine's version: its **expanded size** (each repetition multiplied out, a literal by its
//! bytes, a class by the UTF-8 length of its ranges) is at most [`MAX_EXPANDED`], at pin and
//! replay alike. A pattern a pin admitted therefore passes it at replay under any engine. The
//! replay compile also has [`REPLAY_NFA_BYTES`], 512 times the pin's per-pattern budget, as a
//! memory backstop: it trips only if a later engine grew a pinned pattern's automaton that much.

use regex_automata::meta::Regex;
use regex_automata::util::syntax;
use regex_syntax::hir::{Class, Hir, HirKind};
use serde_json::Value;

use crate::{
    MAX_COMPILED_BYTES, MAX_PATTERN_BYTES, MAX_PATTERNS, PATTERN_NFA_BYTES, SchemaError, err,
};

/// The largest expanded size of one pattern (module docs): far above what
/// [`PATTERN_NFA_BYTES`] admits at pin (an expanded unit costs the automaton at least a few
/// bytes), and far below what made a replay compile take hundreds of megabytes.
pub const MAX_EXPANDED: u64 = 100_000;

/// The automaton cap of one pattern at replay: a backstop, not a budget (module docs).
pub const REPLAY_NFA_BYTES: usize = 512 * PATTERN_NFA_BYTES;

/// `hir`'s expanded size: repetitions multiplied out (an unbounded one counted at its minimum,
/// at least once), literals by their bytes, classes by the UTF-8 length of each range's end.
fn expanded(hir: &Hir) -> u64 {
    match hir.kind() {
        HirKind::Empty => 0,
        HirKind::Literal(l) => l.0.len() as u64,
        HirKind::Class(Class::Unicode(c)) => {
            c.ranges().iter().map(|r| r.end().len_utf8() as u64).sum()
        }
        HirKind::Class(Class::Bytes(c)) => c.ranges().len() as u64,
        HirKind::Look(_) => 1,
        HirKind::Repetition(r) => {
            let times = u64::from(r.max.unwrap_or(r.min).max(1));
            expanded(&r.sub).saturating_mul(times)
        }
        HirKind::Capture(c) => expanded(&c.sub),
        HirKind::Concat(hs) | HirKind::Alternation(hs) => {
            hs.iter().fold(0u64, |a, h| a.saturating_add(expanded(h)))
        }
    }
}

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
    let config = syntax::Config::new().nest_limit(64);
    let hir = syntax::parse_with(s, &config).map_err(|e| {
        err(
            at,
            "pattern",
            format!("{s:?} is not a supported pattern: {e}"),
        )
    })?;
    let size = expanded(&hir);
    if size > MAX_EXPANDED {
        return Err(err(
            at,
            "pattern",
            format!(
                "{s:?} expands to {size} units with its repetitions multiplied out; at most {MAX_EXPANDED}"
            ),
        ));
    }
    let re = Regex::builder()
        .syntax(config)
        .configure(
            Regex::config()
                .nfa_size_limit(Some(if b.limited {
                    PATTERN_NFA_BYTES
                } else {
                    REPLAY_NFA_BYTES
                }))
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
