//! Shared helpers of the verbalisation tests (plan 8C Task 7). Every case in these files is
//! written by us (Decision 8: NeMo's grammars are reference only, none of their tests is used).

#![allow(dead_code)]

use fin_speech::verbalise::{Lang, verbalise};

/// Speaks `display` (words split at ASCII spaces): each word's spoken form, or the word itself
/// when it is spoken as written; a word another word's spoken form says (`Some("")`) is skipped.
pub fn say(lang: Lang, display: &str) -> String {
    let words: Vec<&str> = display.split(' ').collect();
    let spoken = verbalise(lang, &words);
    assert_eq!(
        spoken.len(),
        words.len(),
        "one spoken form per display word"
    );
    let mut out: Vec<String> = Vec::new();
    for (w, s) in words.iter().zip(spoken) {
        match s {
            None => out.push((*w).to_string()),
            Some(s) if s.is_empty() => {}
            Some(s) => out.push(s),
        }
    }
    out.join(" ")
}

/// Checks every `(display, spoken)` pair and reports all differences at once.
pub fn check(lang: Lang, cases: &[(&str, &str)]) {
    let bad: Vec<String> = cases
        .iter()
        .filter_map(|(display, want)| {
            let got = say(lang, display);
            (got != *want).then(|| format!("  {display:?}: got {got:?}, want {want:?}"))
        })
        .collect();
    assert!(
        bad.is_empty(),
        "{lang:?}: {} of {} cases differ:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
}

/// The display words whose spoken form is `None` (said as written).
pub fn unchanged(lang: Lang, display: &str) -> bool {
    let words: Vec<&str> = display.split(' ').collect();
    verbalise(lang, &words).iter().all(Option::is_none)
}
