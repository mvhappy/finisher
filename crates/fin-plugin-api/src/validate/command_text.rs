//! Token-checked command metadata (8J Task 13, fc §3.14 and §6.3 M2): what a command's manifest
//! says of itself reaches a terminal (`fin help @<id>`) and a model (an MCP tool's description),
//! so it is checked at validation instead of trusted.
//!
//! - An argument's **property name**, at every nesting level of the schema, is a token:
//!   `[A-Za-z][A-Za-z0-9_]{0,63}` (`propertyName`, at the `properties` object holding it).
//! - The command's `title` and each argument's `description` are message keys of the grammar
//!   `[a-z0-9][a-z0-9._-]{0,127}` (`textKey`; the broader key rule of `messages` runs as well),
//! - and their `en` texts hold no control, bidi, line- or paragraph-separator or tag character
//!   (`textChars`), a title at most [`MAX_TITLE_CHARS`] characters (`titleLength`) and a
//!   description at most [`MAX_DESCRIPTION_BYTES`] bytes (`descriptionLength`). Other locales are
//!   the person's own reading and are not checked; a missing key is `messages`'.
//!
//! The host scrubs the same texts again for a non-human caller (M2), for a manifest an older
//! host accepted.

use std::collections::BTreeMap;

use serde_json::Value;

use super::files::{catalogue_path, is_package_path};
use super::messages::key_ok;
use super::{Invalid, PackageFiles};
use crate::manifest::{CommandContribution, Manifest};

/// A command title's longest `en` text, in characters.
pub const MAX_TITLE_CHARS: usize = 120;
/// An argument description's longest `en` text, in bytes.
pub const MAX_DESCRIPTION_BYTES: usize = 1024;
/// The deepest schema level whose names are checked (the subset's own depth limit is lower).
const MAX_DEPTH: usize = 32;

/// `[A-Za-z][A-Za-z0-9_]{0,63}`.
pub fn property_name_ok(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_alphabetic()
        && b.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'_')
}

/// `[a-z0-9][a-z0-9._-]{0,127}`.
pub fn text_key_ok(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 128
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|&c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-')
        })
}

/// Unicode category `Cf` (format characters) by range, as of Unicode 16, less ZWNJ and ZWJ
/// (U+200C, U+200D: Persian and Indic words and joined emoji need them). The bidi controls,
/// the zero-width ones, the invisible operators and the tag characters are all in it.
const FORMAT: &[(u32, u32)] = &[
    (0x00ad, 0x00ad),
    (0x0600, 0x0605),
    (0x061c, 0x061c),
    (0x06dd, 0x06dd),
    (0x070f, 0x070f),
    (0x0890, 0x0891),
    (0x08e2, 0x08e2),
    (0x180e, 0x180e),
    (0x200b, 0x200b),
    (0x200e, 0x200f),
    (0x202a, 0x202e),
    (0x2060, 0x2064),
    (0x2066, 0x206f),
    (0xfeff, 0xfeff),
    (0xfff9, 0xfffb),
    (0x110bd, 0x110bd),
    (0x110cd, 0x110cd),
    (0x13430, 0x1343f),
    (0x1bca0, 0x1bca3),
    (0x1d173, 0x1d17a),
    (0xe0000, 0xe007f),
];

/// A character no command text holds: a control (`Cc`: C0, DEL, C1), a format character (`Cf`,
/// [`FORMAT`]: the bidi controls, zero-width characters and Unicode tag characters, which spell
/// hidden ASCII), or a line or paragraph separator (`Zl`, `Zp`). The host's M2 scrubber turns
/// the same set into spaces for an agent.
pub fn forbidden_char(c: char) -> bool {
    let u = c as u32;
    c.is_control()
        || matches!(c, '\u{2028}' | '\u{2029}')
        || FORMAT.iter().any(|&(lo, hi)| (lo..=hi).contains(&u))
}

/// Whether every `properties/<name>` segment of the schema pointer `at` names a token: a
/// description under a refused name is skipped (the name is reported once, as `propertyName`),
/// so no path carries the name.
pub(super) fn pointer_clean(at: &str) -> bool {
    let mut segs = at.split('/');
    while let Some(seg) = segs.next() {
        if seg == "properties" && segs.next().is_some_and(|name| !property_name_ok(name)) {
            return false;
        }
    }
    true
}

