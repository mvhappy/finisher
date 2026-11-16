//! What simplecss costs on a style text, counted from the bytes (`scan.rs`'s CSS bounds).
//!
//! simplecss builds an error's text position (`Stream::gen_text_pos_from`) with two loops: the
//! row, a fast forward byte loop from the start of its text to the error, and the column, a walk
//! back by `chars()` to the previous `\n`, about [`ROW_COST`] times slower per byte (follow-up
//! review of 6b3cffbb, 3: a pretty-printed sheet of 2,400 classes parses in 169 ms, the same
//! sheet on one line in 820 ms). So a text costs its bytes plus, for each error, its offset /
//! [`ROW_COST`] plus its distance from the start of its line. The errors counted, each where
//! simplecss builds its position:
//! - every `:` (a declaration's value ends in an error) and every `{` (a block's);
//! - **every value term that simplecss ends in an error** (re-review of fd583fd4, S1): a number
//!   (`1`, `-1`, `.5`, `1.5`) followed by neither `%` nor an identifier, and a `#` followed by no
//!   identifier (`#0`, `#231f20`), found as simplecss's `consume_term` finds them, so `1 1 1`,
//!   `1,1,1`, `1-1-1`, `1.1.1` and `#0#0` count one per term. Identifiers are skipped as simplecss
//!   skips them, and so is a function's body (`rgba(0,0,0,.5)`, `url(#a)`) **only when its first
//!   `)` comes before any quote, `/`, `;`, `{` or `}`** (second review of 455bb558, A): such a
//!   body holds nothing that opens or closes a comment or a string, so its terms cost simplecss
//!   nothing whether it reads them as a function, a string's or a comment's contents; any other
//!   body is read term by term (`/*a(*/` and `'a('` opened a function simplecss never sees, and hid
//!   every term after them). Strings and comments are not skipped, so their contents count too;
//! - **every `@` that no identifier follows** (follow-up review of 6b3cffbb, 1): simplecss's
//!   `consume_at_rule` fails to read its name, and the next `@` fails again.
//!
//! Terms and `@`s count at any depth (a selector costs nothing: `.cls-1` and `#a` are a `.` or a
//! `#` before an identifier), so no `}` in a comment or a string can hide them. The block shape
//! (selectors × declarations: what simplecss copies) is counted twice, once with every `{` and
//! `}` (as simplecss's error recovery counts them) and once past comments and strings (as its
//! declarations are read), and the larger of the two is kept.

use super::Counts;

/// How much cheaper a byte of simplecss's row count is than a byte of its column walk. Measured
/// with `StyleSheet::parse` alone (release; plan 6D Decision 13): one-line texts, where every
/// error's column walk is as long as its row count, cost 0.44–0.52 ns per byte of offset; texts
/// with a newline every few terms 0.063–0.074 ns; so a column byte is about 0.41 ns and a row
/// byte 0.07 ns, one sixth.
pub const ROW_COST: u64 = 6;

/// The text positions simplecss builds in one style text: Σ offsets and Σ distances back to the
/// line start of its errors.
#[derive(Default)]
struct Cost {
    rows: u64,
    cols: u64,
    /// Where the current line starts.
    line: u64,
}

/// The `)` that ends a plain function body starting at `t[from]` (`Ok`), or the byte that makes
/// it not plain or the end of `t` (`Err`): see the module doc.
fn plain_body(t: &[u8], from: usize) -> Result<usize, usize> {
    let rest = t.get(from..).unwrap_or_default();
    match rest
        .iter()
        .position(|b| matches!(b, b')' | b'"' | b'\'' | b'/' | b';' | b'{' | b'}'))
    {
        Some(k) if rest[k] == b')' => Ok(from + k),
        Some(k) => Err(from + k),
        None => Err(t.len()),
    }
}

impl Cost {
    fn error(&mut self, at: u64) {
        self.rows = self.rows.saturating_add(at);
        self.cols = self.cols.saturating_add(at.saturating_sub(self.line));
    }

