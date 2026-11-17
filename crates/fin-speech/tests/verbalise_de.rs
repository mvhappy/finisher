//! German number verbalisation (plan 8C Task 7, Decision 8). Cases written by us.

mod common;

use common::{check, unchanged};
use fin_speech::verbalise::{Lang, spoken_tokens, verbalise};

const L: Lang = Lang::De;

#[test]
fn cardinals() {
    check(
        L,
        &[
            ("0", "null"),
            ("1", "eins"),
            ("7", "sieben"),
            ("11", "elf"),
            ("12", "zwölf"),
            ("16", "sechzehn"),
            ("17", "siebzehn"),
            ("21", "einundzwanzig"),
            ("30", "dreißig"),
            ("60", "sechzig"),
            ("70", "siebzig"),
            ("99", "neunundneunzig"),
            ("100", "einhundert"),
            ("101", "einhunderteins"),
            ("1.000", "eintausend"),
            ("12.345", "zwölftausenddreihundertfünfundvierzig"),
            ("1.000.000", "eine Million"),
            ("2.000.000", "zwei Millionen"),
            ("3.500.000", "drei Millionen fünfhunderttausend"),
            ("1000000000", "eine Milliarde"),
            ("1 Minute", "eine Minute"),
            ("1 Tag", "ein Tag"),
            ("-4 Grad", "minus vier Grad"),
        ],
    );
}

#[test]
fn ordinals() {
    check(
        L,
        &[
            ("am 3. Oktober", "am dritten Oktober"),
            ("der 1. Platz", "der erste Platz"),
            ("zum 2. Mal", "zum zweiten Mal"),
            ("der 7. Tag", "der siebte Tag"),
            ("die 8. Klasse", "die achte Klasse"),
            ("am 20. Mai", "am zwanzigsten Mai"),
            ("am 31. Dezember", "am einunddreißigsten Dezember"),
            ("den 3. März", "den dritten März"),
            ("das 100. Jubiläum", "das einhundertste Jubiläum"),
            ("der 101. Gast", "der einhunderterste Gast"),
            ("im 19. Jahrhundert", "im neunzehnten Jahrhundert"),
            ("im Jahr 2024.", "im Jahr zweitausendvierundzwanzig"),
        ],
    );
}

#[test]
fn decimals() {
    check(
        L,
        &[
            ("3,14", "drei Komma eins vier"),
            ("0,5", "null Komma fünf"),
            ("1,5", "eins Komma fünf"),
            ("1,05", "eins Komma null fünf"),
            ("-2,5", "minus zwei Komma fünf"),
            ("1.234,5", "eintausendzweihundertvierunddreißig Komma fünf"),
            ("2.5", "zwei Punkt fünf"),
        ],
    );
}

#[test]
fn currency() {
    check(
        L,
        &[
            ("20 €", "zwanzig Euro"),
            ("20€", "zwanzig Euro"),
            ("€20", "zwanzig Euro"),
            ("1 €", "ein Euro"),
            ("5,50 €", "fünf Euro fünfzig"),
            ("0,99 €", "neunundneunzig Cent"),
            ("1,01 €", "ein Euro eins"),
            ("$100", "einhundert Dollar"),
            ("£3", "drei Pfund"),
            ("100 ₴", "einhundert Griwna"),
            ("R$20", "zwanzig Real"),
            ("€2 Millionen", "zwei Millionen Euro"),
            ("$1 Milliarde", "eine Milliarde Dollar"),
        ],
    );
}

#[test]
fn times() {
    check(
        L,
        &[
            ("7:30", "sieben Uhr dreißig"),
            ("7:00", "sieben Uhr"),
            ("7:05", "sieben Uhr fünf"),
            ("19:45", "neunzehn Uhr fünfundvierzig"),
            ("1:15", "ein Uhr fünfzehn"),
            ("0:30", "null Uhr dreißig"),
            ("um 7:30 Uhr", "um sieben Uhr dreißig"),
            ("um 7.30 Uhr", "um sieben Uhr dreißig"),
            ("um 7 Uhr", "um sieben Uhr"),
            ("um 1 Uhr", "um ein Uhr"),
        ],
    );
}

#[test]
fn years() {
    check(
        L,
        &[
            ("im Jahr 1999", "im Jahr neunzehnhundertneunundneunzig"),
            ("seit 1989", "seit neunzehnhundertneunundachtzig"),
            ("im Jahr 2024", "im Jahr zweitausendvierundzwanzig"),
            (
                "von 1914 bis 1918",
                "von neunzehnhundertvierzehn bis neunzehnhundertachtzehn",
            ),
            ("im Mai 1945", "im Mai neunzehnhundertfünfundvierzig"),
            ("im Jahr 1900", "im Jahr neunzehnhundert"),
            ("1100", "eintausendeinhundert"),
            ("2000", "zweitausend"),
        ],
    );
}

#[test]
fn percent() {
    check(
        L,
        &[
            ("25 %", "fünfundzwanzig Prozent"),
            ("25%", "fünfundzwanzig Prozent"),
            ("1 %", "ein Prozent"),
            ("2,5 %", "zwei Komma fünf Prozent"),
            ("100 %", "einhundert Prozent"),
            ("-3 %", "minus drei Prozent"),
            ("0,1 %", "null Komma eins Prozent"),
        ],
    );
}

