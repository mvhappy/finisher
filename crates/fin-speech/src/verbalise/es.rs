//! Spanish: `uno` alone, `un`/`una` before a noun (`veintiún euros`, `veintiuna personas`),
//! hundreds agreeing in gender (`doscientas libras`), `mil millones` for 10⁹, ordinals from
//! `º`/`ª`/`er`, and times as `siete y media`.

use super::lex::{Cur, Num};
use super::{Agree, Ctx, Gender, Speaker, frac_cardinal, join, number, units_cents};

pub(crate) struct Es;

const UNITS: [&str; 30] = [
    "cero",
    "uno",
    "dos",
    "tres",
    "cuatro",
    "cinco",
    "seis",
    "siete",
    "ocho",
    "nueve",
    "diez",
    "once",
    "doce",
    "trece",
    "catorce",
    "quince",
    "dieciséis",
    "diecisiete",
    "dieciocho",
    "diecinueve",
    "veinte",
    "veintiuno",
    "veintidós",
    "veintitrés",
    "veinticuatro",
    "veinticinco",
    "veintiséis",
    "veintisiete",
    "veintiocho",
    "veintinueve",
];
const TENS: [&str; 10] = [
    "",
    "",
    "veinte",
    "treinta",
    "cuarenta",
    "cincuenta",
    "sesenta",
    "setenta",
    "ochenta",
    "noventa",
];
const HUNDREDS: [&str; 10] = [
    "",
    "ciento",
    "doscientos",
    "trescientos",
    "cuatrocientos",
    "quinientos",
    "seiscientos",
    "setecientos",
    "ochocientos",
    "novecientos",
];
const ORD_UNITS: [&str; 10] = [
    "", "primero", "segundo", "tercero", "cuarto", "quinto", "sexto", "séptimo", "octavo", "noveno",
];
const ORD_TENS: [&str; 10] = [
    "",
    "décimo",
    "vigésimo",
    "trigésimo",
    "cuadragésimo",
    "quincuagésimo",
    "sexagésimo",
    "septuagésimo",
    "octogésimo",
    "nonagésimo",
];
const ORD_HUNDREDS: [&str; 10] = [
    "",
    "centésimo",
    "ducentésimo",
    "tricentésimo",
    "cuadringentésimo",
    "quingentésimo",
    "sexcentésimo",
    "septingentésimo",
    "octingentésimo",
    "noningentésimo",
];
/// Nouns ending in `-a` that are masculine.
const MASC_A: [&str; 18] = [
    "día",
    "días",
    "dia",
    "dias",
    "problema",
    "problemas",
    "mapa",
    "mapas",
    "sistema",
    "sistemas",
    "programa",
    "programas",
    "tema",
    "temas",
    "idioma",
    "idiomas",
    "clima",
    "planeta",
];
/// Feminine nouns not ending in `-a`.
const FEM: [&str; 18] = [
    "vez", "veces", "mujer", "mujeres", "noche", "noches", "ciudad", "ciudades", "parte", "partes",
    "gente", "calle", "calles", "clase", "clases", "edad", "imagen", "flores",
];
/// Words after a number that are not its noun.
const STOP: [&str; 36] = [
    "de", "del", "y", "e", "o", "u", "a", "al", "en", "por", "para", "que", "con", "sin", "es",
    "son", "se", "la", "las", "el", "los", "lo", "más", "menos", "entre", "hasta", "desde",
    "sobre", "como", "pero", "ni", "si", "no", "ya", "muy", "mil",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// Counting: `uno`, `veintiuno`.
    Bare,
    /// Before a masculine noun: `un`, `veintiún`.
    Masc,
    Fem,
}

fn form(a: Agree) -> Form {
    match (a.gender, a.noun) {
        (Gender::Fem, _) => Form::Fem,
        (_, true) => Form::Masc,
        _ => Form::Bare,
    }
}

fn one(f: Form) -> &'static str {
    match f {
        Form::Bare => "uno",
        Form::Masc => "un",
        Form::Fem => "una",
    }
}

