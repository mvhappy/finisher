//! Number verbalisation, our own rules per language (plan 8C Task 7, Decision 8): cardinals,
//! ordinals, decimals, currency, clock times, years and percentages in English, Ukrainian,
//! German, Spanish, French and Portuguese (pt-BR conventions). NeMo's text-processing
//! grammars were a reference only; no file of theirs is copied.
//!
//! **The mapping back.** [`verbalise`] gives each display word its spoken form, so the
//! transcript keeps `text: "$20"` with `spoken: "twenty dollars"` (Decision 2) and every
//! spoken token belongs to exactly one display word ([`spoken_tokens`]). Constructions over
//! several display words keep that: in `€ 5` the symbol is said by the amount (`Some("")`,
//! `five euros` on `5`); in `$5 million` the currency moves to the scale word (`five`,
//! `million dollars`); in `7:30 Uhr` the `Uhr` is said with the time.
//!
//! Context comes only from the neighbouring display words (a preposition before, a noun
//! after, from small closed lists per language), so the output is a pure function of the
//! words and the language.

mod de;
mod en;
mod es;
mod fr;
mod lex;
mod pt;
mod uk;

pub(crate) use lex::fold_char;
use lex::{Cur, Num, Word};

/// The six transcript languages (Decision 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lang {
    En,
    Uk,
    De,
    Es,
    Fr,
    Pt,
}

impl Lang {
    pub const ALL: [Lang; 6] = [Lang::En, Lang::Uk, Lang::De, Lang::Es, Lang::Fr, Lang::Pt];

    /// Reads a BCP 47 tag by its primary subtag (`pt-BR` → [`Lang::Pt`], `EN` → [`Lang::En`]).
    pub fn from_tag(tag: &str) -> Option<Lang> {
        let primary = tag.split(['-', '_']).next()?.to_ascii_lowercase();
        Lang::ALL.into_iter().find(|l| l.tag() == primary)
    }

    pub fn tag(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Uk => "uk",
            Lang::De => "de",
            Lang::Es => "es",
            Lang::Fr => "fr",
            Lang::Pt => "pt",
        }
    }
}

/// One spoken word and the display word it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpokenToken {
    /// The display word's index.
    pub word: usize,
    pub text: String,
}

/// Each display word's spoken form: `None` when it is said as written (punctuation and case
/// aside, which normalisation removes), `Some("")` when a neighbouring word's spoken form says
/// it, else the words it is said as. No digit survives in a spoken form.
pub fn verbalise<S: AsRef<str>>(lang: Lang, words: &[S]) -> Vec<Option<String>> {
    let ctx = Ctx {
        w: words.iter().map(|w| Word::new(w.as_ref())).collect(),
    };
    let sp = speaker(lang);
    let mut out = vec![None; words.len()];
    let mut i = 0;
    while i < words.len() {
        match sp.special(&ctx, i).or_else(|| generic(sp, &ctx, i)) {
            Some(hit) if !hit.is_empty() => {
                let n = hit.len().min(words.len() - i);
                for (k, s) in hit.into_iter().take(n).enumerate() {
                    out[i + k] = Some(s);
                }
                i += n;
            }
            _ => i += 1,
        }
    }
    out
}

/// The spoken words in display order, each with its display word: an unchanged word is its
/// own token, a verbalised one gives one token per spoken word (split at spaces).
pub fn spoken_tokens<S: AsRef<str>>(lang: Lang, words: &[S]) -> Vec<SpokenToken> {
    let spoken = verbalise(lang, words);
    let mut out = Vec::new();
    for (i, (w, s)) in words.iter().zip(spoken).enumerate() {
        let text = s.unwrap_or_else(|| w.as_ref().to_string());
        out.extend(text.split_whitespace().map(|t| SpokenToken {
            word: i,
            text: t.to_string(),
        }));
    }
    out
}

/// The display words around the one a rule reads.
pub(crate) struct Ctx<'a> {
    pub w: Vec<Word<'a>>,
}

impl Ctx<'_> {
    pub fn fold(&self, i: usize) -> &str {
        self.w.get(i).map_or("", |w| w.fold.as_str())
    }

    pub fn core(&self, i: usize) -> &str {
        self.w.get(i).map_or("", |w| w.core)
    }

    pub fn prev(&self, i: usize) -> &str {
        i.checked_sub(1).map_or("", |j| self.fold(j))
    }

    pub fn next(&self, i: usize) -> &str {
        self.fold(i + 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gender {
    Masc,
    Fem,
    Neut,
}

/// The grammatical cases (only Ukrainian uses more than the nominative).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Case {
    Nom,
    Gen,
    Dat,
    Acc,
    Ins,
    Loc,
}

/// How a number agrees with its context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Agree {
    pub gender: Gender,
    pub case: Case,
    /// A noun follows (Spanish `un año` vs `uno`, German `ein Tag` vs `eins`).
    pub noun: bool,
}

