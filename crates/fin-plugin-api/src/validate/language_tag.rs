//! BCP 47 language tags (RFC 5646 §2.1) for content languages, such as an analyzer's
//! `appliesTo.languages` (plan 8C Task 4): fin-core's one grammar (`fin_core::analysis::
//! language_tag_ok`), which `canonical_language` also answers in, so a manifest's tag and a
//! request's canonical spelling compare equal (review B1 of 8C Task 17-run).
//!
//! UI message locales keep their own, narrower rule (`messages::locale_ok`).

pub(super) use fin_core::analysis::language_tag_ok;
