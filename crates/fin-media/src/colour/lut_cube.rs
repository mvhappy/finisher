//! The `.cube` parser (6D Decision 7; spec §10.1): pure, no I/O, fuzzed (fin-compositor's
//! `fuzz/`, target `cube`), here so a pack's LUT is validated with it wherever `fin-media` is
//! linked (8H Task 2; `fin-compositor::lut_cube` re-exports it). It reads Adobe's 3D `.cube`
//! format:
//!
//! - **Keywords**, each at most once and before the table: `TITLE "…"`, `LUT_3D_SIZE n` with
//!   `n` 2…65, `DOMAIN_MIN r g b` and `DOMAIN_MAX r g b` (default `0 0 0` and `1 1 1`, finite
//!   with `min < max` on every channel). `LUT_1D_SIZE` is refused (`oneDimensional`), as is
//!   any other keyword (`keyword`, naming it).
//! - **The table:** exactly `n³` rows of three numbers, red fastest, then green, then blue.
//!   Each value is rounded through `f16` here (the GPU's `rgba16float` texture holds the same
//!   values) and must be finite after rounding.
//! - **`LUT_3D_INPUT_RANGE lo hi`** (DaVinci Resolve) is `DOMAIN_MIN lo lo lo` / `DOMAIN_MAX hi
//!   hi hi`; with `DOMAIN_*` too it is `duplicate`.
//! - **Comments** (`#` to the end of the line), blank lines, `\n`, `\r\n` and lone `\r` line
//!   ends and a leading BOM.
//!
//! Every refusal is `LUT_INVALID {line, reason}` (1-based; for a short table or a missing
//! size, the line after the last): `syntax`, `size`, `domain`, `nonFinite`, `rowCount`,
//! `noSize`, `duplicate`, `oneDimensional`, `keyword`.

use fin_core::CoreError;
use serde_json::json;

use super::f16::f16_round;

/// A parsed 3D LUT: `size`³ entries, red fastest (`.cube` order), the input domain
/// `[min, max]`, each value rounded through `f16` (the GPU's `rgba16float` table reads the
/// same values).
#[derive(Debug, Clone, PartialEq)]
pub struct Lut3d {
    pub size: u32,
    pub domain: [[f32; 3]; 2],
    pub table: Vec<[f32; 3]>,
}

/// `LUT_3D_SIZE`'s bounds.
pub const MIN_SIZE: u32 = 2;
pub const MAX_SIZE: u32 = 65;

fn refuse(line: usize, reason: &str, message: impl Into<String>) -> CoreError {
    CoreError::new("LUT_INVALID", message).with_details(json!({ "line": line, "reason": reason }))
}

/// Three numbers and nothing else (`None`: anything else).
fn triple(words: &[&str]) -> Option<[f32; 3]> {
    let [a, b, c] = words else { return None };
    Some([a.parse().ok()?, b.parse().ok()?, c.parse().ok()?])
}

/// The header so far.
#[derive(Default)]
struct Header {
    size: Option<u32>,
    title: bool,
    min: Option<([f32; 3], usize)>,
    max: Option<([f32; 3], usize)>,
}

/// The lines of `text`, ended by `\n`, `\r\n` or a lone `\r`.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let line = &rest[..end];
        let tail = &rest[end..];
        rest = tail
            .strip_prefix("\r\n")
            .or_else(|| tail.strip_prefix(['\n', '\r']))
            .unwrap_or(tail);
        Some(line)
    })
}

/// A pack's `.cube` file as the host reads it (lossy UTF-8, as the LUT fetch does) through
/// [`parse_cube`]: its refusal as `LUT_INVALID <reason>: <message>`, for
/// `ContentChecks::lut_cube` (8H Task 2).
pub fn check_cube_file(bytes: &[u8]) -> Result<(), String> {
    parse_cube(&String::from_utf8_lossy(bytes))
        .map(|_| ())
        .map_err(|e| {
            let reason = e
                .details
                .get("reason")
                .and_then(|r| r.as_str())
                .unwrap_or("invalid");
            format!("{} {reason}: {}", e.code, e.message)
        })
}

/// Parses a 3D `.cube` LUT, its table rounded through `f16` (else `LUT_INVALID {line,
/// reason}`).
pub fn parse_cube(text: &str) -> Result<Lut3d, CoreError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut h = Header::default();
    let mut table: Vec<[f32; 3]> = Vec::new();
    let mut last = 0usize;
    for (i, raw) in lines(text).enumerate() {
        let line = i + 1;
        last = line;
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("TITLE")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            if !table.is_empty() {
                return Err(refuse(line, "syntax", "a keyword after the table"));
            }
            if std::mem::replace(&mut h.title, true) {
                return Err(refuse(line, "duplicate", "TITLE given twice"));
            }
            title(rest.trim_start(), line)?;
            continue;
        }
        let body = trimmed.split('#').next().unwrap_or("");
        let words: Vec<&str> = body.split_whitespace().collect();
        let Some(&first) = words.first() else {
            continue;
        };
        if first.parse::<f32>().is_ok() {
            row(&h, &words, line, &mut table)?;
            continue;
        }
        if !table.is_empty() {
            return Err(refuse(line, "syntax", format!("{first} after the table")));
        }
        keyword(&mut h, first, &words[1..], line)?;
    }
    let Some(size) = h.size else {
        return Err(refuse(last + 1, "noSize", "no LUT_3D_SIZE"));
    };
    let want = (size as usize).pow(3);
    if table.len() != want {
        return Err(refuse(
            last + 1,
            "rowCount",
            format!("{} rows for LUT_3D_SIZE {size} ({want})", table.len()),
        ));
    }
    let (min, min_line) = h.min.unwrap_or(([0.0; 3], 0));
    let (max, max_line) = h.max.unwrap_or(([1.0; 3], 0));
    if (0..3).any(|c| min[c] >= max[c] || !((size - 1) as f32 / (max[c] - min[c])).is_finite()) {
        return Err(refuse(
            min_line.max(max_line),
            "domain",
            "DOMAIN_MIN is not below DOMAIN_MAX on every channel",
        ));
    }
    Ok(Lut3d {
        size,
        domain: [min, max],
        table,
    })
}

