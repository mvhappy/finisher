//! The closed filler lists (Decision 2: "a word is `filler` from a closed per-language list").

use crate::verbalise::{Lang, fold_char};

/// Per language, the folded forms of its hesitation sounds. Only sounds that are not also a
/// word of the language: English `hum`, `er` and `ah`, German `um`, Spanish `este`, Portuguese
/// `é` and `em` are words, so they are not listed.
pub const FILLERS: [(Lang, &[&str]); 6] = [
    (
        Lang::En,
        &[
            "uh", "uhh", "uhm", "um", "umm", "erm", "hm", "hmm", "mm", "mmm",
        ],
    ),
    (Lang::Uk, &["е", "ее", "еее", "ем", "мм", "ммм", "гм", "хм"]),
    (
        Lang::De,
        &["äh", "ähh", "ähm", "öh", "öhm", "hm", "hmm", "mm"],
    ),
    (Lang::Es, &["eh", "ehm", "em", "mm", "mmm", "hmm"]),
    (Lang::Fr, &["euh", "euhm", "heu", "hum", "hmm", "mm"]),
    (Lang::Pt, &["hã", "ãh", "ahn", "hum", "uhm", "hmm", "mm"]),
];

/// `lang`'s fillers.
pub fn fillers(lang: Lang) -> &'static [&'static str] {
    FILLERS
        .iter()
        .find(|(l, _)| *l == lang)
        .map_or(&[], |(_, list)| list)
}

/// Punctuation around a word: ASCII and the quotes, dashes and marks of the six languages.
fn punctuation(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(
            c,
            '…' | '«' | '»' | '“' | '”' | '„' | '‘' | '’' | '¿' | '¡' | '–' | '—'
        )
}

/// Whether `text` is one of `lang`'s fillers: folded (Task 7's case folding) with the
/// punctuation around it dropped.
///
/// **Not normalised.** The lists are NFC, and so is what the recognisers' vocabularies spell
/// (`ä`, `ã`, `ö` precomposed), but a decomposed spelling (`a` + U+0308) is not matched: NFC
/// would need a Unicode-tables crate, and this crate links only `libm` and `serde`
/// (`check-crate-deps`, Decision 6). Of the listed fillers only German's and Portuguese's carry
/// a diacritic.
pub fn is_filler(lang: Lang, text: &str) -> bool {
    let folded: String = text.chars().map(fold_char).collect();
    let core = folded.trim_matches(punctuation);
    fillers(lang).contains(&core)
}
