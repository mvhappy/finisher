//! `media.svgCheck` v2 (6D Task 14): params, result, and the look's `in/svg-checks.json`.

use schemars::SchemaGenerator;

use crate::jobs::{MediaKind, MediaParams, SvgCheckParams, SvgCheckResult, SvgChecks};

pub const NAME: &str = "media.svgCheck";
pub const VERSION: u32 = 2;
pub const ORDER: u32 = 110;
pub const KIND: MediaKind<SvgCheckParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for SvgCheckParams {}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<SvgCheckParams>();
    g.subschema_for::<SvgCheckResult>();
    g.subschema_for::<SvgChecks>();
}