#[test]
fn mixed_tokens_map_back() {
    let words = ["um", "7:30", "Uhr"];
    assert_eq!(
        verbalise(L, &words),
        vec![
            None,
            Some("sieben Uhr dreißig".to_string()),
            Some(String::new())
        ]
    );
    let words = ["5", "€"];
    let pairs: Vec<(usize, String)> = spoken_tokens(L, &words)
        .into_iter()
        .map(|t| (t.word, t.text))
        .collect();
    assert_eq!(pairs, vec![(0, "fünf".into()), (1, "Euro".into())]);
    check(L, &[("Salz & Pfeffer", "Salz und Pfeffer")]);
}

#[test]
fn unchanged_words_pass_through() {
    for s in [
        "Guten Morgen, Welt!",
        "Straße und Größe",
        "Das ist gut.",
        "„Zitat“",
        "E-Mail",
    ] {
        assert!(unchanged(L, s), "{s:?} should pass through");
    }
}

/// Review fix: an article or contracted preposition makes `N.` an ordinal at any size (it fell
/// back to a cardinal above 99 or three digits). A bare preposition (`bis`, `seit`, `ab`)
/// before a full stop is usually a sentence end, so it stays a cardinal unless a month follows.
#[test]
fn ordinals_of_any_size() {
    check(
        L,
        &[
            ("am 100. Tag", "am einhundertsten Tag"),
            ("zum 250. Mal", "zum zweihundertfünfzigsten Mal"),
            ("der 1000. Gast", "der eintausendste Gast"),
            ("der 1001. Gast", "der eintausenderste Gast"),
            ("die 12.000. Besucherin", "die zwölftausendste Besucherin"),
            ("der 1.000.000. Besucher", "der einmillionste Besucher"),
            ("der 2.000.000. Besucher", "der zweimillionste Besucher"),
            (
                "der 1.000.003. Besucher",
                "der eine Million dritte Besucher",
            ),
            ("bis 2024.", "bis zweitausendvierundzwanzig"),
            ("seit 1989.", "seit neunzehnhundertneunundachtzig"),
            ("Kinder ab 3.", "Kinder ab drei"),
            ("ab 3. Oktober", "ab dritten Oktober"),
        ],
    );
}

/// Review fix: after a dative or genitive preposition `der` is feminine dative or genitive (or
/// genitive plural), so the ordinal takes `-en`, not the nominative `-e`. `der` with no such
/// preposition before it stays nominative, and `die`/`das` after a preposition are accusative
/// (`-e`).
#[test]
fn ordinals_after_preposition_der() {
    check(
        L,
        &[
            ("in der 90. Minute", "in der neunzigsten Minute"),
            ("In der 90. Minute", "In der neunzigsten Minute"),
            ("mit der 3. Klasse", "mit der dritten Klasse"),
            ("in der 100. Minute", "in der einhundertsten Minute"),
            ("während der 2. Halbzeit", "während der zweiten Halbzeit"),
            ("über der 4. Etage", "über der vierten Etage"),
            ("Über der 4. Etage", "Über der vierten Etage"),
            ("der 3. Platz", "der dritte Platz"),
            (
                "Heute ist der 3. Platz frei",
                "Heute ist der dritte Platz frei",
            ),
            ("in die 3. Klasse", "in die dritte Klasse"),
        ],
    );
}

/// Review fix: a bare `ihr` is no ordinal trigger. It is a nominative possessive (`ihr 50.
/// Geburtstag`, which would take `-er`), a dative pronoun (`mit ihr`) or the plural `ihr`, and the
/// ending is not derivable from it, so `N.` after it reads as a cardinal like any other
/// unmarked number.
#[test]
fn ordinal_not_triggered_by_ihr() {
    check(L, &[("ihr 50. Geburtstag", "ihr fünfzig Geburtstag")]);
}

/// Review fix: in a whole-scale ordinal every `eine` before a scale word becomes `ein`, not
/// only the first (`einmilliardeeinmillionste`).
#[test]
fn whole_scale_ordinal_every_eine() {
    check(
        L,
        &[
            (
                "der 1.001.000.000. Besucher",
                "der einmilliardeeinmillionste Besucher",
            ),
            ("der 1.000.000.000. Besucher", "der einmilliardste Besucher"),
        ],
    );
}

/// Review fix: the preposition must stand in the same clause. A separable-verb particle ending
/// the clause before (`gab auf.`, `Komm mit!`, `rief an,`) is no preposition, and a capitalised
/// `Der` opens a sentence, so the ordinal stays nominative.
#[test]
fn preposition_der_stops_at_clause_boundary() {
    check(
        L,
        &[
            (
                "Er gab auf. Der 3. Platz ging an Anna.",
                "Er gab auf. Der dritte Platz ging an Anna.",
            ),
            ("Komm mit! Der 3. Wagen", "Komm mit! Der dritte Wagen"),
            ("Er rief an, der 3. Anruf", "Er rief an, der dritte Anruf"),
            ("Er kam an; der 3. Zug", "Er kam an; der dritte Zug"),
            ("Er sah zu: der 3. Wagen", "Er sah zu: der dritte Wagen"),
        ],
    );
}

/// Review fix: `ab` and the less common dative or genitive prepositions are in the list.
#[test]
fn ordinals_after_more_prepositions() {
    check(
        L,
        &[
            ("ab der 46. Minute", "ab der sechsundvierzigsten Minute"),
            ("ab der 3. Klasse", "ab der dritten Klasse"),
            ("aufgrund der 2. Welle", "aufgrund der zweiten Welle"),
            (
                "anlässlich der 50. Feier",
                "anlässlich der fünfzigsten Feier",
            ),
            ("gemäß der 4. Fassung", "gemäß der vierten Fassung"),
            ("binnen der 1. Woche", "binnen der ersten Woche"),
        ],
    );
}
