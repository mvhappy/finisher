//! French (France): `vingt et un`, `soixante-dix`, `quatre-vingts` (the plural `s` dropped
//! before `mille` and other numbers), `un`/`une` with the noun's gender, `-ième` ordinals,
//! clock times as `7h30` → `sept heures trente`. Belgian and Swiss `septante`/`nonante` are
//! not read.

use super::lex::{self, Cur, Num};
use super::{Agree, Ctx, Gender, Speaker, frac_cardinal, join, number, units_cents};

pub(crate) struct Fr;

const UNITS: [&str; 17] = [
    "zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf", "dix", "onze",
    "douze", "treize", "quatorze", "quinze", "seize",
];
const TENS: [&str; 7] = [
    "",
    "",
    "vingt",
    "trente",
    "quarante",
    "cinquante",
    "soixante",
];
const BIG: [(u64, &str, &str); 3] = [
    (1_000_000_000_000, "billion", "billions"),
    (1_000_000_000, "milliard", "milliards"),
    (1_000_000, "million", "millions"),
];
/// Feminine nouns that make `1` read `une`.
const FEM: [&str; 34] = [
    "personne",
    "personnes",
    "heure",
    "heures",
    "minute",
    "minutes",
    "seconde",
    "secondes",
    "semaine",
    "semaines",
    "fois",
    "année",
    "années",
    "journée",
    "journées",
    "fille",
    "filles",
    "femme",
    "femmes",
    "voiture",
    "voitures",
    "page",
    "pages",
    "maison",
    "maisons",
    "ville",
    "villes",
    "chose",
    "choses",
    "nuit",
    "nuits",
    "tonne",
    "tonnes",
    "image",
];

fn unit(n: u64, fem: bool) -> &'static str {
    if n == 1 && fem {
        "une"
    } else {
        UNITS[n as usize]
    }
}

fn below20(n: u64, fem: bool) -> String {
    if n < 17 {
        unit(n, fem).to_string()
    } else {
        format!("dix-{}", UNITS[(n - 10) as usize])
    }
}

/// `s`: the plural `s` of `quatre-vingts` is written (the number ends here).
fn below100(n: u64, fem: bool, s: bool) -> String {
    match n {
        0..20 => below20(n, fem),
        20..70 => match n % 10 {
            0 => TENS[(n / 10) as usize].to_string(),
            1 => format!("{} et {}", TENS[(n / 10) as usize], unit(1, fem)),
            u => format!("{}-{}", TENS[(n / 10) as usize], UNITS[u as usize]),
        },
        71 => "soixante et onze".to_string(),
        70..80 => format!("soixante-{}", below20(n - 60, fem)),
        80 if s => "quatre-vingts".to_string(),
        80 => "quatre-vingt".to_string(),
        _ => format!("quatre-vingt-{}", below20(n - 80, fem)),
    }
}

fn below1000(n: u64, fem: bool, s: bool) -> String {
    let (h, r) = (n / 100, n % 100);
    let hundreds = match h {
        0 => String::new(),
        1 => "cent".to_string(),
        _ if r == 0 && s => format!("{} cents", UNITS[h as usize]),
        _ => format!("{} cent", UNITS[h as usize]),
    };
    let rest = if r > 0 {
        below100(r, fem, s)
    } else {
        String::new()
    };
    join(&[&hundreds, &rest])
}

fn cardinal(n: u64, fem: bool) -> String {
    if n == 0 {
        return UNITS[0].to_string();
    }
    let mut rem = n;
    let mut parts = Vec::new();
    for (v, one, many) in BIG {
        let q = rem / v;
        if q == 1 {
            parts.push(format!("un {one}"));
        } else if q > 1 {
            parts.push(format!("{} {many}", below1000(q, false, true)));
        }
        rem %= v;
    }
    match rem / 1000 {
        0 => {}
        1 => parts.push("mille".to_string()),
        t => parts.push(format!("{} mille", below1000(t, fem, false))),
    }
    if !rem.is_multiple_of(1000) {
        parts.push(below1000(rem % 1000, fem, true));
    }
    parts.join(" ")
}

/// `-ième` from the cardinal's last word.
fn ieme(n: u64) -> String {
    let card = cardinal(n, false);
    let cut = card.rfind([' ', '-']).map_or(0, |p| p + 1);
    let (head, last) = card.split_at(cut);
    let stem = match last {
        "cinq" => "cinqu".to_string(),
        "neuf" => "neuv".to_string(),
        "cents" | "vingts" => last[..last.len() - 1].to_string(),
        _ => last.strip_suffix('e').unwrap_or(last).to_string(),
    };
    format!("{head}{stem}ième")
}

/// `de dollars`, `d'euros`.
fn de(name: &str) -> String {
    if name.starts_with(['a', 'e', 'é', 'i', 'o', 'u']) {
        format!("d'{name}")
    } else {
        format!("de {name}")
    }
}

