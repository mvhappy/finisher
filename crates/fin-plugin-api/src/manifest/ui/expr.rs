//! The expression form of `when` clauses (first-class spec §5.4; plan 8K Decision 3): JSON, not
//! a string grammar. A node is a literal (`null`, a boolean, a number or a string, never parsed),
//! `{"path": "<host-context path>"}`, a comparison `{"eq"|"ne"|"lt"|"le"|"gt"|"ge": [a, b]}`,
//! `{"and"|"or": [e, …]}` (at least one operand) or `{"not": e}`. There are no calls, loops or
//! arithmetic; an expression has at most [`MAX_EXPR_NODES`] nodes and depth [`MAX_EXPR_DEPTH`],
//! and its paths are host context ([`super::context`]), never a live source.
//!
//! Evaluation ([`eval`]) is total and pure: a missing path reads `null`; `eq`/`ne` compare JSON
//! values, numbers by value (`2` equals `2.0`); `lt`/`le`/`gt`/`ge` order numbers only (anything
//! else is `false`); `and`/`or`/`not` read operands by [`truthy`] and answer a boolean. A
//! malformed node evaluates to `null`. `@finisher/contracts`' `ui-expr.ts` is the TypeScript
//! twin; both are held to `tests/data/ui-expr.json`.

use std::borrow::Cow;
use std::collections::BTreeMap;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::context::{PathClass, classify};

/// The most nodes an expression may have.
pub const MAX_EXPR_NODES: usize = 32;
/// The deepest an expression may nest (a literal alone is depth 1).
pub const MAX_EXPR_DEPTH: usize = 8;

/// An expression's operators: the keys a node object may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ExprOp {
    Path,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Not,
}

impl ExprOp {
    pub const ALL: [ExprOp; 10] = [
        ExprOp::Path,
        ExprOp::Eq,
        ExprOp::Ne,
        ExprOp::Lt,
        ExprOp::Le,
        ExprOp::Gt,
        ExprOp::Ge,
        ExprOp::And,
        ExprOp::Or,
        ExprOp::Not,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ExprOp::Path => "path",
            ExprOp::Eq => "eq",
            ExprOp::Ne => "ne",
            ExprOp::Lt => "lt",
            ExprOp::Le => "le",
            ExprOp::Gt => "gt",
            ExprOp::Ge => "ge",
            ExprOp::And => "and",
            ExprOp::Or => "or",
            ExprOp::Not => "not",
        }
    }

    fn parse(s: &str) -> Option<ExprOp> {
        ExprOp::ALL.into_iter().find(|o| o.name() == s)
    }
}

/// An expression, kept as written; [`Expr::check`] is its validation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Expr(Value);

impl JsonSchema for Expr {
    fn schema_name() -> Cow<'static, str> {
        "UiExpr".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A `when` expression (first-class spec §5.4): a literal, `{path}`, a comparison `{eq|ne|lt|le|gt|ge: [a, b]}`, `{and|or: [...]}` or `{not: e}`; at most 32 nodes and depth 8.",
        })
    }
}

/// What is wrong with an expression's form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ExprProblem {
    /// A key that is no operator (a call, arithmetic).
    Operator,
    /// Not a literal or a one-key operator object, or an operator with the wrong operands.
    Shape,
    /// More than [`MAX_EXPR_NODES`] nodes.
    Nodes,
    /// Deeper than [`MAX_EXPR_DEPTH`].
    Depth,
    /// A path outside the host-context table.
    Path,
    /// A path that is a live source.
    LiveSource,
}

/// The first problem of an expression, pre-order: `at` is a JSON pointer into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExprError {
    pub at: String,
    pub problem: ExprProblem,
    pub message: String,
}

impl Expr {
    pub fn new(v: Value) -> Expr {
        Expr(v)
    }

    pub fn as_value(&self) -> &Value {
        &self.0
    }

    /// The form, its limits and its paths; the first problem otherwise.
    pub fn check(&self) -> Result<(), ExprError> {
        let mut nodes = 0;
        check(&self.0, String::new(), 1, &mut nodes)
    }
}

fn fail(at: String, problem: ExprProblem, message: impl Into<String>) -> Result<(), ExprError> {
    Err(ExprError {
        at,
        problem,
        message: message.into(),
    })
}

/// The one `(key, value)` of a node object; `None` unless it has exactly one.
fn single(o: &Map<String, Value>) -> Option<(&String, &Value)> {
    let mut it = o.iter();
    let first = it.next()?;
    it.next().is_none().then_some(first)
}

