//! English, US conventions: no `and` inside numbers (`one hundred one`), `percent`, years in
//! pairs (`nineteen ninety-nine`) where the context says a year.

use super::lex::{self, Cur, Num};
use super::{Agree, Ctx, Speaker, digits, join, number, signed, units_cents};

pub(crate) struct En;

const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
const SCALES: [(u64, &str); 4] = [
    (1_000_000_000_000, "trillion"),
    (1_000_000_000, "billion"),
    (1_000_000, "million"),
    (1_000, "thousand"),
];
const MONTHS: [&str; 24] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "jan",
    "feb",
    "mar",
    "apr",
    "jun",
    "jul",
    "aug",
    "sep",
    "sept",
    "oct",
    "nov",
    "dec",
];
/// Words after which a four-digit number is a year.
const YEAR_BEFORE: [&str; 23] = [
    "in", "since", "from", "until", "till", "by", "of", "year", "around", "circa", "before",
    "after", "during", "early", "late", "mid", "summer", "winter", "spring", "autumn", "fall",
    "to", "through",
];

fn below100(n: u64) -> String {
    let n = n as usize;
    if n < 20 {
        return ONES[n].to_string();
    }
    match n % 10 {
        0 => TENS[n / 10].to_string(),
        u => format!("{}-{}", TENS[n / 10], ONES[u]),
    }
}

fn below1000(n: u64) -> String {
    let h = (n / 100) as usize;
    let hundreds = if h > 0 {
        format!("{} hundred", ONES[h])
    } else {
        String::new()
    };
    let rest = if !n.is_multiple_of(100) {
        below100(n % 100)
    } else {
        String::new()
    };
    join(&[&hundreds, &rest])
}

pub(crate) fn cardinal(n: u64) -> String {
    if n == 0 {
        return ONES[0].to_string();
    }
    let mut rem = n;
    let mut parts = Vec::new();
    for (v, name) in SCALES {
        if rem >= v {
            parts.push(format!("{} {name}", below1000(rem / v)));
            rem %= v;
        }
    }
    if rem > 0 {
        parts.push(below1000(rem));
    }
    parts.join(" ")
}

/// The ordinal of a cardinal's words: the last word changes (`twenty-one` → `twenty-first`).
fn ordinal_words(card: &str) -> String {
    let cut = card.rfind([' ', '-']).map_or(0, |p| p + 1);
    let (head, last) = card.split_at(cut);
    let last = match last {
        "one" => "first".to_string(),
        "two" => "second".to_string(),
        "three" => "third".to_string(),
        "five" => "fifth".to_string(),
        "eight" => "eighth".to_string(),
        "nine" => "ninth".to_string(),
        "twelve" => "twelfth".to_string(),
        w => match w.strip_suffix('y') {
            Some(s) => format!("{s}ieth"),
            None => format!("{w}th"),
        },
    };
    format!("{head}{last}")
}

/// A year in pairs: `nineteen ninety-nine`, `nineteen oh five`, `nineteen hundred`,
/// `two thousand five`, `twenty ten`.
fn year_words(n: u64) -> String {
    let (hi, lo) = (n / 100, n % 100);
    if n.is_multiple_of(1000) || (1000..1010).contains(&n) || (2000..2010).contains(&n) {
        cardinal(n)
    } else if lo == 0 {
        format!("{} hundred", below100(hi))
    } else if lo < 10 {
        format!("{} oh {}", below100(hi), ONES[lo as usize])
    } else {
        format!("{} {}", below100(hi), below100(lo))
    }
}

/// `ninety` → `nineties`, `hundred` → `hundreds`.
fn plural_last(s: &str) -> String {
    match s.strip_suffix('y') {
        Some(t) => format!("{t}ies"),
        None => format!("{s}s"),
    }
}

fn names(cur: Cur) -> [&'static str; 4] {
    match cur {
        Cur::Usd => ["dollar", "dollars", "cent", "cents"],
        Cur::Eur => ["euro", "euros", "cent", "cents"],
        Cur::Gbp => ["pound", "pounds", "penny", "pence"],
        Cur::Uah => ["hryvnia", "hryvnias", "kopiyka", "kopiykas"],
        Cur::Brl => ["real", "reais", "centavo", "centavos"],
    }
}

fn ampm(fold: &str) -> Option<&'static str> {
    match fold {
        "am" | "a.m" => Some("a m"),
        "pm" | "p.m" => Some("p m"),
        _ => None,
    }
}

fn clock_words(h: u32, m: u32, suffix: Option<&str>) -> String {
    let hour = cardinal(u64::from(h));
    let minutes = match (m, suffix) {
        (0, Some(_)) => String::new(),
        (0, None) => "o'clock".to_string(),
        (1..=9, _) => format!("oh {}", ONES[m as usize]),
        _ => cardinal(u64::from(m)),
    };
    join(&[&hour, &minutes, suffix.unwrap_or("")])
}

impl En {
    /// `7pm`, `7:30pm`, `7:30 p.m.`, `7 p.m.`.
    fn ampm_time(&self, c: &Ctx, i: usize) -> Option<Vec<String>> {
        let core = c.core(i);
        let f = c.fold(i);
        if let Some((h, m, rest)) = lex::clock(core) {
            if let Some(s) = ampm(rest.trim_start().to_ascii_lowercase().as_str()) {
                return Some(vec![clock_words(h, m, Some(s))]);
            }
            if rest.is_empty()
                && let Some(s) = ampm(c.next(i))
            {
                return Some(vec![clock_words(h, m, Some(s)), String::new()]);
            }
            return None;
        }
        let split = f.find(|ch: char| !ch.is_ascii_digit())?;
        let (h, rest) = f.split_at(split);
        let h: u32 = h.parse().ok()?;
        if !(1..=12).contains(&h) {
            return None;
        }
        let s = ampm(rest)?;
        Some(vec![clock_words(h, 0, Some(s))])
    }
}

