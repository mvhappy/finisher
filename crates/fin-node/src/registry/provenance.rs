//! This crate's source vocabularies (a plan request's [`SourceReq`], a wire name, fin-registry's
//! [`SourceKind`]) as `fin-plugin-api`'s [`SourceClass`] and fin-core's diagnostics names
//! (plugins-first-class §2.4 gate 3). It converts and calls [`fin_plugin_api::provenance`]; it
//! decides nothing itself.

use fin_core::events::payloads::PluginSourceName;
use fin_plugin_api::SourceClass;
use fin_registry::plan::SourceKind;

use super::SourceReq;

/// The class a plan request's source validates as (a test-hooks package is a registry's).
pub(super) fn class_of(source: &SourceReq) -> SourceClass {
    match source {
        SourceReq::Bundled { .. } => SourceClass::Bundled,
        _ => SourceClass::Registry,
    }
}

/// The source kind a plan request's source is journaled as.
pub(super) fn kind_of(source: &SourceReq) -> SourceKind {
    match class_of(source) {
        SourceClass::Bundled => SourceKind::Bundled,
        SourceClass::Registry => SourceKind::Registry,
        SourceClass::Dev => SourceKind::Dev,
    }
}

/// The class a `validateManifest` caller names (`None`: a registry's); `Err` for an unknown name.
pub(super) fn parse_class(name: Option<&str>) -> Result<SourceClass, String> {
    match name {
        None => Ok(SourceClass::Registry),
        Some(n) => fin_plugin_api::provenance::parse(n).ok_or_else(|| n.to_string()),
    }
}

/// The diagnostics name of a source (`plugin.lifecycle`'s `source`).
pub(super) fn source_name(kind: SourceKind) -> PluginSourceName {
    match kind {
        SourceKind::Bundled => PluginSourceName::Bundled,
        SourceKind::Registry => PluginSourceName::Registry,
        SourceKind::Dev => PluginSourceName::Dev,
    }
}