/// `TITLE`'s value: one quoted string, then at most a comment.
fn title(rest: &str, line: usize) -> Result<(), CoreError> {
    let bad = || refuse(line, "syntax", "TITLE is not a quoted string");
    let inner = rest.strip_prefix('"').ok_or_else(bad)?;
    let end = inner.find('"').ok_or_else(bad)?;
    let after = inner[end + 1..].trim_start();
    if after.is_empty() || after.starts_with('#') {
        Ok(())
    } else {
        Err(bad())
    }
}

/// At most 64 characters of an unknown keyword, for the details.
fn clip(s: &str) -> &str {
    s.char_indices().nth(64).map_or(s, |(i, _)| &s[..i])
}

fn keyword(h: &mut Header, key: &str, args: &[&str], line: usize) -> Result<(), CoreError> {
    match key {
        "LUT_3D_SIZE" => {
            if h.size.is_some() {
                return Err(refuse(line, "duplicate", "LUT_3D_SIZE given twice"));
            }
            let [n] = args else {
                return Err(refuse(line, "size", "LUT_3D_SIZE takes one number"));
            };
            match n.parse::<u32>() {
                Ok(n) if (MIN_SIZE..=MAX_SIZE).contains(&n) => {
                    h.size = Some(n);
                    Ok(())
                }
                _ => Err(refuse(
                    line,
                    "size",
                    format!("LUT_3D_SIZE {n} is not {MIN_SIZE}…{MAX_SIZE}"),
                )),
            }
        }
        "DOMAIN_MIN" | "DOMAIN_MAX" => {
            let slot = if key == "DOMAIN_MIN" {
                &mut h.min
            } else {
                &mut h.max
            };
            if slot.is_some() {
                return Err(refuse(line, "duplicate", format!("{key} given twice")));
            }
            let v = triple(args)
                .ok_or_else(|| refuse(line, "syntax", format!("{key} takes three numbers")))?;
            if !v.iter().all(|x| x.is_finite()) {
                return Err(refuse(line, "domain", format!("{key} is not finite")));
            }
            *slot = Some((v, line));
            Ok(())
        }
        "LUT_3D_INPUT_RANGE" => {
            if h.min.is_some() || h.max.is_some() {
                return Err(refuse(line, "duplicate", "the domain given twice"));
            }
            let [lo, hi] = args else {
                return Err(refuse(
                    line,
                    "syntax",
                    "LUT_3D_INPUT_RANGE takes two numbers",
                ));
            };
            let (Ok(lo), Ok(hi)) = (lo.parse::<f32>(), hi.parse::<f32>()) else {
                return Err(refuse(
                    line,
                    "syntax",
                    "LUT_3D_INPUT_RANGE takes two numbers",
                ));
            };
            if !lo.is_finite() || !hi.is_finite() {
                return Err(refuse(line, "domain", "LUT_3D_INPUT_RANGE is not finite"));
            }
            h.min = Some(([lo; 3], line));
            h.max = Some(([hi; 3], line));
            Ok(())
        }
        "LUT_1D_SIZE" => Err(refuse(
            line,
            "oneDimensional",
            "a 1D LUT (only 3D LUTs are supported)",
        )),
        other => Err(
            CoreError::new("LUT_INVALID", format!("unknown keyword {}", clip(other)))
                .with_details(json!({ "line": line, "reason": "keyword", "keyword": clip(other) })),
        ),
    }
}

fn row(
    h: &Header,
    words: &[&str],
    line: usize,
    table: &mut Vec<[f32; 3]>,
) -> Result<(), CoreError> {
    let Some(size) = h.size else {
        return Err(refuse(line, "noSize", "the table before LUT_3D_SIZE"));
    };
    let want = (size as usize).pow(3);
    if table.len() == want {
        return Err(refuse(
            line,
            "rowCount",
            format!("more than {want} rows for LUT_3D_SIZE {size}"),
        ));
    }
    let v = triple(words).ok_or_else(|| refuse(line, "syntax", "a row is three numbers"))?;
    let v = v.map(f16_round);
    if !v.iter().all(|x| x.is_finite()) {
        return Err(refuse(
            line,
            "nonFinite",
            "a value that is not finite (in f16)",
        ));
    }
    if table.capacity() == 0 {
        table.reserve_exact(want);
    }
    table.push(v);
    Ok(())
}
