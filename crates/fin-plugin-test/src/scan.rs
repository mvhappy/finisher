//! What must never be in a plugin's logs (spec §11) or in agent-facing content (8J Task 15;
//! fc §6.3 M2): a path or a secret.
//!
//! - [`has_path`] matches `apps/finisherd/src/plugins/scrub.ts`'s `PATH_LIKE` (for log scanning:
//!   two-part POSIX paths, `file://` URLs, drive paths, verbatim `\\?\` and UNC paths after a
//!   boundary character).
//! - [`has_data_path`] matches `apps/finisherd/src/plugins/scrub.ts`'s `stripDataPaths` (the
//!   strictest M2 scrubber: delimited path runs, `file://` URLs, and `DATA_PATH` — single-part
//!   POSIX paths, drive-relative paths like `C:x`, and paths after any non-part separator such as
//!   `;`, `|`, `{`, `→`, while keeping relative paths like `a/b`, `./c`, `~/d` and non-`file:`
//!   `scheme://` URLs).

/// Characters a path part holds: the host's `[\p{L}\p{N}\p{M}_.@~+-]` (every Unicode letter,
/// number and mark, as the JavaScript `u` regexes of `scrub.ts` read them).
fn part_char(c: char) -> bool {
    use regex_automata::meta::Regex;
    use std::sync::OnceLock;
    static PART: OnceLock<Regex> = OnceLock::new();
    let re = PART.get_or_init(|| {
        Regex::new(r"\A[\p{L}\p{N}\p{M}_.@~+\-]\z").expect("the part class compiles")
    });
    let mut buf = [0u8; 4];
    re.is_match(c.encode_utf8(&mut buf).as_bytes())
}

fn lead(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | '(' | '=' | ':' | ',' | '`' | '[')
}

/// `file://…` (case-insensitive).
fn file_url_at(s: &[char]) -> bool {
    const PREFIX: &[char] = &['f', 'i', 'l', 'e', ':', '/', '/'];
    s.len() >= PREFIX.len()
        && s[..PREFIX.len()]
            .iter()
            .zip(PREFIX)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
}

/// `file:/` (case-insensitive), as `DELIMITED`'s `PATH_START` recognises it.
fn file_scheme_slash_at(s: &[char]) -> bool {
    const PREFIX: &[char] = &['f', 'i', 'l', 'e', ':', '/'];
    s.len() >= PREFIX.len()
        && s[..PREFIX.len()]
            .iter()
            .zip(PREFIX)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
}

/// `\\?\…` verbatim Windows path.
fn verbatim_at(s: &[char]) -> bool {
    s.len() >= 4 && s[0] == '\\' && s[1] == '\\' && s[2] == '?' && s[3] == '\\'
}

/// `/a/…`: a part, then at least one more `/`.
fn posix_at(s: &[char]) -> bool {
    if s.first() != Some(&'/') {
        return false;
    }
    let part = s[1..].iter().take_while(|c| part_char(**c)).count();
    part > 0 && s.get(1 + part) == Some(&'/')
}

/// `C:\` or `C:/`.
fn drive_at(s: &[char]) -> bool {
    s.len() >= 3 && s[0].is_ascii_alphabetic() && s[1] == ':' && matches!(s[2], '\\' | '/')
}

/// `\\server\`.
fn unc_at(s: &[char]) -> bool {
    if s.len() < 3 || s[0] != '\\' || s[1] != '\\' {
        return false;
    }
    let host = s[2..]
        .iter()
        .take_while(|c| c.is_alphanumeric() || matches!(**c, '_' | '.' | '$' | '-'))
        .count();
    host > 0 && s.get(2 + host) == Some(&'\\')
}

/// Whether `text` holds a path as the host's log scrubber (`PATH_LIKE`) sees one.
pub fn has_path(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len()).any(|i| {
        (i == 0 || lead(chars[i - 1]))
            && (file_url_at(&chars[i..])
                || posix_at(&chars[i..])
                || drive_at(&chars[i..])
                || verbatim_at(&chars[i..])
                || unc_at(&chars[i..]))
    })
}

/// Matches `GLUED` (`(?![\\/\w])`) from `apps/finisherd/src/plugins/scrub.ts`.
fn glued(chars: &[char], after: usize) -> bool {
    chars
        .get(after)
        .is_some_and(|c| *c == '\\' || *c == '/' || c.is_ascii_alphanumeric() || *c == '_')
}