    /// The cost walk over `t` (at offset `base` in its text): calls `structure` with each byte
    /// it does not skip and that byte's index.
    fn walk(&mut self, t: &[u8], base: u64, mut structure: impl FnMut(usize, u8)) {
        let at = |i: usize| base.saturating_add(i as u64);
        // The plain function body being skipped ends at `body` (its `)`); no body before
        // `not_plain` is plain (a body is looked at once, so the walk stays linear).
        let (mut body, mut not_plain) = (0, 0);
        let mut i = 0;
        while i < t.len() {
            let b = t[i];
            match b {
                b'\n' => self.line = at(i + 1),
                b':' | b'{' => self.error(at(i)),
                b'@' if ident(t, i + 1).is_err() => self.error(at(i + 1)),
                _ => {}
            }
            structure(i, b);
            if i >= body {
                let (end, error) = term(t, i);
                if let Some(e) = error {
                    self.error(at(e));
                }
                if end > i {
                    if t.get(end) == Some(&b'(')
                        && !matches!(b, b'#' | b'+' | b'-' | b'.' | b'0'..=b'9')
                        && end >= not_plain
                    {
                        match plain_body(t, end + 1) {
                            Ok(close) => body = close,
                            Err(at) => not_plain = at,
                        }
                    }
                    i = end;
                    continue;
                }
            }
            i += 1;
        }
    }

    /// The text of `bytes` bytes is complete: what it costs.
    fn total(&self, bytes: u64) -> u64 {
        (self.rows / ROW_COST)
            .saturating_add(self.cols)
            .saturating_add(bytes)
    }
}

/// A style sheet's blocks as one reading sees them.
#[derive(Default, Clone)]
struct Blocks {
    depth: u64,
    items: u64,
    block: u64,
    selectors: u64,
    declarations: u64,
    rule_declarations: u64,
}

impl Blocks {
    fn sheet() -> Blocks {
        Blocks {
            items: 1,
            ..Blocks::default()
        }
    }

    fn byte(&mut self, b: u8) {
        match b {
            b':' if self.depth > 0 => self.block += 1,
            b',' if self.depth == 0 => self.items += 1,
            b'{' => self.depth += 1,
            b'}' if self.depth > 0 => {
                self.depth -= 1;
                if self.depth == 0 {
                    self.close();
                }
            }
            _ => {}
        }
    }

    /// A top-level block ends: its selectors get a copy of its declarations each.
    fn close(&mut self) {
        self.selectors = self.selectors.saturating_add(self.items);
        self.declarations = self.declarations.saturating_add(self.block);
        self.rule_declarations = self
            .rule_declarations
            .saturating_add(self.items.saturating_mul(self.block.max(1)));
        (self.items, self.block) = (1, 0);
    }

    fn end(&mut self) {
        if self.depth > 0 {
            self.close();
        }
    }
}

/// Where the reading past comments and strings is.
#[derive(Default, Clone, Copy, PartialEq)]
enum Lexical {
    #[default]
    Code,
    Comment,
    Quoted(u8),
}

/// One style text being read (a `<style>`'s content, possibly in several parts).
pub(super) struct Css {
    bytes: u64,
    cost: Cost,
    /// Every `{` and `}`.
    naive: Blocks,
    /// Past comments and strings.
    read: Blocks,
    lexical: Lexical,
    prev: u8,
}

impl Css {
    pub(super) fn sheet() -> Css {
        Css {
            bytes: 0,
            cost: Cost::default(),
            naive: Blocks::sheet(),
            read: Blocks::sheet(),
            lexical: Lexical::Code,
            prev: 0,
        }
    }

