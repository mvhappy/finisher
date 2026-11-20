//! English number verbalisation (plan 8C Task 7, Decision 8). Cases written by us.

mod common;

use common::{check, unchanged};
use fin_speech::normalise::align_words;
use fin_speech::verbalise::{Lang, SpokenToken, spoken_tokens, verbalise};

const L: Lang = Lang::En;

#[test]
fn cardinals() {
    check(
        L,
        &[
            ("0", "zero"),
            ("7", "seven"),
            ("13", "thirteen"),
            ("21", "twenty-one"),
            ("100", "one hundred"),
            ("101", "one hundred one"),
            ("999", "nine hundred ninety-nine"),
            ("1,000", "one thousand"),
            ("1000 people", "one thousand people"),
            ("12,345", "twelve thousand three hundred forty-five"),
            ("1,000,000", "one million"),
            ("2,500,000", "two million five hundred thousand"),
            ("1000000000", "one billion"),
            ("we had 3 cats.", "we had three cats."),
            ("007", "zero zero seven"),
            ("-5", "minus five"),
            ("+3", "plus three"),
            (
                "4,294,967,296",
                "four billion two hundred ninety-four million nine hundred sixty-seven thousand \
                 two hundred ninety-six",
            ),
            ("(42)", "forty-two"),
        ],
    );
}

#[test]
fn ordinals() {
    check(
        L,
        &[
            ("1st", "first"),
            ("2nd", "second"),
            ("3rd", "third"),
            ("4th", "fourth"),
            ("5th", "fifth"),
            ("8th", "eighth"),
            ("9th", "ninth"),
            ("11th", "eleventh"),
            ("12th", "twelfth"),
            ("13th", "thirteenth"),
            ("20th", "twentieth"),
            ("21st", "twenty-first"),
            ("22nd", "twenty-second"),
            ("90th", "ninetieth"),
            ("100th", "one hundredth"),
            ("101st", "one hundred first"),
            ("1000th", "one thousandth"),
            ("the 5th of May", "the fifth of May"),
        ],
    );
}

#[test]
fn decimals() {
    check(
        L,
        &[
            ("3.14", "three point one four"),
            ("0.5", "zero point five"),
            (".5", "point five"),
            ("1.05", "one point zero five"),
            ("-2.5", "minus two point five"),
            ("1,234.5", "one thousand two hundred thirty-four point five"),
            ("10.0", "ten point zero"),
        ],
    );
}

#[test]
fn currency() {
    check(
        L,
        &[
            ("$20", "twenty dollars"),
            ("$1", "one dollar"),
            ("$20.50", "twenty dollars and fifty cents"),
            ("$0.99", "ninety-nine cents"),
            ("$0.01", "one cent"),
            ("$1.01", "one dollar and one cent"),
            ("$1.00", "one dollar"),
            ("$1,000", "one thousand dollars"),
            ("€5", "five euros"),
            ("£10", "ten pounds"),
            ("£1.50", "one pound and fifty pence"),
            ("₴100", "one hundred hryvnias"),
            ("R$20", "twenty reais"),
            ("US$5", "five dollars"),
            ("$5 million", "five million dollars"),
            ("$1.5 billion", "one point five billion dollars"),
            ("$2M", "two million dollars"),
            ("$3k", "three thousand dollars"),
            ("5 €", "five euros"),
            ("€ 5", "five euros"),
            ("it costs $20.", "it costs twenty dollars"),
        ],
    );
}

#[test]
fn times() {
    check(
        L,
        &[
            ("7:30", "seven thirty"),
            ("7:05", "seven oh five"),
            ("7:00", "seven o'clock"),
            ("12:00", "twelve o'clock"),
            ("19:45", "nineteen forty-five"),
            ("7:30pm", "seven thirty p m"),
            ("7:30 p.m.", "seven thirty p m"),
            ("at 9:15 AM", "at nine fifteen a m"),
            ("7pm", "seven p m"),
            ("at 7 p.m.", "at seven p m"),
            ("10:10.", "ten ten"),
        ],
    );
}

#[test]
fn years() {
    check(
        L,
        &[
            ("in 1999", "in nineteen ninety-nine"),
            ("in 2000", "in two thousand"),
            ("in 2005", "in two thousand five"),
            ("since 2010", "since twenty ten"),
            ("in 2024,", "in twenty twenty-four"),
            ("in 1905", "in nineteen oh five"),
            ("in 1900", "in nineteen hundred"),
            ("in 1066", "in ten sixty-six"),
            ("May 2020", "May twenty twenty"),
            ("May 5, 2020", "May fifth twenty twenty"),
            ("the 1990s", "the nineteen nineties"),
            ("the 1900s", "the nineteen hundreds"),
            ("the 80s", "the eighties"),
            ("the '90s", "the nineties"),
            ("2024 was long", "two thousand twenty-four was long"),
        ],
    );
}

#[test]
fn percent() {
    check(
        L,
        &[
            ("25%", "twenty-five percent"),
            ("100%", "one hundred percent"),
            ("1%", "one percent"),
            ("2.5%", "two point five percent"),
            ("50 %", "fifty percent"),
            ("-3%", "minus three percent"),
            ("0.1%", "zero point one percent"),
        ],
    );
}

#[test]
fn mixed_tokens_map_back() {
    let words = ["it", "costs", "$20"];
    assert_eq!(
        verbalise(L, &words),
        vec![None, None, Some("twenty dollars".to_string())]
    );
    let tokens = spoken_tokens(L, &words);
    let pairs: Vec<(usize, &str)> = tokens.iter().map(|t| (t.word, t.text.as_str())).collect();
    assert_eq!(
        pairs,
        vec![(0, "it"), (1, "costs"), (2, "twenty"), (2, "dollars")]
    );

    // A prefix symbol on its own is said by the amount after it.
    let words = ["€", "5"];
    assert_eq!(
        verbalise(L, &words),
        vec![Some(String::new()), Some("five euros".to_string())]
    );
    assert!(spoken_tokens(L, &words).iter().all(|t| t.word == 1));

    // The currency moves after the scale word, still mapped to its own display word.
    let words = ["$5", "million"];
    assert_eq!(
        spoken_tokens(L, &words),
        vec![
            SpokenToken {
                word: 0,
                text: "five".into()
            },
            SpokenToken {
                word: 1,
                text: "million".into()
            },
            SpokenToken {
                word: 1,
                text: "dollars".into()
            },
        ]
    );

    // The aligner's words map back the same way; hyphenated numbers split.
    let aligned: Vec<(usize, String)> = align_words(L, &["$21", "now"])
        .into_iter()
        .map(|w| (w.word, w.text))
        .collect();
    assert_eq!(
        aligned,
        vec![
            (0, "TWENTY".to_string()),
            (0, "ONE".to_string()),
            (0, "DOLLARS".to_string()),
            (1, "NOW".to_string()),
        ]
    );

    check(
        L,
        &[("rock & roll", "rock and roll"), ("#5", "number five")],
    );
    // Digits inside other words are still said, never left for the aligner.
    check(L, &[("COVID-19", "COVID nineteen"), ("MP3", "MP three")]);
}

#[test]
fn unchanged_words_pass_through() {
    for s in [
        "Hello, world!",
        "don't stop",
        "café au lait",
        "I am here",
        "COVID",
        "\"quoted\" (words)",
        "e-mail",
    ] {
        assert!(unchanged(L, s), "{s:?} should pass through");
    }
    assert!(verbalise::<&str>(L, &[]).is_empty());
}
