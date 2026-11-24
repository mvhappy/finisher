//! Checking arguments against a compiled schema: every problem is reported, or, capped
//! ([`Sink::capped`]), the first ones found, with the values in messages cut short. A path is a
//! stack of segments borrowed from the value, rendered only for a problem that is kept (capped:
//! at most [`CAPPED_PATH_BYTES`]), so a valid value costs no path at all.

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::io::Write;

use serde_json::{Number, Value};

use super::{ArgProblem, Kind, Node, sorted_keys};

/// The longest path a capped check renders, in bytes (cut at a character boundary).
pub const CAPPED_PATH_BYTES: usize = 256;

/// One step of a JSON pointer into the value.
#[derive(Clone, Copy)]
pub(super) enum Seg<'v> {
    Key(&'v str),
    Index(usize),
}

/// `path` as a JSON pointer (RFC 6901 escaping), at most `cap` bytes, never splitting a
/// character; nothing past the cap is rendered.
fn render(path: &[Seg], cap: usize) -> String {
    let mut s = String::new();
    'segs: for seg in path {
        match seg {
            Seg::Key(k) => {
                s.push('/');
                for c in k.chars() {
                    if s.len() > cap {
                        break 'segs;
                    }
                    match c {
                        '~' => s.push_str("~0"),
                        '/' => s.push_str("~1"),
                        c => s.push(c),
                    }
                }
            }
            Seg::Index(i) => {
                let _ = write!(s, "/{i}");
            }
        }
        if s.len() > cap {
            break;
        }
    }
    if s.len() > cap {
        let mut end = cap;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

/// `n` exactly, when it is an integer of `i64` or `u64` range.
fn as_int(n: &Number) -> Option<i128> {
    n.as_i64()
        .map(i128::from)
        .or_else(|| n.as_u64().map(i128::from))
}

/// Numbers by value: exactly when both are integers, as `f64` otherwise.
pub(super) fn num_cmp(a: &Number, b: &Number) -> Ordering {
    match (as_int(a), as_int(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        _ => {
            let (x, y) = (
                a.as_f64().unwrap_or(f64::NAN),
                b.as_f64().unwrap_or(f64::NAN),
            );
            x.partial_cmp(&y).unwrap_or(Ordering::Equal)
        }
    }
}

/// Equality of JSON values with numbers compared by value (`2` equals `2.0`).
pub(super) fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => num_cmp(x, y).is_eq(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_eq(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, p)| y.get(k).is_some_and(|q| json_eq(p, q)))
        }
        _ => a == b,
    }
}

fn is_integer(v: &Value) -> bool {
    v.is_i64()
        || v.is_u64()
        || v.as_f64()
            .is_some_and(|f| f.is_finite() && f.fract() == 0.0)
}

impl Kind {
    /// Whether `v` has this node's JSON type.
    pub(super) fn admits(&self, v: &Value) -> bool {
        match self {
            Kind::Object { .. } => v.is_object(),
            Kind::String { .. } => v.is_string(),
            Kind::Number { integer, .. } => v.is_number() && (!integer || is_integer(v)),
            Kind::Boolean => v.is_boolean(),
            Kind::Array { .. } => v.is_array(),
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Kind::Object { .. } => "an object",
            Kind::String { .. } => "a string",
            Kind::Number { integer: true, .. } => "an integer",
            Kind::Number { .. } => "a number",
            Kind::Boolean => "a boolean",
            Kind::Array { .. } => "an array",
        }
    }
}

/// The most bytes of a value a capped check's message shows.
const BRIEF_BYTES: usize = 64;

/// Where a check puts its problems: all of them, or at most `max`.
pub(super) struct Sink {
    pub(super) list: Vec<ArgProblem>,
    max: usize,
    /// A problem past `max` was found: the check stops.
    pub(super) truncated: bool,
    /// Capped: values in messages are cut to [`BRIEF_BYTES`], paths to [`CAPPED_PATH_BYTES`],
    /// and an object's keys are walked in the value's order (only kept problems are sorted).
    brief: bool,
}

/// A writer that takes at most `cap` bytes, then fails.
struct Capped {
    buf: Vec<u8>,
    cap: usize,
}

