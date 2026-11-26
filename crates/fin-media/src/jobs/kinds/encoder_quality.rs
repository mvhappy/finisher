//! `media.encoderQuality` v1 (6E Task 30): params and result (`ExportQuality` rides the
//! capability answer).

use schemars::SchemaGenerator;

use crate::jobs::{EncoderQualityParams, EncoderQualityResult, MediaKind, MediaParams};

pub const NAME: &str = "media.encoderQuality";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 140;
pub const KIND: MediaKind<EncoderQualityParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for EncoderQualityParams {}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<EncoderQualityParams>();
    g.subschema_for::<EncoderQualityResult>();
}