impl Speaker for En {
    fn decimal_sep(&self) -> char {
        '.'
    }

    fn special(&self, c: &Ctx, i: usize) -> Option<Vec<String>> {
        let core = c.core(i);
        if !c.w[i].has_digit() {
            return None;
        }
        if let Some(hit) = self.ampm_time(c, i) {
            return Some(hit);
        }
        // `7 p.m.`: a bare hour before `a.m.`/`p.m.`.
        if let Some(n) = lex::plain(core, '.').and_then(|(s, n)| s.is_none().then_some(n))
            && let Some(h) = n.whole().filter(|h| (1..=12).contains(h))
            && let Some(s) = ampm(c.next(i)).filter(|_| c.next(i) != "am")
        {
            return Some(vec![clock_words(h as u32, 0, Some(s)), String::new()]);
        }
        // `#5` → `number five`.
        if let Some(r) = core.strip_prefix('#')
            && let Some((None, n)) = lex::plain(r, '.')
        {
            return Some(vec![format!("number {}", number(self, &n, Agree::BARE))]);
        }
        let am = lex::amount(core, '.')?;
        // Decades: `1990s`, `1990's`, `80s`.
        if am.cur.is_none()
            && !am.percent
            && matches!(am.rest, "s" | "'s" | "’s")
            && let Some(v) = am.num.whole()
            && v.is_multiple_of(10)
        {
            let words = match am.num.int.len() {
                4 => year_words(v),
                2 => below100(v),
                _ => return None,
            };
            return Some(vec![plural_last(&words)]);
        }
        // `$5M`, `$3k`, `€2bn`.
        if let Some(cur) = am.cur {
            let scale = match am.rest {
                "k" | "K" => "thousand",
                "m" | "M" | "mn" | "MM" => "million",
                "b" | "B" | "bn" | "BN" => "billion",
                "tn" | "T" => "trillion",
                _ => return None,
            };
            let s = format!(
                "{} {scale} {}",
                number(self, &am.num, Agree::BARE),
                names(cur)[1]
            );
            return Some(vec![signed(self, am.minus, s)]);
        }
        // A day after a month: `May 5, 2020` → `May fifth`.
        if am.rest.is_empty()
            && am.minus.is_none()
            && let Some(v) = am.num.whole()
            && (1..=31).contains(&v)
            && MONTHS.contains(&c.prev(i))
        {
            return Some(vec![ordinal_words(&cardinal(v))]);
        }
        None
    }

    fn agree(&self, _c: &Ctx, _i: usize, _n: &Num) -> Agree {
        Agree::BARE
    }

    fn cardinal(&self, n: u64, _a: Agree) -> String {
        cardinal(n)
    }

    fn digit(&self, d: u32) -> &'static str {
        ONES[d as usize % 10]
    }

    fn decimal(&self, n: &Num, _a: Agree) -> String {
        let int = if n.int.is_empty() {
            String::new()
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
        let frac = n
            .frac
            .as_ref()
            .map_or(String::new(), |(_, f)| digits(self, f));
        join(&[&int, "point", &frac])
    }

    fn ordinal(&self, n: u64, suffix: &str, _a: Agree) -> Option<String> {
        matches!(
            suffix.to_ascii_lowercase().as_str(),
            "st" | "nd" | "rd" | "th"
        )
        .then(|| ordinal_words(&cardinal(n)))
    }

    fn year(&self, c: &Ctx, i: usize, n: u64) -> Option<String> {
        if !(1000..=2099).contains(&n) {
            return None;
        }
        let prev = c.prev(i);
        let day_before =
            i >= 2 && MONTHS.contains(&c.fold(i - 2)) && lex::plain(c.core(i - 1), '.').is_some();
        let era = matches!(c.next(i), "ad" | "bc" | "bce" | "ce");
        (YEAR_BEFORE.contains(&prev) || MONTHS.contains(&prev) || day_before || era)
            .then(|| year_words(n))
    }

    fn percent(&self, _n: &Num, _a: Agree) -> String {
        "percent".to_string()
    }

    fn money(&self, cur: Cur, n: &Num, a: Agree) -> String {
        let [one, many, cent, cents] = names(cur);
        let Some((u, c)) = units_cents(n) else {
            return format!("{} {many}", number(self, n, a));
        };
        let unit = |v: u64, one: &str, many: &str| {
            format!("{} {}", cardinal(v), if v == 1 { one } else { many })
        };
        if n.frac.is_none() || c == 0 {
            unit(u, one, many)
        } else if u == 0 {
            unit(c, cent, cents)
        } else {
            format!("{} and {}", unit(u, one, many), unit(c, cent, cents))
        }
    }

    fn currency(&self, cur: Cur, n: &Num, _a: Agree) -> String {
        names(cur)[if n.count() == Some(1) { 0 } else { 1 }].to_string()
    }

    fn currency_gender(&self, _cur: Cur) -> super::Gender {
        super::Gender::Masc
    }

    fn scale(&self, c: &Ctx, j: usize, cur: Cur, _n: &Num, _a: Agree) -> Option<String> {
        matches!(c.fold(j), "thousand" | "million" | "billion" | "trillion")
            .then(|| format!("{} {}", c.core(j), names(cur)[1]))
    }

    fn time(&self, h: u32, m: u32, _a: Agree) -> String {
        clock_words(h, m, None)
    }

    fn sign(&self, minus: bool) -> &'static str {
        if minus { "minus" } else { "plus" }
    }

    fn and(&self) -> &'static str {
        "and"
    }
}