    /// `text` (decoded) as the next part of the style sheet.
    pub(super) fn feed(&mut self, text: &[u8], c: &mut Counts) {
        c.references = c.references.saturating_add(urls(text));
        let (naive, read, lexical, prev) = (
            &mut self.naive,
            &mut self.read,
            &mut self.lexical,
            &mut self.prev,
        );
        self.cost.walk(text, self.bytes, |_, b| {
            naive.byte(b);
            *lexical = match (*lexical, b) {
                (Lexical::Code, b'*') if *prev == b'/' => Lexical::Comment,
                (Lexical::Code, b'"' | b'\'') => Lexical::Quoted(b),
                (Lexical::Code, b) => {
                    read.byte(b);
                    Lexical::Code
                }
                (Lexical::Comment, b'/') if *prev == b'*' => Lexical::Code,
                (Lexical::Quoted(q), b) if b == q && *prev != b'\\' => Lexical::Code,
                (l, _) => l,
            };
            // `/*/` opens a comment without closing it.
            *prev = if *lexical == Lexical::Comment && b == b'*' && *prev == b'/' {
                0
            } else {
                b
            };
        });
        self.bytes = self.bytes.saturating_add(text.len() as u64);
    }

    /// The text is complete.
    pub(super) fn end(mut self, c: &mut Counts) {
        self.naive.end();
        self.read.end();
        let (n, r) = (&self.naive, &self.read);
        c.selectors = c.selectors.saturating_add(n.selectors.max(r.selectors));
        c.declarations = c
            .declarations
            .saturating_add(n.declarations.max(r.declarations));
        c.rule_declarations = c
            .rule_declarations
            .saturating_add(n.rule_declarations.max(r.rule_declarations));
        c.style_bytes = c.style_bytes.saturating_add(self.bytes);
        c.css_rows = c.css_rows.saturating_add(self.cost.rows);
        c.css_cols = c.css_cols.saturating_add(self.cost.cols);
        c.css_scan = c.css_scan.saturating_add(self.cost.total(self.bytes));
    }
}

/// A `style` attribute's declarations (decoded; a `DeclarationTokenizer` over its value).
pub(super) fn style_attribute(v: &[u8], c: &mut Counts) {
    let mut cost = Cost::default();
    let mut colons = 0u64;
    cost.walk(v, 0, |_, b| colons += u64::from(b == b':'));
    c.declarations = c.declarations.saturating_add(colons);
    c.style_bytes = c.style_bytes.saturating_add(v.len() as u64);
    c.css_rows = c.css_rows.saturating_add(cost.rows);
    c.css_cols = c.css_cols.saturating_add(cost.cols);
    c.css_scan = c.css_scan.saturating_add(cost.total(v.len() as u64));
}

/// How many `url(`s (any case) `v` holds.
pub(super) fn urls(v: &[u8]) -> u64 {
    let mut n = 0;
    let mut at = 0;
    while let Some(i) = memchr::memchr(b'(', &v[at..]) {
        let end = at + i;
        if end >= 3 && v[end - 3..end].eq_ignore_ascii_case(b"url") {
            n += 1;
        }
        at = end + 1;
    }
    n
}

/// The character at `t[i]` and its length, if `t[i]` starts one.
fn char_at(t: &[u8], i: usize) -> Option<(char, usize)> {
    let len = match t[i] {
        0..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => return None,
    };
    let s = std::str::from_utf8(t.get(i..i + len)?).ok()?;
    s.chars().next().map(|c| (c, len))
}

/// simplecss's `is_name_start` (its non-ASCII is past U+00ED; it reads no escapes).
fn name_start(c: char) -> bool {
    c == '_' || c.is_ascii_alphabetic() || c as u32 > 237
}

fn name_char(c: char) -> bool {
    name_start(c) || c.is_ascii_digit() || c == '-'
}

/// simplecss's `consume_ident` from `i`: `Ok(end)`, or `Err(at)` where it stopped (after a
/// leading `-` it consumed); the error's offset is `i`.
fn ident(t: &[u8], i: usize) -> Result<usize, usize> {
    let mut j = i;
    if t.get(j) == Some(&b'-') {
        j += 1;
    }
    if j < t.len() {
        match char_at(t, j) {
            Some((c, len)) if name_start(c) => j += len,
            _ => return Err(j),
        }
    }
    while j < t.len() {
        match char_at(t, j) {
            Some((c, len)) if name_char(c) => j += len,
            _ => break,
        }
    }
    if j == i { Err(j) } else { Ok(j) }
}

