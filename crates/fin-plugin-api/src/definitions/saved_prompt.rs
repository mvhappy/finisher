//! Saved prompts (agent spec §6.4; plan 7B Decision 15): `{name, title, role, mode, template,
//! params, budget?}`, data a person starts, never an agent.
//!
//! - **Templates are data.** `{{name}}` names a declared parameter and nothing else: no
//!   expressions, no code. A `{{` that is not exactly a declared name's slot is refused
//!   (`strayBraces`), and so is a slot naming no parameter (`unknownSlot`). A template that could
//!   expand past the agent's text limit (each slot at its longest value) is refused here, never
//!   at a run (`expandsTooLong`).
//! - **Parameters** are `int` (optional `min`/`max`), `string` or `enum` (one of `values`); one
//!   with a `default` is optional, and the default must be a value a run could give (an `int` as
//!   digits too, as the console sends text).

use fin_core::events::payloads::AgentMode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::check::{
    Check, MODES, SAFE_INT, array, budget, fail, index, int, join, js_len, object, one_of, slug,
    string,
};
use super::{AGENT_TEXT_MAX, Parsed, Problem, read, typed};

/// The longest template, in characters, and the most parameters and enum values.
pub const PROMPT_TEMPLATE_MAX: usize = 20_000;
pub const PROMPT_PARAMS_MAX: usize = 16;
pub const PROMPT_VALUES_MAX: usize = 32;
/// The longest string parameter a run may give, in characters.
pub const PROMPT_STRING_MAX: usize = 2_000;
/// The most characters an `int` slot can take (`-` and 16 digits).
const INT_WIDEST: usize = 17;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SavedPromptParamType {
    Int,
    String,
    Enum,
}

/// A parameter's default: an integer, or text (an `int`'s digits, an enum's value).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PromptDefault {
    Int(i64),
    Text(#[schemars(length(max = 2000))] String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SavedPromptParam {
    #[schemars(regex(pattern = r"^[a-z][A-Za-z0-9]{0,31}$"))]
    pub name: String,
    #[serde(rename = "type")]
    pub kind: SavedPromptParamType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(inner(length(min = 1, max = 64)))]
    pub values: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<PromptDefault>,
}

/// A saved prompt's budget: the session's limits (`0` allowed, as `agent.session.start`'s).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PromptBudget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub money_micros: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_calls_per_run: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls_per_run: Option<u64>,
}

/// A saved prompt: a role and a mode, and a template whose `{{name}}` slots are typed parameters.
/// A person starts one by its name, or a pack's by its qualified id; an agent never does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SavedPrompt {
    #[schemars(
        length(min = 1, max = 64),
        regex(pattern = r"^[a-z][a-z0-9]*(-[a-z0-9]+)*$")
    )]
    pub name: String,
    #[schemars(length(min = 1, max = 200))]
    pub title: String,
    /// The role's local name.
    #[schemars(
        length(min = 1, max = 64),
        regex(pattern = r"^[a-z][a-z0-9]*(-[a-z0-9]+)*$")
    )]
    pub role: String,
    pub mode: AgentMode,
    #[schemars(length(min = 1, max = 20000))]
    pub template: String,
    /// At most [`PROMPT_PARAMS_MAX`] (checked, not in the schema: an array bound would type it
    /// as tuples).
    pub params: Vec<SavedPromptParam>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<PromptBudget>,
}

