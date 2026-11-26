//! `media.previewFrames` v1 (6F Task 19): params, a frame, the result, a frame's plan.

use schemars::SchemaGenerator;

use crate::jobs::kind::{errors, host_computed};
use crate::jobs::{
    MediaKind, MediaParams, ParamsCheck, PreviewFrame, PreviewFramePlan, PreviewFramePlanRequest,
    PreviewFramesParams, PreviewFramesResult,
};

pub const NAME: &str = "media.previewFrames";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 170;
pub const KIND: MediaKind<PreviewFramesParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for PreviewFramesParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// Its counts, side, selection and keys (6F Task 19); the plan samples are the host's.
fn check(p: &PreviewFramesParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)?;
    if !p.plan_samples.is_empty() {
        return Err(host_computed("params.planSamples", false));
    }
    Ok(())
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<PreviewFramesParams>();
    g.subschema_for::<PreviewFrame>();
    g.subschema_for::<PreviewFramesResult>();
    g.subschema_for::<PreviewFramePlanRequest>();
    g.subschema_for::<PreviewFramePlan>();
}