fn below100(n: u64, f: Form) -> String {
    match n {
        1 => one(f).to_string(),
        21 => match f {
            Form::Bare => "veintiuno",
            Form::Masc => "veintiún",
            Form::Fem => "veintiuna",
        }
        .to_string(),
        0..30 => UNITS[n as usize].to_string(),
        _ => match n % 10 {
            0 => TENS[(n / 10) as usize].to_string(),
            1 => format!("{} y {}", TENS[(n / 10) as usize], one(f)),
            u => format!("{} y {}", TENS[(n / 10) as usize], UNITS[u as usize]),
        },
    }
}

fn below1000(n: u64, f: Form) -> String {
    if n == 100 {
        return "cien".to_string();
    }
    let h = (n / 100) as usize;
    let hundreds = match (h, f) {
        (2.., Form::Fem) => format!("{}as", HUNDREDS[h].trim_end_matches("os")),
        _ => HUNDREDS[h].to_string(),
    };
    let rest = if !n.is_multiple_of(100) {
        below100(n % 100, f)
    } else {
        String::new()
    };
    join(&[&hundreds, &rest])
}

fn below_million(n: u64, f: Form) -> String {
    let (t, r) = (n / 1000, n % 1000);
    let thousands = match t {
        0 => String::new(),
        1 => "mil".to_string(),
        _ => {
            let tf = if f == Form::Fem {
                Form::Fem
            } else {
                Form::Masc
            };
            format!("{} mil", below1000(t, tf))
        }
    };
    let rest = if r > 0 {
        below1000(r, f)
    } else {
        String::new()
    };
    join(&[&thousands, &rest])
}

fn cardinal(n: u64, f: Form) -> String {
    if n == 0 {
        return UNITS[0].to_string();
    }
    let (b, m, r) = (
        n / 1_000_000_000_000,
        (n / 1_000_000) % 1_000_000,
        n % 1_000_000,
    );
    let big = |q: u64, one: &str, many: &str| match q {
        0 => String::new(),
        1 => format!("un {one}"),
        _ => format!("{} {many}", below_million(q, Form::Masc)),
    };
    let rest = if r > 0 {
        below_million(r, f)
    } else {
        String::new()
    };
    join(&[
        &big(b, "billón", "billones"),
        &big(m, "millón", "millones"),
        &rest,
    ])
}

