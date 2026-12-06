//! Workflows' closed JSON expression form and pure evaluator (fc §3.9; plan 8L Decision 9).
//!
//! An argument expression is one of:
//! - a JSON literal (`null`, `boolean`, `number`, a `string` containing no `${...}` or `{{...}}`
//!   template, or a bounded array/object literal containing no `$`-prefixed object keys and no
//!   string templates anywhere inside),
//! - `{"$ref": "params.<name>"}` (a declared workflow parameter),
//! - `{"$ref": "steps.<i>.<output>"}` (an earlier step's declared typed-id output, `i < step`),
//! - a flat comparison `{"$eq"|"$ne"|"$lt"|"$le"|"$gt"|"$ge": [a, b]}` where `a` and `b` are
//!   atoms (literals or `$ref`s, never nested comparisons).
//!
//! There are no loops, no functions, no string building, and no nesting past a single comparison.
//! Both static validation ([`check`]) and runtime evaluation ([`eval`]) are pure, iterative
//! (O(1) Rust stack depth), and never panic on any input.

#[path = "expr_eval.rs"]
mod eval_impl;

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::OutputIdKind;

pub use eval_impl::{EvalCtx, EvalError, eval};

/// Maximum container nesting depth inside a JSON literal argument.
pub const MAX_LITERAL_DEPTH: usize = 16;

/// Maximum number of JSON values visited inside a single JSON literal argument.
pub const MAX_LITERAL_NODES: usize = 256;

/// Closed operator keys of a workflow expression object (Decision 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum WorkflowExprOp {
    #[serde(rename = "$ref")]
    Ref,
    #[serde(rename = "$eq")]
    Eq,
    #[serde(rename = "$ne")]
    Ne,
    #[serde(rename = "$lt")]
    Lt,
    #[serde(rename = "$le")]
    Le,
    #[serde(rename = "$gt")]
    Gt,
    #[serde(rename = "$ge")]
    Ge,
}

impl WorkflowExprOp {
    pub const ALL: [WorkflowExprOp; 7] = [
        WorkflowExprOp::Ref,
        WorkflowExprOp::Eq,
        WorkflowExprOp::Ne,
        WorkflowExprOp::Lt,
        WorkflowExprOp::Le,
        WorkflowExprOp::Gt,
        WorkflowExprOp::Ge,
    ];

    pub fn name(self) -> &'static str {
        match self {
            WorkflowExprOp::Ref => "$ref",
            WorkflowExprOp::Eq => "$eq",
            WorkflowExprOp::Ne => "$ne",
            WorkflowExprOp::Lt => "$lt",
            WorkflowExprOp::Le => "$le",
            WorkflowExprOp::Gt => "$gt",
            WorkflowExprOp::Ge => "$ge",
        }
    }

    pub fn parse(s: &str) -> Option<WorkflowExprOp> {
        WorkflowExprOp::ALL.into_iter().find(|o| o.name() == s)
    }

    pub fn is_ordering(self) -> bool {
        matches!(
            self,
            WorkflowExprOp::Lt | WorkflowExprOp::Le | WorkflowExprOp::Gt | WorkflowExprOp::Ge
        )
    }
}

/// A workflow step argument expression, kept as written; [`check`] validates it and [`eval`]
/// evaluates it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorkflowExpr(Value);

impl WorkflowExpr {
    pub fn new(v: Value) -> WorkflowExpr {
        WorkflowExpr(v)
    }

    pub fn as_value(&self) -> &Value {
        &self.0
    }
}

impl JsonSchema for WorkflowExpr {
    fn schema_name() -> Cow<'static, str> {
        "WorkflowExpr".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A workflow argument expression (fc §3.9, Decision 9): a JSON literal (no `${...}`/`{{...}}` templates or nested `$`-prefixed keys), `{\"$ref\": \"params.<name>\" | \"steps.<i>.<output>\"}`, or a flat comparison `{\"$eq\"|\"$ne\"|\"$lt\"|\"$le\"|\"$gt\"|\"$ge\": [a, b]}` of two atoms.",
        })
    }
}

