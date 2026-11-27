//! Content languages (BCP 47, RFC 5646 §2.1): one grammar and one spelling (plan 8C Tasks 4 and
//! 17-run, owner decision 2026-11-27; review B1). A recipe's input names its forced language in
//! this spelling, so `de` and `DE` are one recipe and one cached artifact; the request's
//! `language`, the project's content language and an analyzer's `appliesTo.languages` (checked
//! by fin-plugin-api's manifest validation through [`language_tag_ok`]) are compared in it.
//!
//! [`language_tag_ok`] accepts a well-formed tag in canonical case: `langtag` (language with up
//! to three extlangs, script, region, variants, singleton extensions, private use), a lone `x-`
//! private-use tag, or one of the irregular legacy tags (`irregular` in RFC 5646 §2.2.8) in their registered case. Two
//! rules beyond the grammar, since tags are compared as written (`AppliesTo::covers`): each
//! subtag is in RFC 5646 §2.1.1's case, and a variant or an extension singleton appears once
//! (§2.2.5, §2.2.6).
//!
//! [`canonical_language`] trims, puts each subtag in §2.1.1's case (lower case throughout; before
//! the first singleton, a 4-letter subtag after the first title case and a 2-letter one upper
//! case; an irregular legacy tag its registered case) and answers it when
//! [`language_tag_ok`] accepts the result. Whether an analyzer supports the language is its
//! `appliesTo`'s and its own answer (`ANALYSIS_LANGUAGE_UNSUPPORTED`).

use std::collections::BTreeSet;

use serde_json::json;

use crate::error::CoreError;

fn bad(tag: &str) -> CoreError {
    CoreError::new(
        "INVALID_REQUEST",
        format!("{tag:?} is not a well-formed BCP 47 language tag"),
    )
    .with_details(json!({"field": "language", "reason": "language"}))
    .with_fix("name a language as BCP 47, e.g. en, de or pt-BR")
}

/// `tag` in its canonical spelling (module docs); `INVALID_REQUEST {field: language, reason:
/// language}` when it is not well formed.
pub fn canonical_language(tag: &str) -> Result<String, CoreError> {
    let t = tag.trim();
    if let Some(known) = IRREGULAR.iter().find(|g| g.eq_ignore_ascii_case(t)) {
        return Ok((*known).to_string());
    }
    let mut out = String::with_capacity(t.len());
    let mut extension = false;
    for (i, part) in t.split('-').enumerate() {
        if i > 0 {
            out.push('-');
        }
        let letters = part.bytes().all(|b| b.is_ascii_alphabetic());
        // A singleton (`x` included) starts what stays lower case to the end.
        if part.len() == 1 {
            extension = true;
        }
        match part.len() {
            4 if i > 0 && !extension && letters => {
                out.push_str(&part[..1].to_ascii_uppercase());
                out.push_str(&part[1..].to_ascii_lowercase());
            }
            2 if i > 0 && !extension && letters => out.push_str(&part.to_ascii_uppercase()),
            _ => out.push_str(&part.to_ascii_lowercase()),
        }
    }
    if language_tag_ok(&out) {
        Ok(out)
    } else {
        Err(bad(tag))
    }
}

/// RFC 5646 §2.1's irregular legacy tags (`irregular` in RFC 5646 §2.2.8), in their registered case. (The regular ones
/// are well-formed `langtag`s already.)
const IRREGULAR: [&str; 17] = [
    "en-GB-oed",
    "i-ami",
    "i-bnn",
    "i-default",
    "i-enochian",
    "i-hak",
    "i-klingon",
    "i-lux",
    "i-mingo",
    "i-navajo",
    "i-pwn",
    "i-tao",
    "i-tay",
    "i-tsu",
    "sgn-BE-FR",
    "sgn-BE-NL",
    "sgn-CH-DE",
];

fn lower_alpha(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_lowercase())
}

fn lower_alnum(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn len_in(s: &str, lo: usize, hi: usize) -> bool {
    (lo..=hi).contains(&s.len())
}

/// `4ALPHA`, title case.
fn script(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 4 && b[0].is_ascii_uppercase() && lower_alpha(&s[1..])
}

/// `2ALPHA` upper case, or `3DIGIT`.
fn region(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() == 2 && b.iter().all(u8::is_ascii_uppercase))
        || (b.len() == 3 && b.iter().all(u8::is_ascii_digit))
}

/// `5*8alphanum / (DIGIT 3alphanum)`, lower case.
fn variant(s: &str) -> bool {
    lower_alnum(s) && (len_in(s, 5, 8) || (s.len() == 4 && s.as_bytes()[0].is_ascii_digit()))
}

/// A singleton other than `x`: one lower-case letter or digit.
fn singleton(s: &str) -> bool {
    s.len() == 1 && lower_alnum(s) && s != "x"
}

/// `"x" 1*("-" (1*8alphanum))`, from the `x`.
fn private_use(parts: &[&str]) -> bool {
    parts.first() == Some(&"x")
        && parts.len() > 1
        && parts[1..].iter().all(|p| len_in(p, 1, 8) && lower_alnum(p))
}

/// Whether `tag` is a well-formed BCP 47 language tag in canonical case (module docs): the
/// manifest check of an analyzer's `appliesTo.languages` (fin-plugin-api) and the form
/// [`canonical_language`] answers.
pub fn language_tag_ok(tag: &str) -> bool {
    if IRREGULAR.contains(&tag) {
        return true;
    }
    let parts: Vec<&str> = tag.split('-').collect();
    if private_use(&parts) {
        return true;
    }
    langtag(&parts)
}

fn langtag(parts: &[&str]) -> bool {
    let mut i = 0;
    // language: 2*3ALPHA ["-" extlang], or 4ALPHA, or 5*8ALPHA.
    let Some(lang) = parts.first() else {
        return false;
    };
    if !(len_in(lang, 2, 8) && lower_alpha(lang)) {
        return false;
    }
    i += 1;
    if lang.len() <= 3 {
        // extlang: 3ALPHA, up to three.
        let mut n = 0;
        while n < 3 && parts.get(i).is_some_and(|p| p.len() == 3 && lower_alpha(p)) {
            i += 1;
            n += 1;
        }
    }
    if parts.get(i).is_some_and(|p| script(p)) {
        i += 1;
    }
    if parts.get(i).is_some_and(|p| region(p)) {
        i += 1;
    }
    let mut variants = BTreeSet::new();
    while let Some(p) = parts.get(i).filter(|p| variant(p)) {
        if !variants.insert(*p) {
            return false;
        }
        i += 1;
    }
    let mut singletons = BTreeSet::new();
    while let Some(s) = parts.get(i).filter(|p| singleton(p)) {
        if !singletons.insert(*s) {
            return false;
        }
        i += 1;
        // An extension: the singleton and 1*("-" (2*8alphanum)).
        let start = i;
        while parts
            .get(i)
            .is_some_and(|p| len_in(p, 2, 8) && lower_alnum(p))
        {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    let rest = &parts[i..];
    rest.is_empty() || private_use(rest)
}
