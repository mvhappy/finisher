//! `fin models ls|fetch` (plan 8C Decision 10, Task 20a; Gitea #684 decision 6): the model
//! manager's list (`models.list`: each model an enabled plugin names, its size, licence,
//! attribution and state) and a fetch (`models.fetch`, `jobs.submit`), which answers the list at
//! once while the files download in the server (`fin models ls` shows the progress). Removing a
//! model is the console's only (`finisherd models rm`, human-only with a challenge).

use clap::{Args, Subcommand};
use fin_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::backend::Backend;

#[derive(Debug, Clone, Subcommand)]
pub enum ModelsCmd {
    /// The models enabled plugins name: size, licence, attribution and state on this server.
    Ls,
    /// Download models (by id or SHA-256) into the server; answers the list at once.
    Fetch(FetchArgs),
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FetchArgs {
    #[arg(value_name = "model", required = true, num_args = 1..)]
    pub models: Vec<String>,
}

pub fn run(backend: &dyn Backend, cmd: &ModelsCmd) -> Result<Value, CoreError> {
    match cmd {
        ModelsCmd::Ls => backend.server_call("models.list", json!({})),
        ModelsCmd::Fetch(a) => backend.server_call("models.fetch", json!({ "models": a.models })),
    }
}
