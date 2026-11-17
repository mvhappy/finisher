//! French number verbalisation (plan 8C Task 7, Decision 8). Cases written by us.

mod common;

use common::{check, unchanged};
use fin_speech::verbalise::{Lang, spoken_tokens};

const L: Lang = Lang::Fr;

#[test]
fn cardinals() {
    check(
        L,
        &[
            ("0", "zéro"),
            ("1", "un"),
            ("16", "seize"),
            ("17", "dix-sept"),
            ("21", "vingt et un"),
            ("22", "vingt-deux"),
            ("70", "soixante-dix"),
            ("71", "soixante et onze"),
            ("77", "soixante-dix-sept"),
            ("80", "quatre-vingts"),
            ("81", "quatre-vingt-un"),
            ("91", "quatre-vingt-onze"),
            ("99", "quatre-vingt-dix-neuf"),
            ("100", "cent"),
            ("101", "cent un"),
            ("200", "deux cents"),
            ("201", "deux cent un"),
            ("1000", "mille"),
            ("2000", "deux mille"),
            ("80\u{202f}000", "quatre-vingt mille"),
            ("200\u{a0}000", "deux cent mille"),
            ("1\u{202f}000\u{202f}000", "un million"),
            ("2\u{202f}000\u{202f}000", "deux millions"),
            ("1000000000", "un milliard"),
            ("1 personne", "une personne"),
            ("-5", "moins cinq"),
        ],
    );
}

#[test]
fn ordinals() {
    check(
        L,
        &[
            ("1er", "premier"),
            ("1re", "première"),
            ("1ère", "première"),
            ("2e", "deuxième"),
            ("2ème", "deuxième"),
            ("2nd", "second"),
            ("2nde", "seconde"),
            ("3e", "troisième"),
            ("4e", "quatrième"),
            ("5e", "cinquième"),
            ("9e", "neuvième"),
            ("11e", "onzième"),
            ("21e", "vingt et unième"),
            ("80e", "quatre-vingtième"),
            ("100e", "centième"),
            ("1000e", "millième"),
            ("le 1er janvier", "le premier janvier"),
        ],
    );
}

#[test]
fn decimals() {
    check(
        L,
        &[
            ("3,14", "trois virgule quatorze"),
            ("0,5", "zéro virgule cinq"),
            ("1,05", "un virgule zéro cinq"),
            ("-2,5", "moins deux virgule cinq"),
            ("2.5", "deux point cinq"),
            ("12,75", "douze virgule soixante-quinze"),
        ],
    );
}

#[test]
fn currency() {
    check(
        L,
        &[
            ("20 €", "vingt euros"),
            ("1 €", "un euro"),
            ("5,50 €", "cinq euros cinquante"),
            ("1,50 €", "un euro cinquante"),
            ("0,99 €", "quatre-vingt-dix-neuf centimes"),
            ("$100", "cent dollars"),
            ("£1", "une livre"),
            ("21 £", "vingt et une livres"),
            ("₴100", "cent hryvnias"),
            ("R$20", "vingt réaux"),
            ("€2 millions", "deux millions d'euros"),
            ("$1 million", "un million de dollars"),
        ],
    );
}

#[test]
fn times() {
    check(
        L,
        &[
            ("7h30", "sept heures trente"),
            ("7h", "sept heures"),
            ("1h", "une heure"),
            ("7h05", "sept heures cinq"),
            ("19h45", "dix-neuf heures quarante-cinq"),
            ("7:30", "sept heures trente"),
            ("12h00", "douze heures"),
            ("0h30", "zéro heure trente"),
            ("21h", "vingt et une heures"),
            ("à 7 h 30", "à sept heures trente"),
        ],
    );
}

#[test]
fn years() {
    check(
        L,
        &[
            ("en 1999", "en mille neuf cent quatre-vingt-dix-neuf"),
            ("en 2024", "en deux mille vingt-quatre"),
            ("1789", "mille sept cent quatre-vingt-neuf"),
            ("en 2000", "en deux mille"),
            ("en 1900", "en mille neuf cents"),
            ("en 1515", "en mille cinq cent quinze"),
        ],
    );
}

#[test]
fn percent() {
    check(
        L,
        &[
            ("25 %", "vingt-cinq pour cent"),
            ("25%", "vingt-cinq pour cent"),
            ("100 %", "cent pour cent"),
            ("2,5 %", "deux virgule cinq pour cent"),
            ("1 %", "un pour cent"),
            ("-3 %", "moins trois pour cent"),
            ("80 %", "quatre-vingts pour cent"),
        ],
    );
}

#[test]
fn mixed_tokens_map_back() {
    let pairs: Vec<(usize, String)> = spoken_tokens(L, &["à", "7h30"])
        .into_iter()
        .map(|t| (t.word, t.text))
        .collect();
    assert_eq!(
        pairs,
        vec![
            (0, "à".into()),
            (1, "sept".into()),
            (1, "heures".into()),
            (1, "trente".into())
        ]
    );
    check(L, &[("pain & vin", "pain et vin")]);
}

#[test]
fn unchanged_words_pass_through() {
    for s in [
        "Ça va, l'homme ?",
        "« Bonjour » !",
        "aujourd'hui",
        "Noël et Pâques",
    ] {
        assert!(unchanged(L, s), "{s:?} should pass through");
    }
}

/// Review fix: a currency symbol after the amount follows the same money grammar as one
/// before it (`d'euros` for whole millions), and the symbol still says the currency words.
#[test]
fn detached_symbol_uses_money_grammar() {
    check(
        L,
        &[
            ("1000000 €", "un million d'euros"),
            ("€1000000", "un million d'euros"),
            ("1\u{202f}000\u{202f}000 €", "un million d'euros"),
            ("3000000 €", "trois millions d'euros"),
            ("€3000000", "trois millions d'euros"),
            ("2000 €", "deux mille euros"),
            ("€2000", "deux mille euros"),
            ("1 €", "un euro"),
        ],
    );
    let words = ["1000000", "€"];
    assert_eq!(
        fin_speech::verbalise::verbalise(L, &words),
        vec![Some("un million".to_string()), Some("d'euros".to_string())]
    );
}
