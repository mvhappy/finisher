//! `media.proxy` v1 (6B-1 Task 14): params, result, `media.proxy.status`.

use schemars::SchemaGenerator;

use crate::jobs::kind::errors;
use crate::jobs::{MediaKind, MediaParams, ParamsCheck, ProxyParams, ProxyResult, ProxyStatus};

pub const NAME: &str = "media.proxy";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 40;
pub const KIND: MediaKind<ProxyParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for ProxyParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// One source and a well-formed key (6B-1 Task 14); a library file as submitted carries the
/// catalogue's `expect` (host only: the worker's params leave it out, #654).
fn check(p: &ProxyParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)?;
    p.file
        .as_ref()
        .map_or(Ok(()), |f| f.check_submitted().map_err(errors))
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<ProxyParams>();
    g.subschema_for::<ProxyResult>();
    g.subschema_for::<ProxyStatus>();
}
