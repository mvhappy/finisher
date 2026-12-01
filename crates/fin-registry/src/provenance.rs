//! This crate's source vocabulary ([`SourceKind`]) as `fin-plugin-api`'s ([`SourceClass`]), and
//! the §2.3 rows asked of it (plugins-first-class §2.4 gate 3). It converts and calls
//! [`fin_plugin_api::provenance`]; it decides nothing itself.

use fin_plugin_api::SourceClass;
use fin_plugin_api::provenance;

use crate::plan::SourceKind;

/// `kind` as the validator's source class.
pub fn class(kind: SourceKind) -> SourceClass {
    match kind {
        SourceKind::Bundled => SourceClass::Bundled,
        SourceKind::Registry => SourceClass::Registry,
        SourceKind::Dev => SourceClass::Dev,
    }
}

/// §2.3 "`thirdPartyCode` warning" for a plugin from `kind`.
pub fn third_party_code(kind: SourceKind) -> bool {
    provenance::third_party_code(class(kind))
}

/// §2.3 "Installed and updated by": whether an update from `kind` comes from a registry.
pub fn registry_update(kind: SourceKind) -> bool {
    provenance::registry_update(class(kind))
}
