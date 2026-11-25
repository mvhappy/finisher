//! Pass 2 of [`super::redact_text`], the shape scan, linear in the text (B1).
//!
//! A token starts at the start of a run or after an opener inside it (`([{<=|&`, which close
//! nothing), so every token starting in a run is a suffix of that run, trimmed to the same end
//! (see [`judge_run`]). One right-to-left pass over the run carries what [`path_shaped`] and
//! [`file_name`] read of a suffix (its parts, whether its `..` escapes, whether a segment names
//! something), so each token is judged in constant time and no run is scanned twice.

use std::borrow::Cow;

use super::{opens, opens_in_run, run_end, trim_run};
use crate::plugin_paths::{escapes, file_name, url};

/// Whether `tok` has the shape of a path outside the project (see [`super`]'s docs). The
/// reference: [`judge_run`] answers it, and [`named`], per suffix of a run.
pub(super) fn path_shaped(tok: &str) -> bool {
    let b = tok.as_bytes();
    let parts = |seps: &[char]| tok.split(seps).filter(|s| !s.is_empty()).count();
    match b {
        [b'~', b'/' | b'\\', ..] => true,
        [d, b':', b'/' | b'\\', ..] if d.is_ascii_alphabetic() => true,
        // UNC `\\srv\share`, `\Users\x`, JSON's `\/opt\/x`.
        [b'\\', ..] => parts(&['\\', '/']) >= 2,
        [b'/', ..] => parts(&['/']) >= 2,
        _ if is_file_url(b) => true,
        // A web URL is kept, even one whose `..` would escape.
        _ => !url(tok) && tok.contains(['/', '\\']) && escapes(tok),
    }
}

/// Whether `tok` is read as a path with a name, so it becomes that name.
pub(super) fn accepted(tok: &str) -> bool {
    path_shaped(tok) && !file_name(tok).is_empty()
}

fn is_file_url(b: &[u8]) -> bool {
    b.get(..5).is_some_and(|s| s.eq_ignore_ascii_case(b"file:"))
}