fn check(v: &Value, at: String, depth: usize, nodes: &mut usize) -> Result<(), ExprError> {
    use ExprProblem as P;
    if depth > MAX_EXPR_DEPTH {
        return fail(
            at,
            P::Depth,
            format!("an expression nests at most {MAX_EXPR_DEPTH} deep"),
        );
    }
    *nodes += 1;
    if *nodes > MAX_EXPR_NODES {
        return fail(
            at,
            P::Nodes,
            format!("an expression has at most {MAX_EXPR_NODES} nodes"),
        );
    }
    let o = match v {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => return Ok(()),
        Value::Array(_) => return fail(at, P::Shape, "a list is not an expression"),
        Value::Object(o) => o,
    };
    let Some((key, arg)) = single(o) else {
        return fail(
            at,
            P::Shape,
            "an expression object has exactly one operator",
        );
    };
    let Some(op) = ExprOp::parse(key) else {
        return fail(
            at,
            P::Operator,
            format!("{key:?} is not an operator (path, eq, ne, lt, le, gt, ge, and, or, not)"),
        );
    };
    let at = format!("{at}/{}", key.replace('~', "~0").replace('/', "~1"));
    match op {
        ExprOp::Path => {
            let Some(p) = arg.as_str() else {
                return fail(at, P::Shape, "a path is a string");
            };
            match classify(p) {
                Some(PathClass::Context) => Ok(()),
                Some(PathClass::Live) => fail(
                    at,
                    P::LiveSource,
                    format!("{p} is a live source: it is drawn, never evaluated"),
                ),
                None => fail(at, P::Path, format!("{p:?} is not a host-context path")),
            }
        }
        ExprOp::Not => check(arg, at, depth + 1, nodes),
        ExprOp::And | ExprOp::Or => match arg.as_array() {
            Some(list) if !list.is_empty() => list
                .iter()
                .enumerate()
                .try_for_each(|(i, e)| check(e, format!("{at}/{i}"), depth + 1, nodes)),
            _ => fail(at, P::Shape, format!("{key} takes a non-empty list")),
        },
        _ => match arg.as_array() {
            Some(list) if list.len() == 2 => list
                .iter()
                .enumerate()
                .try_for_each(|(i, e)| check(e, format!("{at}/{i}"), depth + 1, nodes)),
            _ => fail(at, P::Shape, format!("{key} takes a list of two")),
        },
    }
}

/// What an expression reads by path.
pub trait HostContext {
    /// The value at a host-context path; `None` when the host has none.
    fn get(&self, path: &str) -> Option<Value>;
}

impl HostContext for Map<String, Value> {
    fn get(&self, path: &str) -> Option<Value> {
        Map::get(self, path).cloned()
    }
}

impl HostContext for BTreeMap<String, Value> {
    fn get(&self, path: &str) -> Option<Value> {
        BTreeMap::get(self, path).cloned()
    }
}

/// `null`, `false`, `0`, `""`, `[]` and `{}` are false; every other value is true.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// JSON equality with numbers compared by value.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, a)| y.get(k).is_some_and(|b| same(a, b)))
        }
        _ => a == b,
    }
}

/// Evaluates `e` against `ctx` (module docs); never fails.
pub fn eval(e: &Expr, ctx: &dyn HostContext) -> Value {
    value(&e.0, ctx)
}

fn value(v: &Value, ctx: &dyn HostContext) -> Value {
    let o = match v {
        Value::Object(o) => o,
        Value::Array(_) => return Value::Null,
        lit => return lit.clone(),
    };
    let Some((op, arg)) = single(o).and_then(|(k, a)| Some((ExprOp::parse(k)?, a))) else {
        return Value::Null;
    };
    let list = || arg.as_array().map(Vec::as_slice).unwrap_or_default();
    let pair = || match list() {
        [a, b] => Some((value(a, ctx), value(b, ctx))),
        _ => None,
    };
    let order = |f: fn(f64, f64) -> bool| match pair() {
        Some((Value::Number(a), Value::Number(b))) => {
            Value::Bool(a.as_f64().zip(b.as_f64()).is_some_and(|(a, b)| f(a, b)))
        }
        Some(_) => Value::Bool(false),
        None => Value::Null,
    };
    match op {
        ExprOp::Path => arg.as_str().and_then(|p| ctx.get(p)).unwrap_or(Value::Null),
        ExprOp::Eq => pair().map_or(Value::Null, |(a, b)| Value::Bool(same(&a, &b))),
        ExprOp::Ne => pair().map_or(Value::Null, |(a, b)| Value::Bool(!same(&a, &b))),
        ExprOp::Lt => order(|a, b| a < b),
        ExprOp::Le => order(|a, b| a <= b),
        ExprOp::Gt => order(|a, b| a > b),
        ExprOp::Ge => order(|a, b| a >= b),
        ExprOp::And | ExprOp::Or if list().is_empty() => Value::Null,
        ExprOp::And => Value::Bool(list().iter().all(|e| truthy(&value(e, ctx)))),
        ExprOp::Or => Value::Bool(list().iter().any(|e| truthy(&value(e, ctx)))),
        ExprOp::Not => Value::Bool(!truthy(&value(arg, ctx))),
    }
}
