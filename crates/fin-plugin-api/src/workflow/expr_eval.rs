//! Runtime evaluator for [`WorkflowExpr`] (fc §3.9, Decision 9): pure, iterative (O(1) Rust
//! call stack depth even for deeply nested referenced values), exact integer comparisons, and
//! never panics on any input.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde_json::{Map, Number, Value};

use super::{
    WorkflowExpr, WorkflowExprOp, WorkflowRef, check_literal, has_dollar_key, parse_ref, single,
};

/// Runtime values available when evaluating a workflow step's argument expressions.
pub struct EvalCtx<'a> {
    pub params: &'a BTreeMap<String, Value>,
    pub steps: &'a [BTreeMap<String, Value>],
}

/// Runtime evaluation refusal (never panics).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvalError {
    /// Expression is outside the closed form (template, unknown op, bad shape, nested comparison,
    /// or literal depth/node limit exceeded).
    InvalidExpr,
    /// A `$ref` target is absent at evaluation time.
    MissingRef,
    /// Comparison operands have incompatible runtime types or non-numeric ordering.
    TypeMismatch,
}

fn resolve_atom<'a>(v: &'a Value, ctx: &'a EvalCtx<'a>) -> Result<&'a Value, EvalError> {
    match v {
        Value::Object(o) if has_dollar_key(o) => {
            let (key, arg) = single(o).ok_or(EvalError::InvalidExpr)?;
            if key != "$ref" {
                return Err(EvalError::InvalidExpr);
            }
            let r = arg
                .as_str()
                .and_then(parse_ref)
                .ok_or(EvalError::InvalidExpr)?;
            match r {
                WorkflowRef::Param(name) => ctx.params.get(name).ok_or(EvalError::MissingRef),
                WorkflowRef::StepOutput { step, output } => ctx
                    .steps
                    .get(step)
                    .and_then(|m| m.get(output))
                    .ok_or(EvalError::MissingRef),
            }
        }
        other => {
            check_literal(other).map_err(|_| EvalError::InvalidExpr)?;
            Ok(other)
        }
    }
}

fn as_i128(n: &Number) -> Option<i128> {
    n.as_i64()
        .map(i128::from)
        .or_else(|| n.as_u64().map(i128::from))
}

fn cmp_i128_f64(i: i128, f: f64) -> Result<Ordering, EvalError> {
    if !f.is_finite() {
        return Err(EvalError::TypeMismatch);
    }
    // 2^64 is exact in IEEE-754 f64; every u64 is strictly less than 2^64.
    const TWO_POW_64: f64 = 18_446_744_073_709_551_616.0;
    // -(2^63) is exact in IEEE-754 f64; every i64 is >= -(2^63).
    const NEG_TWO_POW_63: f64 = -9_223_372_036_854_775_808.0;
    if f >= TWO_POW_64 {
        return Ok(Ordering::Less);
    }
    if f < NEG_TWO_POW_63 {
        return Ok(Ordering::Greater);
    }
    let trunc = f.trunc();
    let t = trunc as i128;
    match i.cmp(&t) {
        Ordering::Equal => {
            if f > trunc {
                Ok(Ordering::Less)
            } else if f < trunc {
                Ok(Ordering::Greater)
            } else {
                Ok(Ordering::Equal)
            }
        }
        ord => Ok(ord),
    }
}

fn cmp_numbers(x: &Number, y: &Number) -> Result<Ordering, EvalError> {
    match (as_i128(x), as_i128(y)) {
        (Some(a), Some(b)) => Ok(a.cmp(&b)),
        (Some(a), None) => cmp_i128_f64(a, y.as_f64().ok_or(EvalError::TypeMismatch)?),
        (None, Some(b)) => {
            cmp_i128_f64(b, x.as_f64().ok_or(EvalError::TypeMismatch)?).map(Ordering::reverse)
        }
        (None, None) => {
            let xf = x.as_f64().ok_or(EvalError::TypeMismatch)?;
            let yf = y.as_f64().ok_or(EvalError::TypeMismatch)?;
            if !xf.is_finite() || !yf.is_finite() {
                return Err(EvalError::TypeMismatch);
            }
            xf.partial_cmp(&yf).ok_or(EvalError::TypeMismatch)
        }
    }
}

fn same_scalar(a: &Value, b: &Value) -> Result<bool, EvalError> {
    match (a, b) {
        (Value::Null, Value::Null) => Ok(true),
        (Value::Bool(x), Value::Bool(y)) => Ok(x == y),
        (Value::String(x), Value::String(y)) => Ok(x == y),
        (Value::Number(x), Value::Number(y)) => Ok(cmp_numbers(x, y)? == Ordering::Equal),
        _ => Err(EvalError::TypeMismatch),
    }
}