/// Matches `PATH_START` (`(?:file:/|[A-Za-z]:[\\/]|\/|\\(?!["']))`), returning its char length.
fn delimited_path_start(s: &[char]) -> Option<usize> {
    if file_scheme_slash_at(s) {
        Some(6)
    } else if drive_at(s) {
        Some(3)
    } else if s.first() == Some(&'/')
        || (s.first() == Some(&'\\') && !matches!(s.get(1), Some('"' | '\'')))
    {
        Some(1)
    } else {
        None
    }
}

/// Matches `DELIMITED` (`stripDelimitedPaths` in `apps/finisherd/src/plugins/scrub.ts`).
fn has_delimited_path(chars: &[char]) -> bool {
    for i in 0..chars.len() {
        // 1. JSON-escaped quotes: `\"(file:/|[A-Za-z]:(\\|/)|/|\\)(?:[^"\\\n]|\\)*\"`
        if chars[i] == '\\' && chars.get(i + 1) == Some(&'"') {
            let s = &chars[i + 2..];
            let start = if file_scheme_slash_at(s) {
                Some(6)
            } else if s.len() >= 4
                && s[0].is_ascii_alphabetic()
                && s[1] == ':'
                && s[2] == '\\'
                && s[3] == '\\'
            {
                Some(4)
            } else if s.len() >= 3 && s[0].is_ascii_alphabetic() && s[1] == ':' && s[2] == '/' {
                Some(3)
            } else if s.first() == Some(&'/') {
                Some(1)
            } else if s.len() >= 2 && s[0] == '\\' && s[1] == '\\' {
                Some(2)
            } else {
                None
            };
            if let Some(len) = start {
                let mut k = i + 2 + len;
                while k < chars.len() {
                    if chars[k] == '\\' && chars.get(k + 1) == Some(&'"') {
                        if !glued(chars, k + 2) {
                            return true;
                        }
                        break;
                    } else if chars[k] == '\\' && chars.get(k + 1) == Some(&'\\') {
                        k += 2;
                    } else if matches!(chars[k], '"' | '\\' | '\n') {
                        break;
                    } else {
                        k += 1;
                    }
                }
            }
        }

        // 2. Bracketed runs: `(...)`, `<...>`, `[...]`, `{...}` (with one nested pair).
        for (open, close) in [('(', ')'), ('<', '>'), ('[', ']'), ('{', '}')] {
            if chars[i] != open {
                continue;
            }
            let Some(len) = delimited_path_start(&chars[i + 1..]) else {
                continue;
            };
            let mut k = i + 1 + len;
            while k < chars.len() {
                if chars[k] == close {
                    if !glued(chars, k + 1) {
                        return true;
                    }
                    break;
                } else if chars[k] == '\n' {
                    break;
                } else if chars[k] == open {
                    k += 1;
                    while k < chars.len()
                        && chars[k] != open
                        && chars[k] != close
                        && chars[k] != '\n'
                    {
                        k += 1;
                    }
                    if chars.get(k) == Some(&close) {
                        k += 1;
                    } else {
                        break;
                    }
                } else {
                    k += 1;
                }
            }
        }

        // 3. Quoted runs: `"..."`, `'...'`, `` `...` `` (not an escaped opener).
        for q in ['"', '\'', '`'] {
            if chars[i] != q || (i > 0 && chars[i - 1] == '\\') {
                continue;
            }
            let Some(len) = delimited_path_start(&chars[i + 1..]) else {
                continue;
            };
            let mut k = i + 1 + len;
            while k < chars.len() {
                if chars[k] == q {
                    if !glued(chars, k + 1) {
                        return true;
                    }
                    break;
                } else if chars[k] == '\n' {
                    break;
                } else if chars[k] == '\\' {
                    if chars.get(k + 1) == Some(&'\\') {
                        k += 2;
                    } else if chars.get(k + 1) == Some(&q) {
                        break;
                    } else {
                        k += 1;
                    }
                } else {
                    k += 1;
                }
            }
        }
    }
    false
}

