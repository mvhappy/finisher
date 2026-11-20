//! Ukrainian numerals in every case: cardinals (each part declined, `до двадцяти п'яти`),
//! the counted noun's form a numeral governs, and ordinals (adjectival endings on the last
//! part only, `дві тисячі двадцять четвертому`). Animate accusatives are not distinguished.

use super::super::{Case, Gender};
use super::nouns::{MILLIARD, MILLION, Noun, THOUSAND, TRILLION};

/// The position of a case in the tables: nominative, genitive, dative, accusative,
/// instrumental, locative.
pub(crate) fn ci(c: Case) -> usize {
    match c {
        Case::Nom => 0,
        Case::Gen => 1,
        Case::Dat => 2,
        Case::Acc => 3,
        Case::Ins => 4,
        Case::Loc => 5,
    }
}

pub(crate) const CASES: [Case; 6] = [
    Case::Nom,
    Case::Gen,
    Case::Dat,
    Case::Acc,
    Case::Ins,
    Case::Loc,
];

type Row = [&'static str; 6];

/// 0–19 (masculine forms of 1 and 2).
const SMALL: [Row; 20] = [
    ["нуль", "нуля", "нулю", "нуль", "нулем", "нулі"],
    ["один", "одного", "одному", "один", "одним", "одному"],
    ["два", "двох", "двом", "два", "двома", "двох"],
    ["три", "трьох", "трьом", "три", "трьома", "трьох"],
    [
        "чотири",
        "чотирьох",
        "чотирьом",
        "чотири",
        "чотирма",
        "чотирьох",
    ],
    ["п'ять", "п'яти", "п'яти", "п'ять", "п'ятьма", "п'яти"],
    ["шість", "шести", "шести", "шість", "шістьма", "шести"],
    ["сім", "семи", "семи", "сім", "сьома", "семи"],
    ["вісім", "восьми", "восьми", "вісім", "вісьмома", "восьми"],
    [
        "дев'ять",
        "дев'яти",
        "дев'яти",
        "дев'ять",
        "дев'ятьма",
        "дев'яти",
    ],
    ["десять", "десяти", "десяти", "десять", "десятьма", "десяти"],
    [
        "одинадцять",
        "одинадцяти",
        "одинадцяти",
        "одинадцять",
        "одинадцятьма",
        "одинадцяти",
    ],
    [
        "дванадцять",
        "дванадцяти",
        "дванадцяти",
        "дванадцять",
        "дванадцятьма",
        "дванадцяти",
    ],
    [
        "тринадцять",
        "тринадцяти",
        "тринадцяти",
        "тринадцять",
        "тринадцятьма",
        "тринадцяти",
    ],
    [
        "чотирнадцять",
        "чотирнадцяти",
        "чотирнадцяти",
        "чотирнадцять",
        "чотирнадцятьма",
        "чотирнадцяти",
    ],
    [
        "п'ятнадцять",
        "п'ятнадцяти",
        "п'ятнадцяти",
        "п'ятнадцять",
        "п'ятнадцятьма",
        "п'ятнадцяти",
    ],
    [
        "шістнадцять",
        "шістнадцяти",
        "шістнадцяти",
        "шістнадцять",
        "шістнадцятьма",
        "шістнадцяти",
    ],
    [
        "сімнадцять",
        "сімнадцяти",
        "сімнадцяти",
        "сімнадцять",
        "сімнадцятьма",
        "сімнадцяти",
    ],
    [
        "вісімнадцять",
        "вісімнадцяти",
        "вісімнадцяти",
        "вісімнадцять",
        "вісімнадцятьма",
        "вісімнадцяти",
    ],
    [
        "дев'ятнадцять",
        "дев'ятнадцяти",
        "дев'ятнадцяти",
        "дев'ятнадцять",
        "дев'ятнадцятьма",
        "дев'ятнадцяти",
    ],
];
const ONE_FEM: Row = ["одна", "однієї", "одній", "одну", "однією", "одній"];
const ONE_NEUT: Row = ["одне", "одного", "одному", "одне", "одним", "одному"];
const TWO_FEM: Row = ["дві", "двох", "двом", "дві", "двома", "двох"];
/// 20–90.
const TENS: [Row; 8] = [
    [
        "двадцять",
        "двадцяти",
        "двадцяти",
        "двадцять",
        "двадцятьма",
        "двадцяти",
    ],
    [
        "тридцять",
        "тридцяти",
        "тридцяти",
        "тридцять",
        "тридцятьма",
        "тридцяти",
    ],
    ["сорок", "сорока", "сорока", "сорок", "сорока", "сорока"],
    [
        "п'ятдесят",
        "п'ятдесяти",
        "п'ятдесяти",
        "п'ятдесят",
        "п'ятдесятьма",
        "п'ятдесяти",
    ],
    [
        "шістдесят",
        "шістдесяти",
        "шістдесяти",
        "шістдесят",
        "шістдесятьма",
        "шістдесяти",
    ],
    [
        "сімдесят",
        "сімдесяти",
        "сімдесяти",
        "сімдесят",
        "сімдесятьма",
        "сімдесяти",
    ],
    [
        "вісімдесят",
        "вісімдесяти",
        "вісімдесяти",
        "вісімдесят",
        "вісімдесятьма",
        "вісімдесяти",
    ],
    [
        "дев'яносто",
        "дев'яноста",
        "дев'яноста",
        "дев'яносто",
        "дев'яноста",
        "дев'яноста",
    ],
];
/// 100–900.
const HUNDREDS: [Row; 9] = [
    ["сто", "ста", "ста", "сто", "ста", "ста"],
    [
        "двісті",
        "двохсот",
        "двомстам",
        "двісті",
        "двомастами",
        "двохстах",
    ],
    [
        "триста",
        "трьохсот",
        "трьомстам",
        "триста",
        "трьомастами",
        "трьохстах",
    ],
    [
        "чотириста",
        "чотирьохсот",
        "чотирьомстам",
        "чотириста",
        "чотирмастами",
        "чотирьохстах",
    ],
    [
        "п'ятсот",
        "п'ятисот",
        "п'ятистам",
        "п'ятсот",
        "п'ятьмастами",
        "п'ятистах",
    ],
    [
        "шістсот",
        "шестисот",
        "шестистам",
        "шістсот",
        "шістьмастами",
        "шестистах",
    ],
    [
        "сімсот",
        "семисот",
        "семистам",
        "сімсот",
        "сьомастами",
        "семистах",
    ],
    [
        "вісімсот",
        "восьмисот",
        "восьмистам",
        "вісімсот",
        "вісьмастами",
        "восьмистах",
    ],
    [
        "дев'ятсот",
        "дев'ятисот",
        "дев'ятистам",
        "дев'ятсот",
        "дев'ятьмастами",
        "дев'ятистах",
    ],
];
const BIG: [(u64, &Noun); 4] = [
    (1_000_000_000_000, &TRILLION),
    (1_000_000_000, &MILLIARD),
    (1_000_000, &MILLION),
    (1_000, &THOUSAND),
];

fn small(n: u64, g: Gender, c: Case) -> &'static str {
    match (n, g) {
        (1, Gender::Fem) => ONE_FEM[ci(c)],
        (1, Gender::Neut) => ONE_NEUT[ci(c)],
        (2, Gender::Fem) => TWO_FEM[ci(c)],
        _ => SMALL[n as usize][ci(c)],
    }
}

