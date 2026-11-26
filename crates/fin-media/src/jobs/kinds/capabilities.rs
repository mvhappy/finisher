//! `media.capabilities` v2 (6B-1 Task 8): the capability probe's report.

use schemars::SchemaGenerator;

use crate::jobs::{CapabilitiesParams, MediaCapabilities, MediaKind, MediaParams};

pub const NAME: &str = "media.capabilities";
pub const VERSION: u32 = 2;
pub const ORDER: u32 = 20;
pub const KIND: MediaKind<CapabilitiesParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for CapabilitiesParams {}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<CapabilitiesParams>();
    g.subschema_for::<MediaCapabilities>();
}
