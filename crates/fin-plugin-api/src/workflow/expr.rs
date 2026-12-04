//! Workflows' closed JSON expression form and pure evaluator (fc §3.9; plan 8L Decision 9).
//!
//! An argument expression is one of:
//! - a JSON literal (`null`, `boolean`, `number`, or a `string` containing no `${...}` template),
//! - `{"$ref": "params.<name>"}` (a declared workflow parameter),
//! - `{"$ref": "steps.<i>.<output>"}` (an earlier step's declared typed-id output, `i < step`),
//! - a flat comparison `{"$eq"|"$ne"|"$lt"|"$le"|"$gt"|"$ge": [a, b]}` where `a` and `b` are
//!   atoms (literals or `$ref`s, never nested comparisons).
//!
//! There are no loops, no functions, no string building, and no nesting past a single comparison.
//! Evaluation ([`eval`]) is pure, O(1) stack depth, and never panics on any input.

use std::borrow::Cow;
use std::collections::BTreeMap;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::OutputIdKind;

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
            "description": "A workflow argument expression (fc §3.9, Decision 9): a JSON literal (no `${...}` templates), `{\"$ref\": \"params.<name>\" | \"steps.<i>.<output>\"}`, or a flat comparison `{\"$eq\"|\"$ne\"|\"$lt\"|\"$le\"|\"$gt\"|\"$ge\": [a, b]}` of two atoms.",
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
pub enum ExprProblem {
    /// String contains a `${...}` template (no string templates).
    Template,
    /// Object key is not a closed `$op` (e.g. `$fn`, `$concat`, or plain object key).
    Operator,
    /// Malformed shape (array, empty object, multiple keys, wrong operand count, non-string `$ref`).
    Shape,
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
    pub problem: ExprProblem,
    pub message: String,
    pub param: Option<String>,
    pub name: Option<String>,
}