impl Agree {
    pub const BARE: Agree = Agree {
        gender: Gender::Masc,
        case: Case::Nom,
        noun: false,
    };

    pub fn noun(gender: Gender) -> Agree {
        Agree {
            gender,
            case: Case::Nom,
            noun: true,
        }
    }

    pub fn with_gender(self, gender: Gender) -> Agree {
        Agree {
            gender,
            noun: true,
            ..self
        }
    }
}

/// One language's words. The shared driver ([`generic`]) reads the token shapes; a language
/// says them and adds its own constructions in [`Speaker::special`].
pub(crate) trait Speaker {
    /// The decimal separator (`.` in English, `,` elsewhere).
    fn decimal_sep(&self) -> char;
    /// Language-specific constructions, tried before the shared ones.
    fn special(&self, _c: &Ctx, _i: usize) -> Option<Vec<String>> {
        None
    }
    /// The agreement of a number at `i` from its neighbours.
    fn agree(&self, c: &Ctx, i: usize, n: &Num) -> Agree;
    fn cardinal(&self, n: u64, a: Agree) -> String;
    fn digit(&self, d: u32) -> &'static str;
    /// A number with a fraction part.
    fn decimal(&self, n: &Num, a: Agree) -> String;
    /// `n` with the ordinal suffix `suffix` (after the digits); `None` if it is not one.
    fn ordinal(&self, n: u64, suffix: &str, a: Agree) -> Option<String>;
    /// A four-digit integer read as a year from its context, when the language reads years
    /// differently from cardinals.
    fn year(&self, _c: &Ctx, _i: usize, _n: u64) -> Option<String> {
        None
    }
    /// The words after a number for `%`.
    fn percent(&self, n: &Num, a: Agree) -> String;
    /// The agreement of a number before `%` (German `ein Prozent`, Ukrainian masculine).
    fn percent_agree(&self, a: Agree) -> Agree {
        a
    }
    /// A whole amount of money (`twenty dollars and fifty cents`).
    fn money(&self, cur: Cur, n: &Num, a: Agree) -> String;
    fn currency_gender(&self, cur: Cur) -> Gender;
    /// The scale word at `j` (`million`, `Millionen`, `млн`) with the currency after it, or
    /// `None` when the word is not a scale word.
    fn scale(&self, c: &Ctx, j: usize, cur: Cur, n: &Num, a: Agree) -> Option<String>;
    /// A clock time.
    fn time(&self, h: u32, m: u32, a: Agree) -> String;
    fn sign(&self, minus: bool) -> &'static str;
    fn and(&self) -> &'static str;
}

fn speaker(lang: Lang) -> &'static dyn Speaker {
    match lang {
        Lang::En => &en::En,
        Lang::Uk => &uk::Uk,
        Lang::De => &de::De,
        Lang::Es => &es::Es,
        Lang::Fr => &fr::Fr,
        Lang::Pt => &pt::Pt,
    }
}

/// A number said as a cardinal, a decimal, or digit by digit (a leading zero, or too long).
pub(crate) fn number(sp: &dyn Speaker, n: &Num, a: Agree) -> String {
    if n.frac.is_some() {
        return sp.decimal(n, a);
    }
    match n.value() {
        Some(v) => sp.cardinal(v, a),
        None => digits(sp, &n.int),
    }
}

