//! German: compounds below a million in one word (`zweitausendvierundzwanzig`), `eins` alone
//! and `ein`/`eine` before a noun, ordinals written `3.` read from the article or preposition
//! before them, years 1100–1999 in hundreds (`neunzehnhundertneunundneunzig`).

use super::lex::{self, Cur, Num};
use super::{Agree, Ctx, Gender, Speaker, digits, join, number, units_cents};

pub(crate) struct De;

const UNITS: [&str; 20] = [
    "null",
    "eins",
    "zwei",
    "drei",
    "vier",
    "fünf",
    "sechs",
    "sieben",
    "acht",
    "neun",
    "zehn",
    "elf",
    "zwölf",
    "dreizehn",
    "vierzehn",
    "fünfzehn",
    "sechzehn",
    "siebzehn",
    "achtzehn",
    "neunzehn",
];
const TENS: [&str; 10] = [
    "", "", "zwanzig", "dreißig", "vierzig", "fünfzig", "sechzig", "siebzig", "achtzig", "neunzig",
];
const BIG: [(u64, &str, &str); 3] = [
    (1_000_000_000_000, "Billion", "Billionen"),
    (1_000_000_000, "Milliarde", "Milliarden"),
    (1_000_000, "Million", "Millionen"),
];
const MONTHS: [&str; 13] = [
    "januar",
    "jänner",
    "februar",
    "märz",
    "april",
    "mai",
    "juni",
    "juli",
    "august",
    "september",
    "oktober",
    "november",
    "dezember",
];
/// Feminine nouns (singular and plural) that make `1` read `eine`.
const FEM: [&str; 24] = [
    "minute",
    "minuten",
    "stunde",
    "stunden",
    "sekunde",
    "sekunden",
    "woche",
    "wochen",
    "person",
    "personen",
    "million",
    "millionen",
    "milliarde",
    "milliarden",
    "frau",
    "frauen",
    "stadt",
    "seite",
    "seiten",
    "sache",
    "nacht",
    "flasche",
    "runde",
    "folge",
];
/// Articles and prepositions after which `N.` is an ordinal at any size, with the ending they
/// take. `der` is nominative (`-e`) unless a [`DAT_GEN_PREP`] comes before it. A bare `ihr` is
/// no trigger: it is a nominative possessive (`ihr 50. Geburtstag` takes `-er`), a dative
/// pronoun or the plural `ihr`, so no ending follows from it.
const ORD_E: [&str; 3] = ["der", "die", "das"];
const ORD_EN: [&str; 9] = ["den", "dem", "des", "am", "im", "vom", "zum", "zur", "beim"];
/// Prepositions that govern the dative or genitive: after one of them a lowercase `der` in the
/// same clause is feminine dative or genitive (or genitive plural), so the ordinal takes `-en`
/// (`in der neunzigsten Minute`). A fixed list; accusative-only prepositions (`für`, `durch`)
/// never stand before `der`. `während` and `seit` are also conjunctions, and one followed by a
/// nominative subject (`Während der 3. Läufer startete`) gets `-en` wrongly; that is rare and
/// accepted.
const DAT_GEN_PREP: [&str; 40] = [
    "in",
    "an",
    "auf",
    "mit",
    "von",
    "zu",
    "bei",
    "nach",
    "aus",
    "vor",
    "unter",
    "über",
    "hinter",
    "neben",
    "zwischen",
    "seit",
    "während",
    "wegen",
    "trotz",
    "statt",
    "anstatt",
    "außer",
    "innerhalb",
    "außerhalb",
    "gegenüber",
    "dank",
    "laut",
    "ab",
    "aufgrund",
    "anlässlich",
    "angesichts",
    "infolge",
    "oberhalb",
    "unterhalb",
    "jenseits",
    "bezüglich",
    "hinsichtlich",
    "gemäß",
    "entlang",
    "binnen",
];
/// Bare prepositions: before a full stop they usually end a sentence (`bis 2024.`, `ab 3.`), so
/// `N.` after them is an ordinal only before a month (`ab 3. Oktober`).
const ORD_EN_MONTH: [&str; 3] = ["ab", "seit", "bis"];
const YEAR_BEFORE: [&str; 20] = [
    "im",
    "in",
    "jahr",
    "jahre",
    "jahres",
    "seit",
    "bis",
    "von",
    "ab",
    "vor",
    "nach",
    "um",
    "anfang",
    "ende",
    "mitte",
    "sommer",
    "winter",
    "herbst",
    "frühjahr",
    "frühling",
];

/// A unit inside a compound: `ein` for 1.
fn unit_in(n: u64) -> &'static str {
    if n == 1 { "ein" } else { UNITS[n as usize] }
}

