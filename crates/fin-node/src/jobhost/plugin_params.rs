//! Sub-project 8's plugin kinds' params (napi-free, so `tests/jobhost_params.rs` includes it by
//! path): a command run (`fin_plugin_api::protocol::CommandRun`), a hook handler's run
//! (`HookRun`, 7F Task 10) and an analysis (`AnalyzeRun`, 8C Task 15, Decision 13); the kinds
//! themselves are registered by finisherd's plugin host.

use fin_jobs::KindParams;
use fin_jobs::kinds::{schema_as, validate_as};
use fin_plugin_api::protocol::{
    ANALYZE_KIND, ANALYZE_KIND_VERSION, AnalyzeRun, COMMAND_KIND, COMMAND_KIND_VERSION, CommandRun,
    HOOK_KIND, HOOK_KIND_VERSION, HookRun,
};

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
];
