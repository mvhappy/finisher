//! `media.listen` v1 (6C Task 21): params and result.

use schemars::SchemaGenerator;

use crate::jobs::kind::{errors, host_computed};
use crate::jobs::{ListenParams, ListenResult, MediaKind, MediaParams, ParamsCheck};

pub const NAME: &str = "media.listen";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 90;
pub const KIND: MediaKind<ListenParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for ListenParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// Its range, as the worker checks it; the plan samples are the host's (6C Task 21).
fn check(p: &ListenParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)?;
    if !p.plan_samples.is_empty() {
        return Err(host_computed("params.planSamples", false));
    }
    Ok(())
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<ListenParams>();
    g.subschema_for::<ListenResult>();
}
