//! `media.shaderCache` v1 (sp6 §26.7 answer 8).

use schemars::SchemaGenerator;

use crate::jobs::{MediaKind, MediaParams, ShaderCacheParams, ShaderCacheResult};

pub const NAME: &str = "media.shaderCache";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 100;
pub const KIND: MediaKind<ShaderCacheParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for ShaderCacheParams {}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<ShaderCacheParams>();
    g.subschema_for::<ShaderCacheResult>();
}