/// A parsed `$ref` target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowRef<'a> {
    Param(&'a str),
    StepOutput { step: usize, output: &'a str },
}

/// Parses `params.<name>` or `steps.<i>.<output>` (canonical non-negative index, no extra dots).
pub fn parse_ref(s: &str) -> Option<WorkflowRef<'_>> {
    if let Some(name) = s.strip_prefix("params.") {
        if !name.is_empty() && !name.contains('.') && !name.chars().any(char::is_whitespace) {
            return Some(WorkflowRef::Param(name));
        }
        return None;
    }
    if let Some(rest) = s.strip_prefix("steps.") {
        let (idx_str, output) = rest.split_once('.')?;
        if idx_str.is_empty() || !idx_str.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if idx_str.len() > 1 && idx_str.starts_with('0') {
            return None;
        }
        let step = idx_str.parse::<usize>().ok()?;
        if !output.is_empty() && !output.contains('.') && !output.chars().any(char::is_whitespace) {
            return Some(WorkflowRef::StepOutput { step, output });
        }
        return None;
    }
    None
}

/// Static value type of an expression atom or result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExprType {
    Null,
    Bool,
    Number,
    String,
    Id(OutputIdKind),
    Array,
    Object,
}

impl ExprType {
    pub fn from_schema_type(ty: &str) -> Option<ExprType> {
        match ty {
            "string" => Some(ExprType::String),
            "number" | "integer" => Some(ExprType::Number),
            "boolean" => Some(ExprType::Bool),
            "array" => Some(ExprType::Array),
            "object" => Some(ExprType::Object),
            _ => None,
        }
    }
}

/// What is wrong with a workflow expression at static validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowExprProblem {
    /// String contains a `${...}` or `{{...}}` template (no string templates).
    Template,
    /// Object key starts with `$` but is not a valid top-level operator (or appears inside a literal).
    Operator,
    /// Malformed shape (multiple keys alongside `$op`, wrong operand count, non-string `$ref`).
    Shape,
    /// Literal container nesting exceeds [`MAX_LITERAL_DEPTH`].
    Depth,
    /// Literal value count exceeds [`MAX_LITERAL_NODES`].
    Nodes,
    /// Comparison nested inside a comparison (operands must be literals or `$ref`s).
    NestedComparison,
    /// `$ref` string is not `params.<name>` or `steps.<i>.<output>`.
    Ref,
    /// `$ref` names an undeclared workflow parameter.
    UnknownParam,
    /// `$ref` targets the current step or a later step (`i >= current_step`).
    StepOrder,
    /// `$ref` names an output not declared by step `i`.
    UnknownOutput,
    /// Comparison operands have incompatible types or ordering on non-numbers.
    TypeMismatch,
}

/// Static validation failure for one workflow expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExprError {
    pub problem: WorkflowExprProblem,
    pub message: String,
    pub param: Option<String>,
    pub name: Option<String>,
}

impl ExprError {
    fn new(problem: WorkflowExprProblem, message: impl Into<String>) -> Self {
        Self {
            problem,
            message: message.into(),
            param: None,
            name: None,
        }
    }
}

/// Static type environment for checking expressions in step `current_step`.
pub trait ExprSchema {
    fn param_type(&self, name: &str) -> Option<ExprType>;
    fn step_output_type(&self, step: usize, output: &str) -> Option<OutputIdKind>;
}

/// Whether `s` contains a `${...}` or `{{...}}` template marker (Decision 9 refuses string
/// templates).
pub fn has_template(s: &str) -> bool {
    let has_dollar = s.find("${").is_some_and(|i| s[i + 2..].contains('}'));
    let has_mustache = s.find("{{").is_some_and(|i| s[i + 2..].contains("}}"));
    has_dollar || has_mustache
}

pub(super) fn single(o: &Map<String, Value>) -> Option<(&String, &Value)> {
    let mut it = o.iter();
    let first = it.next()?;
    it.next().is_none().then_some(first)
}

pub(super) fn has_dollar_key(o: &Map<String, Value>) -> bool {
    o.keys().any(|k| k.starts_with('$'))
}

/// Iteratively validates a JSON literal (primitive, array, or plain object) with bounded depth
/// and node count: refuses any `$`-prefixed object key anywhere inside and any string template
/// (`${...}`, `{{...}}`) anywhere inside.
pub(super) fn check_literal(root: &Value) -> Result<ExprType, ExprError> {
    check_literal_tracked(root, &mut 0)
}