/// Matches `URL_RUN` (`(?<![\p{L}\p{N}\p{M}_.@~+-])(?!file:)[A-Za-z][A-Za-z0-9+.-]+:\/\/[^\s"'<>]*`).
fn url_run_end(chars: &[char], i: usize) -> Option<usize> {
    if i > 0 && part_char(chars[i - 1]) {
        return None;
    }
    if !chars[i].is_ascii_alphabetic() {
        return None;
    }
    let mut j = i + 1;
    while j < chars.len()
        && (chars[j].is_ascii_alphanumeric() || matches!(chars[j], '+' | '.' | '-'))
    {
        j += 1;
    }
    if j < i + 2 || chars.get(j..j + 3) != Some(&[':', '/', '/']) {
        return None;
    }
    if j - i == 4
        && chars[i..j]
            .iter()
            .zip(['f', 'i', 'l', 'e'])
            .all(|(a, b)| a.to_ascii_lowercase() == b)
    {
        return None;
    }
    let mut end = j + 3;
    while end < chars.len()
        && !chars[end].is_whitespace()
        && !matches!(chars[end], '"' | '\'' | '<' | '>')
    {
        end += 1;
    }
    Some(end)
}

/// Matches `DATA_PATH` (`(?<![\p{L}\p{N}\p{M}_.@~+\-\/\\])(?:[\/\\]|[A-Za-z]:)[^\s"',;)\]]+`).
fn data_path_at(chars: &[char], i: usize) -> bool {
    if i > 0 && (part_char(chars[i - 1]) || matches!(chars[i - 1], '/' | '\\')) {
        return false;
    }
    let body = |c: &char| !c.is_whitespace() && !matches!(*c, '"' | '\'' | ',' | ';' | ')' | ']');
    if matches!(chars[i], '/' | '\\') {
        chars.get(i + 1).is_some_and(body)
    } else if chars[i].is_ascii_alphabetic() && chars.get(i + 1) == Some(&':') {
        chars.get(i + 2).is_some_and(body)
    } else {
        false
    }
}

/// Matches `PATH_MORE` (`<path>` then `MORE`: `[ \t][^\s"',;)\]\/\\]*[\/\\][^\s"',;)\]]*`): the
/// host folds the words of a path after a `<path>` into it, so `<path> a/b` is a path.
fn path_more_at(chars: &[char], i: usize) -> bool {
    const TAG: &[char] = &['<', 'p', 'a', 't', 'h', '>'];
    if chars.get(i..i + TAG.len()) != Some(TAG) {
        return false;
    }
    let mut k = i + TAG.len();
    if !matches!(chars.get(k), Some(' ' | '\t')) {
        return false;
    }
    k += 1;
    let stop = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | ']');
    while let Some(&c) = chars.get(k) {
        if matches!(c, '/' | '\\') {
            return true;
        }
        if stop(c) {
            return false;
        }
        k += 1;
    }
    false
}

/// Whether `text` holds a path as the host's M2 data scrubber (`stripDataPaths` in
/// `apps/finisherd/src/plugins/scrub.ts`) sees one.
pub fn has_data_path(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    if has_delimited_path(&chars) {
        return true;
    }
    let mut i = 0;
    while i < chars.len() {
        if let Some(end) = url_run_end(&chars, i) {
            i = end;
            continue;
        }
        if data_path_at(&chars, i)
            || path_more_at(&chars, i)
            || ((i == 0 || lead(chars[i - 1])) && file_url_at(&chars[i..]))
        {
            return true;
        }
        i += 1;
    }
    false
}

