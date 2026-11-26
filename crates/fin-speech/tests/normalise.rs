//! The aligner's normalisation (plan 8C Task 7, Decision 7): accents stripped, Ukrainian
//! romanised by the official 2010 rules (#158), digits verbalised first, and only wav2vec2-base-960h's
//! letters (`A`–`Z`, `'`) and the word separator `|` left.

use fin_speech::normalise::{ALPHABET, WORD_SEPARATOR, align_words, aligner_text, normalise};
use fin_speech::verbalise::Lang;

fn one(s: &str) -> String {
    normalise(s).join(" ")
}

#[test]
fn normalise_strips_accents() {
    for (input, want) in [
        ("é", "E"),
        ("ñ", "N"),
        ("ç", "C"),
        ("ã", "A"),
        ("café", "CAFE"),
        ("Ação", "ACAO"),
        ("niño", "NINO"),
        ("Größe", "GROSSE"),
        ("Straße", "STRASSE"),
        ("cœur", "COEUR"),
        ("Æsop", "AESOP"),
        ("Noël", "NOEL"),
        ("ÀÉÎÕÜ", "AEIOU"),
        ("dziękuję", "DZIEKUJE"),
        ("Łódź", "LODZ"),
        ("Dvořák", "DVORAK"),
    ] {
        assert_eq!(one(input), want, "{input:?}");
    }
}

#[test]
fn normalise_transliterates_cyrillic() {
    for (input, want) in [
        // The official Ukrainian romanisation (Cabinet of Ministers resolution 55, 2010; owner,
        // 2026-11-18, #158): `є ї й ю я` are `YE YI Y YU YA` at the start of a word and
        // `IE I I IU IA` elsewhere; `зг` is `ZGH`; the soft sign and the apostrophe are dropped.
        ("київ", "KYIV"),
        ("Київ", "KYIV"),
        ("Їжак", "YIZHAK"),
        ("єнот", "YENOT"),
        ("моє", "MOIE"),
        ("йод", "YOD"),
        ("Андрій", "ANDRII"),
        ("ґанок", "GANOK"),
        ("щука", "SHCHUKA"),
        ("п'ять", "PIAT"),
        ("м’ята", "MIATA"),
        ("Знам'янка", "ZNAMIANKA"),
        ("Згорани", "ZGHORANY"),
        ("розгін", "ROZGHIN"),
        ("день", "DEN"),
        ("хвилина", "KHVYLYNA"),
        ("цукор", "TSUKOR"),
        ("чай", "CHAI"),
        ("юшка", "YUSHKA"),
        ("люди", "LIUDY"),
        ("ГРИВНЯ", "HRYVNIA"),
        ("Іван", "IVAN"),
        // A hyphen splits a word, so the letter after it starts one (the 2010 rules say
        // nothing of hyphens; the aligner splits on them anyway).
        ("Івано-Франківськ", "IVANO FRANKIVSK"),
        ("Ньютон", "NIUTON"),
        // Russian letters ASR may give keep the fixed table (the 2010 rules are Ukrainian's).
        ("ёж", "YOZH"),
        ("эхо", "EKHO"),
        ("мы", "MY"),
        ("объём", "OBYOM"),
    ] {
        assert_eq!(one(input), want, "{input:?}");
    }
}

