//! Portuguese, Brazilian conventions: `quatorze`, `dezesseis`, `bilhão` for 10⁹, `e` between
//! hundreds, tens and units and before a last group under 100 or a round hundred
//! (`mil e cem`, `mil duzentos e trinta e quatro`), `um`/`uma`, `dois`/`duas` and the hundreds
//! (`duzentas`) with the noun's gender, `R$ 20` → `vinte reais`.

use super::lex::{self, Cur, Num};
use super::{Agree, Ctx, Gender, Speaker, frac_cardinal, join, number, units_cents};

pub(crate) struct Pt;

const UNITS: [&str; 20] = [
    "zero",
    "um",
    "dois",
    "três",
    "quatro",
    "cinco",
    "seis",
    "sete",
    "oito",
    "nove",
    "dez",
    "onze",
    "doze",
    "treze",
    "quatorze",
    "quinze",
    "dezesseis",
    "dezessete",
    "dezoito",
    "dezenove",
];
const TENS: [&str; 10] = [
    "",
    "",
    "vinte",
    "trinta",
    "quarenta",
    "cinquenta",
    "sessenta",
    "setenta",
    "oitenta",
    "noventa",
];
const HUNDREDS: [&str; 10] = [
    "",
    "cento",
    "duzentos",
    "trezentos",
    "quatrocentos",
    "quinhentos",
    "seiscentos",
    "setecentos",
    "oitocentos",
    "novecentos",
];
const BIG: [(u64, &str, &str); 3] = [
    (1_000_000_000_000, "trilhão", "trilhões"),
    (1_000_000_000, "bilhão", "bilhões"),
    (1_000_000, "milhão", "milhões"),
];
const ORD_UNITS: [&str; 10] = [
    "", "primeiro", "segundo", "terceiro", "quarto", "quinto", "sexto", "sétimo", "oitavo", "nono",
];
const ORD_TENS: [&str; 10] = [
    "",
    "décimo",
    "vigésimo",
    "trigésimo",
    "quadragésimo",
    "quinquagésimo",
    "sexagésimo",
    "septuagésimo",
    "octogésimo",
    "nonagésimo",
];
const ORD_HUNDREDS: [&str; 10] = [
    "",
    "centésimo",
    "ducentésimo",
    "trecentésimo",
    "quadringentésimo",
    "quingentésimo",
    "sexcentésimo",
    "septingentésimo",
    "octingentésimo",
    "nongentésimo",
];
/// Nouns ending in `-a` that are masculine.
const MASC_A: [&str; 16] = [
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
const FEM: [&str; 16] = [
    "vez", "vezes", "mulher", "mulheres", "noite", "noites", "cidade", "cidades", "parte",
    "partes", "gente", "classe", "classes", "imagem", "imagens", "flor",
];
/// Words after a number that are not its noun.
const STOP: [&str; 38] = [
    "de", "do", "da", "dos", "das", "e", "ou", "a", "o", "os", "as", "em", "no", "na", "nos",
    "nas", "por", "para", "que", "com", "sem", "é", "são", "se", "mais", "menos", "entre", "até",
    "desde", "sobre", "como", "mas", "nem", "não", "já", "muito", "mil", "à",
];

fn unit(n: u64, fem: bool) -> &'static str {
    match (n, fem) {
        (1, true) => "uma",
        (2, true) => "duas",
        _ => UNITS[n as usize],
    }
}

fn below100(n: u64, fem: bool) -> String {
    match (n, n % 10) {
        (0..20, _) => unit(n, fem).to_string(),
        (_, 0) => TENS[(n / 10) as usize].to_string(),
        (_, u) => format!("{} e {}", TENS[(n / 10) as usize], unit(u, fem)),
    }
}

fn below1000(n: u64, fem: bool) -> String {
    if n == 100 {
        return "cem".to_string();
    }
    let (h, r) = ((n / 100) as usize, n % 100);
    let hundreds = match (h, fem) {
        (0, _) => String::new(),
        (2.., true) => format!("{}as", HUNDREDS[h].trim_end_matches("os")),
        _ => HUNDREDS[h].to_string(),
    };
    match (hundreds.is_empty(), r) {
        (_, 0) => hundreds,
        (true, _) => below100(r, fem),
        (false, _) => format!("{hundreds} e {}", below100(r, fem)),
    }
}

