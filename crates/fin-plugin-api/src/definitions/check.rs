//! The checks the definitions share, over a parsed JSON value: each answers the first problem
//! as a [`Problem`] naming the field (`a.b[0].c`, `""` for the file) and a stable reason.

use serde_json::{Map, Value};

use super::Problem;

/// The largest integer JSON carries exactly to a JavaScript reader (`Number.MAX_SAFE_INTEGER`).
pub const SAFE_INT: i64 = (1 << 53) - 1;

pub type Check<T> = Result<T, Problem>;

pub fn fail<T>(field: &str, reason: &str, message: impl Into<String>) -> Check<T> {
    Err(Problem {
        field: field.to_owned(),
        reason: reason.to_owned(),
        message: message.into(),
    })
}

/// `at.key` (`key` at the top).
pub fn join(at: &str, key: &str) -> String {
    if at.is_empty() {
        key.to_owned()
    } else {
        format!("{at}.{key}")
    }
}

pub fn index(at: &str, i: usize) -> String {
    format!("{at}[{i}]")
}

/// A string's length as JavaScript counts it (UTF-16 code units), so both sides agree on limits.
pub fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

/// An object naming only `known` keys and every `required` one.
pub fn object<'a>(
    v: &'a Value,
    at: &str,
    known: &[&str],
    required: &[&str],
) -> Check<&'a Map<String, Value>> {
    let Some(m) = v.as_object() else {
        return fail(at, "type", format!("must be an object, not {}", kind(v)));
    };
    if let Some(k) = m.keys().find(|k| !known.contains(&k.as_str())) {
        return fail(
            &join(at, k),
            "unknownField",
            format!("is not a field here (fields: {})", known.join(", ")),
        );
    }
    if let Some(k) = required.iter().find(|k| !m.contains_key(**k)) {
        return fail(&join(at, k), "missing", "is required");
    }
    Ok(m)
}

/// A string of `min..=max` characters (UTF-16 units).
pub fn string<'a>(v: &'a Value, at: &str, min: usize, max: usize) -> Check<&'a str> {
    let Some(s) = v.as_str() else {
        return fail(at, "type", format!("must be a string, not {}", kind(v)));
    };
    let n = js_len(s);
    if n == 0 && min > 0 {
        return fail(at, "empty", "must not be empty");
    }
    if n < min {
        return fail(at, "tooShort", format!("must be at least {min} characters"));
    }
    if n > max {
        return fail(at, "tooLong", format!("must be at most {max} characters"));
    }
    Ok(s)
}

/// `^[a-z][a-z0-9]*(-[a-z0-9]+)*$`.
pub fn is_slug(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b[0].is_ascii_lowercase()
        && !s.ends_with('-')
        && !s.contains("--")
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

pub const SLUG_PATTERN: &str = "^[a-z][a-z0-9]*(-[a-z0-9]+)*$";

/// A slug of at most 64 characters: a role, prompt or skill name.
pub fn slug<'a>(v: &'a Value, at: &str) -> Check<&'a str> {
    let s = string(v, at, 1, 64)?;
    if !is_slug(s) {
        return fail(
            at,
            "pattern",
            format!("{s:?} is not a lower-case name ({SLUG_PATTERN})"),
        );
    }
    Ok(s)
}

/// An integer written as one, in `min..=max`.
pub fn int(v: &Value, at: &str, min: i64, max: i64) -> Check<i64> {
    let Value::Number(n) = v else {
        return fail(at, "type", format!("must be an integer, not {}", kind(v)));
    };
    let Some(i) = n.as_i64() else {
        if n.as_u64().is_some() {
            return fail(at, "range", format!("must be at most {max}"));
        }
        return fail(at, "notInt", "must be a whole number");
    };
    if i < min || i > max {
        return fail(at, "range", format!("must be between {min} and {max}"));
    }
    Ok(i)
}

/// One of `values` (a string).
pub fn one_of(v: &Value, at: &str, values: &[&'static str]) -> Check<&'static str> {
    match v.as_str().and_then(|s| values.iter().find(|x| **x == s)) {
        Some(x) => Ok(x),
        None => fail(
            at,
            "notOneOf",
            format!("must be one of {}", values.join(", ")),
        ),
    }
}

/// An array of `min..=max` items.
pub fn array<'a>(v: &'a Value, at: &str, min: usize, max: usize) -> Check<&'a Vec<Value>> {
    let Some(a) = v.as_array() else {
        return fail(at, "type", format!("must be an array, not {}", kind(v)));
    };
    if a.is_empty() && min > 0 {
        return fail(at, "empty", "must not be empty");
    }
    if a.len() > max {
        return fail(at, "tooLong", format!("must hold at most {max} items"));
    }
    Ok(a)
}

pub const MODES: &[&str] = &["plan", "draft", "auto"];

/// `plan` < `draft` < `auto`.
pub fn mode_rank(m: &str) -> usize {
    MODES.iter().position(|x| *x == m).unwrap_or(0)
}

/// A budget object whose `keys` are integers of at least `min`.
pub fn budget(v: &Value, at: &str, min: i64) -> Check<()> {
    let m = object(v, at, BUDGET_KEYS, &[])?;
    for (k, x) in m {
        int(x, &join(at, k), min, SAFE_INT)?;
    }
    Ok(())
}

pub const BUDGET_KEYS: &[&str] = &[
    "tokens",
    "moneyMicros",
    "wallMs",
    "modelCallsPerRun",
    "toolCallsPerRun",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        for ok in ["a", "editor", "clip-finder", "a1-b2"] {
            assert!(is_slug(ok), "{ok}");
        }
        for bad in ["", "A", "1a", "a-", "a--b", "a_b", "-a", "a b"] {
            assert!(!is_slug(bad), "{bad}");
        }
    }

    #[test]
    fn lengths_count_utf16() {
        assert_eq!(js_len("😀"), 2);
        assert_eq!(js_len("é"), 1);
    }
}
