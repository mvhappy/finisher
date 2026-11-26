//! `media.templateCheck` v2 (6D Task 24): params, result, and the look's `in/template-checks.json`.

use schemars::SchemaGenerator;

use crate::jobs::{
    MediaKind, MediaParams, TemplateCheckParams, TemplateCheckResult, TemplateChecks,
};

pub const NAME: &str = "media.templateCheck";
pub const VERSION: u32 = 2;
pub const ORDER: u32 = 120;
pub const KIND: MediaKind<TemplateCheckParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for TemplateCheckParams {}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<TemplateCheckParams>();
    g.subschema_for::<TemplateCheckResult>();
    g.subschema_for::<TemplateChecks>();
}
