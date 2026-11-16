//! Ukrainian: the number's case comes from the preposition before it (`до 5 хвилин` →
//! genitive `п'яти`) and, among the cases that preposition takes, from the form of the noun
//! after it (`з 5 хвилинами` → instrumental); gender from that noun (`одна хвилина`,
//! `дві гривні`, `одне євро`); the noun a rule says itself (currencies, `відсоток`,
//! abbreviations such as `грн`, `млн`) takes the form the number governs. Years before `рік`
//! and hours are ordinals (`у дві тисячі двадцять четвертому році`, `о сьомій тридцять`);
//! fractions are said formally (`одна ціла п'ять десятих`).

mod nouns;
mod numerals;

use super::lex::{self, Cur, Num};
use super::{Agree, Case, Ctx, Gender, Speaker, digits, join, number, units_cents};
use nouns::{Noun, YEAR};
use numerals::{cardinal, ci, govern, ordinal, ordinal_forms, paradigm};

pub(crate) struct Uk;

fn currency_nouns(cur: Cur) -> (&'static Noun, &'static Noun) {
    match cur {
        Cur::Usd => (&nouns::DOLLAR, &nouns::CENT),
        Cur::Eur => (&nouns::EURO, &nouns::CENT),
        Cur::Gbp => (&nouns::POUND, &nouns::PENNY),
        Cur::Uah => (&nouns::HRYVNIA, &nouns::KOPIYKA),
        Cur::Brl => (&nouns::REAL, &nouns::CENT),
    }
}

/// The case of a number: among the preposition's cases (else all), the first whose governed
/// noun form is the next word; else the preposition's first case, or the nominative.
fn case_of(prep: Option<&[Case]>, noun: Option<&Noun>, next: &str, count: Option<u64>) -> Case {
    let fits = |c: Case| noun.is_some_and(|n| govern(n, count, c) == next);
    match prep {
        Some(cases) => cases.iter().copied().find(|&c| fits(c)).unwrap_or(cases[0]),
        None => [Case::Nom, Case::Gen, Case::Dat, Case::Ins, Case::Loc]
            .into_iter()
            .find(|&c| fits(c))
            .unwrap_or(Case::Nom),
    }
}

/// The case of a year before a form of `рік` (or `р.`).
fn year_case(prep: Option<&[Case]>, next: &str) -> Option<Case> {
    if next == "р" {
        return Some(prep.map_or(Case::Nom, |p| p[0]));
    }
    if !YEAR.sg.contains(&next) {
        return None;
    }
    let cases = prep.unwrap_or(&numerals::CASES);
    cases
        .iter()
        .copied()
        .find(|&c| YEAR.sg[ci(c)] == next)
        .or_else(|| {
            numerals::CASES
                .into_iter()
                .find(|&c| YEAR.sg[ci(c)] == next)
        })
}

fn is_one(n: u64) -> bool {
    n % 10 == 1 && n % 100 != 11
}

impl Speaker for Uk {
    fn decimal_sep(&self) -> char {
        ','
    }

    fn special(&self, c: &Ctx, i: usize) -> Option<Vec<String>> {
        let w = &c.w[i];
        if !w.has_digit() {
            return None;
        }
        let (minus, n) = lex::plain(w.core, ',')?;
        let (prev, next) = (c.prev(i), c.next(i));
        let prep = nouns::preposition(prev);
        // `100 грн`, `5 млн`: the abbreviation said as its noun.
        if let Some(noun) = nouns::abbreviation(next) {
            let case = prep.map_or(Case::Nom, |p| p[0]);
            let a = Agree {
                gender: noun.gender,
                case,
                noun: true,
            };
            let s = super::signed(self, minus, number(self, &n, a));
            return Some(vec![s, govern(noun, n.count(), case).to_string()]);
        }
        if minus.is_some() {
            return None;
        }
        let v = n.whole()?;
        if n.int.len() == 4 {
            if let Some(case) = year_case(prep, next) {
                let s = ordinal(v, 0, case)?;
                if next == "р" {
                    return Some(vec![s, YEAR.sg[ci(case)].to_string()]);
                }
                return Some(vec![s]);
            }
            if matches!(prev, "у" | "в") && nouns::lookup(next).is_none() {
                return Some(vec![ordinal(v, 0, Case::Loc)?]);
            }
        }
        // `о 7`: an hour.
        if matches!(prev, "о" | "об") && (1..=24).contains(&v) {
            return Some(vec![ordinal(v, paradigm(Gender::Fem, false), Case::Loc)?]);
        }
        None
    }

    fn agree(&self, c: &Ctx, i: usize, n: &Num) -> Agree {
        let next = c.next(i);
        let noun = nouns::lookup(next);
        let prep = nouns::preposition(c.prev(i));
        Agree {
            gender: noun.map_or(Gender::Masc, |n| n.gender),
            case: case_of(prep, noun, next, n.count()),
            noun: noun.is_some(),
        }
    }