const PROMPT_KEYS: &[&str] = &[
    "name", "title", "role", "mode", "template", "params", "budget",
];
const PARAM_KEYS: &[&str] = &["name", "type", "values", "min", "max", "default"];
/// `Object.prototype`'s members a parameter name could spell: a run's values are a plain object.
const PROTOTYPE_NAMES: &[&str] = &[
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

/// A saved prompt's text, checked: the definition and its hash, or the first problem.
pub fn parse_saved_prompt(json: &str) -> Result<Parsed<SavedPrompt>, Problem> {
    let (v, sha256) = read(json)?;
    check_prompt(&v)?;
    Ok(Parsed {
        definition: typed(v)?,
        sha256,
    })
}

fn check_prompt(v: &Value) -> Check<()> {
    let m = object(v, "", PROMPT_KEYS, &PROMPT_KEYS[..6])?;
    let name = slug(&m["name"], "name")?;
    string(&m["title"], "title", 1, 200)?;
    slug(&m["role"], "role")?;
    one_of(&m["mode"], "mode", MODES)?;
    let template = string(&m["template"], "template", 1, PROMPT_TEMPLATE_MAX)?;
    let mut widest: Vec<(&str, usize)> = Vec::new();
    for (i, q) in array(&m["params"], "params", 0, PROMPT_PARAMS_MAX)?
        .iter()
        .enumerate()
    {
        let at = index("params", i);
        let (name, w) = check_param(q, &at)?;
        if widest.iter().any(|(n, _)| *n == name) {
            return fail(
                &join(&at, "name"),
                "duplicate",
                format!("{name} is declared twice"),
            );
        }
        widest.push((name, w));
    }
    if let Some(b) = m.get("budget") {
        budget(b, "budget", 0)?;
    }
    check_template(name, template, &widest)
}

/// A parameter's name and the most characters a run can put in its slot.
fn check_param<'a>(v: &'a Value, at: &str) -> Check<(&'a str, usize)> {
    let m = object(v, at, PARAM_KEYS, &["name", "type"])?;
    let at_name = join(at, "name");
    let name = string(&m["name"], &at_name, 1, 32)?;
    if !param_name_ok(name) {
        return fail(
            &at_name,
            "pattern",
            format!("{name:?} is not a parameter name (^[a-z][A-Za-z0-9]{{0,31}}$)"),
        );
    }
    if PROTOTYPE_NAMES.contains(&name) {
        return fail(
            &at_name,
            "prototypeName",
            format!("{name} is the name of an Object.prototype member"),
        );
    }
    let kind = one_of(&m["type"], &join(at, "type"), &["int", "string", "enum"])?;
    let mut values = Vec::new();
    if let Some(vs) = m.get("values") {
        let at_v = join(at, "values");
        for (j, x) in array(vs, &at_v, 0, PROMPT_VALUES_MAX)?.iter().enumerate() {
            let s = string(x, &index(&at_v, j), 1, 64)?;
            if kind == "enum" && values.contains(&s) {
                return fail(&index(&at_v, j), "duplicate", "values repeat");
            }
            values.push(s);
        }
    }
    let bound = |k: &str| {
        m.get(k)
            .map(|x| int(x, &join(at, k), -SAFE_INT, SAFE_INT))
            .transpose()
    };
    let (min, max) = (bound("min")?, bound("max")?);
    if let Some(d) = m.get("default") {
        let ok = matches!(d, Value::String(s) if js_len(s) <= PROMPT_STRING_MAX)
            || matches!(d, Value::Number(n) if n.as_i64().is_some_and(|i| i.abs() <= SAFE_INT));
        if !ok {
            return fail(
                &join(at, "default"),
                "type",
                "must be an integer or a string of at most 2000 characters",
            );
        }
    }
    match kind {
        "enum" => {
            if !m.contains_key("values") {
                return fail(&join(at, "values"), "missing", "an enum needs values");
            }
            if values.is_empty() {
                return fail(&join(at, "values"), "empty", "an enum needs values");
            }
        }
        _ if m.contains_key("values") => {
            return fail(&join(at, "values"), "notForType", "only an enum has values");
        }
        _ => {}
    }
    if kind != "int" {
        for k in ["min", "max"] {
            if m.contains_key(k) {
                return fail(&join(at, k), "notForType", "only an int has min and max");
            }
        }
    }
    if let (Some(lo), Some(hi)) = (min, max)
        && lo > hi
    {
        return fail(&join(at, "max"), "minAboveMax", "min is above max");
    }
    if let Some(d) = m.get("default")
        && !default_fits(kind, &values, min, max, d)
    {
        return fail(
            &join(at, "default"),
            "badDefault",
            "its default does not satisfy the parameter",
        );
    }
    let widest = match kind {
        "int" => INT_WIDEST,
        "enum" => values.iter().map(|s| js_len(s)).max().unwrap_or(0),
        _ => PROMPT_STRING_MAX,
    };
    Ok((name, widest))
}

