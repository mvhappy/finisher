//! `validateJobParams` and `jobKindVersions` (5C-1 plan, Decision 27): each kind's params are
//! decoded by its Rust type, registered by the family's crate in one static list.

use fin_jobs::KindParams;
use fin_jobs::kinds::{find, schema_as, validate_as};
use fin_media::jobs::{MediaKind, MediaParams};
use napi_derive::napi;
use serde_json::{Value, json};

#[path = "media_kinds_gen.rs"]
mod media_kinds_gen;
use media_kinds_gen::MEDIA;

/// Every family's params, in registration order. Families append theirs (6A-2: `fin_media`).
static PARAMS: &[&[KindParams]] = &[
    fin_library::params::PARAMS,
    #[cfg(feature = "test-hooks")]
    fin_jobs::test_kinds::PARAMS,
    #[cfg(feature = "test-hooks")]
    fin_library::params_test::PARAMS,
    MEDIA,
    PLUGIN,
];

/// Sub-project 8B's plugin kinds: a command run (`fin_plugin_api::protocol::CommandRun`) and a
/// hook handler's run (`HookRun`, 7F Task 10); the kinds themselves are registered by
/// finisherd's plugin host.
static PLUGIN: &[KindParams] = &[
    KindParams {
        kind: fin_plugin_api::protocol::COMMAND_KIND,
        version: fin_plugin_api::protocol::COMMAND_KIND_VERSION,
        validate: validate_as::<fin_plugin_api::protocol::CommandRun>,
        schema: schema_as::<fin_plugin_api::protocol::CommandRun>,
    },
    KindParams {
        kind: fin_plugin_api::protocol::HOOK_KIND,
        version: fin_plugin_api::protocol::HOOK_KIND_VERSION,
        validate: validate_as::<fin_plugin_api::protocol::HookRun>,
        schema: schema_as::<fin_plugin_api::protocol::HookRun>,
    },
];

/// A media kind's row: its params decoded, filled and checked by their own
/// [`MediaParams::CHECK`] (`fin_media::jobs::kinds`, beside each kind's descriptor).
const fn media<P: MediaParams>(k: &MediaKind<P>) -> KindParams {
    KindParams {
        kind: k.kind,
        version: k.version,
        validate: validate_media::<P>,
        schema: schema_as::<P>,
    }
}

/// `P`, then its checks serde cannot make, if it has any.
fn validate_media<P: MediaParams>(params: &Value) -> Result<Value, Vec<String>> {
    let filled = validate_as::<P>(params)?;
    if let Some(check) = P::CHECK {
        let p: P = serde_json::from_value(filled.clone()).map_err(|e| vec![e.to_string()])?;
        check(&p)?;
    }
    Ok(filled)
}

/// The longest params JSON a job may carry: a `start` must fit a 1 MiB line (Decision 4)
/// beside its other fields, so longer params would make a job that can never run.
pub(crate) const MAX_PARAMS_BYTES: usize = 512 << 10;

/// `{ok: true, params}` (defaults filled) or `{ok: false, errors}`, each error naming the field
/// when it can. `len` is the JSON's length as given.
pub(crate) fn validate(kind: &str, version: u32, params: &Value, len: usize) -> Value {
    if len > MAX_PARAMS_BYTES {
        let error = format!("params: {len} bytes of JSON, over the {MAX_PARAMS_BYTES} limit");
        return json!({ "ok": false, "errors": [error] });
    }
    match find(PARAMS, kind, version) {
        None => json!({ "ok": false, "errors": [format!("no params type for {kind}@{version}")] }),
        Some(k) => match (k.validate)(params) {
            // Defaults may lengthen it: what the job carries is checked too.
            Ok(params) if params.to_string().len() > MAX_PARAMS_BYTES => {
                let error =
                    format!("params: over {MAX_PARAMS_BYTES} bytes once defaults are filled");
                json!({ "ok": false, "errors": [error] })
            }
            Ok(params) => json!({ "ok": true, "params": params }),
            Err(errors) => json!({ "ok": false, "errors": errors }),
        },
    }
}

/// A kind and version `validateJobParams` knows.
#[napi(object)]
pub struct JobKindVersion {
    pub kind: String,
    pub version: u32,
}

/// The kinds and versions `validateJobParams` knows (release builds: the library and media kinds).
#[napi(catch_unwind)]
pub fn job_kind_versions() -> Vec<JobKindVersion> {
    PARAMS
        .iter()
        .flat_map(|family| family.iter())
        .map(|k| JobKindVersion {
            kind: k.kind.to_owned(),
            version: k.version,
        })
        .collect()
}