pub(super) fn check(m: &Manifest, files: &dyn PackageFiles, out: &mut Vec<Invalid>) {
    let en = english(m, files);
    for (i, c) in m.contributes.commands.iter().enumerate() {
        let base = format!("/contributes/commands/{i}");
        names(c.args.as_value(), &format!("{base}/args"), c, 0, out);
        texts(c, &base, en.as_ref(), out);
    }
}

/// The `en` catalogue, when the package has a readable one (`messages` reports the rest).
fn english(m: &Manifest, files: &dyn PackageFiles) -> Option<BTreeMap<String, String>> {
    let dir = m.messages.as_deref()?;
    if !m.locales.iter().any(|l| l == "en") || !is_package_path(dir.trim_end_matches('/')) {
        return None;
    }
    serde_json::from_slice(&files.read(&catalogue_path(dir, "en"))?).ok()
}

/// The schema's `properties` objects, outermost first: a name that is no token is one error at
/// the object holding it. A refused name is not entered, so no path carries it.
fn names(schema: &Value, at: &str, c: &CommandContribution, depth: usize, out: &mut Vec<Invalid>) {
    if depth >= MAX_DEPTH {
        return;
    }
    if let Some(Value::Object(props)) = schema.get("properties") {
        let bad: Vec<&String> = props.keys().filter(|k| !property_name_ok(k)).collect();
        if let Some(first) = bad.first() {
            // Debug spelling: a control or bidi character is written out, never sent as itself.
            let shown: String = format!("{first:?}").chars().take(80).collect();
            out.push(
                Invalid::manifest(
                    &format!("{at}/properties"),
                    "propertyName",
                    format!(
                        "command {}: argument name {shown} is not a token [A-Za-z][A-Za-z0-9_]{{0,63}}",
                        c.name
                    ),
                )
                .with("name", shown)
                .with("count", bad.len()),
            );
        }
        for (k, child) in props.iter().filter(|(k, _)| property_name_ok(k)) {
            names(child, &format!("{at}/properties/{k}"), c, depth + 1, out);
        }
    }
    if let Some(items) = schema.get("items") {
        names(items, &format!("{at}/items"), c, depth + 1, out);
    }
}

/// The command's title and descriptions: key grammar, then the `en` text.
fn texts(
    c: &CommandContribution,
    base: &str,
    en: Option<&BTreeMap<String, String>>,
    out: &mut Vec<Invalid>,
) {
    let mut keys = vec![(format!("{base}/title"), c.title.clone(), true)];
    keys.extend(
        c.args
            .descriptions()
            .into_iter()
            .filter(|(at, _)| pointer_clean(at))
            .map(|(at, key)| (format!("{base}/args{at}"), key, false)),
    );
    for (path, key, title) in keys {
        // `messages` refuses a key outside its own grammar; this adds the lower-case rule.
        if !key_ok(&key) {
            continue;
        }
        if !text_key_ok(&key) {
            out.push(
                Invalid::manifest(
                    &path,
                    "textKey",
                    format!("{key:?} is not a command text key [a-z0-9][a-z0-9._-]{{0,127}}"),
                )
                .with("key", key),
            );
            continue;
        }
        let Some(text) = en.and_then(|e| e.get(&key)) else {
            continue;
        };
        if text.chars().any(forbidden_char) {
            out.push(
                Invalid::manifest(
                    &path,
                    "textChars",
                    format!(
                        "the en text of {key} holds a control, bidi, separator or tag character"
                    ),
                )
                .with("key", key.clone()),
            );
        }
        if title && text.chars().count() > MAX_TITLE_CHARS {
            out.push(
                Invalid::manifest(
                    &path,
                    "titleLength",
                    format!("the en text of {key} is over {MAX_TITLE_CHARS} characters"),
                )
                .with("key", key)
                .with("max", MAX_TITLE_CHARS)
                .with("length", text.chars().count()),
            );
        } else if !title && text.len() > MAX_DESCRIPTION_BYTES {
            out.push(
                Invalid::manifest(
                    &path,
                    "descriptionLength",
                    format!("the en text of {key} is over {MAX_DESCRIPTION_BYTES} bytes"),
                )
                .with("key", key)
                .with("max", MAX_DESCRIPTION_BYTES)
                .with("length", text.len()),
            );
        }
    }
}
