//! BCP 47 language tags (RFC 5646 §2.1) for content languages, such as an analyzer's
//! `appliesTo.languages` (plan 8C Task 4).
//!
//! [`language_tag_ok`] accepts a well-formed tag: `langtag` (language with up to three extlangs,
//! script, region, variants, singleton extensions, private use), a lone `x-` private-use tag, or
//! one of the irregular grandfathered tags. Two rules beyond the grammar, since tags are compared
//! as written (`AppliesTo::covers`): each subtag is in RFC 5646 §2.1.1's case (script title case,
//! alphabetic region upper case, everything else lower case), and a variant or an extension
//! singleton appears once (§2.2.5, §2.2.6).
//!
//! UI message locales keep their own, narrower rule (`messages::locale_ok`).

use std::collections::BTreeSet;

/// RFC 5646 §2.1's irregular grandfathered tags, in their registered case. (The regular ones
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

/// Whether `tag` is a well-formed BCP 47 language tag in canonical case (see the module).
pub(super) fn language_tag_ok(tag: &str) -> bool {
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
