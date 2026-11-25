//! The linear passes against the plain ones they replace (B1): every token judged on its own,
//! every root occurrence's run scanned whole. Pseudo-random texts from path-like pieces.

use std::borrow::Cow;

use super::shape::{accepted, shape_scan};
use super::{Roots, opens, prefix_len, run_end, strip_roots, trim_run};
use crate::plugin_paths::file_name;

/// The shape scan as first written: quadratic, the reference.
fn shape_scan_plain(text: &str) -> String {
    let (mut out, mut i, mut at_start) = (String::new(), 0, true);
    while i < text.len() {
        if at_start {
            let tok = trim_run(&text[i..run_end(text, i)], 0);
            if accepted(tok) {
                out.push_str(file_name(tok));
                i += tok.len();
                at_start = false;
                continue;
            }
        }
        let c = text[i..].chars().next().unwrap_or_default();
        out.push(c);
        at_start = opens(c);
        i += c.len_utf8();
    }
    out
}

/// The roots pass as first written.
fn strip_roots_plain(text: &str, roots: &Roots) -> String {
    let (mut out, mut i, mut prev) = (String::new(), 0, None::<char>);
    while i < text.len() {
        let rest = &text[i..];
        let found = if prev.is_some_and(super::joins) {
            None
        } else {
            roots.forms.iter().find_map(|form| {
                let n = prefix_len(rest, form, roots.fold)?;
                let run = trim_run(&rest[..run_end(rest, n).max(n)], n);
                matches!(run.as_bytes().get(n), None | Some(b'/' | b'\\')).then_some((n, run.len()))
            })
        };
        if let Some((n, len)) = found {
            out.push_str(super::run_name(&rest[..len], n));
            i += len;
            prev = text[..i].chars().next_back();
            continue;
        }
        let c = rest.chars().next().unwrap_or_default();
        out.push(c);
        prev = Some(c);
        i += c.len_utf8();
    }
    out
}

const PIECES: &[&str] = &[
    "/",
    "\\",
    "//",
    "\\\\",
    "\\/",
    ".",
    "..",
    ":",
    "?",
    "#",
    "~",
    "a",
    "bc",
    "C",
    "C:",
    "file:",
    "FILE:",
    "http:",
    "(",
    "[",
    "{",
    "<",
    "=",
    "|",
    "&",
    ",",
    ";",
    ")",
    " ",
    "\"",
    "'",
    "`",
    "\\\"",
    "!",
    "-",
    "é",
    "“",
    "”",
    "«",
    "x.mov",
    "/Users/x",
    "Users",
    "/opt/m",
    "\\\\srv\\share",
];

/// xorshift64*: enough to spread the pieces, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
}

fn texts() -> impl Iterator<Item = String> {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    (0..60_000).map(move |_| {
        let len = 1 + rng.next(14);
        (0..len).map(|_| PIECES[rng.next(PIECES.len())]).collect()
    })
}

#[test]
fn the_linear_shape_scan_reads_as_the_plain_one() {
    for text in texts() {
        let fast = shape_scan(&text);
        assert_eq!(fast, Cow::<str>::Owned(shape_scan_plain(&text)), "{text:?}");
    }
}

#[test]
fn the_linear_roots_pass_reads_as_the_plain_one() {
    let roots = [
        Roots::with_case_folding(["/Users/x", r"\\srv\share", r"C:\Users\Jo Doe"], false),
        Roots::with_case_folding(["/Users/x", r"\\srv\share"], true),
    ];
    for text in texts() {
        for r in &roots {
            assert_eq!(
                strip_roots(&text, r),
                strip_roots_plain(&text, r),
                "{text:?}"
            );
        }
    }
}
