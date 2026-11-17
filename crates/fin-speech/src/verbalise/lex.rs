//! Reading display words: surrounding punctuation, case folding for context checks, numbers
//! with grouping and decimal separators, currency symbols, signs and clock times. Shared by
//! every language; no language's words live here.

/// A display word as the rules see it.
pub(crate) struct Word<'a> {
    /// Without surrounding quotes, brackets and trailing sentence punctuation.
    pub core: &'a str,
    /// A `.` directly followed the core (German ordinals, `a.m.`, `р.`).
    pub dot: bool,
    /// The core case-folded (see [`fold`]), for comparisons with closed word lists.
    pub fold: String,
    /// Sentence or clause punctuation (`.`, `,`, `;`, `:`, `!`, `?`, `…`) followed the core, so
    /// the next word starts a new clause.
    pub stop: bool,
}

/// The trailing marks that end a sentence or a clause.
const STOPS: &[char] = &[',', ';', ':', '!', '?', '…'];

const LEADING: &[char] = &[
    '"', '\'', '“', '”', '‘', '’', '„', '«', '»', '(', '[', '{', '¿', '¡', '‹', '›',
];
const TRAILING: &[char] = &[
    '"', '\'', '“', '”', '‘', '’', '»', '«', ')', ']', '}', ',', ';', ':', '!', '?', '…', '›',
];

impl<'a> Word<'a> {
    pub fn new(raw: &'a str) -> Self {
        // A leading apostrophe stays on decades (`'90s`) only as far as the rules care: they
        // read the digits after it.
        let mut s = raw.trim_start_matches(LEADING);
        let mut dot = false;
        let mut stop = false;
        loop {
            let t = s.trim_end_matches(TRAILING);
            stop |= s[t.len()..].contains(STOPS);
            if let Some(u) = t.strip_suffix('.') {
                stop = true;
                // A single dot is kept as `dot`; `...` is punctuation.
                if !u.ends_with('.') {
                    dot = true;
                }
                s = u.trim_end_matches('.');
                continue;
            }
            s = t;
            break;
        }
        Word {
            core: s,
            dot,
            fold: fold(s),
            stop,
        }
    }

    pub fn has_digit(&self) -> bool {
        self.core.bytes().any(|b| b.is_ascii_digit())
    }
}

/// Lower-cases the scripts the six languages are written in (ASCII, Latin-1, Latin
/// Extended-A, Cyrillic) by fixed arithmetic, so the result never depends on the toolchain's
/// Unicode tables; other characters are kept. Typographic apostrophes become `'`.
pub(crate) fn fold(s: &str) -> String {
    s.chars().map(fold_char).collect()
}

pub(crate) fn fold_char(c: char) -> char {
    let u = c as u32;
    let l = match u {
        0x41..=0x5A | 0xC0..=0xD6 | 0xD8..=0xDE | 0x410..=0x42F => u + 0x20,
        0x400..=0x40F => u + 0x50,
        0x100..=0x137 | 0x14A..=0x177 | 0x490..=0x4BF if u.is_multiple_of(2) => u + 1,
        0x139..=0x148 | 0x179..=0x17E if u % 2 == 1 => u + 1,
        0x178 => 0xFF,
        0x2019 | 0x2BC | 0x2018 | 0x60 | 0xB4 => 0x27,
        _ => u,
    };
    char::from_u32(l).unwrap_or(c)
}

/// The currencies with a symbol the rules read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cur {
    Usd,
    Eur,
    Gbp,
    Uah,
    Brl,
}

/// The symbols, longest first so `R$` and `US$` win over `$`.
const SYMBOLS: &[(&str, Cur)] = &[
    ("US$", Cur::Usd),
    ("R$", Cur::Brl),
    ("$", Cur::Usd),
    ("€", Cur::Eur),
    ("£", Cur::Gbp),
    ("₴", Cur::Uah),
];

/// The whole of `s` is one currency symbol.
pub(crate) fn symbol(s: &str) -> Option<Cur> {
    SYMBOLS.iter().find(|(t, _)| *t == s).map(|&(_, c)| c)
}

