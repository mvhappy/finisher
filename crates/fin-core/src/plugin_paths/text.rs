//! A path inside longer text, as a plugin reads it (#545; design judge 2026-11-24, the #439
//! leak-2 rule): `import /Users/x/a.mov` reads `import a.mov`. Best effort, in two passes:
//!
//! 1. **Known roots** (home, temp, server data: [`Roots`]), exact. An occurrence of a root in
//!    any spelling the server log scrub knows (`rootStripper` in finisherd's `plugins/scrub.ts`:
//!    native, `/`-separated, Windows verbatim `\\?\`, JSON-escaped once and twice, `file:` URL,
//!    case-folded on Windows) with its tail becomes the file name of the whole run. A root with
//!    spaces matches whole; one that starts mid-word (`/x` in `a/x/b`) or ends inside a longer
//!    name (`/Users/x` in `/Users/xavier`) does not.
//! 2. **Shape scan** for paths under unknown roots, conservative: only a token at the start of
//!    the text or after whitespace, a quote, an opening bracket, `=` or `,`, that is a POSIX
//!    path of two or more parts, `~/…`, `C:\…` or `C:/…`, UNC `\\srv\share…`, a `file:` URL or
//!    a relative run whose `..` escapes. `/cut`, `and/or`, `16:9` and web URLs are kept.
//!
//! A run ends at whitespace or a closing delimiter (quotes, a backtick, `)]}>`, `,;`), and short
//! of a `\` that escapes a quote (`\"` in JSON text, a `\\` taken as a pair); trailing sentence
//! punctuation (`.:!?`) and `\`s stay outside it. The name is [`redacted_path`]'s name rule
//! (`super::file_name`), never holding a separator, so the output is idempotent and holds no
//! known root outside a word.
//!
//! [`redacted_path`]: super::redacted_path

use std::borrow::Cow;
use std::fmt::Write as _;

use super::{escapes, file_name};

/// The host folders whose every spelling [`redact_text`] takes out of a text.
#[derive(Clone, Debug, Default)]
pub struct Roots {
    /// Each root's spellings, longest first.
    forms: Vec<String>,
    /// Matched case-insensitively (Windows).
    fold: bool,
}

impl Roots {
    /// `roots` (absolute folders; others are skipped), case-folded on Windows only.
    pub fn new<S: AsRef<str>>(roots: impl IntoIterator<Item = S>) -> Self {
        Self::with_case_folding(roots, cfg!(windows))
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
        Self { forms, fold }
    }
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
    out.push(format!("file://{sep}{slash}"));
    out.push(file_url(r));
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
    match shape_scan(&known) {
        Cow::Owned(s) => Cow::Owned(s),
        Cow::Borrowed(_) => known,
    }
}

/// Characters a run never crosses: closing delimiters.
fn closes(c: char) -> bool {
    matches!(c, '"' | '\'' | '`' | ')' | ']' | '}' | '>' | ',' | ';')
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

/// `run` without its trailing sentence punctuation and `\`s (a `..` segment's dots are kept),
/// never shorter than `min` bytes.
fn trim_run(run: &str, min: usize) -> &str {
    let mut end = run.len();
    while end > min {
        let r = &run[..end];
        let dots = r == ".." || r.ends_with("/..") || r.ends_with("\\..");
        match r.as_bytes()[end - 1] {
            b'\\' | b':' | b'!' | b'?' => end -= 1,
            b'.' if !dots => end -= 1,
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
    let mut h = hay.char_indices();
    for f in form.chars() {
        let (_, c) = h.next()?;
        if c != f && !c.to_lowercase().eq(f.to_lowercase()) {
            return None;
        }
    }
    Some(h.next().map_or(hay.len(), |(i, _)| i))
}

/// Pass 1: each known root's spelling, with its tail, as its file name.
fn strip_roots<'a>(text: &'a str, roots: &Roots) -> Cow<'a, str> {
    if roots.forms.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::new();
    let mut copied = 0;
    let mut i = 0;
    let mut prev: Option<char> = None;
    while i < text.len() {
        let rest = &text[i..];
        let found = if prev.is_some_and(joins) {
            None
        } else {
            roots.forms.iter().find_map(|form| {
                let n = prefix_len(rest, form, roots.fold)?;
                let run = trim_run(&rest[..run_end(rest, n).max(n)], n);
                // The tail goes on below the root, never on into a longer name.
                matches!(run.as_bytes().get(n), None | Some(b'/' | b'\\')).then_some(run.len())
            })
        };
        if let Some(len) = found {
            out.push_str(&text[copied..i]);
            out.push_str(file_name(&rest[..len]));
            i += len;
            copied = i;
            prev = text[..i].chars().next_back();
            continue;
        }
        let c = rest.chars().next().unwrap_or_default();
        prev = Some(c);
        i += c.len_utf8();
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// Characters after which the shape scan reads a token.
fn opens(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '(' | '[' | '{' | '<' | '=' | ',')
}

/// Whether `tok` has the shape of a path outside the project (see the module docs).
fn path_shaped(tok: &str) -> bool {
    let b = tok.as_bytes();
    let parts = |t: &str, seps: &[char]| t.split(seps).filter(|s| !s.is_empty()).count();
    match b {
        [b'~', b'/' | b'\\', ..] => true,
        [d, b':', b'/' | b'\\', ..] if d.is_ascii_alphabetic() => true,
        [b'\\', b'\\', ..] => parts(tok, &['\\', '/']) >= 2,
        [b'/', ..] => parts(tok, &['/']) >= 2,
        _ if tok
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("file:")) =>
        {
            true
        }
        _ => tok.contains(['/', '\\']) && escapes(tok),
    }
}

/// Pass 2: each path-shaped token as its file name; a token whose name is empty is kept.
fn shape_scan(text: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut copied = 0;
    let mut i = 0;
    let mut at_start = true;
    while i < text.len() {
        if at_start {
            let tok = trim_run(&text[i..run_end(text, i)], 0);
            if path_shaped(tok) {
                let name = file_name(tok);
                if !name.is_empty() {
                    out.push_str(&text[copied..i]);
                    out.push_str(name);
                    i += tok.len();
                    copied = i;
                    at_start = false;
                    continue;
                }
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
