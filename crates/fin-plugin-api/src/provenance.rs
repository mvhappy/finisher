//! Where a plugin came from, asked in one place (plugins-first-class §2.3, §2.4 gate 3).
//!
//! A plugin's source may change how much the host trusts it and nothing else; the closed table of
//! §2.3 lists every difference. Rust host code outside this module never matches on
//! [`SourceClass`] (or another source enum) and never reads a publisher scope: it calls the
//! function named for the §2.3 row the question belongs to (`scripts/check-private-door.mjs`
//! refuses anything else). `fin-registry` and `fin-node` convert their own source enums to
//! [`SourceClass`] in one `provenance.rs` each and call these.

use crate::manifest::PluginId;
use crate::validate::SourceClass;

/// §2.3 "Publisher scopes": why `id` may not come from `source`, if it may not (the reserved
/// scopes are a bundled plugin's only, `@dev` is developer mode's only).
pub fn scope_refusal(id: &PluginId, source: SourceClass) -> Option<ScopeRefusal> {
    if id.is_reserved() && source != SourceClass::Bundled {
        return Some(ScopeRefusal::Reserved);
    }
    if id.is_dev() && source != SourceClass::Dev {
        return Some(ScopeRefusal::Dev);
    }
    None
}

/// Why a publisher scope is refused for a source ([`scope_refusal`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeRefusal {
    /// A reserved publisher (`@finisher`, `@fin`, `@official`, `@system`, `@local`) outside a
    /// bundled source.
    Reserved,
    /// `@dev` outside developer mode.
    Dev,
}

/// §2.3 "Publisher scopes": the class the publishing tools (`fin-plugin`, its conformance
/// harness, the registry editor) validate a package as: a package any registry may carry, so a
/// reserved or `@dev` publisher is refused there.
pub const fn publishable() -> SourceClass {
    SourceClass::Registry
}

/// §2.3 "Licence refusals": whether `source`'s licences are held to the bundled rules (`unknown`
/// and copyleft refused, a model's licence on the model licence list).
pub fn strict_licences(source: SourceClass) -> bool {
    source == SourceClass::Bundled
}

/// §2.3 "`thirdPartyCode` warning": whether installing code from `source` warns.
pub fn third_party_code(source: SourceClass) -> bool {
    source == SourceClass::Registry
}

/// §2.3 "Installed and updated by": whether an update from `source` comes from a registry (and so
/// opens the command names' re-pointing window, `fin-registry::plan::names`).
pub fn registry_update(source: SourceClass) -> bool {
    source == SourceClass::Registry
}

/// §2.3 "Model download origins": where a model of a plugin from `source` may be fetched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelOrigins {
    /// Only the hosts its manifest's model files name, and their CDN hosts.
    Listed,
    /// Any origin the egress policy admits.
    Any,
}

/// §2.3 "Model download origins" for `source`.
pub fn model_origins(source: SourceClass) -> ModelOrigins {
    match source {
        SourceClass::Bundled => ModelOrigins::Listed,
        SourceClass::Registry | SourceClass::Dev => ModelOrigins::Any,
    }
}

/// §2.3 "What it is", for the wire and the logs: the source's name.
pub fn name(source: SourceClass) -> &'static str {
    match source {
        SourceClass::Bundled => "bundled",
        SourceClass::Registry => "registry",
        SourceClass::Dev => "dev",
    }
}

/// §2.3 "What it is": the class a wire name (`bundled | registry | dev`) names; `None` for any
/// other.
pub fn parse(name: &str) -> Option<SourceClass> {
    match name {
        "bundled" => Some(SourceClass::Bundled),
        "registry" => Some(SourceClass::Registry),
        "dev" => Some(SourceClass::Dev),
        _ => None,
    }
}
