//! The A0 case of plan 8C Task 7 (`a0_verbalise_all_languages`): verbalisation and the
//! aligner's normalisation over a generated corpus in all six languages. Included by
//! `tests/a0.rs`; inputs are generated in code.

use fin_speech::normalise::align_words;
use fin_speech::verbalise::{Lang, verbalise};

/// The numbers every shape is tried with: all of 0–130, a stride to 10 000, and larger ones.
fn numbers() -> Vec<u64> {
    let mut v: Vec<u64> = (0..=130).collect();
    v.extend((131..=10_000).step_by(97));
    let mut big = 10_007u64;
    while big < 1_000_000_000_000_000 {
        v.push(big);
        big = big * 13 + 7;
    }
    v.extend([
        1_000,
        1_000_000,
        2_000_000,
        1_000_000_000,
        21_000,
        100_000,
        999_999,
    ]);
    v
}

/// Context words per language: (preposition, noun, year preposition, ordinal suffix).
fn context(lang: Lang) -> (&'static str, &'static str, &'static str, &'static str) {
    match lang {
        Lang::En => ("about", "people", "in", "th"),
        Lang::Uk => ("до", "хвилин", "у", "-й"),
        Lang::De => ("über", "Minuten", "im", "."),
        Lang::Es => ("unos", "personas", "en", "º"),
        Lang::Fr => ("environ", "personnes", "en", "e"),
        Lang::Pt => ("cerca", "pessoas", "em", "º"),
    }
}

fn phrases(lang: Lang) -> Vec<String> {
    let (prep, noun, year_prep, ord) = context(lang);
    let dec = if lang == Lang::En { '.' } else { ',' };
    let mut out = Vec::new();
    for n in numbers() {
        out.push(format!("{n}"));
        out.push(format!("{prep} {n} {noun}"));
        out.push(format!("${n}"));
        out.push(format!("{n} €"));
        out.push(format!("{n}%"));
        out.push(format!("-{n}{dec}5"));
        out.push(format!("₴{n}{dec}25"));
        if n > 0 && n < 2000 {
            out.push(format!("der {n}{ord}"));
        }
    }
    for y in (1000..2100).step_by(13) {
        out.push(format!("{year_prep} {y}"));
        out.push(format!("{year_prep} {y} році"));
    }
    for h in 0..=24 {
        for m in [0, 5, 15, 30, 45] {
            out.push(format!("{h}:{m:02}"));
        }
    }
    for fixed in [
        "$5 million",
        "R$ 20,50",
        "€ 5",
        "7:30 Uhr",
        "7h30",
        "1990s",
        "COVID-19 & MP3",
        "100 грн",
        "5 млн",
        "2024-го",
        "Ça va, l'homme? п'ять м’ята Größe",
        // The 8C Task 7 review fixes: a dative `der` after a preposition, a bare `ihr`, every
        // `eine` of a whole-scale ordinal, a Cyrillic combining mark, `ab`, a clause boundary.
        "in der 90. Minute",
        "ihr 50. Geburtstag",
        "der 1.001.000.000. Besucher",
        "бо\u{483}г",
        "ab der 46. Minute",
        "Er gab auf. Der 3. Platz",
    ] {
        out.push(fixed.to_string());
    }
    out
}

/// The corpus bytes: per language its tag, then per phrase each word's spoken form
/// (`N` for none, `S` + text + NUL) and each aligner word (display index as little-endian
/// `u32`, text, newline).
pub fn verbalise_all_languages() -> Vec<u8> {
    let mut out = Vec::new();
    for lang in Lang::ALL {
        out.extend_from_slice(lang.tag().as_bytes());
        out.push(0);
        for phrase in phrases(lang) {
            let words: Vec<&str> = phrase.split(' ').collect();
            for s in verbalise(lang, &words) {
                match s {
                    None => out.push(b'N'),
                    Some(s) => {
                        out.push(b'S');
                        out.extend_from_slice(s.as_bytes());
                        out.push(0);
                    }
                }
            }
            for w in align_words(lang, &words) {
                let index = u32::try_from(w.word).expect("word index fits u32");
                out.extend_from_slice(&index.to_le_bytes());
                out.extend_from_slice(w.text.as_bytes());
                out.push(b'\n');
            }
        }
    }
    out
}
