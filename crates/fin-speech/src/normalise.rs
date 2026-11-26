//! The aligner's view of a transcript (plan 8C Task 7, Decision 7): every language is aligned
//! by wav2vec2-base-960h, whose letters are `A`–`Z` and `'` with `|` between words, so each
//! display word is verbalised first ([`crate::verbalise`]), then its spoken words are
//! upper-cased, stripped of accents (`é` → `E`, `ß` → `SS`), Ukrainian is romanised by the
//! official 2010 rules (Cabinet of Ministers resolution 55; owner, 2026-11-18, #158: `є ї й ю я`
//! are `YE YI Y YU YA` at the start of a word and `IE I I IU IA` elsewhere, `зг` is `ZGH`, so
//! `Київ` is `KYIV`), the Russian letters ASR may give keep one fixed table, a combining mark
//! joins the letter before it (decomposed text reads like precomposed), and anything else
//! splits words. No Unicode tables are consulted, so the output is the same on every target and
//! toolchain.

use crate::verbalise::{Lang, verbalise};

/// The aligner's letters (wav2vec2-base-960h's vocabulary without its specials).
pub const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ'";
/// Between words in the aligner's transcript.
pub const WORD_SEPARATOR: char = '|';

/// One aligner word and the display word it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlignWord {
    /// The display word's index.
    pub word: usize,
    /// Letters of [`ALPHABET`] only, never empty, no apostrophe at either end.
    pub text: String,
}

/// A character's letters for the aligner: `Some("")` for a letter that is not pronounced
/// (`ь`, `ъ`), `None` for a character that is not a letter (it ends the word).
fn letters(c: char) -> Option<&'static str> {
    let c = crate::verbalise::fold_char(c);
    Some(match c {
        'a'..='z' => {
            const UPPER: [&str; 26] = [
                "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P",
                "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
            ];
            UPPER[(c as u32 - 'a' as u32) as usize]
        }
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "A",
        'æ' => "AE",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "C",
        'ď' | 'đ' | 'ð' => "D",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "E",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "G",
        'ĥ' | 'ħ' => "H",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "I",
        'ĳ' => "IJ",
        'ĵ' => "J",
        'ķ' => "K",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "L",
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ŋ' => "N",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "O",
        'œ' => "OE",
        'ŕ' | 'ŗ' | 'ř' => "R",
        'ś' | 'ŝ' | 'ş' | 'š' => "S",
        'ß' => "SS",
        'ţ' | 'ť' | 'ŧ' => "T",
        'þ' => "TH",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "U",
        'ŵ' => "W",
        'ý' | 'ÿ' | 'ŷ' => "Y",
        'ź' | 'ż' | 'ž' => "Z",
        _ => cyrillic(c)?,
    })
}

/// A (lower-case) Cyrillic letter in a word: at its `start`, after `prev` (the word's previous
/// letter, lower-case), by the 2010 rules (module docs). Other letters as [`letters`].
fn letters_at(c: char, start: bool, prev: Option<char>) -> Option<&'static str> {
    let f = crate::verbalise::fold_char(c);
    Some(match f {
        'є' | 'ї' | 'й' | 'ю' | 'я' if !start => match f {
            'є' => "IE",
            'ї' | 'й' => "I",
            'ю' => "IU",
            _ => "IA",
        },
        'г' if prev == Some('з') => "GH",
        _ => return letters(c),
    })
}

/// The transliteration of (lower-case) Ukrainian letters at the start of a word (elsewhere see
/// [`letters_at`]), and the fixed table of the Russian letters ASR output may contain.
fn cyrillic(c: char) -> Option<&'static str> {
    Some(match c {
        'а' => "A",
        'б' => "B",
        'в' => "V",
        'г' => "H",
        'ґ' => "G",
        'д' => "D",
        'е' => "E",
        'є' => "YE",
        'ж' => "ZH",
        'з' => "Z",
        'и' => "Y",
        'і' => "I",
        'ї' => "YI",
        'й' => "Y",
        'к' => "K",
        'л' => "L",
        'м' => "M",
        'н' => "N",
        'о' => "O",
        'п' => "P",
        'р' => "R",
        'с' => "S",
        'т' => "T",
        'у' => "U",
        'ф' => "F",
        'х' => "KH",
        'ц' => "TS",
        'ч' => "CH",
        'ш' => "SH",
        'щ' => "SHCH",
        'ь' | 'ъ' => "",
        'ю' => "YU",
        'я' => "YA",
        'ё' => "YO",
        'ы' => "Y",
        'э' => "E",
        _ => return None,
    })
}

