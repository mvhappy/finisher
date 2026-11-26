//! `media.probeDeep` v1 (6B-1 Task 11).

use schemars::SchemaGenerator;

use crate::jobs::{MediaKind, MediaParams, ProbeDeepParams, ProbeDeepResult};

pub const NAME: &str = "media.probeDeep";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 30;
pub const KIND: MediaKind<ProbeDeepParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for ProbeDeepParams {}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<ProbeDeepParams>();
    g.subschema_for::<ProbeDeepResult>();
}