fn check_literal_tracked(root: &Value, peak_stack: &mut usize) -> Result<ExprType, ExprError> {
    let mut stack: Vec<(&Value, usize)> = vec![(root, 0)];
    *peak_stack = (*peak_stack).max(stack.len());
    // Count `root` plus every child as it is admitted, checking container width against the
    // remaining budget before pushing so wide arrays/objects fail fast in O(1) without queuing.
    let mut seen: usize = 1;

    while let Some((val, depth)) = stack.pop() {
        match val {
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
            Value::String(s) => {
                if has_template(s) {
                    return Err(ExprError::new(
                        WorkflowExprProblem::Template,
                        "string templates (`${...}` / `{{...}}`) are not allowed; use JSON `{\"$ref\": ...}`",
                    ));
                }
            }
            Value::Array(arr) => {
                let next = depth + 1;
                if next > MAX_LITERAL_DEPTH {
                    return Err(ExprError::new(
                        WorkflowExprProblem::Depth,
                        format!("literal nesting exceeds maximum depth of {MAX_LITERAL_DEPTH}"),
                    ));
                }
                let remaining = MAX_LITERAL_NODES.saturating_sub(seen);
                if arr.len() > remaining {
                    return Err(ExprError::new(
                        WorkflowExprProblem::Nodes,
                        format!("literal exceeds {MAX_LITERAL_NODES} JSON values"),
                    ));
                }
                seen += arr.len();
                for item in arr.iter().rev() {
                    stack.push((item, next));
                }
                *peak_stack = (*peak_stack).max(stack.len());
            }
            Value::Object(map) => {
                let next = depth + 1;
                if next > MAX_LITERAL_DEPTH {
                    return Err(ExprError::new(
                        WorkflowExprProblem::Depth,
                        format!("literal nesting exceeds maximum depth of {MAX_LITERAL_DEPTH}"),
                    ));
                }
                let remaining = MAX_LITERAL_NODES.saturating_sub(seen);
                if map.len() > remaining {
                    return Err(ExprError::new(
                        WorkflowExprProblem::Nodes,
                        format!("literal exceeds {MAX_LITERAL_NODES} JSON values"),
                    ));
                }
                seen += map.len();
                for k in map.keys() {
                    if k.starts_with('$') {
                        return Err(ExprError::new(
                            WorkflowExprProblem::Operator,
                            format!(
                                "object key {k:?} starting with '$' is not allowed inside a literal (refs and comparisons are only allowed at the top level)"
                            ),
                        ));
                    }
                    if has_template(k) {
                        return Err(ExprError::new(
                            WorkflowExprProblem::Template,
                            "string templates (`${...}` / `{{...}}`) are not allowed in object keys",
                        ));
                    }
                }
                for v in map.values().rev() {
                    stack.push((v, next));
                }
                *peak_stack = (*peak_stack).max(stack.len());
            }
        }
    }

    Ok(match root {
        Value::Null => ExprType::Null,
        Value::Bool(_) => ExprType::Bool,
        Value::Number(_) => ExprType::Number,
        Value::String(_) => ExprType::String,
        Value::Array(_) => ExprType::Array,
        Value::Object(_) => ExprType::Object,
    })
}

fn check_atom(
    v: &Value,
    current_step: usize,
    schema: &dyn ExprSchema,
    inside_comparison: bool,
) -> Result<ExprType, ExprError> {
    match v {
        Value::Object(o) if has_dollar_key(o) => {
            let Some((key, arg)) = single(o) else {
                return Err(ExprError::new(
                    WorkflowExprProblem::Shape,
                    "a workflow expression object with a '$' key must have exactly one operator key",
                ));
            };
            let Some(op) = WorkflowExprOp::parse(key) else {
                return Err(ExprError::new(
                    WorkflowExprProblem::Operator,
                    format!(
                        "{key:?} is not a workflow operator ($ref, $eq, $ne, $lt, $le, $gt, $ge)"
                    ),
                ));
            };
            match op {
                WorkflowExprOp::Ref => check_ref(arg, current_step, schema),
                _ if inside_comparison => Err(ExprError::new(
                    WorkflowExprProblem::NestedComparison,
                    format!(
                        "comparison {key} cannot be nested inside another comparison; operands must be literals or $ref"
                    ),
                )),
                _ => check_comparison(op, key, arg, current_step, schema),
            }
        }
        other => check_literal(other),
    }
}