fn below100(n: u64, end: bool) -> String {
    match n {
        1 if end => "eins".to_string(),
        1 => "ein".to_string(),
        0..20 => UNITS[n as usize].to_string(),
        _ if n.is_multiple_of(10) => TENS[(n / 10) as usize].to_string(),
        _ => format!("{}und{}", unit_in(n % 10), TENS[(n / 10) as usize]),
    }
}

fn below1000(n: u64, end: bool) -> String {
    let mut s = String::new();
    if n >= 100 {
        s.push_str(unit_in(n / 100));
        s.push_str("hundert");
    }
    if !n.is_multiple_of(100) {
        s.push_str(&below100(n % 100, end));
    }
    s
}

/// `end`: a final 1 reads `eins` (counting), else `ein` (inside a compound).
fn cardinal(n: u64, end: bool) -> String {
    if n == 0 {
        return UNITS[0].to_string();
    }
    let mut rem = n;
    let mut parts = Vec::new();
    for (v, one, many) in BIG {
        let q = rem / v;
        if q == 1 {
            parts.push(format!("eine {one}"));
        } else if q > 1 {
            parts.push(format!("{} {many}", below1000(q, false)));
        }
        rem %= v;
    }
    let mut low = String::new();
    if rem >= 1000 {
        low.push_str(&below1000(rem / 1000, false));
        low.push_str("tausend");
    }
    if !rem.is_multiple_of(1000) {
        low.push_str(&below1000(rem % 1000, end));
    }
    if !low.is_empty() {
        parts.push(low);
    }
    parts.join(" ")
}

/// The ordinal stem (`dritt`, `zwanzigst`, `einhunderterst`, `einmillionst`); the ending is
/// added after. A whole number of millions and up is one word (`zweimillionst`); with a rest
/// below a million the scale words stay apart as in the cardinal (`eine Million dritt`).
fn ordinal_stem(n: u64) -> String {
    let low = n % 1_000_000;
    if n < 1_000_000 {
        return low_ordinal_stem(n);
    }
    if low > 0 {
        return format!("{} {}", cardinal(n - low, false), low_ordinal_stem(low));
    }
    // Only the ASCII capitals of `Million`, `Milliarde`, `Billion` need lowering.
    let words = cardinal(n, false).to_ascii_lowercase();
    let mut words: Vec<&str> = words.split(' ').collect();
    let scale = words.pop().unwrap_or_default();
    let stem = scale.trim_end_matches("en").trim_end_matches('e');
    for w in &mut words {
        if *w == "eine" {
            *w = "ein";
        }
    }
    format!("{}{stem}st", words.concat())
}

/// [`ordinal_stem`] below a million.
fn low_ordinal_stem(n: u64) -> String {
    let r = n % 100;
    if (1..20).contains(&r) {
        let head = if n >= 100 {
            cardinal(n - r, false)
        } else {
            String::new()
        };
        let small = match r {
            1 => "erst".to_string(),
            2 => "zweit".to_string(),
            3 => "dritt".to_string(),
            7 => "siebt".to_string(),
            8 => "acht".to_string(),
            _ => format!("{}t", UNITS[r as usize]),
        };
        format!("{head}{small}")
    } else {
        format!("{}st", cardinal(n, true))
    }
}

fn hundreds_year(n: u64) -> String {
    let (hi, lo) = (n / 100, n % 100);
    let mut s = format!("{}hundert", UNITS[hi as usize]);
    if lo > 0 {
        s.push_str(&below100(lo, true));
    }
    s
}

fn names(cur: Cur) -> [&'static str; 2] {
    match cur {
        Cur::Usd => ["Dollar", "Cent"],
        Cur::Eur => ["Euro", "Cent"],
        Cur::Gbp => ["Pfund", "Pence"],
        Cur::Uah => ["Griwna", "Kopeken"],
        Cur::Brl => ["Real", "Centavos"],
    }
}

/// `7.30` before `Uhr`.
fn dotted_time(s: &str) -> Option<(u32, u32)> {
    let (h, m) = s.split_once('.')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 24 && m <= 59).then_some((h, m))
}

impl Speaker for De {
    fn decimal_sep(&self) -> char {
        ','
    }

