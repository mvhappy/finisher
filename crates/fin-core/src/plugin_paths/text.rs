//! A path inside longer text, as a plugin reads it (#545; design judge 2026-11-24, the #439
//! leak-2 rule): `import /Users/x/a.mov` reads `import a.mov`. Best effort, in two passes:
//!
//! 1. **Known roots** (home, temp, server data: [`Roots`]), exact. An occurrence of a root in
//!    any spelling the server log scrub knows (`rootStripper` in finisherd's `plugins/scrub.ts`:
//!    native, `/`-separated, Windows verbatim `\\?\`, JSON-escaped once and twice, `file:` URL)
//!    or with its slashes JSON-escaped (`\/Users\/x`), case-folded on Windows and macOS, with its
//!    tail becomes the file name of the whole run. A root with spaces matches whole; one that
//!    starts mid-word (`/x` in `a/x/b`) or ends inside a longer name (`/Users/x` in
//!    `/Users/xavier`) does not.
//! 2. **Shape scan** ([`shape`]) for paths under unknown roots, conservative: only a token at the
//!    start of the text or after whitespace, a quote, an opening bracket, `=`, `,`, `;`, `|` or
//!    `&`, that is a POSIX path of two or more parts, `~/…`, `C:\…` or `C:/…`, one starting with
//!    `\` of two or more parts (UNC `\\srv\share…`, `\Users\x`, JSON's `\/opt\/x`), a `file:`
//!    URL or a relative run (no URL) whose `..` escapes. `/cut`, `and/or`, `16:9` and web URLs
//!    are kept.
//!
//! A run ends at whitespace or a closing delimiter (quotes, typographic ones too, a backtick,
//! `)]}>`, `,;`), and short of a `\` that escapes a quote (`\"` in JSON text, a `\\` taken as a
//! pair); trailing sentence punctuation (`.:!?`) and `\`s stay outside it. `|` and `&` open a
//! token but never end a run (#711): `a;/opt/x/a.mov|/opt/y/b.mov` reads `a;b.mov`, text lost
//! and nothing leaked, where ending it would keep a folder name's tail (`/opt/R&D/a.mov`). The
//! name is [`redacted_path`]'s name rule (`super::file_name`), never holding a separator, so the output
//! holds no known root outside a word and redacting twice is redacting once (but for a name that
//! itself holds a token, `/opt/a(file:b`).
//!
//! Both passes are linear in the text (a payload is redacted on finisherd's main thread before
//! its size cap is checked): a run is judged once, whatever number of tokens start inside it.
//!
//! [`redacted_path`]: super::redacted_path

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Range;

use super::file_name;

mod shape;
#[cfg(test)]
mod tests;

/// The host folders whose every spelling [`redact_text`] takes out of a text.
#[derive(Clone, Debug, Default)]
pub struct Roots {
    /// Each root's spellings, longest first.
    forms: Vec<String>,
    /// Matched case-insensitively (Windows, macOS).
    fold: bool,
    /// The spellings (indices into `forms`, longest first) by their first two bytes,
    /// ASCII-lowercased when folding ([`pair`]).
    by_pair: BTreeMap<usize, Vec<usize>>,
    /// A bit per pair in `by_pair`, so most places are refused before any lookup.
    pairs: Vec<u64>,
}

impl Roots {
    /// `roots` (absolute folders; others are skipped), case-folded where the default file
    /// system is case-insensitive (Windows, macOS).
    pub fn new<S: AsRef<str>>(roots: impl IntoIterator<Item = S>) -> Self {
        Self::with_case_folding(roots, cfg!(any(windows, target_os = "macos")))
    }

