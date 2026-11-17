//! Spanish number verbalisation (plan 8C Task 7, Decision 8). Cases written by us.

mod common;

use common::{check, unchanged};
use fin_speech::verbalise::{Lang, spoken_tokens};

const L: Lang = Lang::Es;

#[test]
fn cardinals() {
    check(
        L,
        &[
            ("0", "cero"),
            ("1", "uno"),
            ("15", "quince"),
            ("16", "dieciséis"),
            ("21", "veintiuno"),
            ("22", "veintidós"),
            ("30", "treinta"),
            ("31", "treinta y uno"),
            ("100", "cien"),
            ("101", "ciento uno"),
            ("200", "doscientos"),
            ("500", "quinientos"),
            ("999", "novecientos noventa y nueve"),
            ("1.000", "mil"),
            ("2.000", "dos mil"),
            ("21.000", "veintiún mil"),
            ("1.000.000", "un millón"),
            ("1.500.000", "un millón quinientos mil"),
            ("2.000.000", "dos millones"),
            ("1.000.000.000", "mil millones"),
            ("1 año", "un año"),
            ("1 persona", "una persona"),
            ("21 personas", "veintiuna personas"),
            ("200 personas", "doscientas personas"),
            ("-7", "menos siete"),
        ],
    );
}

#[test]
fn ordinals() {
    check(
        L,
        &[
            ("1.º", "primero"),
            ("1º", "primero"),
            ("1ª", "primera"),
            ("el 1er día", "el primer día"),
            ("3er", "tercer"),
            ("3.º", "tercero"),
            ("2.ª", "segunda"),
            ("5ª", "quinta"),
            ("7.º", "séptimo"),
            ("9.º", "noveno"),
            ("10.º", "décimo"),
            ("11.º", "undécimo"),
            ("12.º", "duodécimo"),
            ("13.º", "decimotercero"),
            ("20.º", "vigésimo"),
            ("21.º", "vigésimo primero"),
            ("50.º", "quincuagésimo"),
            ("100.º", "centésimo"),
        ],
    );
}

#[test]
fn decimals() {
    check(
        L,
        &[
            ("3,14", "tres coma catorce"),
            ("0,5", "cero coma cinco"),
            ("1,05", "uno coma cero cinco"),
            ("2.5", "dos punto cinco"),
            ("-1,5", "menos uno coma cinco"),
            (
                "1.234,56",
                "mil doscientos treinta y cuatro coma cincuenta y seis",
            ),
            ("0,125", "cero coma ciento veinticinco"),
        ],
    );
}

#[test]
fn currency() {
    check(
        L,
        &[
            ("$20", "veinte dólares"),
            ("$1", "un dólar"),
            ("20 €", "veinte euros"),
            ("€1", "un euro"),
            ("21 €", "veintiún euros"),
            ("5,50 €", "cinco euros con cincuenta céntimos"),
            ("$0,50", "cincuenta centavos"),
            ("£1", "una libra"),
            ("£200", "doscientas libras"),
            ("₴100", "cien grivnas"),
            ("R$20", "veinte reales"),
            ("€2 millones", "dos millones de euros"),
            ("$1 millón", "un millón de dólares"),
        ],
    );
}

#[test]
fn times() {
    check(
        L,
        &[
            ("7:30", "siete y media"),
            ("7:15", "siete y cuarto"),
            ("7:00", "siete en punto"),
            ("7:05", "siete y cinco"),
            ("19:45", "diecinueve y cuarenta y cinco"),
            ("1:00", "una en punto"),
            ("1:20", "una y veinte"),
            ("a las 9:10", "a las nueve y diez"),
            ("21:00", "veintiuna en punto"),
        ],
    );
}

#[test]
fn years() {
    check(
        L,
        &[
            ("en 1999", "en mil novecientos noventa y nueve"),
            ("en 2024", "en dos mil veinticuatro"),
            ("1492", "mil cuatrocientos noventa y dos"),
            ("desde 2001", "desde dos mil uno"),
            ("en 1810", "en mil ochocientos diez"),
            ("del 2000", "del dos mil"),
            ("en 1900", "en mil novecientos"),
        ],
    );
}

#[test]
fn percent() {
    check(
        L,
        &[
            ("25%", "veinticinco por ciento"),
            ("100 %", "cien por ciento"),
            ("1%", "uno por ciento"),
            ("21%", "veintiuno por ciento"),
            ("2,5%", "dos coma cinco por ciento"),
            ("-3%", "menos tres por ciento"),
            ("0,1%", "cero coma uno por ciento"),
        ],
    );
}

#[test]
fn mixed_tokens_map_back() {
    let pairs: Vec<(usize, String)> = spoken_tokens(L, &["cuesta", "$20"])
        .into_iter()
        .map(|t| (t.word, t.text))
        .collect();
    assert_eq!(
        pairs,
        vec![
            (0, "cuesta".into()),
            (1, "veinte".into()),
            (1, "dólares".into())
        ]
    );
    check(L, &[("pan & vino", "pan y vino")]);
}

#[test]
fn unchanged_words_pass_through() {
    for s in ["¿Qué tal, señor?", "¡Mañana!", "el niño", "«hola»"] {
        assert!(unchanged(L, s), "{s:?} should pass through");
    }
}

/// Review fix: a currency symbol after the amount follows the same money grammar as one
/// before it (`de euros` for whole millions), and the symbol still says the currency words.
#[test]
fn detached_symbol_uses_money_grammar() {
    check(
        L,
        &[
            ("1000000 €", "un millón de euros"),
            ("€1000000", "un millón de euros"),
            ("3000000 €", "tres millones de euros"),
            ("€3000000", "tres millones de euros"),
            ("2000 €", "dos mil euros"),
            ("€2000", "dos mil euros"),
            ("21 €", "veintiún euros"),
        ],
    );
    let words = ["1000000", "€"];
    assert_eq!(
        fin_speech::verbalise::verbalise(L, &words),
        vec![Some("un millón".to_string()), Some("de euros".to_string())]
    );
}
