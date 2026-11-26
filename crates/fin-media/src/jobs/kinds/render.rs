//! `media.render` v1 (6E Task 6): params, result and the export report.

use schemars::SchemaGenerator;

use crate::jobs::kind::{errors, host_computed};
use crate::jobs::{ExportReport, MediaKind, MediaParams, ParamsCheck, RenderParams, RenderResult};

pub const NAME: &str = "media.render";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 150;
pub const KIND: MediaKind<RenderParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for RenderParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// The checks serde cannot make (6E Task 13): the range, the digest, the output name, the
/// destination's spelling, the template re-parsed; the plan samples and the audio plan are the
/// kind's `prepare`'s.
fn check(p: &RenderParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)?;
    if !p.plan_samples.is_empty()
        || p.audio_plan.is_some()
        || !p.qualified.is_empty()
        || p.software.is_some()
    {
        return Err(host_computed(
            "params.planSamples, params.audioPlan, params.qualified, params.software",
            true,
        ));
    }
    Ok(())
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<RenderParams>();
    g.subschema_for::<RenderResult>();
    g.subschema_for::<ExportReport>();
}