    /// `roots`, matched case-insensitively when `fold`.
    pub fn with_case_folding<S: AsRef<str>>(
        roots: impl IntoIterator<Item = S>,
        fold: bool,
    ) -> Self {
        let mut forms: Vec<String> = Vec::new();
        for r in roots {
            let r = r.as_ref().trim_end_matches(['/', '\\']);
            if r.len() < 2 || !super::host_absolute(r) || is_drive(r) {
                continue;
            }
            forms.extend(spellings(r));
        }
        forms.retain(|f| f.len() >= 2);
        forms.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        forms.dedup();
        let mut by_pair = BTreeMap::<usize, Vec<usize>>::new();
        let mut pairs = vec![0u64; 1024];
        for (k, f) in forms.iter().enumerate() {
            let (b0, b1) = (f.as_bytes()[0], f.as_bytes()[1]);
            // Every spelling starts with `/`, `\` or an ASCII letter; a folded non-ASCII
            // letter after it may be spelled with other bytes, so it takes any second byte.
            let seconds = if fold && !b1.is_ascii() {
                0..=255
            } else {
                b1..=b1
            };
            for b1 in seconds {
                let bit = pair(b0, b1, fold);
                by_pair.entry(bit).or_default().push(k);
                pairs[bit / 64] |= 1 << (bit % 64);
            }
        }
        Self {
            forms,
            fold,
            by_pair,
            pairs,
        }
    }

    /// Whether `s` names one of the roots itself, in any spelling [`redact_text`] knows: the
    /// spelling followed by nothing that names a file below it (separators, `.` and `..`
    /// segments, a `file:` URL's query or fragment), compared case-insensitively when folding;
    /// what [`redact_text`] reads as [`FOLDER`] (#545 Q2).
    pub fn is_root(&self, s: &str) -> bool {
        self.forms.iter().any(|f| {
            let Some(n) = prefix_len(s, f, self.fold) else {
                return false;
            };
            let below = match s.as_bytes().get(n) {
                None | Some(b'/' | b'\\') => true,
                Some(b'?' | b'#') => is_url_form(f),
                _ => false,
            };
            below && names_no_file(s, n)
        })
    }

    /// The spellings that may start at the head of `rest`, longest first. When folding, a
    /// non-ASCII char that folds to an ASCII one (KELVIN SIGN to `k`) is keyed as that one, as
    /// [`prefix_len`] compares it (#711).
    fn starting(&self, rest: &str) -> impl Iterator<Item = &str> {
        let mut chars = rest.char_indices();
        let mut key = || match chars.next() {
            None => 0,
            Some((_, c)) if c.is_ascii() => c as u8,
            Some((i, c)) => self
                .fold
                .then(|| folds_to_ascii(c))
                .flatten()
                .unwrap_or(rest.as_bytes()[i]),
        };
        let (b0, b1) = (key(), key());
        let bit = pair(b0, b1, self.fold);
        let some = self
            .pairs
            .get(bit / 64)
            .is_some_and(|w| w & (1 << (bit % 64)) != 0);
        let ks = if some { self.by_pair.get(&bit) } else { None };
        ks.into_iter().flatten().map(|&k| self.forms[k].as_str())
    }
}

/// The ASCII char a non-ASCII `c` lowercases to, when it lowercases to exactly one.
fn folds_to_ascii(c: char) -> Option<u8> {
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(a), None) if a.is_ascii() => Some(a as u8),
        _ => None,
    }
}

/// The key of a spelling's first two bytes, ASCII-lowercased when `fold`.
fn pair(b0: u8, b1: u8, fold: bool) -> usize {
    let key = |b: u8| usize::from(if fold { b.to_ascii_lowercase() } else { b });
    key(b0) << 8 | key(b1)
}

/// `C:` alone: a drive, no folder.
fn is_drive(r: &str) -> bool {
    r.len() == 2 && r.as_bytes()[1] == b':'
}

/// `r`'s spellings, as `rootStripper` (finisherd `plugins/scrub.ts`) builds them.
fn spellings(r: &str) -> Vec<String> {
    let slash = r.replace('\\', "/");
    // A UNC root's verbatim spelling is `\\?\UNC\srv\share`, a drive's `\\?\C:\…`.
    let verbatim = match r.strip_prefix(r"\\") {
        Some(unc) => format!(r"\\?\UNC\{unc}"),
        None => format!(r"\\?\{r}"),
    };
    let esc = |t: &str| t.replace('\\', r"\\");
    let mut out = Vec::new();
    for w in [r.to_owned(), verbatim] {
        out.push(esc(&esc(&w)));
        out.push(esc(&w));
        out.push(w);
    }
    let sep = if slash.starts_with('/') { "" } else { "/" };
    let urls = [format!("file://{sep}{slash}"), file_url(r)];
    // JSON may escape a `/` as `\/`.
    let json = |t: &str| t.replace('/', r"\/");
    out.extend(urls.iter().map(|u| json(u)));
    out.push(json(&slash));
    out.extend(urls);
    out.push(slash);
    out
}

