//! `fin project set <path> (<value>|--reset)` (sub-project 9 O19): a setting of the project
//! itself, in the form `fin style set <st> safeArea …` has. Each path is one op of its own:
//! `contentLanguage` is `project.setContentLanguage`, whose value is a BCP 47 tag in canonical
//! case (the op judges it); `--reset` returns it to unset. A later project setting is another
//! arm of [`set_op`] and another `RpcUse` of the command's registry row.

use clap::Args;
use fin_core::{CoreError, Op, ProjectSetContentLanguage};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Builder;
use super::track::value_or_reset;
use crate::output::usage;

/// The project's content language: the language of its speech and captions.
const CONTENT_LANGUAGE: &str = "contentLanguage";
/// The paths `fin project set` takes.
const PATHS: &[&str] = &[CONTENT_LANGUAGE];

fn is_false(b: &bool) -> bool {
    !*b
}

/// Set one setting of the project (`contentLanguage`: a BCP 47 tag such as `en` or `pt-BR`),
/// or return it to unset with `reset`.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetArgs {
    #[arg(value_name = "path")]
    pub path: String,
    #[arg(
        value_name = "value",
        allow_hyphen_values = true,
        required_unless_present = "reset",
        conflicts_with = "reset"
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[arg(long)]
    #[serde(default, skip_serializing_if = "is_false")]
    pub reset: bool,
}

/// The op of `fin project set`: the path's own, with the value as given or none to reset.
fn set_op(a: &SetArgs) -> Result<Op, CoreError> {
    let value = match (&a.value, a.reset) {
        (Some(v), false) => Some(v.clone()),
        (None, true) => None,
        _ => return Err(value_or_reset(&a.path)),
    };
    match a.path.as_str() {
        CONTENT_LANGUAGE => Ok(ProjectSetContentLanguage { language: value }.into()),
        _ => Err(usage(
            format!("{:?} is not a setting of the project", a.path),
            json!({ "path": a.path, "paths": PATHS }),
            format!("set one of: {}", PATHS.join(", ")),
        )),
    }
}

pub fn plan(b: &mut Builder<'_>, a: &SetArgs) -> Result<Value, CoreError> {
    b.push(set_op(a)?)?;
    Ok(json!({ "path": a.path, "value": a.value }))
}