fn strip_symbol(s: &str) -> Option<(Cur, &str)> {
    SYMBOLS
        .iter()
        .find_map(|&(t, c)| s.strip_prefix(t).map(|r| (c, r)))
}

/// A number as written: its integer digits (without grouping), and the fraction digits with
/// the separator that introduced them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Num {
    /// The integer digits; empty for `.5`.
    pub int: String,
    pub frac: Option<(char, String)>,
}

/// The largest integer the cardinal rules say; longer numbers are read digit by digit.
pub(crate) const MAX_CARDINAL: u64 = 999_999_999_999_999;

impl Num {
    pub fn int(n: u64) -> Num {
        Num {
            int: n.to_string(),
            frac: None,
        }
    }

    /// The integer part's value, when it is said as a cardinal (no leading zero, in range).
    pub fn value(&self) -> Option<u64> {
        if self.int.len() > 1 && self.int.starts_with('0') {
            return None;
        }
        let v: u64 = if self.int.is_empty() {
            0
        } else {
            self.int.parse().ok()?
        };
        (v <= MAX_CARDINAL).then_some(v)
    }

    /// An integer said as a cardinal.
    pub fn whole(&self) -> Option<u64> {
        if self.frac.is_some() || self.int.is_empty() {
            return None;
        }
        self.value()
    }

    /// The count a following noun agrees with: the integer, or `None` for a fraction.
    pub fn count(&self) -> Option<u64> {
        self.whole()
    }
}

fn is_group(c: char) -> bool {
    matches!(c, '\u{a0}' | '\u{202f}' | '\u{2009}')
}

/// Reads the whole of `s` as a number; `dec` is the language's decimal separator. A `.` or
/// `,` is grouping when every group after the first has three digits and it is not the
/// language's decimal separator used once; both present means the last one is the decimal.
pub(crate) fn number(s: &str, dec: char) -> Option<Num> {
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',' || is_group(c))
        || !s.chars().last().is_some_and(|c| c.is_ascii_digit())
    {
        return None;
    }
    let first = s.chars().next()?;
    if !first.is_ascii_digit() && !((first == '.' || first == ',') && s.len() > 1) {
        return None;
    }
    let dots = s.matches('.').count();
    let commas = s.matches(',').count();
    let decimal = match (dots, commas) {
        (0, 0) => None,
        (_, 0) | (0, _) => {
            let sep = if dots > 0 { '.' } else { ',' };
            let count = dots.max(commas);
            let last = s.rsplit(sep).next().unwrap_or("");
            if count == 1 && (sep == dec || last.len() != 3 || first == sep) {
                Some(sep)
            } else {
                None
            }
        }
        _ => {
            let last = if s.rfind('.') > s.rfind(',') {
                '.'
            } else {
                ','
            };
            if s.matches(last).count() != 1 {
                return None;
            }
            Some(last)
        }
    };
    let (int_part, frac) = match decimal {
        Some(sep) => {
            let (a, b) = s.split_once(sep)?;
            (a, Some((sep, b.to_string())))
        }
        None => (s, None),
    };
    // The integer part: groups of three after the first, any group separator.
    let groups: Vec<&str> = int_part.split(|c: char| !c.is_ascii_digit()).collect();
    if groups.len() > 1
        && (groups[0].is_empty() || groups[0].len() > 3 || groups[1..].iter().any(|g| g.len() != 3))
    {
        return None;
    }
    if let Some((_, f)) = &frac
        && (f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(Num {
        int: groups.concat(),
        frac,
    })
}

/// A word that holds a number: an optional sign, a currency symbol before or after it, a `%`
/// after it, and whatever follows (`rest`: an ordinal suffix, `s`, `h30`, …).
#[derive(Debug)]
pub(crate) struct Amount<'a> {
    pub minus: Option<bool>,
    pub cur: Option<Cur>,
    pub num: Num,
    pub percent: bool,
    pub rest: &'a str,
}