fn digits(t: &[u8], mut j: usize) -> usize {
    while t.get(j).is_some_and(u8::is_ascii_digit) {
        j += 1;
    }
    j
}

/// The value term at `t[i]` as simplecss's `consume_term` reads it: where it ends, and the
/// offset of its error if it ends in one. A byte that starts no number, `#` or identifier is
/// one byte (`end == i`: the caller steps over it).
fn term(t: &[u8], i: usize) -> (usize, Option<usize>) {
    match t[i] {
        b'#' => match ident(t, i + 1) {
            Ok(end) => (end, None),
            Err(mut j) => {
                while t.get(j).is_some_and(u8::is_ascii_hexdigit) {
                    j += 1;
                }
                (j, Some(i + 1))
            }
        },
        b'+' | b'-' | b'.' | b'0'..=b'9' => {
            let mut j = digits(t, i + 1);
            if t.get(j) == Some(&b'.') {
                j = digits(t, j + 1);
            }
            if t.get(j) == Some(&b'%') {
                return (j + 1, None);
            }
            match ident(t, j) {
                Ok(end) => (end, None),
                Err(at) => (at, Some(j)),
            }
        }
        _ => match char_at(t, i) {
            Some((c, _)) if name_start(c) => (ident(t, i).unwrap_or(i), None),
            _ => (i, None),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::term;

    /// The errors simplecss meets in a value, by offset.
    fn errors(v: &str) -> Vec<usize> {
        let t = v.as_bytes();
        let (mut i, mut out) = (0, Vec::new());
        while i < t.len() {
            let (end, e) = term(t, i);
            out.extend(e);
            i = if end > i { end } else { i + 1 };
        }
        out
    }

    #[test]
    fn function_bodies_and_named_at_rules_cost_nothing() {
        let cost = |v: &str| {
            let mut c = super::Cost::default();
            c.walk(v.as_bytes(), 0, |_, _| {});
            c.rows
        };
        assert_eq!(cost("rgba(0,0,0,.5) url(1 1 1) @media x"), 0);
        // Each bare `@` is an error just after it (offsets 1, 2, 3).
        assert_eq!(cost("@@@"), 1 + 2 + 3);
        // A body that a `;`, a quote, a `/` or a brace cuts before its `)` is read term by term.
        assert_eq!(cost("a(1;1 "), 3 + 5);
        assert_eq!(cost("a(1 'x' 1)"), 3 + 9);
        assert_eq!(cost("/*a(*/1 1"), 7 + 9);
        assert_eq!(cost("'a(' 1 1"), 6 + 8);
        // No `)` at all: nothing is skipped (and the body is looked at once).
        assert_eq!(cost("a(1 1"), 3 + 5);
    }

    #[test]
    fn a_line_break_shortens_the_column_walk() {
        let mut c = super::Cost::default();
        c.walk(b"x\n  1 ", 0, |_, _| {});
        assert_eq!((c.rows, c.cols), (5, 3));
    }

    #[test]
    fn terms_err_where_simplecss_does() {
        assert_eq!(errors("1 1,1"), [1, 3, 5]);
        assert_eq!(errors("1-1-1"), [1, 3, 5]);
        assert_eq!(errors("1.5.5"), [3, 5]);
        assert_eq!(errors("#0#0"), [1, 3]);
        assert_eq!(errors("#0a- 1"), [1, 4, 6]);
        assert_eq!(
            errors("#fff 0.5px 10% stroke-width -webkit-x"),
            Vec::<usize>::new()
        );
        assert_eq!(errors("#231f20 10"), [1, 10]);
    }
}
