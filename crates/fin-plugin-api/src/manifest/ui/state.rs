//! A surface's state document (first-class spec §5.4): a JSON value the plugin computes
//! (`ui.render`, `ui.state.set`), checked against the surface's declared `state` schema and at
//! most [`MAX_STATE_BYTES`] serialised.

use serde_json::Value;

use crate::schema_subset::{ArgProblem, CompiledArgs};

/// The largest state document, serialised as compact JSON.
pub const MAX_STATE_BYTES: usize = 64 * 1024;

/// Checks `state` against its surface's compiled schema: a document over [`MAX_STATE_BYTES`] is
/// one problem `{path: "", reason: size}`, checked first; otherwise every schema problem, sorted
/// by path.
pub fn check_state(schema: &CompiledArgs, state: &Value) -> Result<(), Vec<ArgProblem>> {
    let bytes = serde_json::to_vec(state).map_or(usize::MAX, |b| b.len());
    if bytes > MAX_STATE_BYTES {
        return Err(vec![ArgProblem {
            path: String::new(),
            reason: "size".into(),
            message: format!("the state document is {bytes} bytes; at most {MAX_STATE_BYTES}"),
        }]);
    }
    schema.validate(state)
}