/// Reads `s` as [`Amount`]; `None` when no number starts it (after the sign and symbol).
pub(crate) fn amount(s: &str, dec: char) -> Option<Amount<'_>> {
    let (minus, s) = match s.chars().next()? {
        '-' | '−' | '–' => (Some(true), &s[s.chars().next()?.len_utf8()..]),
        '+' => (Some(false), &s[1..]),
        _ => (None, s),
    };
    let (mut cur, s) = match strip_symbol(s) {
        Some((c, r)) => (Some(c), r),
        None => (None, s),
    };
    // The longest run of number characters that ends in a digit.
    let mut end = 0;
    for (i, c) in s.char_indices() {
        if c.is_ascii_digit() {
            end = i + 1;
        } else if !(c == '.' || c == ',' || is_group(c)) {
            break;
        }
    }
    let num = number(&s[..end], dec)?;
    let mut rest = &s[end..];
    let mut percent = false;
    if let Some(r) = rest.strip_prefix('%') {
        percent = true;
        rest = r;
    } else if cur.is_none()
        && let Some((c, r)) = strip_symbol(rest)
    {
        cur = Some(c);
        rest = r;
    }
    Some(Amount {
        minus,
        cur,
        num,
        percent,
        rest,
    })
}

/// A plain amount: a number with at most a sign, nothing else.
pub(crate) fn plain(s: &str, dec: char) -> Option<(Option<bool>, Num)> {
    let a = amount(s, dec)?;
    (a.cur.is_none() && !a.percent && a.rest.is_empty()).then_some((a.minus, a.num))
}

/// `H:MM` (hours 0–24, minutes two digits 00–59) and what follows it.
pub(crate) fn clock(s: &str) -> Option<(u32, u32, &str)> {
    let (h, r) = s.split_once(':')?;
    if h.is_empty() || h.len() > 2 || !h.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let m = r.get(..2)?;
    if !m.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let rest = &r[2..];
    if rest.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 24 && m <= 59).then_some((h, m, rest))
}

/// `H` + `h` + optional `MM` (French and Portuguese clock times: `7h`, `7h30`, `19h05`).
pub(crate) fn hours_h(s: &str) -> Option<(u32, u32)> {
    let (h, m) = s.split_once(['h', 'H'])?;
    if h.is_empty() || h.len() > 2 || !h.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !(m.is_empty() || (m.len() == 2 && m.bytes().all(|b| b.is_ascii_digit()))) {
        return None;
    }
    let h: u32 = h.parse().ok()?;
    let m: u32 = if m.is_empty() { 0 } else { m.parse().ok()? };
    (h <= 24 && m <= 59).then_some((h, m))
}

/// Splits `s` into runs of ASCII digits and runs of letters; anything else separates. The
/// fallback for words with digits no rule reads (`COVID-19`, `MP3`).
pub(crate) fn runs(s: &str) -> Vec<(bool, &str)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, bool)> = None;
    for (i, c) in s.char_indices() {
        let kind = if c.is_ascii_digit() {
            Some(true)
        } else if letterish(c) {
            Some(false)
        } else {
            None
        };
        if let Some((b, k)) = open
            && kind != Some(k)
        {
            out.push((k, &s[b..i]));
            open = None;
        }
        if open.is_none() {
            open = kind.map(|k| (i, k));
        }
    }
    if let Some((b, k)) = open {
        out.push((k, &s[b..]));
    }
    out
}

/// A letter for [`runs`]: ASCII letters and any non-ASCII character that is not a space, a
/// currency, ordinal or degree sign, or general punctuation (decided without Unicode tables).
fn letterish(c: char) -> bool {
    c.is_ascii_alphabetic()
        || (!c.is_ascii()
            && !is_group(c)
            && !matches!(
                c,
                '\u{2000}'..='\u{206f}'
                    | '\u{20a0}'..='\u{20cf}'
                    | '£'
                    | '°'
                    | 'º'
                    | 'ª'
                    | '«'
                    | '»'
                    | '¿'
                    | '¡'
                    | '§'
                    | '©'
                    | '®'
                    | '±'
                    | '×'
                    | '÷'
            ))
}