fn order_numbers(a: &Value, b: &Value, pred: fn(Ordering) -> bool) -> Result<Value, EvalError> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => Ok(Value::Bool(pred(cmp_numbers(x, y)?))),
        _ => Err(EvalError::TypeMismatch),
    }
}

enum CloneFrame<'a> {
    Array {
        iter: std::slice::Iter<'a, Value>,
        out: Vec<Value>,
    },
    Object {
        iter: serde_json::map::Iter<'a>,
        out: Map<String, Value>,
        key: String,
    },
}

/// Clones `root` using an explicit heap stack so deeply nested values never overflow the
/// call stack (O(1) Rust stack depth).
fn clone_value_iter(root: &Value) -> Value {
    let mut stack: Vec<CloneFrame<'_>> = Vec::new();
    let mut cur = root;

    loop {
        let mut val = match cur {
            Value::Null => Value::Null,
            Value::Bool(b) => Value::Bool(*b),
            Value::Number(n) => Value::Number(n.clone()),
            Value::String(s) => Value::String(s.clone()),
            Value::Array(arr) => {
                let mut iter = arr.iter();
                match iter.next() {
                    None => Value::Array(Vec::new()),
                    Some(first) => {
                        stack.push(CloneFrame::Array {
                            iter,
                            out: Vec::with_capacity(arr.len()),
                        });
                        cur = first;
                        continue;
                    }
                }
            }
            Value::Object(map) => {
                let mut iter = map.iter();
                match iter.next() {
                    None => Value::Object(Map::new()),
                    Some((k, first)) => {
                        stack.push(CloneFrame::Object {
                            iter,
                            out: Map::with_capacity(map.len()),
                            key: k.clone(),
                        });
                        cur = first;
                        continue;
                    }
                }
            }
        };

        loop {
            match stack.last_mut() {
                None => return val,
                Some(CloneFrame::Array { iter, out }) => {
                    out.push(val);
                    if let Some(next) = iter.next() {
                        cur = next;
                        break;
                    }
                    let Some(CloneFrame::Array { out, .. }) = stack.pop() else {
                        unreachable!()
                    };
                    val = Value::Array(out);
                }
                Some(CloneFrame::Object { iter, out, key }) => {
                    let finished_key = std::mem::take(key);
                    out.insert(finished_key, val);
                    if let Some((next_k, next_v)) = iter.next() {
                        *key = next_k.clone();
                        cur = next_v;
                        break;
                    }
                    let Some(CloneFrame::Object { out, .. }) = stack.pop() else {
                        unreachable!()
                    };
                    val = Value::Object(out);
                }
            }
        }
    }
}

/// Evaluates `expr` against `ctx`. Pure, iterative (O(1) Rust stack depth), and never panics on
/// any input.
pub fn eval(expr: &WorkflowExpr, ctx: &EvalCtx<'_>) -> Result<Value, EvalError> {
    let Value::Object(o) = &expr.0 else {
        return resolve_atom(&expr.0, ctx).map(clone_value_iter);
    };
    if !has_dollar_key(o) {
        return resolve_atom(&expr.0, ctx).map(clone_value_iter);
    }
    let (key, arg) = single(o).ok_or(EvalError::InvalidExpr)?;
    let op = WorkflowExprOp::parse(key).ok_or(EvalError::InvalidExpr)?;
    if op == WorkflowExprOp::Ref {
        return resolve_atom(&expr.0, ctx).map(clone_value_iter);
    }
    let list = arg.as_array().ok_or(EvalError::InvalidExpr)?;
    if list.len() != 2 {
        return Err(EvalError::InvalidExpr);
    }
    let lhs = resolve_atom(&list[0], ctx)?;
    let rhs = resolve_atom(&list[1], ctx)?;
    match op {
        WorkflowExprOp::Ref => unreachable!(),
        WorkflowExprOp::Eq => Ok(Value::Bool(same_scalar(lhs, rhs)?)),
        WorkflowExprOp::Ne => Ok(Value::Bool(!same_scalar(lhs, rhs)?)),
        WorkflowExprOp::Lt => order_numbers(lhs, rhs, Ordering::is_lt),
        WorkflowExprOp::Le => order_numbers(lhs, rhs, Ordering::is_le),
        WorkflowExprOp::Gt => order_numbers(lhs, rhs, Ordering::is_gt),
        WorkflowExprOp::Ge => order_numbers(lhs, rhs, Ordering::is_ge),
    }
}