/// A combining mark (decomposed, NFD-style text): the blocks of combining diacritics, plus the
/// Cyrillic combining marks U+0483–U+0489 (titlo, palatalisation, number signs).
fn is_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x300..=0x36F
            | 0x483..=0x489
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

/// The characters of `text` with combining marks folded into the letter before them, so
/// decomposed text normalises like precomposed text (`e\u{301}cole` → `ECOLE`, not `E|COLE`).
///
/// No full NFC composition is needed: every precomposed Latin letter in [`letters`] maps to
/// its base letter's output, so dropping the mark gives the same result. The Cyrillic letters
/// of the table whose output differs from their base's are composed here by a fixed list
/// (`і` + U+0308 → `ї`, `YI` at the start of a word; `е` + U+0308 → `ё` `YO`; `и` + U+0306 →
/// `й` for clarity, `Y` at the start of a word). Any other mark is dropped and ends nothing. No Unicode tables are consulted.
fn compose(text: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::with_capacity(text.len());
    for c in text.chars() {
        if !is_mark(c) {
            out.push(c);
            continue;
        }
        if let Some(last) = out.last_mut() {
            let composed = match (*last, c) {
                ('и', '\u{306}') => Some('й'),
                ('И', '\u{306}') => Some('Й'),
                ('і', '\u{308}') => Some('ї'),
                ('І', '\u{308}') => Some('Ї'),
                ('е', '\u{308}') => Some('ё'),
                ('Е', '\u{308}') => Some('Ё'),
                _ => None,
            };
            if let Some(k) = composed {
                *last = k;
            }
        }
    }
    out
}

fn is_latin(c: char) -> bool {
    letters(c).is_some() && cyrillic(crate::verbalise::fold_char(c)).is_none()
}

/// The aligner words of a spoken text. An apostrophe between two Latin letters is kept
/// (`DON'T`, `L'HOMME`); elsewhere it is dropped inside a word (`п'ять` → `PIAT`, as the
/// 2010 Ukrainian romanisation does) and ends nothing. Digits, which verbalisation
/// never leaves, are not letters.
pub fn normalise(text: &str) -> Vec<String> {
    let chars = compose(text);
    let mut out = Vec::new();
    let mut word = String::new();
    let mut open = false;
    let mut prev: Option<char> = None;
    for (k, &c) in chars.iter().enumerate() {
        if let Some(l) = letters_at(c, word.is_empty(), prev) {
            word.push_str(l);
            open = true;
            prev = Some(crate::verbalise::fold_char(c));
            continue;
        }
        let apostrophe = crate::verbalise::fold_char(c) == '\'';
        if apostrophe && open {
            let before = k > 0 && is_latin(chars[k - 1]);
            let after = chars.get(k + 1).is_some_and(|&n| is_latin(n));
            if before && after {
                word.push('\'');
            }
            if chars.get(k + 1).is_some_and(|&n| letters(n).is_some()) {
                continue;
            }
        }
        if !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        open = false;
        prev = None;
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// The display words as aligner words, in order, each mapped to its display word.
pub fn align_words<S: AsRef<str>>(lang: Lang, words: &[S]) -> Vec<AlignWord> {
    let spoken = verbalise(lang, words);
    let mut out = Vec::new();
    for (i, (w, s)) in words.iter().zip(spoken).enumerate() {
        let text = s.as_deref().unwrap_or(w.as_ref());
        out.extend(
            normalise(text)
                .into_iter()
                .map(|text| AlignWord { word: i, text }),
        );
    }
    out
}

/// The aligner's transcript: the words joined by [`WORD_SEPARATOR`].
pub fn aligner_text(words: &[AlignWord]) -> String {
    let mut s = String::new();
    for (k, w) in words.iter().enumerate() {
        if k > 0 {
            s.push(WORD_SEPARATOR);
        }
        s.push_str(&w.text);
    }
    s
}