/// `^[a-z][A-Za-z0-9]{0,31}$`.
fn param_name_ok(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=32).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter().all(u8::is_ascii_alphanumeric)
}

/// Whether `d` is a value a run could give the parameter (finisherd's `coerce`).
fn default_fits(
    kind: &str,
    values: &[&str],
    min: Option<i64>,
    max: Option<i64>,
    d: &Value,
) -> bool {
    if kind == "int" {
        let n = match d {
            Value::Number(n) => n.as_i64(),
            Value::String(s) if is_digits(s) => s.parse::<i64>().ok(),
            _ => None,
        };
        return n.is_some_and(|n| {
            n.abs() <= SAFE_INT && min.is_none_or(|lo| n >= lo) && max.is_none_or(|hi| n <= hi)
        });
    }
    let s = match d {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return false,
    };
    if kind == "enum" {
        values.contains(&s.as_str())
    } else {
        js_len(&s) <= PROMPT_STRING_MAX
    }
}

/// `^-?\d{1,15}$`.
fn is_digits(s: &str) -> bool {
    let d = s.strip_prefix('-').unwrap_or(s);
    (1..=15).contains(&d.len()) && d.bytes().all(|c| c.is_ascii_digit())
}

/// Each `{{name}}` slot names a declared parameter, no other `{{` stands, and the expansion fits.
fn check_template(prompt: &str, template: &str, widest: &[(&str, usize)]) -> Check<()> {
    let chars: Vec<char> = template.chars().collect();
    let mut rest = String::new();
    let mut worst = 0usize;
    let mut i = 0;
    while i < chars.len() {
        if let Some((name, end)) = slot_at(&chars, i) {
            let Some((_, w)) = widest.iter().find(|(n, _)| *n == name) else {
                return fail(
                    "template",
                    "unknownSlot",
                    format!("{{{{{name}}}}} is not a declared parameter"),
                );
            };
            worst += w;
            i = end;
        } else {
            rest.push(chars[i]);
            i += 1;
        }
    }
    if rest.contains("{{") {
        return fail(
            "template",
            "strayBraces",
            "a {{ that is not exactly a declared parameter's {{name}} slot (templates have no expressions)",
        );
    }
    if js_len(&rest) + worst > AGENT_TEXT_MAX {
        return fail(
            "template",
            "expandsTooLong",
            format!(
                "prompt {prompt} could expand past {AGENT_TEXT_MAX} characters (the template's {} plus each slot's longest value)",
                js_len(&rest)
            ),
        );
    }
    Ok(())
}

/// The slot `{{name}}` starting at `i`: its name and the index after it.
fn slot_at(c: &[char], i: usize) -> Option<(String, usize)> {
    if c.get(i) != Some(&'{') || c.get(i + 1) != Some(&'{') || !c.get(i + 2)?.is_ascii_lowercase() {
        return None;
    }
    let mut j = i + 3;
    while j < c.len() && j - (i + 2) < 32 && c[j].is_ascii_alphanumeric() {
        j += 1;
    }
    (c.get(j) == Some(&'}') && c.get(j + 1) == Some(&'}'))
        .then(|| (c[i + 2..j].iter().collect(), j + 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_as_the_typescript_pattern_reads_them() {
        let c: Vec<char> = "{{abc}}".chars().collect();
        assert_eq!(slot_at(&c, 0), Some(("abc".into(), 7)));
        let c: Vec<char> = "{{{a}}}".chars().collect();
        assert_eq!(slot_at(&c, 0), None);
        assert_eq!(slot_at(&c, 1), Some(("a".into(), 6)));
        let long: Vec<char> = format!("{{{{a{}}}}}", "b".repeat(32)).chars().collect();
        assert_eq!(slot_at(&long, 0), None);
    }
}
