//! The one spelling of a content language (plan 8C Task 17-run, owner decision 2026-11-27): a
//! recipe's input names its forced language by this form, so `de` and `DE` are one recipe and
//! one cached artifact. The request's `language`, the project's content language and an
//! analyzer's `appliesTo.languages` are compared in it.
//!
//! The form is BCP 47's case convention (RFC 5646 §2.1.1) over a well-formed tag: the primary
//! subtag of 2–8 letters lower case, a 4-letter subtag after it title case (a script), a
//! 2-letter subtag upper case (a region), every other subtag (3 digits for a region, a variant,
//! an extension, a private use) lower case; subtags of 1–8 ASCII letters or digits, joined by
//! `-`. Surrounding whitespace is trimmed. Nothing else is checked: whether an analyzer
//! supports the language is its `appliesTo`'s and its own answer
//! (`ANALYSIS_LANGUAGE_UNSUPPORTED`).

use serde_json::json;

use crate::error::CoreError;

fn bad(tag: &str, why: &str) -> CoreError {
    CoreError::new(
        "INVALID_REQUEST",
        format!("{tag:?} is not a BCP 47 language tag: {why}"),
    )
    .with_details(json!({"field": "language", "reason": "language"}))
    .with_fix("name a language as BCP 47, e.g. en, de or pt-BR")
}

/// `tag` in its canonical spelling (module docs); `INVALID_REQUEST {field: language, reason:
/// language}` when it is not well formed.
pub fn canonical_language(tag: &str) -> Result<String, CoreError> {
    let t = tag.trim();
    let mut out = String::with_capacity(t.len());
    for (i, part) in t.split('-').enumerate() {
        if part.is_empty() || part.len() > 8 || !part.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(bad(tag, "each subtag is 1 to 8 ASCII letters or digits"));
        }
        if i == 0 {
            if part.len() < 2 || !part.bytes().all(|b| b.is_ascii_alphabetic()) {
                return Err(bad(tag, "the primary subtag is 2 to 8 letters"));
            }
            out.push_str(&part.to_ascii_lowercase());
            continue;
        }
        out.push('-');
        let letters = part.bytes().all(|b| b.is_ascii_alphabetic());
        match part.len() {
            4 if letters => {
                out.push_str(&part[..1].to_ascii_uppercase());
                out.push_str(&part[1..].to_ascii_lowercase());
            }
            2 if letters => out.push_str(&part.to_ascii_uppercase()),
            _ => out.push_str(&part.to_ascii_lowercase()),
        }
    }
    Ok(out)
}