#[test]
fn normalise_alphabet_is_the_aligners() {
    assert_eq!(ALPHABET, "ABCDEFGHIJKLMNOPQRSTUVWXYZ'");
    assert_eq!(WORD_SEPARATOR, '|');
    let inputs = [
        "Hello, world!",
        "don't",
        "rock'n'roll",
        "'quoted'",
        "l'homme",
        "e-mail",
        "a—b",
        "x_y",
        "tab\there",
        "emoji 😀 here",
        "中文 text",
        "Ελληνικά",
        "100% 7:30 $20",
        "«ça» ¿qué? ¡sí!",
        "п'ять м’ята",
        "",
        "   ",
        "''",
    ];
    for s in inputs {
        for w in normalise(s) {
            assert!(!w.is_empty(), "{s:?}: an empty aligner word");
            assert!(
                w.chars().all(|c| ALPHABET.contains(c)),
                "{s:?}: {w:?} leaves the aligner's alphabet"
            );
            assert!(
                !w.starts_with('\'') && !w.ends_with('\''),
                "{s:?}: {w:?} has an outer apostrophe"
            );
        }
    }
    assert_eq!(normalise("don't"), vec!["DON'T"]);
    assert_eq!(normalise("l'homme"), vec!["L'HOMME"]);
    assert_eq!(normalise("'quoted'"), vec!["QUOTED"]);
    assert_eq!(normalise("e-mail"), vec!["E", "MAIL"]);
    assert_eq!(normalise("Ελληνικά"), Vec::<String>::new());
    assert!(
        normalise("100%").is_empty(),
        "digits never reach the aligner"
    );

    // Every language's words, verbalised first, stay inside the alphabet.
    for (lang, words) in [
        (
            Lang::En,
            vec!["It's", "$20.50", "at", "7:30pm", "on", "the", "1st."],
        ),
        (
            Lang::Uk,
            vec!["О", "7:30", "коштувало", "₴22,", "у", "2024", "році"],
        ),
        (
            Lang::De,
            vec!["Am", "3.", "Oktober", "um", "7:30", "Uhr:", "25 %"],
        ),
        (Lang::Es, vec!["¿Cuesta", "21", "€", "o", "£200?"]),
        (Lang::Fr, vec!["Le", "1er", "à", "7h30,", "80 %"]),
        (Lang::Pt, vec!["Às", "7h,", "R$", "20,50", "e", "1º"]),
    ] {
        let aligned = align_words(lang, &words);
        assert!(!aligned.is_empty());
        for w in &aligned {
            assert!(w.word < words.len());
            assert!(
                !w.text.is_empty() && w.text.chars().all(|c| ALPHABET.contains(c)),
                "{lang:?}: {:?}",
                w.text
            );
        }
        let text = aligner_text(&aligned);
        assert!(
            text.chars()
                .all(|c| c == WORD_SEPARATOR || ALPHABET.contains(c)),
            "{text}"
        );
        // Word indices never go backwards: tokens follow the display order.
        assert!(aligned.windows(2).all(|p| p[0].word <= p[1].word));
    }
}

#[test]
fn aligner_text_joins_with_the_separator() {
    let aligned = align_words(Lang::Uk, &["Привіт,", "₴2"]);
    let pairs: Vec<(usize, &str)> = aligned.iter().map(|w| (w.word, w.text.as_str())).collect();
    assert_eq!(pairs, vec![(0, "PRYVIT"), (1, "DVI"), (1, "HRYVNI")]);
    assert_eq!(aligner_text(&aligned), "PRYVIT|DVI|HRYVNI");
    assert_eq!(aligner_text(&[]), "");
}

/// Review fix: a combining mark (decomposed input, NFD) is part of the letter before it, not a
/// word break, so decomposed text normalises like the precomposed text. Ukrainian `й`, `ї` and
/// Russian `ё` decompose to a base plus a mark, and the romanisation maps them (`ї` → `YI` at
/// the start of a word, `I` elsewhere), so those pairs are composed first; any other mark is dropped, as the accent of a precomposed
/// Latin letter is.
#[test]
fn normalise_decomposed_like_composed() {
    let pairs = [
        ("école", "e\u{0301}cole"),
        ("Élan", "E\u{0301}lan"),
        ("niño", "nin\u{0303}o"),
        ("Ação", "Ac\u{0327}a\u{0303}o"),
        ("Größe", "Gro\u{0308}ße"),
        ("Dvořák", "Dvor\u{030c}a\u{0301}k"),
        ("Noël", "Noe\u{0308}l"),
        ("мій", "мі\u{0438}\u{0306}"),
        ("й", "и\u{0306}"),
        ("Йорк", "И\u{0306}орк"),
        ("Україна", "Украі\u{0308}на"),
        ("її", "і\u{0308}і\u{0308}"),
        ("Їжак", "І\u{0308}жак"),
        ("ёж", "е\u{0308}ж"),
    ];
    for (composed, decomposed) in pairs {
        assert_eq!(
            one(decomposed),
            one(composed),
            "{decomposed:?} vs {composed:?}"
        );
    }
    assert_eq!(one("e\u{0301}cole"), "ECOLE");
    assert_eq!(one("Украі\u{0308}на"), "UKRAINA");
    assert_eq!(one("і\u{0308}і\u{0308}"), "YII");
    assert_eq!(one("и\u{0306}ти"), "YTY");
    // A mark with no letter before it is dropped and breaks nothing.
    assert_eq!(one("\u{0301}a b"), "A B");
}

/// Review fix: the Cyrillic combining marks U+0483–U+0489 (titlo, palatalisation, the
/// hundred-thousands and millions signs) join the letter before them like any other mark, so
/// they no longer split a word.
#[test]
fn normalise_cyrillic_combining_marks_join() {
    for c in '\u{0483}'..='\u{0489}' {
        let s = format!("бо{c}г");
        assert_eq!(one(&s), "BOH", "U+{:04X}", c as u32);
    }
}