    fn special(&self, c: &Ctx, i: usize) -> Option<Vec<String>> {
        let w = &c.w[i];
        if !w.has_digit() {
            return None;
        }
        // `7:30 Uhr`, `7.30 Uhr`: the time says `Uhr`.
        if c.next(i) == "uhr" {
            let t = lex::clock(w.core)
                .filter(|(_, _, r)| r.is_empty())
                .map(|(h, m, _)| (h, m))
                .or_else(|| dotted_time(w.core));
            if let Some((h, m)) = t {
                return Some(vec![self.time(h, m, Agree::BARE), String::new()]);
            }
        }
        // `am 3. Oktober`, `der 1000. Gast`: an ordinal read from the word before it.
        if w.dot
            && let Some((None, n)) = lex::plain(w.core, ',')
            && let Some(v) = n.whole()
            && v > 0
        {
            let prev = c.prev(i);
            let month = MONTHS.contains(&c.next(i));
            // A dative/genitive preposition, then a lowercase `der`, in one clause: a particle
            // ending the clause before (`Er gab auf. Der 3. Platz`) is no preposition.
            let dat_gen = i >= 2
                && c.core(i - 1) == "der"
                && !c.w[i - 1].stop
                && !c.w[i - 2].stop
                && DAT_GEN_PREP.contains(&c.fold(i - 2));
            let ending = if dat_gen {
                Some("en")
            } else if ORD_E.contains(&prev) {
                Some("e")
            } else if ORD_EN.contains(&prev) || (ORD_EN_MONTH.contains(&prev) && month) {
                Some("en")
            } else if month && v <= 31 {
                Some("er")
            } else {
                None
            };
            if let Some(e) = ending {
                return Some(vec![format!("{}{e}", ordinal_stem(v))]);
            }
        }
        None
    }

    fn agree(&self, c: &Ctx, i: usize, _n: &Num) -> Agree {
        let next = c.core(i + 1);
        if c.next(i) == "uhr" || next == "%" || lex::symbol(next).is_some() {
            return Agree::noun(Gender::Masc);
        }
        if next.starts_with(|ch: char| ch.is_uppercase()) {
            let g = if FEM.contains(&c.next(i)) {
                Gender::Fem
            } else {
                Gender::Masc
            };
            return Agree::noun(g);
        }
        Agree::BARE
    }

    fn cardinal(&self, n: u64, a: Agree) -> String {
        match (n, a.noun, a.gender) {
            (1, true, Gender::Fem) => "eine".to_string(),
            (1, true, _) => "ein".to_string(),
            _ => cardinal(n, true),
        }
    }

    fn digit(&self, d: u32) -> &'static str {
        UNITS[d as usize % 10]
    }

    fn decimal(&self, n: &Num, _a: Agree) -> String {
        let int = number(
            self,
            &Num {
                int: if n.int.is_empty() {
                    "0".to_string()
                } else {
                    n.int.clone()
                },
                frac: None,
            },
            Agree::BARE,
        );
        let (sep, f) = n.frac.clone().unwrap_or_default();
        let word = if sep == '.' { "Punkt" } else { "Komma" };
        join(&[&int, word, &digits(self, &f)])
    }

    fn ordinal(&self, _n: u64, _suffix: &str, _a: Agree) -> Option<String> {
        None
    }

    fn year(&self, c: &Ctx, i: usize, n: u64) -> Option<String> {
        let prev = c.prev(i);
        ((1100..=1999).contains(&n) && (YEAR_BEFORE.contains(&prev) || MONTHS.contains(&prev)))
            .then(|| hundreds_year(n))
    }

    fn percent(&self, _n: &Num, _a: Agree) -> String {
        "Prozent".to_string()
    }

    fn percent_agree(&self, a: Agree) -> Agree {
        a.with_gender(Gender::Neut)
    }

    fn money(&self, cur: Cur, n: &Num, a: Agree) -> String {
        let [name, cent] = names(cur);
        let Some((u, c)) = units_cents(n) else {
            return format!("{} {name}", number(self, n, a));
        };
        let units = self.cardinal(u, a);
        if n.frac.is_none() || c == 0 {
            format!("{units} {name}")
        } else if u == 0 {
            format!("{} {cent}", self.cardinal(c, a))
        } else {
            format!("{units} {name} {}", cardinal(c, true))
        }
    }

    fn currency_gender(&self, _cur: Cur) -> Gender {
        Gender::Masc
    }

    fn scale(&self, c: &Ctx, j: usize, cur: Cur, _n: &Num, _a: Agree) -> Option<String> {
        matches!(
            c.fold(j),
            "tausend"
                | "million"
                | "millionen"
                | "milliarde"
                | "milliarden"
                | "billion"
                | "billionen"
                | "mio"
                | "mrd"
        )
        .then(|| format!("{} {}", c.core(j), names(cur)[0]))
    }

    fn time(&self, h: u32, m: u32, _a: Agree) -> String {
        let hour = if h == 1 {
            "ein".to_string()
        } else {
            cardinal(u64::from(h), true)
        };
        let minutes = if m == 0 {
            String::new()
        } else {
            cardinal(u64::from(m), true)
        };
        join(&[&hour, "Uhr", &minutes])
    }

    fn sign(&self, minus: bool) -> &'static str {
        if minus { "minus" } else { "plus" }
    }

    fn and(&self) -> &'static str {
        "und"
    }
}
