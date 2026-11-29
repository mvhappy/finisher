//! The content hash of an agent definition (plugins-first-class spec §3.2, §4.1; 8J plan
//! Decision 7): the SHA-256 of the definition's canonical JSON, RFC 8785 (JCS), UTF-8, in
//! lower-case hex. One generic function, so a role, a saved prompt and later any definition
//! hash the same way, and `finisherd` reaches it through `fin-node` instead of serialising in
//! TypeScript.
//!
//! RFC 8785 in brief: object members sorted by their names' UTF-16 code units, no whitespace,
//! strings escaped as ECMAScript's `JSON.stringify` escapes them (`\b \t \n \f \r`, `\"`, `\\`,
//! other controls as `\u00xx`, everything else as itself), and every number written as an IEEE
//! 754 double the way ECMAScript's `Number.prototype.toString` writes it (`-0` as `0`).
//! Non-finite numbers cannot occur in parsed JSON; a duplicate member name is refused (I-JSON).

use serde_json::Value;
use sha2::{Digest, Sha256};

/// Why a text has no canonical form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanonicalError {
    /// Not JSON (serde_json's message).
    NotJson(String),
    /// An object names a member twice (RFC 8785 §3.1 requires I-JSON).
    DuplicateKey(String),
}

impl std::fmt::Display for CanonicalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotJson(m) => write!(f, "not JSON: {m}"),
            Self::DuplicateKey(k) => write!(f, "the member {k:?} is named twice"),
        }
    }
}

impl std::error::Error for CanonicalError {}

/// The RFC 8785 canonical form of the JSON text `json`.
pub fn canonical_json(json: &str) -> Result<String, CanonicalError> {
    no_duplicate_keys(json)?;
    let v: Value =
        serde_json::from_str(json).map_err(|e| CanonicalError::NotJson(e.to_string()))?;
    let mut out = String::with_capacity(json.len());
    write_value(&v, &mut out);
    Ok(out)
}

/// The SHA-256 (64 lower-case hex digits) of `json`'s RFC 8785 canonical form, UTF-8.
pub fn canonical_sha256(json: &str) -> Result<String, CanonicalError> {
    let c = canonical_json(json)?;
    Ok(Sha256::digest(c.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// serde_json keeps the last of two equal member names; I-JSON refuses them.
fn no_duplicate_keys(json: &str) -> Result<(), CanonicalError> {
    use serde::de::{Deserializer, MapAccess, SeqAccess, Visitor};
    struct Check;
    impl<'de> Visitor<'de> for Check {
        type Value = Option<String>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("JSON")
        }
        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
            let mut dup = None;
            while let Some(d) = a.next_element_seed(Seed)? {
                dup = dup.or(d);
            }
            Ok(dup)
        }
        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
            let mut seen = std::collections::HashSet::new();
            let mut dup = None;
            while let Some(k) = a.next_key::<String>()? {
                let d = a.next_value_seed(Seed)?;
                if !seen.insert(k.clone()) && dup.is_none() {
                    dup = Some(k);
                }
                dup = dup.or(d);
            }
            Ok(dup)
        }
    }
    struct Seed;
    impl<'de> serde::de::DeserializeSeed<'de> for Seed {
        type Value = Option<String>;
        fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_any(Check)
        }
    }
    let mut de = serde_json::Deserializer::from_str(json);
    match de.deserialize_any(Check) {
        Ok(Some(k)) => Err(CanonicalError::DuplicateKey(k)),
        Ok(None) => Ok(()),
        Err(e) => Err(CanonicalError::NotJson(e.to_string())),
    }
}

fn write_value(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => write_number(n.as_f64().unwrap_or(0.0), out),
        Value::String(s) => write_string(s, out),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(x, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(k, out);
                out.push(':');
                write_value(&m[k.as_str()], out);
            }
            out.push('}');
        }
    }
}

fn write_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// ECMAScript's `Number.prototype.toString` (ECMA-262 `Number::toString`, radix 10) for a
/// finite double.
fn write_number(x: f64, out: &mut String) {
    if x == 0.0 {
        out.push('0');
        return;
    }
    if x < 0.0 {
        out.push('-');
    }
    // Rust's `{:e}` writes the shortest digits that read back as `x`: `d[.ddd]e<exp>`.
    let sci = format!("{:e}", x.abs());
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp = exp.parse::<i32>().unwrap_or(0);
    let digits = nearest_even(
        x.abs(),
        mantissa.chars().filter(|c| *c != '.').collect(),
        exp,
    );
    let k = digits.len() as i32;
    let n = exp + 1;
    if k <= n && n <= 21 {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let e = n - 1;
        out.push('e');
        out.push(if e < 0 { '-' } else { '+' });
        out.push_str(&e.abs().to_string());
    }
}