impl ExprError {
    fn new(problem: ExprProblem, message: impl Into<String>) -> Self {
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

/// Whether `s` contains a `${...}` template marker (Decision 9 refuses string templates).
pub fn has_template(s: &str) -> bool {
    if let Some(i) = s.find("${") {
        s[i + 2..].contains('}')
    } else {
        false
    }
}

fn single(o: &Map<String, Value>) -> Option<(&String, &Value)> {
    let mut it = o.iter();
    let first = it.next()?;
    it.next().is_none().then_some(first)
}

fn check_atom(
    v: &Value,
    current_step: usize,
    schema: &dyn ExprSchema,
    inside_comparison: bool,
) -> Result<ExprType, ExprError> {
    match v {
        Value::Null => Ok(ExprType::Null),
        Value::Bool(_) => Ok(ExprType::Bool),
        Value::Number(_) => Ok(ExprType::Number),
        Value::String(s) => {
            if has_template(s) {
                Err(ExprError::new(
                    ExprProblem::Template,
                    "string templates (`${...}`) are not allowed; use JSON `{\"$ref\": ...}`",
                ))
            } else {
                Ok(ExprType::String)
            }
        }
        Value::Array(_) => Err(ExprError::new(
            ExprProblem::Shape,
            "an array is not a workflow expression",
        )),
        Value::Object(o) => {
            let Some((key, arg)) = single(o) else {
                return Err(ExprError::new(
                    ExprProblem::Shape,
                    "a workflow expression object must have exactly one operator key",
                ));
            };
            let Some(op) = WorkflowExprOp::parse(key) else {
                return Err(ExprError::new(
                    ExprProblem::Operator,
                    format!(
                        "{key:?} is not a workflow operator ($ref, $eq, $ne, $lt, $le, $gt, $ge)"
                    ),
                ));
            };
            match op {
                WorkflowExprOp::Ref => check_ref(arg, current_step, schema),
                _ if inside_comparison => Err(ExprError::new(
                    ExprProblem::NestedComparison,
                    format!(
                        "comparison {key} cannot be nested inside another comparison; operands must be literals or $ref"
                    ),
                )),
                _ => check_comparison(op, key, arg, current_step, schema),
            }
        }
    }
}

fn check_ref(
    arg: &Value,
    current_step: usize,
    schema: &dyn ExprSchema,
) -> Result<ExprType, ExprError> {
    let Some(s) = arg.as_str() else {
        return Err(ExprError::new(
            ExprProblem::Shape,
            "$ref value must be a string",
        ));
    };
    let Some(r) = parse_ref(s) else {
        return Err(ExprError::new(
            ExprProblem::Ref,
            format!("{s:?} is not a valid $ref (expected params.<name> or steps.<i>.<output>)"),
        ));
    };
    match r {
        WorkflowRef::Param(name) => schema.param_type(name).ok_or_else(|| ExprError {
            problem: ExprProblem::UnknownParam,
            message: format!("parameter {name:?} is not declared in workflow params"),
            param: Some(name.to_owned()),
            name: None,
        }),
        WorkflowRef::StepOutput { step, output } => {
            if step >= current_step {
                return Err(ExprError::new(
                    ExprProblem::StepOrder,
                    format!(
                        "step {current_step} cannot reference step {step}; only earlier steps (0..{current_step}) may be referenced"
                    ),
                ));
            }
            schema
                .step_output_type(step, output)
                .map(ExprType::Id)
                .ok_or_else(|| ExprError {
                    problem: ExprProblem::UnknownOutput,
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
            ExprProblem::Shape,
            format!("{key} takes a 2-element array [a, b]"),
        ));
    };
    if list.len() != 2 {
        return Err(ExprError::new(
            ExprProblem::Shape,
            format!("{key} takes exactly 2 operands, got {}", list.len()),
        ));
    }
    let lhs = check_atom(&list[0], current_step, schema, true)?;
    let rhs = check_atom(&list[1], current_step, schema, true)?;
    if !types_compatible(op, lhs, rhs) {
        return Err(ExprError::new(
            ExprProblem::TypeMismatch,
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

/// Runtime values available when evaluating a workflow step's argument expressions.
pub struct EvalCtx<'a> {
    pub params: &'a BTreeMap<String, Value>,
    pub steps: &'a [BTreeMap<String, Value>],
}

/// Runtime evaluation refusal (never panics).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvalError {
    /// Expression is outside the closed form (template, unknown op, bad shape, nested comparison).
    InvalidExpr,
    /// A `$ref` target is absent at evaluation time.
    MissingRef,
    /// Comparison operands have incompatible runtime types or non-numeric ordering.
    TypeMismatch,
}

fn eval_atom(v: &Value, ctx: &EvalCtx<'_>) -> Result<Value, EvalError> {
    match v {
        Value::Null | Value::Bool(_) | Value::Number(_) => Ok(v.clone()),
        Value::String(s) => {
            if has_template(s) {
                Err(EvalError::InvalidExpr)
            } else {
                Ok(Value::String(s.clone()))
            }
        }
        Value::Array(_) => Err(EvalError::InvalidExpr),
        Value::Object(o) => {
            let (key, arg) = single(o).ok_or(EvalError::InvalidExpr)?;
            if key != "$ref" {
                return Err(EvalError::InvalidExpr);
            }
            let r = arg
                .as_str()
                .and_then(parse_ref)
                .ok_or(EvalError::InvalidExpr)?;
            match r {
                WorkflowRef::Param(name) => {
                    ctx.params.get(name).cloned().ok_or(EvalError::MissingRef)
                }
                WorkflowRef::StepOutput { step, output } => ctx
                    .steps
                    .get(step)
                    .and_then(|m| m.get(output))
                    .cloned()
                    .ok_or(EvalError::MissingRef),
            }
        }
    }
}

fn same_scalar(a: &Value, b: &Value) -> Result<bool, EvalError> {
    match (a, b) {
        (Value::Null, Value::Null) => Ok(true),
        (Value::Bool(x), Value::Bool(y)) => Ok(x == y),
        (Value::String(x), Value::String(y)) => Ok(x == y),
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(xf), Some(yf)) if xf.is_finite() && yf.is_finite() => Ok(xf == yf),
            _ => Err(EvalError::TypeMismatch),
        },
        _ => Err(EvalError::TypeMismatch),
    }
}

fn order_numbers(a: &Value, b: &Value, f: fn(f64, f64) -> bool) -> Result<Value, EvalError> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(xf), Some(yf)) if xf.is_finite() && yf.is_finite() => Ok(Value::Bool(f(xf, yf))),
            _ => Err(EvalError::TypeMismatch),
        },
        _ => Err(EvalError::TypeMismatch),
    }
}

/// Evaluates `expr` against `ctx`. Pure, O(1) stack depth, and never panics on any input.
pub fn eval(expr: &WorkflowExpr, ctx: &EvalCtx<'_>) -> Result<Value, EvalError> {
    let Value::Object(o) = &expr.0 else {
        return eval_atom(&expr.0, ctx);
    };
    let (key, arg) = single(o).ok_or(EvalError::InvalidExpr)?;
    let op = WorkflowExprOp::parse(key).ok_or(EvalError::InvalidExpr)?;
    if op == WorkflowExprOp::Ref {
        return eval_atom(&expr.0, ctx);
    }
    let list = arg.as_array().ok_or(EvalError::InvalidExpr)?;
    if list.len() != 2 {
        return Err(EvalError::InvalidExpr);
    }
    let lhs = eval_atom(&list[0], ctx)?;
    let rhs = eval_atom(&list[1], ctx)?;
    match op {
        WorkflowExprOp::Ref => unreachable!(),
        WorkflowExprOp::Eq => Ok(Value::Bool(same_scalar(&lhs, &rhs)?)),
        WorkflowExprOp::Ne => Ok(Value::Bool(!same_scalar(&lhs, &rhs)?)),
        WorkflowExprOp::Lt => order_numbers(&lhs, &rhs, |a, b| a < b),
        WorkflowExprOp::Le => order_numbers(&lhs, &rhs, |a, b| a <= b),
        WorkflowExprOp::Gt => order_numbers(&lhs, &rhs, |a, b| a > b),
        WorkflowExprOp::Ge => order_numbers(&lhs, &rhs, |a, b| a >= b),
    }
}