impl Write for Capped {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let room = self.cap - self.buf.len();
        if room == 0 {
            return Err(std::io::Error::other("full"));
        }
        let n = room.min(b.len());
        self.buf.extend_from_slice(&b[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Sink {
    pub(super) fn all() -> Sink {
        Sink {
            list: Vec::new(),
            max: usize::MAX,
            truncated: false,
            brief: false,
        }
    }

    pub(super) fn capped(max: usize) -> Sink {
        Sink {
            list: Vec::new(),
            max,
            truncated: false,
            brief: true,
        }
    }

    /// `v` as JSON, cut to [`BRIEF_BYTES`] (never rendering more) when brief.
    fn show(&self, v: &Value) -> String {
        if !self.brief {
            return v.to_string();
        }
        let mut w = Capped {
            buf: Vec::new(),
            cap: BRIEF_BYTES,
        };
        let whole = serde_json::to_writer(&mut w, v).is_ok();
        let text = match std::str::from_utf8(&w.buf) {
            Ok(t) => t,
            Err(e) => std::str::from_utf8(&w.buf[..e.valid_up_to()]).unwrap_or_default(),
        };
        if whole {
            text.to_string()
        } else {
            format!("{text}…")
        }
    }

    /// `k` quoted, cut to [`BRIEF_BYTES`] when brief.
    fn key(&self, k: &str) -> String {
        if !self.brief || k.len() <= BRIEF_BYTES {
            return format!("{k:?}");
        }
        let mut end = BRIEF_BYTES;
        while !k.is_char_boundary(end) {
            end -= 1;
        }
        format!("{:?}…", &k[..end])
    }
}

/// Adds a problem; its path and message are made only when it is kept.
fn push(out: &mut Sink, path: &[Seg], reason: &str, message: impl FnOnce(&Sink) -> String) {
    if out.list.len() >= out.max {
        out.truncated = true;
        return;
    }
    let message = message(out);
    let cap = if out.brief {
        CAPPED_PATH_BYTES
    } else {
        usize::MAX
    };
    out.list.push(ArgProblem {
        path: render(path, cap),
        reason: reason.into(),
        message,
    });
}

/// `n` against optional bounds, as `(reason, message)` problems.
fn bounds<T: PartialOrd + std::fmt::Display + Copy>(
    n: T,
    min: Option<T>,
    max: Option<T>,
    names: (&str, &str),
    unit: &str,
) -> Vec<(String, String)> {
    let mut v = Vec::new();
    if let Some(m) = min
        && n < m
    {
        v.push((names.0.to_string(), format!("at least {m}{unit}")));
    }
    if let Some(m) = max
        && n > m
    {
        v.push((names.1.to_string(), format!("at most {m}{unit}")));
    }
    v
}

impl Node {
    pub(super) fn validate<'v>(&self, v: &'v Value, path: &mut Vec<Seg<'v>>, out: &mut Sink) {
        if out.truncated {
            return;
        }
        if !self.kind.admits(v) {
            push(out, path, "type", |_| {
                format!("expected {}", self.kind.name())
            });
            return;
        }
        if let Some(values) = &self.one_of
            && !values.iter().any(|e| json_eq(e, v))
        {
            push(out, path, "enum", |o| {
                format!("{} is not one of the listed values", o.show(v))
            });
        }
        if let Some(c) = &self.konst
            && !json_eq(c, v)
        {
            push(out, path, "const", |o| format!("expected {}", o.show(c)));
        }
        let found = match (&self.kind, v) {
            (
                Kind::Object {
                    properties,
                    required,
                },
                Value::Object(o),
            ) => {
                for name in required.iter().filter(|n| !o.contains_key(*n)) {
                    push(out, path, "required", |o| {
                        format!("missing required argument {}", o.key(name))
                    });
                }
                // Capped: in the value's order, nothing collected; all: sorted, as before.
                let keys: Box<dyn Iterator<Item = (&'v String, &'v Value)>> = if out.brief {
                    Box::new(o.iter())
                } else {
                    Box::new(sorted_keys(o).into_iter().map(move |k| (k, &o[k])))
                };
                for (k, item) in keys {
                    if out.truncated {
                        break;
                    }
                    path.push(Seg::Key(k));
                    match properties.get(k) {
                        Some(child) => child.validate(item, path, out),
                        None => push(out, path, "additionalProperties", |o| {
                            format!("unknown argument {}", o.key(k))
                        }),
                    }
                    path.pop();
                }
                Vec::new()
            }
            (Kind::String { min, max, pattern }, Value::String(s)) => {
                let n = s.chars().count() as u64;
                let mut found = bounds(n, *min, *max, ("minLength", "maxLength"), " characters");
                if let Some((src, re)) = pattern
                    && !re.is_match(s.as_str())
                {
                    found.push(("pattern".into(), format!("does not match {src:?}")));
                }
                found
            }
            (Kind::Number { min, max, .. }, Value::Number(n)) => {
                let mut found = Vec::new();
                if let Some(m) = min
                    && num_cmp(n, m).is_lt()
                {
                    found.push(("minimum".to_string(), format!("at least {m}")));
                }
                if let Some(m) = max
                    && num_cmp(n, m).is_gt()
                {
                    found.push(("maximum".to_string(), format!("at most {m}")));
                }
                found
            }
            (Kind::Array { items, min, max }, Value::Array(a)) => {
                for (i, item) in a.iter().enumerate() {
                    if out.truncated {
                        break;
                    }
                    path.push(Seg::Index(i));
                    items.validate(item, path, out);
                    path.pop();
                }
                bounds(
                    a.len() as u64,
                    *min,
                    *max,
                    ("minItems", "maxItems"),
                    " items",
                )
            }
            _ => Vec::new(),
        };
        for (reason, message) in found {
            push(out, path, &reason, |_| message);
        }
    }
}