/// ECMA-262 picks, of two shortest digit strings equally close to `x`, the even one; Rust's
/// shortest form rounds such a tie up. `x` (positive) is exactly halfway between two `k`-digit
/// decimals when its exact expansion is their common prefix followed by a single `5`.
fn nearest_even(x: f64, digits: String, exp: i32) -> String {
    let k = digits.len();
    let last = digits.as_bytes()[k - 1] - b'0';
    if last.is_multiple_of(2) {
        return digits;
    }
    // A double's exact decimal expansion has at most 767 significant digits.
    let exact = format!("{x:.800e}");
    let (m, e) = exact.split_once('e').unwrap_or((&exact, "0"));
    if e.parse::<i32>().ok() != Some(exp) {
        return digits;
    }
    let all: Vec<u8> = m.bytes().filter(|c| *c != b'.').collect();
    let tie = all.len() > k && all[k] == b'5' && all[k + 1..].iter().all(|c| *c == b'0');
    if !tie {
        return digits;
    }
    // The other candidate: the exact prefix when `digits` rounded up, else the prefix plus one.
    let prefix = String::from_utf8_lossy(&all[..k]).into_owned();
    let other = if prefix != digits {
        prefix
    } else {
        let mut b = prefix.into_bytes();
        let i = k - 1;
        if b[i] == b'9' {
            return digits;
        }
        b[i] += 1;
        String::from_utf8_lossy(&b).into_owned()
    };
    // `d` is `k` digits whose first one is at 10^exp: `d × 10^(exp − k + 1)`.
    let scale = exp - (k as i32 - 1);
    let reads_back = |d: &str| format!("{d}e{scale}").parse::<f64>().ok() == Some(x);
    if reads_back(&other) { other } else { digits }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(bits: u64) -> String {
        let mut s = String::new();
        write_number(f64::from_bits(bits), &mut s);
        s
    }

    /// RFC 8785 Appendix B: the IEEE 754 bit patterns and their canonical forms.
    #[test]
    fn canonical_sha256_rfc8785_vectors_numbers() {
        let cases: &[(u64, &str)] = &[
            (0x0000000000000000, "0"),
            (0x8000000000000000, "0"),
            (0x0000000000000001, "5e-324"),
            (0x8000000000000001, "-5e-324"),
            (0x7fefffffffffffff, "1.7976931348623157e+308"),
            (0xffefffffffffffff, "-1.7976931348623157e+308"),
            (0x4340000000000000, "9007199254740992"),
            (0xc340000000000000, "-9007199254740992"),
            (0x4430000000000000, "295147905179352830000"),
            (0x44b52d02c7e14af5, "9.999999999999997e+22"),
            (0x44b52d02c7e14af6, "1e+23"),
            (0x44b52d02c7e14af7, "1.0000000000000001e+23"),
            (0x444b1ae4d6e2ef4e, "999999999999999700000"),
            (0x444b1ae4d6e2ef4f, "999999999999999900000"),
            (0x444b1ae4d6e2ef50, "1e+21"),
            (0x3eb0c6f7a0b5ed8c, "9.999999999999997e-7"),
            (0x3eb0c6f7a0b5ed8d, "0.000001"),
            (0x41b3de4355555553, "333333333.3333332"),
            (0x41b3de4355555554, "333333333.33333325"),
            (0x41b3de4355555555, "333333333.3333333"),
            (0x41b3de4355555556, "333333333.3333334"),
            (0x41b3de4355555557, "333333333.33333343"),
            (0xbecbf647612f3696, "-0.0000033333333333333333"),
            (0x43143ff3c1cb0959, "1424953923781206.2"),
        ];
        for (bits, want) in cases {
            assert_eq!(num(*bits), *want, "{bits:#018x}");
        }
    }

    /// RFC 8785 §3.2.2: the whitespace, number and string example.
    #[test]
    fn canonical_sha256_rfc8785_vectors_example() {
        let input = r#"{
          "numbers": [333333333.33333329, 1E30, 4.50, 2e-3, 0.000000000000000000000000001],
          "string": "\u20ac$\u000F\u000aA'\u0042\u0022\u005c\\\"\/",
          "literals": [null, true, false]
        }"#;
        let want = r#"{"literals":[null,true,false],"numbers":[333333333.3333333,1e+30,4.5,0.002,1e-27],"string":"€$\u000f\nA'B\"\\\\\"/"}"#;
        assert_eq!(canonical_json(input).unwrap(), want);
    }

    /// RFC 8785 §3.2.3: members sorted by UTF-16 code units (the emoji's surrogates before U+FB33).
    #[test]
    fn canonical_sha256_rfc8785_vectors_key_order() {
        let input = r#"{
          "\u20ac": "Euro Sign", "\r": "Carriage Return", "\ufb33": "Hebrew Letter Dalet With Dagesh",
          "1": "One", "\ud83d\ude00": "Emoji: Grinning Face", "\u0080": "Control",
          "\u00f6": "Latin Small Letter O With Diaeresis"
        }"#;
        let c = canonical_json(input).unwrap();
        let v: Vec<&str> = c
            .split("\":\"")
            .skip(1)
            .map(|s| s.split('"').next().unwrap())
            .collect();
        assert_eq!(
            v,
            [
                "Carriage Return",
                "One",
                "Control",
                "Latin Small Letter O With Diaeresis",
                "Euro Sign",
                "Emoji: Grinning Face",
                "Hebrew Letter Dalet With Dagesh",
            ]
        );
    }

    #[test]
    fn canonical_sha256_hashes_the_canonical_bytes() {
        // The same value in two spellings has one hash; the TS binding test pins the same hex.
        let a = canonical_sha256(r#"{"b": [1.0, "x"], "a": true}"#).unwrap();
        let b = canonical_sha256(r#"{"a":true,"b":[1,"x"]}"#).unwrap();
        assert_eq!(a, b);
        let want: String = Sha256::digest(br#"{"a":true,"b":[1,"x"]}"#)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(a, want);
        assert_eq!(
            a,
            "654427f8ddece654ee0bf1dba626b0dfc326497be50eaef4e31006bdc495703e"
        );
    }

    #[test]
    fn canonical_refuses_duplicates_and_non_json() {
        assert_eq!(
            canonical_json(r#"{"a":1,"b":{"c":1,"c":2}}"#),
            Err(CanonicalError::DuplicateKey("c".into()))
        );
        assert!(matches!(
            canonical_json("{"),
            Err(CanonicalError::NotJson(_))
        ));
    }
}
