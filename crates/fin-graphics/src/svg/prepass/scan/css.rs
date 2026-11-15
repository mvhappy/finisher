//! What simplecss costs on a style text, counted from the bytes (`scan.rs`'s CSS bounds).
//!
//! simplecss builds an error's text position by scanning from the start of its text to the
//! error (`Stream::gen_text_pos_from`), so a text costs, besides its bytes, the offset of each
//! error it meets. The errors counted here, each at its offset in the text:
//! - every `:` (a declaration's value ends in an error) and every `{` (a block's);
//! - **every term of a declaration value that simplecss ends in an error** (6D Task 14
//!   re-review of fd583fd4, S1): a number (`1`, `-1`, `.5`, `1.5`) followed by neither `%` nor an
//!   identifier, and a `#` followed by no identifier (`#0`, `#231f20`), found as simplecss's
//!   `consume_term` finds them, so `1 1 1`, `1,1,1`, `1-1-1`, `1.1.1` and `#0#0` each count one per
//!   term. Identifiers are skipped as simplecss skips them; strings, functions and comments are
//!   not, so their contents count as terms too (an over-count, never an under-count).
//!
//! In a style sheet the terms are counted inside blocks only (selectors are another parser's);
//! a `style` attribute is all declarations.

use super::Counts;

/// One style text being read (a `<style>`'s content, possibly in several parts).
#[derive(Default)]
pub(super) struct Css {
    bytes: u64,
    /// Σ of the errors' offsets.
    scan: u64,
    depth: u64,
    items: u64,
    block: u64,
}

impl Css {
    pub(super) fn sheet() -> Css {
        Css {
            items: 1,
            ..Css::default()
        }
    }

    /// `text` (decoded) as the next part of the style sheet.
    pub(super) fn feed(&mut self, text: &[u8], c: &mut Counts) {
        c.references = c.references.saturating_add(urls(text));
        let base = self.bytes;
        let at = |i: usize| base.saturating_add(i as u64);
        let mut i = 0;
        while i < text.len() {
            match text[i] {
                b':' => {
                    self.scan = self.scan.saturating_add(at(i));
                    if self.depth > 0 {
                        self.block += 1;
                    }
                }
                b',' if self.depth == 0 => self.items += 1,
                b'{' => {
                    self.scan = self.scan.saturating_add(at(i));
                    self.depth += 1;
                }
                b'}' if self.depth > 0 => {
                    self.depth -= 1;
                    if self.depth == 0 {
                        self.close(c);
                    }
                }
                _ if self.depth > 0 => {
                    let (end, error) = term(text, i);
                    if let Some(e) = error {
                        self.scan = self.scan.saturating_add(at(e));
                    }
                    if end > i {
                        i = end;
                        continue;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        self.bytes = self.bytes.saturating_add(text.len() as u64);
    }

    /// A top-level block ends: its selectors get a copy of its declarations each.
    fn close(&mut self, c: &mut Counts) {
        c.selectors = c.selectors.saturating_add(self.items);
        c.declarations = c.declarations.saturating_add(self.block);
        c.rule_declarations = c
            .rule_declarations
            .saturating_add(self.items.saturating_mul(self.block.max(1)));
        (self.items, self.block) = (1, 0);
    }

    /// The text is complete.
    pub(super) fn end(mut self, c: &mut Counts) {
        if self.depth > 0 {
            self.close(c);
        }
        c.style_bytes = c.style_bytes.saturating_add(self.bytes);
        c.css_scan = c
            .css_scan
            .saturating_add(self.scan.saturating_add(self.bytes));
    }
}

/// A `style` attribute's declarations (decoded; a `DeclarationTokenizer` over its value).
pub(super) fn style_attribute(v: &[u8], c: &mut Counts) {
    let mut scan = 0u64;
    let mut i = 0;
    while i < v.len() {
        if v[i] == b':' {
            c.declarations = c.declarations.saturating_add(1);
            scan = scan.saturating_add(i as u64);
        } else {
            let (end, error) = term(v, i);
            if let Some(e) = error {
                scan = scan.saturating_add(e as u64);
            }
            if end > i {
                i = end;
                continue;
            }
        }
        i += 1;
    }
    c.style_bytes = c.style_bytes.saturating_add(v.len() as u64);
    c.css_scan = c
        .css_scan
        .saturating_add(scan.saturating_add(v.len() as u64));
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