pub(crate) fn digits(sp: &dyn Speaker, s: &str) -> String {
    s.chars()
        .filter_map(|c| c.to_digit(10))
        .map(|d| sp.digit(d))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Prefixes a sign word.
pub(crate) fn signed(sp: &dyn Speaker, minus: Option<bool>, s: String) -> String {
    match minus {
        Some(m) => format!("{} {s}", sp.sign(m)),
        None => s,
    }
}

/// The fraction part as most of the languages say it: leading zeros one by one, the rest as a
/// cardinal up to three digits, longer ones digit by digit.
pub(crate) fn frac_cardinal(sp: &dyn Speaker, f: &str) -> String {
    let zeros = f.len() - f.trim_start_matches('0').len();
    let rest = &f[zeros..];
    let mut out: Vec<String> = (0..zeros).map(|_| sp.digit(0).to_string()).collect();
    if !rest.is_empty() {
        if rest.len() <= 3 {
            out.push(sp.cardinal(rest.parse().unwrap_or(0), Agree::BARE));
        } else {
            out.push(digits(sp, rest));
        }
    }
    out.join(" ")
}

/// Splits a money amount into whole units and two-digit cents (`None` when the fraction is
/// not two digits, so the amount is said as a decimal).
pub(crate) fn units_cents(n: &Num) -> Option<(u64, u64)> {
    let units = if n.int.is_empty() { 0 } else { n.value()? };
    match &n.frac {
        None => Some((units, 0)),
        Some((_, f)) if f.len() == 2 => Some((units, f.parse().ok()?)),
        Some(_) => None,
    }
}

/// The shared token shapes; `None` leaves the word as written.
fn generic(sp: &dyn Speaker, c: &Ctx, i: usize) -> Option<Vec<String>> {
    let w = &c.w[i];
    let dec = sp.decimal_sep();
    if w.core == "&" {
        return Some(vec![sp.and().to_string()]);
    }
    // A symbol on its own before an amount: the amount says it (`€ 5`, `R$ 20`).
    if let Some(cur) = lex::symbol(w.core) {
        let (minus, n) = lex::plain(c.core(i + 1), dec)?;
        let a = sp.agree(c, i, &n).with_gender(sp.currency_gender(cur));
        let mut hit = vec![String::new()];
        hit.extend(money_words(sp, c, i + 1, minus, cur, &n, a));
        return Some(hit);
    }
    if !w.has_digit() {
        return None;
    }
    if let Some((h, m, rest)) = lex::clock(w.core)
        && rest.is_empty()
    {
        let a = sp.agree(c, i, &Num::int(u64::from(h)));
        return Some(vec![sp.time(h, m, a)]);
    }
    let Some(am) = lex::amount(w.core, dec) else {
        return Some(vec![fallback(sp, w.core)]);
    };
    let a = sp.agree(c, i, &am.num);
    if let Some(cur) = am.cur
        && am.rest.is_empty()
        && !am.percent
    {
        let a = a.with_gender(sp.currency_gender(cur));
        return Some(money_words(sp, c, i, am.minus, cur, &am.num, a));
    }
    if am.percent && am.rest.is_empty() && am.cur.is_none() {
        let a = sp.percent_agree(a);
        let s = format!("{} {}", number(sp, &am.num, a), sp.percent(&am.num, a));
        return Some(vec![signed(sp, am.minus, s)]);
    }
    if !am.rest.is_empty() || am.cur.is_some() {
        if let Some(v) = am.num.whole()
            && am.cur.is_none()
            && !am.percent
            && let Some(s) = sp.ordinal(v, am.rest, a)
        {
            return Some(vec![signed(sp, am.minus, s)]);
        }
        return Some(vec![fallback(sp, w.core)]);
    }
    // A plain number; the next word may be a lone `%` or currency symbol.
    let next = c.core(i + 1);
    if next == "%" {
        let a = sp.percent_agree(a);
        let s = signed(sp, am.minus, number(sp, &am.num, a));
        return Some(vec![s, sp.percent(&am.num, a)]);
    }
    if let Some(cur) = lex::symbol(next) {
        let a = a.with_gender(sp.currency_gender(cur));
        return Some(trailing_money(sp, cur, am.minus, &am.num, a));
    }
    if am.minus.is_none()
        && am.num.int.len() == 4
        && let Some(v) = am.num.whole()
        && let Some(s) = sp.year(c, i, v)
    {
        return Some(vec![s]);
    }
    Some(vec![signed(sp, am.minus, number(sp, &am.num, a))])
}

/// An amount of money at `i`, with the scale word after it taking the currency (`$5 million`).
fn money_words(
    sp: &dyn Speaker,
    c: &Ctx,
    i: usize,
    minus: Option<bool>,
    cur: Cur,
    n: &Num,
    a: Agree,
) -> Vec<String> {
    if let Some(scale) = sp.scale(c, i + 1, cur, n, a) {
        // The number agrees with the scale word (`eine Milliarde`), not the currency.
        let a = sp.agree(c, i, n);
        return vec![signed(sp, minus, number(sp, n, a)), scale];
    }
    vec![signed(sp, minus, sp.money(cur, n, a))]
}

/// An amount with its currency symbol after it (`1000000 €`): said by the same money grammar
/// as `€1000000` (`un million d'euros`, `un millón de euros`). The amount says the number and
/// the symbol says the rest (`un million` + `d'euros`); when the phrase does not start with
/// the number on its own (cents: `fünf Euro fünfzig`), the amount says all of it.
fn trailing_money(
    sp: &dyn Speaker,
    cur: Cur,
    minus: Option<bool>,
    n: &Num,
    a: Agree,
) -> Vec<String> {
    let said = sp.money(cur, n, a);
    let num = number(sp, n, a);
    match said
        .strip_prefix(num.as_str())
        .and_then(|r| r.strip_prefix(' '))
    {
        Some(rest) if !rest.is_empty() => vec![signed(sp, minus, num), rest.to_string()],
        _ => vec![signed(sp, minus, said), String::new()],
    }
}

/// Digits no rule reads: each run of digits as a cardinal (or digit by digit), letters kept.
pub(crate) fn fallback(sp: &dyn Speaker, s: &str) -> String {
    lex::runs(s)
        .into_iter()
        .map(|(digit, run)| {
            if digit {
                number(
                    sp,
                    &Num {
                        int: run.to_string(),
                        frac: None,
                    },
                    Agree::BARE,
                )
            } else {
                run.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Joins words with single spaces, skipping empty ones.
pub(crate) fn join(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}