/// Pass 2: each path-shaped token as its file name; a token whose name is empty is kept.
pub(super) fn shape_scan(text: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut copied = 0;
    let mut i = 0;
    let mut at_start = true;
    while i < text.len() {
        if at_start {
            let e = run_end(text, i);
            if e > i {
                if let Some((a, end)) = judge_run(text, i, e) {
                    out.push_str(&text[copied..a]);
                    out.push_str(file_name(&text[a..end]));
                    i = end;
                    copied = end;
                    at_start = false;
                    continue;
                }
                // Every token starting inside the run was judged with it.
                at_start = text[..e].chars().next_back().is_some_and(opens);
                i = e;
                continue;
            }
        }
        let c = text[i..].chars().next().unwrap_or_default();
        at_start = opens(c);
        i += c.len_utf8();
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// The leftmost token starting in the run `s..e` that is [`accepted`], as `(start, end)`.
///
/// A token starting at `j` is `trim_run(&text[j..e], 0)`; `run_end` from `j` is `e`, since the
/// byte before `j` is an opener, never a `\` a pair would take. When the trimmed run `s..t` is at
/// least 3 bytes longer than `j`, trimming from `j` stops at `t` too (the `..` rule reads at most
/// 3 bytes back), so the token is `text[j..t]` and is judged in the pass; the last starts are
/// judged as written, at most three, each over the run's tail.
fn judge_run(text: &str, s: usize, e: usize) -> Option<(usize, usize)> {
    let t = s + trim_run(&text[s..e], 0).len();
    let b = text.as_bytes();
    let starts = |j: usize| j == s || opens_in_run(char::from(b[j - 1]));
    if t >= s + 3
        && let Some(a) = judge_suffixes(&b[..t], s, &starts)
    {
        return Some((a, t));
    }
    (t.saturating_sub(2).max(s)..=t)
        .filter(|&j| j < e && starts(j))
        .find_map(|j| {
            let tok = trim_run(&text[j..e], 0);
            accepted(tok).then_some((j, j + tok.len()))
        })
}

/// What a name rule reads of one segment (split on `/` and `\`): whether it names something,
/// `file_name`'s mapping (past a drive's or `file:`'s colon) not being empty, `.` or `..`.
fn named(seg: &[u8]) -> bool {
    let drive = seg.len() >= 2 && seg[0].is_ascii_alphabetic() && seg[1] == b':';
    if drive || is_file_url(seg) {
        return ![&b":"[..], b":.", b":.."]
            .iter()
            .any(|end| seg.ends_with(end));
    }
    !matches!(seg, b"" | b"." | b"..")
}

/// A segment's step in `escapes`' depth walk.
fn depth_step(seg: &[u8]) -> i64 {
    match seg {
        b".." => -1,
        b"" | b"." => 0,
        _ => 1,
    }
}

/// One pass from the end of the trimmed run `run[s..]` back to `s`: the leftmost start `j` with
/// `run.len() - j >= 3` whose token `run[j..]` is [`accepted`].
fn judge_suffixes(run: &[u8], s: usize, starts: &dyn Fn(usize) -> bool) -> Option<usize> {
    let t = run.len();
    // Split on `/` and `\`: the current segment ends at `seg_end`; past it, the lowest depth
    // `escapes` reaches (capped at 0), whether a segment is named, the parts (capped at 2).
    let (mut seg_end, mut low, mut named_after, mut parts_after) = (t, 0i64, false, 0u8);
    // Split on `/` alone.
    let (mut slash_end, mut slash_parts_after) = (t, 0u8);
    // A URL's path ends at `?` or `#`: the next one, the next `/`, the current segment's end and
    // the rightmost named segment before that end; kept for the last 8 bytes, as a `file:`
    // token reads them 5 and 7 bytes on.
    let (mut next_q, mut next_slash, mut qseg_end, mut q_named) = (t, t, t, None::<usize>);
    let mut ahead = [(t, t, t); 8];
    let mut scheme_run = 0usize;
    let mut best = None;
    for j in (s..t).rev() {
        let c = run[j];
        let sep = matches!(c, b'/' | b'\\');
        if sep {
            let seg = &run[j + 1..seg_end];
            parts_after = (parts_after + u8::from(!seg.is_empty())).min(2);
            low = (depth_step(seg) + low).min(0);
            named_after |= named(seg);
            seg_end = j;
        }
        if c == b'/' {
            slash_parts_after = (slash_parts_after + u8::from(slash_end > j + 1)).min(2);
            slash_end = j;
            next_slash = j;
        }
        if matches!(c, b'?' | b'#') {
            (next_q, qseg_end, q_named) = (j, j, None);
        } else if sep {
            if q_named.is_none() && named(&run[j + 1..qseg_end]) {
                q_named = Some(j + 1);
            }
            qseg_end = j;
        }
        ahead[j % 8] = (next_q, next_slash, qseg_end);
        let scheme_char = c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.');
        scheme_run = if scheme_char { scheme_run + 1 } else { 0 };
        if j + 3 > t || !starts(j) {
            continue;
        }
        let (low_j, named_j, parts_j) = if sep {
            (low, named_after, parts_after)
        } else {
            let part = &run[j..seg_end];
            let low_j = (depth_step(part) + low).min(0);
            (low_j, named(part) || named_after, (parts_after + 1).min(2))
        };
        let slash_parts_j = if c == b'/' {
            slash_parts_after
        } else {
            (slash_parts_after + 1).min(2)
        };
        let tok = &run[j..];
        let ok = match tok {
            [b'~', b'/' | b'\\', ..] => named_j,
            [d, b':', b'/' | b'\\', ..] if d.is_ascii_alphabetic() => named_j,
            [b'\\', ..] => parts_j >= 2 && named_j,
            [b'/', ..] => slash_parts_j >= 2 && named_j,
            _ if is_file_url(tok) => {
                // `file_name` of a URL: its path, past `//authority`, short of `?` and `#`.
                let rest = j + 5;
                let at = |k: usize| ahead[k % 8];
                if rest >= t {
                    false
                } else if run[rest] == b'/' && run.get(rest + 1) == Some(&b'/') {
                    let (q, _, _) = at(rest);
                    let path = if rest + 2 < t { at(rest + 2).1 } else { t };
                    path < q && q_named.is_some_and(|n| n > path)
                } else {
                    named(&run[rest..at(rest).2]) || q_named.is_some_and(|n| n > rest)
                }
            }
            _ => {
                let colon = j + scheme_run;
                let is_url = c.is_ascii_alphabetic()
                    && scheme_run > 1
                    && run.get(colon) == Some(&b':')
                    && (run[j..colon].eq_ignore_ascii_case(b"file")
                        || run.get(colon + 1..colon + 3) == Some(b"//"));
                !is_url && seg_end < t && low_j < 0 && named_j
            }
        };
        if ok {
            best = Some(j);
        }
    }
    best
}