/// `text` with each of `roots` (the run's folders and programs), then every other path the
/// host's scrubber sees, replaced by `<path>`: a finding's text names no path (a spawn error
/// carries the program's; spec §11).
pub fn scrub(text: &str, roots: &[String]) -> String {
    let mut t = text.to_owned();
    for r in roots.iter().filter(|r| r.len() > 1) {
        t = t.replace(r.as_str(), "<path>");
    }
    let chars: Vec<char> = t.chars().collect();
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    while i < chars.len() {
        let rest = &chars[i..];
        if (i == 0 || lead(chars[i - 1]))
            && (file_url_at(rest)
                || posix_at(rest)
                || drive_at(rest)
                || verbatim_at(rest)
                || unc_at(rest))
        {
            out.push_str("<path>");
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !matches!(chars[i], '"' | '\'' | ')' | ',')
            {
                i += 1;
            }
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Why `text` must not be logged: `path` or `secret` (one of `secrets` appears in it).
pub fn leak(text: &str, secrets: &[String], paths: &[String]) -> Option<&'static str> {
    if secrets
        .iter()
        .any(|s| !s.is_empty() && text.contains(s.as_str()))
    {
        return Some("secret");
    }
    if has_path(text)
        || paths
            .iter()
            .any(|p| !p.is_empty() && text.contains(p.as_str()))
    {
        return Some("path");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn posix(parts: &[&str]) -> String {
        format!("/{}", parts.join("/"))
    }

    fn win_drive(letter: char, parts: &[&str]) -> String {
        format!("{letter}:\\{}", parts.join("\\"))
    }

    #[test]
    fn paths_as_the_host_scrubs_them() {
        for p in [
            posix(&["srv", "proj", "file.txt"]),
            format!("open {} failed", posix(&["var", "lib", "x"])),
            format!("at ({}:3:1)", posix(&["srv", "app", "main.mjs"])),
            format!("path={}", posix(&["tmp", "a"])),
            win_drive('C', &["Proj", "x"]),
            format!("D:/{}", "data"),
            format!("\\\\{}\\{}", "server", "share"),
        ] {
            assert!(has_path(&p), "{p}");
        }
        for p in [
            "trim-silence: 4 items".to_owned(),
            "https://api.example.org/about".to_owned(),
            "a/b/c".to_owned(),
            posix(&["single"]),
            "ratio 1/2/3".to_owned(),
        ] {
            assert!(!has_path(&p), "{p}");
        }
    }

    #[test]
    fn data_paths_match_host_m2_scrubber() {
        let srv_x = posix(&["srv", "x"]);
        let single_private = posix(&["private"]);
        for p in [
            format!("Read {single_private}."),
            posix(&["srv"]),
            format!("a;{srv_x}"),
            format!("{{{srv_x}}}"),
            format!("<{srv_x}>"),
            format!("a|{srv_x}"),
            format!("a\u{2192}{srv_x}"),
            format!("a\u{200B}{srv_x}"),
            format!("C:secret\\{}", "x"),
            posix(&["srv", "My Project", "cut.mov"]),
            format!("{}://{}{}", "file", "", posix(&["opt", "data.txt"])),
            format!("\\\\?\\{}", win_drive('C', &["Proj", "a.mov"])),
            format!("\\\\{}\\{}\\{}", "server", "share", "a.mov"),
            "\"/\"".to_owned(),
            format!("({single_private})"),
            format!("\\\"{}\\\"", posix(&["srv", "a"])),
        ] {
            assert!(has_data_path(&p), "expected data path in: {p}");
        }
        for ok in [
            "plain words",
            "https://example.com/a/b",
            "See http://example.org/docs/guide for details.",
            "a/b ./c ~/d 10:30",
            "at 00:01:02 track v1, 3/4 done",
            "trim-silence: 4 items",
            "Inspect the timeline with `fin view` before cutting.",
            "note: keep transitions crisp",
        ] {
            assert!(!has_data_path(ok), "unexpected data path in: {ok}");
        }
    }

    /// The table `apps/finisherd/test/plugins-m2-parity.test.ts` runs against the host too.
    #[test]
    fn m2_parity_table() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../tests/data/m2-parity.json")).expect("table");
        let cases = table["cases"].as_array().expect("cases");
        assert!(!cases.is_empty());
        for case in cases {
            let text = case["text"].as_str().expect("text");
            let path = case["path"].as_bool().expect("path");
            assert_eq!(has_data_path(text), path, "{text:?}");
        }
    }

    #[test]
    fn secrets_and_known_dirs() {
        let secrets = ["s3cr3t".to_owned()];
        let paths = ["plugin-tmp-xyz".to_owned()];
        assert_eq!(leak("cookie s3cr3t", &secrets, &paths), Some("secret"));
        assert_eq!(leak("in plugin-tmp-xyz", &secrets, &paths), Some("path"));
        assert_eq!(leak("all fine", &secrets, &paths), None);
    }

    #[test]
    fn scrub_replaces_roots_then_any_path() {
        let roots = ["/opt/My Plugins".to_owned()];
        assert_eq!(
            scrub("/opt/My Plugins/node does not start: gone", &roots),
            "<path>/node does not start: gone"
        );
        assert_eq!(
            scrub("spawn /tmp/x/node failed (os error 2)", &[]),
            "spawn <path> failed (os error 2)"
        );
        assert_eq!(scrub(r"open C:\Users\a\b.txt", &[]), "open <path>");
        assert_eq!(
            scrub("see https://h/p and a/b", &[]),
            "see https://h/p and a/b"
        );
        assert!(!has_path(&scrub("x=/a/b,y='/c/d'", &[])));
    }
}
