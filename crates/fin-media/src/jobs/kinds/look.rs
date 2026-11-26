//! `media.look` v1 (6A): frames of a timeline at some times.

use schemars::SchemaGenerator;

use crate::jobs::kind::{errors, host_computed};
use crate::jobs::{LookParams, LookResult, MediaKind, MediaParams, ParamsCheck};

pub const NAME: &str = "media.look";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 10;
pub const KIND: MediaKind<LookParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for LookParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// The checks serde cannot make (counts, sizes, the output name), as the worker makes them. The
/// plan samples are the host's: `prepare` computes them from the snapshot it writes, and a
/// submitter's would only ever be ignored (the worker prefers the kind's), so say so.
fn check(p: &LookParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)?;
    if !p.plan_samples.is_empty() {
        return Err(host_computed("params.planSamples", false));
    }
    Ok(())
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<LookParams>();
    g.subschema_for::<LookResult>();
}