fn below1000(n: u64, g: Gender, c: Case) -> Vec<&'static str> {
    let mut out = Vec::new();
    if n >= 100 {
        out.push(HUNDREDS[(n / 100 - 1) as usize][ci(c)]);
    }
    let r = n % 100;
    if r >= 20 {
        out.push(TENS[(r / 10 - 2) as usize][ci(c)]);
        if !r.is_multiple_of(10) {
            out.push(small(r % 10, g, c));
        }
    } else if r > 0 {
        out.push(small(r, g, c));
    }
    out
}

/// The form of `noun` after the numeral `n` in case `c` (`None`: a fraction, genitive
/// singular). In the nominative and accusative the numeral governs (1 → singular, 2–4 →
/// nominative plural, 5–20 and 0 → genitive plural); in the other cases the noun takes the
/// case, singular after a final 1.
pub(crate) fn govern(noun: &Noun, n: Option<u64>, c: Case) -> &'static str {
    let Some(n) = n else {
        return noun.sg[ci(Case::Gen)];
    };
    let (l1, l2) = (n % 10, n % 100);
    let one = l1 == 1 && l2 != 11;
    match c {
        Case::Nom | Case::Acc => {
            if one {
                noun.sg[ci(c)]
            } else if (2..=4).contains(&l1) && !(12..=14).contains(&l2) {
                noun.pl[ci(Case::Nom)]
            } else {
                noun.pl[ci(Case::Gen)]
            }
        }
        _ if one => noun.sg[ci(c)],
        _ => noun.pl[ci(c)],
    }
}

/// `n` in gender `g` (of the counted noun) and case `c`. A bare thousand is `тисяча`.
pub(crate) fn cardinal(n: u64, g: Gender, c: Case) -> String {
    if n == 0 {
        return SMALL[0][ci(c)].to_string();
    }
    let mut rem = n;
    let mut words: Vec<&str> = Vec::new();
    for (v, noun) in BIG {
        let q = rem / v;
        if q > 0 {
            if !(q == 1 && v == 1000) {
                words.extend(below1000(q, noun.gender, c));
            }
            words.push(govern(noun, Some(q), c));
            rem %= v;
        }
    }
    words.extend(below1000(rem, g, c));
    words.join(" ")
}