/// `r` as Node's `pathToFileURL(r).href` spells it: percent-encoded, a drive as `file:///C:/…`,
/// a UNC root as `file://srv/share`.
fn file_url(r: &str) -> String {
    let (prefix, path) = match r.strip_prefix(r"\\") {
        Some(unc) => ("file://", unc.replace('\\', "/")),
        None if r.starts_with('/') => ("file://", r.to_owned()),
        None => ("file:///", r.replace('\\', "/")),
    };
    let mut out = String::from(prefix);
    for b in path.bytes() {
        let keep = b.is_ascii_graphic()
            && !matches!(
                b,
                b'"' | b'#' | b'%' | b'<' | b'>' | b'?' | b'`' | b'{' | b'}'
            );
        if keep {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `text` with each path inside it as its file name (see the module docs). Borrowed when no
/// path was found.
pub fn redact_text<'a>(text: &'a str, roots: &Roots) -> Cow<'a, str> {
    let known = strip_roots(text, roots);
    match shape::shape_scan(&known) {
        Cow::Owned(s) => Cow::Owned(s),
        Cow::Borrowed(_) => known,
    }
}

/// Characters a run never crosses: closing delimiters.
fn closes(c: char) -> bool {
    matches!(
        c,
        '"' | '\''
            | '`'
            | ')'
            | ']'
            | '}'
            | '>'
            | ','
            | ';'
            | '“'
            | '”'
            | '‘'
            | '’'
            | '«'
            | '»'
            | '「'
            | '」'
    )
}

/// Characters after which the shape scan reads a token.
fn opens(c: char) -> bool {
    c.is_whitespace() || (closes(c) && !matches!(c, ')' | ']' | '}' | '>')) || opens_in_run(c)
}

/// The openers a run may hold (they close nothing), so a token may start inside a run.
fn opens_in_run(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '<' | '=' | '|' | '&')
}

/// The end of the run starting at `from`: whitespace, a closing delimiter or a `\` escaping a
/// quote ends it; `\\` is a pair.
fn run_end(text: &str, from: usize) -> usize {
    let mut chars = text[from..].char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c.is_whitespace() || closes(c) {
            return from + i;
        }
        if c == '\\' {
            match chars.peek() {
                Some((_, '\\')) => {
                    chars.next();
                }
                Some((_, '"' | '\'')) => return from + i,
                _ => {}
            }
        }
    }
    text.len()
}

/// Trailing sentence punctuation and `\`s, which stay outside a run.
fn trailing(b: u8) -> bool {
    matches!(b, b'\\' | b':' | b'!' | b'?' | b'.')
}

/// `run` without its trailing sentence punctuation and `\`s (a `..` segment's dots are kept),
/// never shorter than `min` bytes.
fn trim_run(run: &str, min: usize) -> &str {
    let mut end = run.len();
    while end > min {
        let r = &run[..end];
        let dots = r == ".." || r.ends_with("/..") || r.ends_with("\\..");
        match r.as_bytes()[end - 1] {
            b'.' if dots => break,
            b if trailing(b) => end -= 1,
            _ => break,
        }
    }
    &run[..end]
}

/// A character that joins a word or path: a root right after it starts mid-word.
fn joins(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | '/' | '\\' | '~' | '%')
}

/// The byte length of `form` at the start of `hay`, compared case-insensitively when `fold`.
fn prefix_len(hay: &str, form: &str, fold: bool) -> Option<usize> {
    if !fold {
        return hay.starts_with(form).then_some(form.len());
    }
    // ASCII against ASCII compares bytes, a mismatch ending it early; else chars, folded.
    let (hb, fb) = (hay.as_bytes(), form.as_bytes());
    let ascii = (0..fb.len()).try_for_each(|k| match hb.get(k) {
        None => Err(true),
        Some(&c) if c.is_ascii() && fb[k].is_ascii() => match c.eq_ignore_ascii_case(&fb[k]) {
            true => Ok(()),
            false => Err(true),
        },
        Some(_) => Err(false),
    });
    match ascii {
        Ok(()) => return Some(form.len()),
        Err(true) => return None,
        Err(false) => {}
    }
    let mut h = hay.char_indices();
    for f in form.chars() {
        let (_, c) = h.next()?;
        let same = if c.is_ascii() && f.is_ascii() {
            c.eq_ignore_ascii_case(&f)
        } else {
            c == f || c.to_lowercase().eq(f.to_lowercase())
        };
        if !same {
            return None;
        }
    }
    Some(h.next().map_or(hay.len(), |(i, _)| i))
}