fn ordinal_words(n: u64) -> Option<String> {
    if n == 0 || n > 1999 {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if n >= 1000 {
        parts.push("milésimo".to_string());
    }
    let h = ((n / 100) % 10) as usize;
    if h > 0 {
        parts.push(ORD_HUNDREDS[h].to_string());
    }
    let r = (n % 100) as usize;
    match r {
        0 => {}
        11 => parts.push("undécimo".to_string()),
        12 => parts.push("duodécimo".to_string()),
        13..=19 => parts.push(format!("decimo{}", ORD_UNITS[r - 10])),
        _ => {
            if r >= 10 {
                parts.push(ORD_TENS[r / 10].to_string());
            }
            if !r.is_multiple_of(10) {
                parts.push(ORD_UNITS[r % 10].to_string());
            }
        }
    }
    Some(parts.join(" "))
}

/// The gender of an ordinal suffix (`º`, `ª`, `er`, `ra`, …); `None` if `s` is not one.
fn ordinal_suffix(s: &str) -> Option<(Gender, bool)> {
    let s = s.strip_prefix('.').unwrap_or(s);
    match s {
        "º" | "°" | "o" | "ro" | "do" | "to" | "vo" | "no" | "mo" | "ero" => {
            Some((Gender::Masc, false))
        }
        "ª" | "a" | "ra" | "da" | "ta" | "va" | "na" | "ma" | "era" => Some((Gender::Fem, false)),
        "er" => Some((Gender::Masc, true)),
        _ => None,
    }
}

fn names(cur: Cur) -> [&'static str; 4] {
    match cur {
        Cur::Usd => ["dólar", "dólares", "centavo", "centavos"],
        Cur::Eur => ["euro", "euros", "céntimo", "céntimos"],
        Cur::Gbp => ["libra", "libras", "penique", "peniques"],
        Cur::Uah => ["grivna", "grivnas", "kópek", "kópeks"],
        Cur::Brl => ["real", "reales", "centavo", "centavos"],
    }
}

impl Speaker for Es {
    fn decimal_sep(&self) -> char {
        ','
    }

    fn agree(&self, c: &Ctx, i: usize, _n: &Num) -> Agree {
        let next = c.next(i);
        if next.is_empty() || !next.chars().all(char::is_alphabetic) || STOP.contains(&next) {
            return Agree::BARE;
        }
        let fem = FEM.contains(&next)
            || ((next.ends_with('a') || next.ends_with("as")) && !MASC_A.contains(&next));
        Agree::noun(if fem { Gender::Fem } else { Gender::Masc })
    }

    fn cardinal(&self, n: u64, a: Agree) -> String {
        cardinal(n, form(a))
    }

    fn digit(&self, d: u32) -> &'static str {
        UNITS[d as usize % 10]
    }

    fn decimal(&self, n: &Num, _a: Agree) -> String {
        let int = if n.int.is_empty() {
            UNITS[0].to_string()
        } else {
            number(
                self,
                &Num {
                    int: n.int.clone(),
                    frac: None,
                },
                Agree::BARE,
            )
        };
        let (sep, f) = n.frac.clone().unwrap_or_default();
        let word = if sep == '.' { "punto" } else { "coma" };
        join(&[&int, word, &frac_cardinal(self, &f)])
    }

    fn ordinal(&self, n: u64, suffix: &str, _a: Agree) -> Option<String> {
        let (g, apocope) = ordinal_suffix(suffix)?;
        let mut s = ordinal_words(n)?;
        if apocope {
            for (full, short) in [("primero", "primer"), ("tercero", "tercer")] {
                if let Some(head) = s.strip_suffix(full) {
                    s = format!("{head}{short}");
                }
            }
        }
        if g == Gender::Fem {
            s = s
                .split(' ')
                .map(|w| match w.strip_suffix('o') {
                    Some(t) => format!("{t}a"),
                    None => w.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
        Some(s)
    }

    fn percent(&self, _n: &Num, _a: Agree) -> String {
        "por ciento".to_string()
    }

    fn percent_agree(&self, _a: Agree) -> Agree {
        Agree::BARE
    }

    fn money(&self, cur: Cur, n: &Num, a: Agree) -> String {
        let [one, many, cent, cents] = names(cur);
        let Some((u, c)) = units_cents(n) else {
            return format!("{} {many}", number(self, n, Agree::BARE));
        };
        let units = |u: u64| {
            let de = if u >= 1_000_000 && u.is_multiple_of(1_000_000) {
                "de "
            } else {
                ""
            };
            let name = if u == 1 { one } else { many };
            format!("{} {de}{name}", cardinal(u, form(a)))
        };
        let cents_words = |c: u64| {
            let name = if c == 1 { cent } else { cents };
            format!("{} {name}", cardinal(c, Form::Masc))
        };
        if n.frac.is_none() || c == 0 {
            units(u)
        } else if u == 0 {
            cents_words(c)
        } else {
            format!("{} con {}", units(u), cents_words(c))
        }
    }

    fn currency(&self, cur: Cur, n: &Num, _a: Agree) -> String {
        names(cur)[if n.count() == Some(1) { 0 } else { 1 }].to_string()
    }

    fn currency_gender(&self, cur: Cur) -> Gender {
        match cur {
            Cur::Gbp | Cur::Uah => Gender::Fem,
            _ => Gender::Masc,
        }
    }

    fn scale(&self, c: &Ctx, j: usize, cur: Cur, _n: &Num, _a: Agree) -> Option<String> {
        let de = match c.fold(j) {
            "mil" => "",
            "millón" | "millon" | "millones" | "billón" | "billon" | "billones" => "de ",
            _ => return None,
        };
        Some(format!("{} {de}{}", c.core(j), names(cur)[1]))
    }

    fn time(&self, h: u32, m: u32, _a: Agree) -> String {
        let hour = cardinal(u64::from(h), Form::Fem);
        let minutes = match m {
            0 => "en punto".to_string(),
            15 => "y cuarto".to_string(),
            30 => "y media".to_string(),
            _ => format!("y {}", cardinal(u64::from(m), Form::Bare)),
        };
        format!("{hour} {minutes}")
    }

    fn sign(&self, minus: bool) -> &'static str {
        if minus { "menos" } else { "más" }
    }

    fn and(&self) -> &'static str {
        "y"
    }
}