const ORD_UNITS: [&str; 10] = [
    "",
    "перш",
    "друг",
    "трет",
    "четверт",
    "п'ят",
    "шост",
    "сьом",
    "восьм",
    "дев'ят",
];
const ORD_TEENS: [&str; 10] = [
    "десят",
    "одинадцят",
    "дванадцят",
    "тринадцят",
    "чотирнадцят",
    "п'ятнадцят",
    "шістнадцят",
    "сімнадцят",
    "вісімнадцят",
    "дев'ятнадцят",
];
const ORD_TENS: [&str; 10] = [
    "",
    "",
    "двадцят",
    "тридцят",
    "сороков",
    "п'ятдесят",
    "шістдесят",
    "сімдесят",
    "вісімдесят",
    "дев'яност",
];
const ORD_HUNDREDS: [&str; 10] = [
    "",
    "сот",
    "двохсот",
    "трьохсот",
    "чотирьохсот",
    "п'ятисот",
    "шестисот",
    "семисот",
    "восьмисот",
    "дев'ятисот",
];

/// The adjectival endings, per gender (masculine, feminine, neuter, plural) and case.
const HARD: [Row; 4] = [
    ["ий", "ого", "ому", "ий", "им", "ому"],
    ["а", "ої", "ій", "у", "ою", "ій"],
    ["е", "ого", "ому", "е", "им", "ому"],
    ["і", "их", "им", "і", "ими", "их"],
];
const SOFT: [Row; 4] = [
    ["ій", "ього", "ьому", "ій", "ім", "ьому"],
    ["я", "ьої", "ій", "ю", "ьою", "ій"],
    ["є", "ього", "ьому", "є", "ім", "ьому"],
    ["і", "іх", "ім", "і", "іми", "іх"],
];

/// The ordinal's words before the declined one, its stem, and whether the stem is soft
/// (`трет-`). `None` for 0 and numbers past the trillions.
fn ordinal_parts(n: u64) -> Option<(String, String, bool)> {
    if n == 0 || n > 999_999_999_999_999 {
        return None;
    }
    let head = |below: u64| {
        let h = n - n % below;
        if h > 0 {
            cardinal(h, Gender::Masc, Case::Nom)
        } else {
            String::new()
        }
    };
    let r = n % 100;
    if r > 0 {
        let mut prefix = head(100);
        let stem = if r < 10 {
            ORD_UNITS[r as usize]
        } else if r < 20 {
            ORD_TEENS[(r - 10) as usize]
        } else if r.is_multiple_of(10) {
            ORD_TENS[(r / 10) as usize]
        } else {
            let tens = TENS[(r / 10 - 2) as usize][0];
            prefix = if prefix.is_empty() {
                tens.to_string()
            } else {
                format!("{prefix} {tens}")
            };
            ORD_UNITS[(r % 10) as usize]
        };
        let soft = r % 10 == 3 && r != 13;
        return Some((prefix, stem.to_string(), soft));
    }
    let h = (n / 100) % 10;
    if h > 0 {
        return Some((head(1000), ORD_HUNDREDS[h as usize].to_string(), false));
    }
    // A round thousand, million, …: the multiplier's genitive joined to the stem
    // (`двохтисячний`, `п'ятимільйонний`).
    for (v, stem) in [
        (1_000_000_000_000, "трильйонн"),
        (1_000_000_000, "мільярдн"),
        (1_000_000, "мільйонн"),
        (1_000, "тисячн"),
    ] {
        let q = (n / v) % 1000;
        if n.is_multiple_of(v) && q > 0 {
            let mult = if q == 1 {
                String::new()
            } else {
                cardinal(q, Gender::Masc, Case::Gen).replace(' ', "")
            };
            return Some((head(v * 1000), format!("{mult}{stem}"), false));
        }
    }
    None
}

/// The four ordinal paradigms: index 0–2 for the genders, 3 for the plural.
pub(crate) fn paradigm(g: Gender, plural: bool) -> usize {
    match (plural, g) {
        (true, _) => 3,
        (_, Gender::Masc) => 0,
        (_, Gender::Fem) => 1,
        (_, Gender::Neut) => 2,
    }
}

/// `n` as an ordinal of paradigm `p` (see [`paradigm`]) in case `c`.
pub(crate) fn ordinal(n: u64, p: usize, c: Case) -> Option<String> {
    let (prefix, stem, soft) = ordinal_parts(n)?;
    let ending = if soft { SOFT[p][ci(c)] } else { HARD[p][ci(c)] };
    let word = format!("{stem}{ending}");
    Some(if prefix.is_empty() {
        word
    } else {
        format!("{prefix} {word}")
    })
}

/// Every form of the ordinal of `n`: (paradigm, case, words), masculine first.
pub(crate) fn ordinal_forms(n: u64) -> Vec<(usize, Case, String)> {
    let mut out = Vec::new();
    for p in 0..4 {
        for c in CASES {
            if let Some(s) = ordinal(n, p, c) {
                out.push((p, c, s));
            }
        }
    }
    out
}

/// The cardinal nominative of digit `d`.
pub(crate) fn digit(d: u32) -> &'static str {
    SMALL[d as usize % 10][0]
}