fn cardinal(n: u64, fem: bool) -> String {
    if n == 0 {
        return UNITS[0].to_string();
    }
    let mut rem = n;
    // (the group's value 0–999, its words)
    let mut parts: Vec<(u64, String)> = Vec::new();
    for (v, one, many) in BIG {
        let q = rem / v;
        if q == 1 {
            parts.push((q, format!("um {one}")));
        } else if q > 1 {
            parts.push((q, format!("{} {many}", below1000(q, false))));
        }
        rem %= v;
    }
    match rem / 1000 {
        0 => {}
        1 => parts.push((1, "mil".to_string())),
        t => parts.push((t, format!("{} mil", below1000(t, fem)))),
    }
    if !rem.is_multiple_of(1000) {
        parts.push((rem % 1000, below1000(rem % 1000, fem)));
    }
    let last = parts.len().saturating_sub(1);
    let mut out = String::new();
    for (k, (v, words)) in parts.iter().enumerate() {
        if k > 0 {
            out.push_str(if k == last && (*v < 100 || v.is_multiple_of(100)) {
                " e "
            } else {
                " "
            });
        }
        out.push_str(words);
    }
    out
}

fn ordinal_words(n: u64) -> Option<String> {
    if n == 0 || n > 1999 {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    if n >= 1000 {
        parts.push("milésimo");
    }
    let (h, t, u) = (
        ((n / 100) % 10) as usize,
        ((n / 10) % 10) as usize,
        (n % 10) as usize,
    );
    for w in [ORD_HUNDREDS[h], ORD_TENS[t], ORD_UNITS[u]] {
        if !w.is_empty() {
            parts.push(w);
        }
    }
    Some(parts.join(" "))
}

fn names(cur: Cur) -> [&'static str; 4] {
    match cur {
        Cur::Usd => ["dólar", "dólares", "centavo", "centavos"],
        Cur::Eur => ["euro", "euros", "centavo", "centavos"],
        Cur::Gbp => ["libra", "libras", "pêni", "pence"],
        Cur::Uah => ["grívnia", "grívnias", "copeque", "copeques"],
        Cur::Brl => ["real", "reais", "centavo", "centavos"],
    }
}

impl Speaker for Pt {
    fn decimal_sep(&self) -> char {
        ','
    }

    fn special(&self, c: &Ctx, i: usize) -> Option<Vec<String>> {
        let (h, m) = lex::hours_h(c.core(i))?;
        Some(vec![self.time(h, m, Agree::BARE)])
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
        let word = if sep == '.' { "ponto" } else { "vírgula" };
        join(&[&int, word, &frac_cardinal(self, &f)])
    }

    fn ordinal(&self, n: u64, suffix: &str, _a: Agree) -> Option<String> {
        let fem = match suffix.strip_prefix('.').unwrap_or(suffix) {
            "º" | "°" | "o" => false,
            "ª" | "a" => true,
            _ => return None,
        };
        let s = ordinal_words(n)?;
        if !fem {
            return Some(s);
        }
        Some(
            s.split(' ')
                .map(|w| match w.strip_suffix('o') {
                    Some(t) => format!("{t}a"),
                    None => w.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    fn percent(&self, _n: &Num, _a: Agree) -> String {
        "por cento".to_string()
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
            format!("{} de {many}", cardinal(u, false))
        } else {
            format!("{} {}", cardinal(u, fem), if u == 1 { one } else { many })
        };
        let cents_words = format!(
            "{} {}",
            cardinal(c, false),
            if c == 1 { cent } else { cents }
        );
        if n.frac.is_none() || c == 0 {
            units
        } else if u == 0 {
            cents_words
        } else {
            format!("{units} e {cents_words}")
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
        let many = names(cur)[1];
        match c.fold(j) {
            "mil" => Some(format!("{} {many}", c.core(j))),
            "milhão" | "milhao" | "milhões" | "milhoes" | "bilhão" | "bilhao" | "bilhões"
            | "bilhoes" | "trilhão" | "trilhões" => Some(format!("{} de {many}", c.core(j))),
            _ => None,
        }
    }

    fn time(&self, h: u32, m: u32, _a: Agree) -> String {
        let hour = cardinal(u64::from(h), true);
        if m == 0 {
            format!("{hour} {}", if h == 1 { "hora" } else { "horas" })
        } else {
            format!("{hour} e {}", cardinal(u64::from(m), false))
        }
    }

    fn sign(&self, minus: bool) -> &'static str {
        if minus { "menos" } else { "mais" }
    }

    fn and(&self) -> &'static str {
        "e"
    }
}