/// The length of the run a root spelling `n` bytes long starts at the head of `rest`, when the
/// run goes on below the root (or is the root alone), never into a longer name. A refused
/// occurrence costs only the punctuation after it, so no run is rescanned (B1). After a `file:`
/// URL spelling (`url`), a query or fragment (`?`, `#`) goes on below the root too.
fn root_run(rest: &str, n: usize, url: bool) -> Option<usize> {
    let b = rest.as_bytes();
    let below = |c: Option<&u8>| match c {
        None | Some(b'/' | b'\\') => true,
        Some(b'?' | b'#') => url,
        _ => false,
    };
    let to = if below(b.get(n)) {
        rest.len()
    } else {
        // Otherwise only a run trimmed back to the root itself is taken: what follows the root
        // to the run's end must all be trailing punctuation.
        let m = n + b[n..].iter().take_while(|&&c| trailing(c)).count();
        let to = rest[m..].chars().next().map_or(m, |c| m + c.len_utf8());
        if to < rest.len() && run_end(&rest[..to], n) == to {
            return None;
        }
        to
    };
    let run = trim_run(&rest[..run_end(&rest[..to], n).max(n)], n);
    below(run.as_bytes().get(n)).then_some(run.len())
}

/// Whether `form` is a `file:` URL spelling.
fn is_url_form(form: &str) -> bool {
    form.get(..5)
        .is_some_and(|p| p.eq_ignore_ascii_case("file:"))
}

/// What a plugin reads for a known root's `run` whose spelling is `n` bytes long: its file name,
/// or [`FOLDER`] when nothing names a file below the root (owner decision 2026-11-24, #545 Q2),
/// so a root's own folder name (a user or machine name) never reaches a plugin.
fn run_name(run: &str, n: usize) -> &str {
    if names_no_file(run, n) {
        FOLDER
    } else {
        file_name(run)
    }
}

/// Whether nothing in `run` past its root spelling (`n` bytes) names a file.
fn names_no_file(run: &str, n: usize) -> bool {
    // A `file:` URL's query or fragment is no name.
    let tail = run[n..].split(['?', '#']).next().unwrap_or("");
    file_name(tail).is_empty()
}

/// The word a bare known root reads as (owner decision 2026-11-24, #545 Q2).
pub const FOLDER: &str = "<folder>";

/// Pass 1: each known root's spelling, with its tail, as its file name.
fn strip_roots<'a>(text: &'a str, roots: &Roots) -> Cow<'a, str> {
    let spans = root_spans(text, roots);
    if spans.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::new();
    let mut copied = 0;
    for (at, name) in spans {
        out.push_str(&text[copied..at.start]);
        out.push_str(name);
        copied = at.end;
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// Pass 1's runs of `text`: each known root's spelling with its tail, in order and apart, with
/// what a plugin reads for it (its file name, or [`FOLDER`]).
pub(super) fn root_spans<'a>(text: &'a str, roots: &Roots) -> Vec<(Range<usize>, &'a str)> {
    let mut out = Vec::new();
    if roots.forms.is_empty() {
        return out;
    }
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let mut forms = roots.starting(rest).peekable();
        // Only where a spelling may start is one tried, and the char before read.
        let found = if forms.peek().is_none() || text[..i].chars().next_back().is_some_and(joins) {
            None
        } else {
            forms.find_map(|form| {
                let n = prefix_len(rest, form, roots.fold)?;
                Some((n, root_run(rest, n, is_url_form(form))?))
            })
        };
        if let Some((n, len)) = found {
            out.push((i..i + len, run_name(&rest[..len], n)));
            i += len;
            continue;
        }
        i += 1;
        while !text.is_char_boundary(i) {
            i += 1;
        }
    }
    out
}
