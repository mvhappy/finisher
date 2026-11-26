//! A media job kind's descriptor (#230, arch-registries plan Task 7; spec §3.3): each kind is
//! declared once, as a file `kinds/<kind>.rs` holding its [`MediaKind`], its order and its schema
//! roots; `scripts/registries/media-kinds.mjs` lists them in `kinds_gen.rs`, in fin-node's
//! `validateJobParams` rows and in fin-core's `JOB_KINDS`. The params' own checks are
//! [`MediaParams::CHECK`], beside the descriptor.
//!
//! `fin-media` does not link `fin-jobs` (`scripts/check-crate-deps.mjs`: fin-wasm and fin-audio
//! would reach it), so a descriptor names its params type and fin-node makes the `KindParams` row.

use std::marker::PhantomData;

use fin_core::CoreError;
use schemars::JsonSchema;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The checks serde cannot make, on the params as submitted (defaults filled), each error
/// naming the field when it can.
pub type ParamsCheck<P> = Option<fn(&P) -> Result<(), Vec<String>>>;

/// A media kind's params type: `validateJobParams` decodes it, fills its defaults, then runs
/// [`Self::CHECK`].
pub trait MediaParams: Serialize + DeserializeOwned + JsonSchema {
    /// `None`: the decode is the whole check.
    const CHECK: ParamsCheck<Self> = None;
}

/// A media job kind at one version, whose params are `P`.
pub struct MediaKind<P> {
    pub kind: &'static str,
    pub version: u32,
    params: PhantomData<fn() -> P>,
}

impl<P: MediaParams> MediaKind<P> {
    pub const fn new(kind: &'static str, version: u32) -> Self {
        Self {
            kind,
            version,
            params: PhantomData,
        }
    }
}

/// A [`CoreError`] as a check's errors.
pub(crate) fn errors(e: CoreError) -> Vec<String> {
    vec![e.message]
}

/// The error of fields the kind's `prepare` computes, which a submitter must leave out.
pub(crate) fn host_computed(fields: &str, many: bool) -> Vec<String> {
    let it = if many { "them" } else { "it" };
    vec![format!(
        "{fields}: computed by the kind's prepare; leave {it} out"
    )]
}