fn names(cur: Cur) -> [&'static str; 4] {
    match cur {
        Cur::Usd => ["dollar", "dollars", "cent", "cents"],
        Cur::Eur => ["euro", "euros", "centime", "centimes"],
        Cur::Gbp => ["livre", "livres", "penny", "pence"],
        Cur::Uah => ["hryvnia", "hryvnias", "kopiyka", "kopiykas"],
        Cur::Brl => ["réal", "réaux", "centavo", "centavos"],
    }
}

fn hours(h: u32, m: u32) -> [String; 3] {
    let hour = cardinal(u64::from(h), true);
    let word = if h <= 1 { "heure" } else { "heures" };
    let minutes = if m == 0 {
        String::new()
    } else {
        cardinal(u64::from(m), false)
    };
    [hour, word.to_string(), minutes]
}

impl Speaker for Fr {
    fn decimal_sep(&self) -> char {
        ','
    }

    fn special(&self, c: &Ctx, i: usize) -> Option<Vec<String>> {
        let w = &c.w[i];
        if !w.has_digit() {
            return None;
        }
        if let Some((h, m)) = lex::hours_h(w.core) {
            let [a, b, m] = hours(h, m);
            return Some(vec![join(&[&a, &b, &m])]);
        }
        // `7 h 30`, `7 h`.
        let h = lex::plain(w.core, ',')?.1.whole()?;
        if h > 24 || c.next(i) != "h" {
            return None;
        }
        let m = lex::plain(c.core(i + 2), ',')
            .and_then(|(s, n)| s.is_none().then_some(n))
            .filter(|n| n.int.len() == 2)
            .and_then(|n| n.whole())
            .filter(|m| *m < 60);
        let [a, b, mm] = hours(h as u32, m.unwrap_or(0) as u32);
        let mut hit = vec![a, b];
        if m.is_some() {
            hit.push(if mm.is_empty() { String::new() } else { mm });
        }
        Some(hit)
    }

    fn agree(&self, c: &Ctx, i: usize, _n: &Num) -> Agree {
        let next = c.next(i);
        if next.is_empty() || !next.chars().all(char::is_alphabetic) {
            return Agree::BARE;
        }
        Agree::noun(if FEM.contains(&next) {
            Gender::Fem
        } else {
            Gender::Masc
        })
    }

    fn cardinal(&self, n: u64, a: Agree) -> String {
        cardinal(n, a.gender == Gender::Fem)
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
        let word = if sep == '.' { "point" } else { "virgule" };
        join(&[&int, word, &frac_cardinal(self, &f)])
    }

    fn ordinal(&self, n: u64, suffix: &str, _a: Agree) -> Option<String> {
        let s = suffix.to_lowercase();
        match (n, s.as_str()) {
            (1, "er" | "e" | "ème" | "eme") => Some("premier".to_string()),
            (1, "re" | "ère" | "ere") => Some("première".to_string()),
            (2, "nd") => Some("second".to_string()),
            (2, "nde") => Some("seconde".to_string()),
            (_, "e" | "ème" | "eme" | "è" | "ième" | "ieme") => Some(ieme(n)),
            _ => None,
        }
    }

    fn percent(&self, _n: &Num, _a: Agree) -> String {
        "pour cent".to_string()
    }

    fn percent_agree(&self, _a: Agree) -> Agree {
        Agree::BARE
    }

    fn money(&self, cur: Cur, n: &Num, a: Agree) -> String {
        let [one, many, cent, cents] = names(cur);
        let fem = a.gender == Gender::Fem;
        let Some((u, c)) = units_cents(n) else {
            return format!("{} {many}", number(self, n, Agree::BARE));
        };
        let units = if u >= 1_000_000 && u.is_multiple_of(1_000_000) {
            format!("{} {}", cardinal(u, false), de(many))
        } else {
            format!("{} {}", cardinal(u, fem), if u <= 1 { one } else { many })
        };
        if n.frac.is_none() || c == 0 {
            units
        } else if u == 0 {
            format!(
                "{} {}",
                cardinal(c, false),
                if c == 1 { cent } else { cents }
            )
        } else {
            format!("{units} {}", cardinal(c, false))
        }
    }

    fn currency(&self, cur: Cur, n: &Num, _a: Agree) -> String {
        let one = matches!(n.count(), Some(0 | 1));
        names(cur)[if one { 0 } else { 1 }].to_string()
    }

    fn currency_gender(&self, cur: Cur) -> Gender {
        match cur {
            Cur::Gbp | Cur::Uah => Gender::Fem,
            _ => Gender::Masc,
        }
    }

    fn scale(&self, c: &Ctx, j: usize, cur: Cur, _n: &Num, _a: Agree) -> Option<String> {
        let many = names(cur)[1];
        match c.fold(j) {
            "mille" => Some(format!("{} {many}", c.core(j))),
            "million" | "millions" | "milliard" | "milliards" => {
                Some(format!("{} {}", c.core(j), de(many)))
            }
            _ => None,
        }
    }

    fn time(&self, h: u32, m: u32, _a: Agree) -> String {
        let [a, b, m] = hours(h, m);
        join(&[&a, &b, &m])
    }

    fn sign(&self, minus: bool) -> &'static str {
        if minus { "moins" } else { "plus" }
    }

    fn and(&self) -> &'static str {
        "et"
    }
}
