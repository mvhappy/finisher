//! Sub-project 8's plugin kinds' params (napi-free, so `tests/jobhost_params.rs` includes it by
//! path): a command run (`fin_plugin_api::protocol::CommandRun`), a hook handler's run
//! (`HookRun`, 7F Task 10), an analysis (`AnalyzeRun`, 8C Task 15, Decision 13) and a file
//! command (`FileRun` and its direction rule, 8L Task 2, Decision 3) and a surface's render
//! (`UiRender`, 8K Task 8); the kinds themselves are
//! registered by finisherd's plugin host.

use fin_jobs::KindParams;
use fin_jobs::kinds::{schema_as, validate_as};
use fin_plugin_api::protocol::{
    ANALYZE_KIND, ANALYZE_KIND_VERSION, AnalyzeRun, COMMAND_KIND, COMMAND_KIND_VERSION, CommandRun,
    FILE_KIND, FILE_KIND_VERSION, FileRun, HOOK_KIND, HOOK_KIND_VERSION, HookRun, UI_KIND,
    UI_KIND_VERSION, UiRender,
};
use serde::Deserialize;
use serde_json::Value;

/// `FileRun` decoded once, then its direction and input rule, then encoded (defaults filled,
/// as `validate_as`). Only a failed decode goes through `validate_as` again, for its error that
/// names the field.
fn validate_file_run(params: &Value) -> Result<Value, Vec<String>> {
    let run = match FileRun::deserialize(params) {
        Ok(run) => run,
        Err(e) => {
            return Err(validate_as::<FileRun>(params)
                .err()
                .unwrap_or_else(|| vec![format!("params: {e}")]));
        }
    };
    run.check().map_err(|e| vec![format!("params: {e}")])?;
    serde_json::to_value(run).map_err(|e| vec![e.to_string()])
}

pub static PLUGIN: &[KindParams] = &[
    KindParams {
        kind: COMMAND_KIND,
        version: COMMAND_KIND_VERSION,
        validate: validate_as::<CommandRun>,
        schema: schema_as::<CommandRun>,
    },
    KindParams {
        kind: HOOK_KIND,
        version: HOOK_KIND_VERSION,
        validate: validate_as::<HookRun>,
        schema: schema_as::<HookRun>,
    },
    KindParams {
        kind: ANALYZE_KIND,
        version: ANALYZE_KIND_VERSION,
        validate: validate_as::<AnalyzeRun>,
        schema: schema_as::<AnalyzeRun>,
    },
    KindParams {
        kind: FILE_KIND,
        version: FILE_KIND_VERSION,
        validate: validate_file_run,
        schema: schema_as::<FileRun>,
    },
    KindParams {
        kind: UI_KIND,
        version: UI_KIND_VERSION,
        validate: validate_as::<UiRender>,
        schema: schema_as::<UiRender>,
    },
];
