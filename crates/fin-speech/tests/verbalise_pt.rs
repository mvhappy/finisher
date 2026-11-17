//! Portuguese (pt-BR conventions) number verbalisation (plan 8C Task 7, Decision 8). Cases
//! written by us.

mod common;

use common::{check, unchanged};
use fin_speech::verbalise::{Lang, spoken_tokens, verbalise};

const L: Lang = Lang::Pt;

#[test]
fn cardinals() {
    check(
        L,
        &[
            ("0", "zero"),
            ("1", "um"),
            ("14", "quatorze"),
            ("16", "dezesseis"),
            ("17", "dezessete"),
            ("19", "dezenove"),
            ("21", "vinte e um"),
            ("100", "cem"),
            ("101", "cento e um"),
            ("200", "duzentos"),
            ("345", "trezentos e quarenta e cinco"),
            ("1.000", "mil"),
            ("1.001", "mil e um"),
            ("1.100", "mil e cem"),
            ("1.234", "mil duzentos e trinta e quatro"),
            ("2.000", "dois mil"),
            ("1.000.000", "um milhão"),
            ("2.000.000", "dois milhões"),
            ("1.000.000.000", "um bilhão"),
            ("1 pessoa", "uma pessoa"),
            ("2 pessoas", "duas pessoas"),
            ("200 pessoas", "duzentas pessoas"),
            ("2 dias", "dois dias"),
            ("-5", "menos cinco"),
        ],
    );
}

#[test]
fn ordinals() {
    check(
        L,
        &[
            ("1º", "primeiro"),
            ("1ª", "primeira"),
            ("1.º", "primeiro"),
            ("2º", "segundo"),
            ("2ª", "segunda"),
            ("3º", "terceiro"),
            ("4º", "quarto"),
            ("7º", "sétimo"),
            ("9º", "nono"),
            ("10º", "décimo"),
            ("11º", "décimo primeiro"),
            ("20º", "vigésimo"),
            ("21ª", "vigésima primeira"),
            ("50º", "quinquagésimo"),
            ("100º", "centésimo"),
            ("200º", "ducentésimo"),
            ("1000º", "milésimo"),
        ],
    );
}

#[test]
fn decimals() {
    check(
        L,
        &[
            ("3,14", "três vírgula quatorze"),
            ("0,5", "zero vírgula cinco"),
            ("1,05", "um vírgula zero cinco"),
            ("-2,5", "menos dois vírgula cinco"),
            ("2.5", "dois ponto cinco"),
            ("12,75", "doze vírgula setenta e cinco"),
        ],
    );
}

#[test]
fn currency() {
    check(
        L,
        &[
            ("R$ 20", "vinte reais"),
            ("R$20", "vinte reais"),
            ("R$ 1", "um real"),
            ("R$ 20,50", "vinte reais e cinquenta centavos"),
            ("R$ 0,50", "cinquenta centavos"),
            ("R$ 1,01", "um real e um centavo"),
            ("$100", "cem dólares"),
            ("US$ 5", "cinco dólares"),
            ("€1", "um euro"),
            ("£2", "duas libras"),
            ("₴100", "cem grívnias"),
            ("R$ 2 milhões", "dois milhões de reais"),
            ("R$ 1 milhão", "um milhão de reais"),
        ],
    );
}

#[test]
fn times() {
    check(
        L,
        &[
            ("7:30", "sete e trinta"),
            ("7h30", "sete e trinta"),
            ("às 7h", "às sete horas"),
            ("1h", "uma hora"),
            ("2h", "duas horas"),
            ("12h30", "doze e trinta"),
            ("7:05", "sete e cinco"),
            ("19:45", "dezenove e quarenta e cinco"),
            ("7:00", "sete horas"),
            ("21h", "vinte e uma horas"),
            ("1:15", "uma e quinze"),
        ],
    );
}

#[test]
fn years() {
    check(
        L,
        &[
            ("em 1999", "em mil novecentos e noventa e nove"),
            ("em 2024", "em dois mil e vinte e quatro"),
            ("1500", "mil e quinhentos"),
            ("em 1822", "em mil oitocentos e vinte e dois"),
            ("em 2000", "em dois mil"),
            ("em 1900", "em mil e novecentos"),
            ("2010", "dois mil e dez"),
        ],
    );
}

#[test]
fn percent() {
    check(
        L,
        &[
            ("25%", "vinte e cinco por cento"),
            ("100%", "cem por cento"),
            ("1%", "um por cento"),
            ("2,5%", "dois vírgula cinco por cento"),
            ("-3%", "menos três por cento"),
            ("50 %", "cinquenta por cento"),
            ("0,1%", "zero vírgula um por cento"),
        ],
    );
}

#[test]
fn mixed_tokens_map_back() {
    let words = ["custa", "R$", "20"];
    assert_eq!(
        verbalise(L, &words),
        vec![None, Some(String::new()), Some("vinte reais".to_string())]
    );
    let pairs: Vec<(usize, String)> = spoken_tokens(L, &words)
        .into_iter()
        .map(|t| (t.word, t.text))
        .collect();
    assert_eq!(
        pairs,
        vec![
            (0, "custa".into()),
            (2, "vinte".into()),
            (2, "reais".into())
        ]
    );
    check(L, &[("arroz & feijão", "arroz e feijão")]);
}

#[test]
fn unchanged_words_pass_through() {
    for s in ["Olá, tudo bem?", "não é?", "São Paulo", "ação e coração"] {
        assert!(unchanged(L, s), "{s:?} should pass through");
    }
}

/// Review fix: a currency symbol after the amount follows the same money grammar as one
/// before it (`de reais` for whole millions), and the symbol still says the currency words.
#[test]
fn detached_symbol_uses_money_grammar() {
    check(
        L,
        &[
            ("1000000 R$", "um milhão de reais"),
            ("R$1000000", "um milhão de reais"),
            ("R$ 1000000", "um milhão de reais"),
            ("3000000 €", "três milhões de euros"),
            ("€3000000", "três milhões de euros"),
            ("2000 €", "dois mil euros"),
            ("1 R$", "um real"),
        ],
    );
    let words = ["1000000", "R$"];
    assert_eq!(
        fin_speech::verbalise::verbalise(L, &words),
        vec![Some("um milhão".to_string()), Some("de reais".to_string())]
    );
}