fn check_ref(
    arg: &Value,
    current_step: usize,
    schema: &dyn ExprSchema,
) -> Result<ExprType, ExprError> {
    let Some(s) = arg.as_str() else {
        return Err(ExprError::new(
            WorkflowExprProblem::Shape,
            "$ref value must be a string",
        ));
    };
    let Some(r) = parse_ref(s) else {
        return Err(ExprError::new(
            WorkflowExprProblem::Ref,
            format!("{s:?} is not a valid $ref (expected params.<name> or steps.<i>.<output>)"),
        ));
    };
    match r {
        WorkflowRef::Param(name) => schema.param_type(name).ok_or_else(|| ExprError {
            problem: WorkflowExprProblem::UnknownParam,
            message: format!("parameter {name:?} is not declared in workflow params"),
            param: Some(name.to_owned()),
            name: None,
        }),
        WorkflowRef::StepOutput { step, output } => {
            if step >= current_step {
                return Err(ExprError::new(
                    WorkflowExprProblem::StepOrder,
                    format!(
                        "step {current_step} cannot reference step {step}; only earlier steps (0..{current_step}) may be referenced"
                    ),
                ));
            }
            schema
                .step_output_type(step, output)
                .map(ExprType::Id)
                .ok_or_else(|| ExprError {
                    problem: WorkflowExprProblem::UnknownOutput,
                    message: format!("step {step} does not declare output {output:?}"),
                    param: None,
                    name: Some(output.to_owned()),
                })
        }
    }
}

fn types_compatible(op: WorkflowExprOp, lhs: ExprType, rhs: ExprType) -> bool {
    if op.is_ordering() {
        return lhs == ExprType::Number && rhs == ExprType::Number;
    }
    match (lhs, rhs) {
        (ExprType::Null, ExprType::Null)
        | (ExprType::Bool, ExprType::Bool)
        | (ExprType::Number, ExprType::Number)
        | (ExprType::String, ExprType::String)
        | (ExprType::Id(_), ExprType::String)
        | (ExprType::String, ExprType::Id(_)) => true,
        (ExprType::Id(a), ExprType::Id(b)) => a == b,
        _ => false,
    }
}

fn check_comparison(
    op: WorkflowExprOp,
    key: &str,
    arg: &Value,
    current_step: usize,
    schema: &dyn ExprSchema,
) -> Result<ExprType, ExprError> {
    let Some(list) = arg.as_array() else {
        return Err(ExprError::new(
            WorkflowExprProblem::Shape,
            format!("{key} takes a 2-element array [a, b]"),
        ));
    };
    if list.len() != 2 {
        return Err(ExprError::new(
            WorkflowExprProblem::Shape,
            format!("{key} takes exactly 2 operands, got {}", list.len()),
        ));
    }
    let lhs = check_atom(&list[0], current_step, schema, true)?;
    let rhs = check_atom(&list[1], current_step, schema, true)?;
    if !types_compatible(op, lhs, rhs) {
        return Err(ExprError::new(
            WorkflowExprProblem::TypeMismatch,
            format!("{key} cannot compare {lhs:?} with {rhs:?}"),
        ));
    }
    Ok(ExprType::Bool)
}

/// Validates `expr` in step `current_step` against `schema`, returning its static [`ExprType`].
pub fn check(
    expr: &WorkflowExpr,
    current_step: usize,
    schema: &dyn ExprSchema,
) -> Result<ExprType, ExprError> {
    check_atom(&expr.0, current_step, schema, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_array_and_object_never_queue_children_past_budget() {
        let huge_arr = Value::Array(vec![Value::Null; 1_000_000]);
        let mut peak = 0;
        let err = check_literal_tracked(&huge_arr, &mut peak).unwrap_err();
        assert_eq!(err.problem, WorkflowExprProblem::Nodes);
        assert_eq!(
            peak, 1,
            "1,000,000-element array must refuse before pushing any child"
        );

        let mut wide_obj = Map::new();
        for i in 0..1_000 {
            wide_obj.insert(format!("k{i}"), Value::Null);
        }
        let mut obj_peak = 0;
        let err = check_literal_tracked(&Value::Object(wide_obj), &mut obj_peak).unwrap_err();
        assert_eq!(err.problem, WorkflowExprProblem::Nodes);
        assert_eq!(
            obj_peak, 1,
            "1,000-key object must refuse before pushing any child"
        );
    }
}