    fn cardinal(&self, n: u64, a: Agree) -> String {
        cardinal(n, a.gender, a.case)
    }

    fn digit(&self, d: u32) -> &'static str {
        numerals::digit(d)
    }

    fn decimal(&self, n: &Num, _a: Agree) -> String {
        let f = n.frac.as_ref().map_or("", |(_, f)| f.as_str());
        let int = if n.int.is_empty() { Some(0) } else { n.value() };
        let (Some(iv), true) = (int, f.len() <= 3) else {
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
            return join(&[&int, "кома", &digits(self, f)]);
        };
        let fv: u64 = f.parse().unwrap_or(0);
        let (sg, pl) = match f.len() {
            1 => ("десята", "десятих"),
            2 => ("сота", "сотих"),
            _ => ("тисячна", "тисячних"),
        };
        format!(
            "{} {} {} {}",
            cardinal(iv, Gender::Fem, Case::Nom),
            if is_one(iv) { "ціла" } else { "цілих" },
            cardinal(fv, Gender::Fem, Case::Nom),
            if is_one(fv) { sg } else { pl }
        )
    }

    fn ordinal(&self, n: u64, suffix: &str, a: Agree) -> Option<String> {
        let s = lex::fold(suffix.strip_prefix(['-', '‑', '–'])?);
        if s.is_empty()
            || s.chars().count() > 3
            || !s.chars().all(|ch| ('\u{430}'..='\u{45f}').contains(&ch))
        {
            return None;
        }
        let forms: Vec<(usize, Case, String)> = ordinal_forms(n)
            .into_iter()
            .filter(|(_, _, w)| w.ends_with(s.as_str()))
            .collect();
        let want = paradigm(a.gender, false);
        forms
            .iter()
            .find(|(p, c, _)| a.noun && *p == want && *c == a.case)
            .or_else(|| {
                forms
                    .iter()
                    .find(|(_, c, _)| a.case != Case::Nom && *c == a.case)
            })
            .or(forms.first())
            .map(|(_, _, w)| w.clone())
    }

    fn percent(&self, n: &Num, a: Agree) -> String {
        govern(&nouns::PERCENT, n.count(), a.case).to_string()
    }

    fn percent_agree(&self, a: Agree) -> Agree {
        Agree {
            gender: Gender::Masc,
            ..a
        }
    }

    fn money(&self, cur: Cur, n: &Num, a: Agree) -> String {
        let (unit, cent) = currency_nouns(cur);
        let case = a.case;
        let Some((u, k)) = units_cents(n) else {
            return format!("{} {}", number(self, n, a), govern(unit, None, case));
        };
        let units = format!(
            "{} {}",
            cardinal(u, unit.gender, case),
            govern(unit, Some(u), case)
        );
        let cents = format!(
            "{} {}",
            cardinal(k, cent.gender, case),
            govern(cent, Some(k), case)
        );
        if n.frac.is_none() || k == 0 {
            units
        } else if u == 0 {
            cents
        } else {
            format!("{units} {cents}")
        }
    }

    fn currency(&self, cur: Cur, n: &Num, a: Agree) -> String {
        govern(currency_nouns(cur).0, n.count(), a.case).to_string()
    }

    fn currency_gender(&self, cur: Cur) -> Gender {
        currency_nouns(cur).0.gender
    }

    fn scale(&self, c: &Ctx, j: usize, cur: Cur, n: &Num, a: Agree) -> Option<String> {
        let fold = c.fold(j);
        let many = currency_nouns(cur).0.pl[ci(Case::Gen)];
        let is_scale = |noun: &Noun| nouns::SCALES.iter().any(|s| s.sg[0] == noun.sg[0]);
        if let Some(noun) = nouns::abbreviation(fold).filter(|n| is_scale(n)) {
            return Some(format!("{} {many}", govern(noun, n.count(), a.case)));
        }
        nouns::SCALES
            .iter()
            .any(|s| s.sg.contains(&fold) || s.pl.contains(&fold))
            .then(|| format!("{} {many}", c.core(j)))
    }

    fn time(&self, h: u32, m: u32, a: Agree) -> String {
        let hour = ordinal(u64::from(h), paradigm(Gender::Fem, false), a.case)
            .unwrap_or_else(|| cardinal(u64::from(h), Gender::Fem, a.case));
        let minutes = match m {
            0 => String::new(),
            1..=9 => format!(
                "{} {}",
                numerals::digit(0),
                cardinal(u64::from(m), Gender::Fem, Case::Nom)
            ),
            _ => cardinal(u64::from(m), Gender::Fem, Case::Nom),
        };
        join(&[&hour, &minutes])
    }

    fn sign(&self, minus: bool) -> &'static str {
        if minus { "мінус" } else { "плюс" }
    }

    fn and(&self) -> &'static str {
        "і"
    }
}
