//! #545 (design judge 2026-11-24, the #439 leak-2 rule): a path inside longer text in a
//! plugin-bound hook payload reaches the plugin as its file name. Known roots (home, server
//! data, ...) are matched exactly in every spelling, spaces and all; paths under unknown roots
//! by a conservative shape scan. Prose (`/cut`, `and/or`, `16:9`, web URLs) is kept.

use fin_core::plugin_paths::{Roots, redact_text, redact_value_in};
use serde_json::json;

const ROOTS: [&str; 4] = [
    "/Users/x",
    "/Users/My Name/Library/Application Support/Finisher",
    r"C:\Users\Jo Doe",
    r"\\srv\share\media",
];

fn roots() -> Roots {
    Roots::with_case_folding(ROOTS, false)
}

/// `(text, as the plugin reads it)`.
const ROWS: &[(&str, &str)] = &[
    // Known roots, native spellings; a root with spaces matches whole.
    ("import /Users/x/a.mov", "import a.mov"),
    (
        "open /Users/My Name/Library/Application Support/Finisher/projects/p1 now",
        "open p1 now",
    ),
    (
        r"see C:\Users\Jo Doe\Videos\clip.mov here",
        "see clip.mov here",
    ),
    ("see C:/Users/Jo Doe/Videos/clip.mov", "see clip.mov"),
    (r"from \\srv\share\media\b.mov", "from b.mov"),
    // Windows verbatim spellings.
    (r"at \\?\C:\Users\Jo Doe\a.mov", "at a.mov"),
    (r"at \\?\UNC\srv\share\media\b.mov", "at b.mov"),
    // JSON-escaped once and twice (a hook's context holds JSON in JSON, #496).
    (
        r#"{"dir":"C:\\Users\\Jo Doe\\Videos\\a.mov"}"#,
        r#"{"dir":"a.mov"}"#,
    ),
    (
        r#"{\"dir\":\"C:\\\\Users\\\\Jo Doe\\\\a.mov\"}"#,
        r#"{\"dir\":\"a.mov\"}"#,
    ),
    (
        r#"{\"d\":\"C:\\\\Users\\\\Jo Doe\\\\out\\\\\"}"#,
        r#"{\"d\":\"out\\\\\"}"#,
    ),
    (
        r#"{"dir":"\\\\?\\C:\\Users\\Jo Doe\\a.mov"}"#,
        r#"{"dir":"a.mov"}"#,
    ),
    // `file:` URLs, as written and percent-encoded.
    ("load file:///Users/x/a.mov", "load a.mov"),
    (
        "load file:///Users/My%20Name/Library/Application%20Support/Finisher/p.fin",
        "load p.fin",
    ),
    ("load file:///C:/Users/Jo%20Doe/a.mov", "load a.mov"),
    ("<file:///Users/x/a.mov>", "<a.mov>"),
    // JSON-escaped slashes (`\/`), a known root's and an unknown one's.
    (r"see \/Users\/x\/a.mov", "see a.mov"),
    (r#"{"p":"\/Users\/x\/a.mov"}"#, r#"{"p":"a.mov"}"#),
    (r#"{"p":"\/opt\/media\/a.mov"}"#, r#"{"p":"a.mov"}"#),
    // Trailing sentence punctuation stays outside; closing delimiters end the path.
    ("saved to /Users/x/out.mp4.", "saved to out.mp4."),
    ("is it /Users/x/a.mov?", "is it a.mov?"),
    ("in /Users/x: done!", "in <folder>: done!"),
    ("(/Users/x/a.mov), [/Users/x/b.mov];", "(a.mov), [b.mov];"),
    ("'/Users/x/a.mov' or `/Users/x/b.mov`", "'a.mov' or `b.mov`"),
    // A bare root is a fixed word, never its last segment (owner, #545 Q2).
    ("home is /Users/x", "home is <folder>"),
    ("home is /Users/x/", "home is <folder>"),
    ("home is /Users/x/..", "home is <folder>"),
    (r"home is C:\Users\Jo Doe.", "home is <folder>."),
    (r"see \/Users\/x.", "see <folder>."),
    // A root never starts mid-word, nor ends inside a longer name.
    ("see/Users/x/a.mov", "see/Users/x/a.mov"),
    ("see /Users/xavier/a.mov", "see a.mov"),
    // Unknown roots: the shape scan.
    (
        "copy /opt/media/a.mov to D:\\out\\b.mov",
        "copy a.mov to b.mov",
    ),
    (r"from \\nas\vol\c.mov ok", "from c.mov ok"),
    ("--in=/srv/m/a.mov,x=/srv/m/b.mov", "--in=a.mov,x=b.mov"),
    ("see ~/Movies/a.mov and ~/x", "see a.mov and x"),
    ("see ../../secret/a.mov", "see a.mov"),
    ("load file:///tmp/z.mov", "load z.mov"),
    ("f(/opt/a/b.mov)", "f(b.mov)"),
    // Typographic and other quotes open and close a token.
    ("see “/opt/media/secret/a.mov”", "see “a.mov”"),
    (
        "see ‘/opt/media/a.mov’ and «/opt/m/b.mov»",
        "see ‘a.mov’ and «b.mov»",
    ),
    ("見る「/opt/media/a.mov」", "見る「a.mov」"),
    // A single leading `\` with two or more segments; `;`, `|` and `&` open a token.
    (r"see \Users\x\a.mov", "see a.mov"),
    (r"see \??\D:\x\a.mov", "see a.mov"),
    ("a.mov;/opt/media/b.mov", "a.mov;b.mov"),
    (
        "x|/opt/media/a.mov && y&/opt/media/b.mov",
        "x|a.mov && y&b.mov",
    ),
    // A path inside a URL's query.
    (
        "see https://example.org/p?f=/opt/x/a.mov now",
        "see https://example.org/p?f=a.mov now",
    ),
    // Prose and web URLs are kept.
    ("use /cut and/or 16:9 now", "use /cut and/or 16:9 now"),
    (
        "see https://example.org/a/b now",
        "see https://example.org/a/b now",
    ),
    (
        "Q:what a/../b media/in.mov ../ ..",
        "Q:what a/../b media/in.mov ../ ..",
    ),
];

#[test]
fn paths_in_text_read_as_their_file_names() {
    let roots = roots();
    for (text, want) in ROWS {
        assert_eq!(redact_text(text, &roots), *want, "{text}");
    }
}

/// `|` and `&` open a token inside a run but never end it (#711): a run holding two paths so
/// joined reads as the last one's name, losing text but leaking nothing. Ending the run there
/// would leak instead: a folder name holding `&` (`R&D`) would keep its tail as written.
#[test]
fn a_run_joined_by_a_pipe_or_ampersand_is_one_path() {
    let roots = roots();
    for (text, want) in [
        ("run a;/opt/x/a.mov|/opt/y/b.mov", "run a;b.mov"),
        ("run /opt/x/a.mov&/opt/y/b.mov", "run b.mov"),
        ("cp /opt/R&D/cut.mov .", "cp cut.mov ."),
        ("cp /Users/x/R&D/cut.mov .", "cp cut.mov ."),
    ] {
        assert_eq!(redact_text(text, &roots), want, "{text}");
    }
}

/// A char that folds to an ASCII one at the head of a root's occurrence (KELVIN SIGN for `k`)
/// still finds the root when folding (#711): the root goes whole, spaces and all.
#[test]
fn a_root_spelled_with_a_char_folding_to_ascii_is_found() {
    let roots = Roots::with_case_folding([r"K:\My Media"], true);
    assert_eq!(
        redact_text("see \u{212A}:\\My Media\\a.mov now", &roots),
        "see a.mov now"
    );
    assert_eq!(
        redact_text("see k:/my media/a.mov now", &roots),
        "see a.mov now"
    );
}

#[test]
fn redacting_twice_is_redacting_once() {
    let roots = roots();
    for (text, _) in ROWS {
        let once = redact_text(text, &roots).into_owned();
        assert_eq!(redact_text(&once, &roots), once, "{text}");
    }
}

#[test]
fn no_known_root_is_left() {
    let roots = roots();
    for (text, _) in ROWS.iter().filter(|(t, _)| !t.starts_with("see/")) {
        let out = redact_text(text, &roots);
        for r in ROOTS {
            let slash = r.replace('\\', "/");
            let json_slash = slash.replace('/', r"\/");
            for form in [r.to_owned(), slash, json_slash, r.replace('\\', r"\\")] {
                assert!(!out.contains(&form), "{text} -> {out} holds {form}");
            }
        }
        assert!(!out.contains("Users"), "{text} -> {out}");
    }
}

#[test]
fn a_root_starting_mid_word_is_not_matched() {
    let roots = Roots::with_case_folding(["/x"], false);
    assert_eq!(redact_text("a/x/b", &roots), "a/x/b");
    assert_eq!(redact_text("in /x/b.", &roots), "in b.");
}

#[test]
fn windows_roots_match_case_insensitively_when_folding() {
    let text = r"see c:\users\jo doe\a.mov";
    let folded = Roots::with_case_folding([r"C:\Users\Jo Doe"], true);
    assert_eq!(redact_text(text, &folded), "see a.mov");
    // Without folding only the shape scan sees it, and stops at the space.
    let exact = Roots::with_case_folding([r"C:\Users\Jo Doe"], false);
    assert_eq!(redact_text(text, &exact), r"see jo doe\a.mov");
}

#[test]
fn host_identifiers_in_sentences_are_kept() {
    let ids = [
        "plugin:acme/cut",
        "@acme/vision:faces",
        "ar:x",
        "kind:commands",
        "status.waitingApproval",
        "agent/s1/draft",
        "history list",
        "0:01:02.5",
        "#ff0000",
        "01JD8X7Y2Q3R4S5T6V7W8X9Y0Z",
        "data:image/png;base64,AA/B",
    ];
    let roots = roots();
    for id in ids {
        for text in [format!("run {id} now"), format!("({id}), \"{id}\". x={id}")] {
            assert_eq!(redact_text(&text, &roots), text);
        }
    }
}

#[test]
fn hook_payload_strings_get_the_whole_string_rule_then_the_text_rule() {
    let mut v = json!({
        "whole": "/Users/x/a.mov",
        "prompt": "import /Users/x/a.mov",
        "nested": [{ "c": r"see C:\Users\Jo Doe\b.mov and /opt/c/d.mov" }],
        "url": "https://example.com/x/y.png",
        "n": 1,
    });
    redact_value_in(&mut v, &roots());
    assert_eq!(
        v,
        json!({
            "whole": "a.mov",
            "prompt": "import a.mov",
            "nested": [{ "c": "see b.mov and d.mov" }],
            "url": "y.png",
            "n": 1,
        })
    );
}

#[test]
fn known_roots_fold_case_where_the_file_system_does() {
    let roots = Roots::new(["/Users/My Name"]);
    let out = redact_text("see /users/my name/a.mov", &roots);
    if cfg!(any(windows, target_os = "macos")) {
        assert_eq!(out, "see a.mov");
    } else {
        // Only the shape scan sees it, and stops at the space.
        assert_eq!(out, "see my name/a.mov");
    }
}

/// B1: both passes are linear. Each adversarial text (384 KiB) is redacted well under the bound
/// (about 5 ms in a release build, 30-150 ms in a debug one; retried on a loaded host). Before
/// the fix the shape scan took about 4.4 s on 64 KiB of `(` in a release build, so about 160 s
/// on these.
#[test]
fn adversarial_texts_redact_in_linear_time() {
    const BYTES: usize = 384 * 1024;
    const BOUND: std::time::Duration =
        std::time::Duration::from_millis(if cfg!(debug_assertions) { 3_000 } else { 500 });
    let roots = Roots::with_case_folding(ROOTS, false);
    let folded = Roots::with_case_folding(ROOTS, true);
    let units = [
        // The shape scan: openers that never end a run.
        "(",
        "{",
        "=",
        "<",
        "[",
        "|",
        "(/",
        "(\\/",
        "(./",
        "(a/..",
        "(file:",
        "(file://a:(",
        "(C:/a:(",
        "(~/",
        "(\\",
        "(http://x/../..",
        // The roots pass: a root whose tail check fails, each spelling.
        "(/Users/xx",
        "(/Users/x.",
        "(/Users/x.!",
        "(\\/Users\\/xx",
        "(file:///Users/xx",
        "(C:\\Users\\Jo Doex",
        "(\\\\srv\\share\\mediax",
    ];
    for unit in units {
        let text = unit.repeat(BYTES / unit.len());
        for r in [&roots, &folded] {
            let mut took = std::time::Duration::MAX;
            // Retried on a slow run only (a loaded host).
            for _ in 0..3 {
                if took < BOUND {
                    break;
                }
                let start = std::time::Instant::now();
                let out = redact_text(&text, r);
                took = took.min(start.elapsed());
                assert!(out.len() <= text.len());
            }
            assert!(
                took < BOUND,
                "{unit:?} x {}: {took:?}",
                text.len() / unit.len()
            );
        }
    }
}
