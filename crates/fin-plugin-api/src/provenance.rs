//! Where a plugin came from, asked in one place (plugins-first-class §2.3, §2.4 gate 3).
//!
//! A plugin's source may change how much the host trusts it and nothing else; the closed table of
//! §2.3 lists every difference. Rust host code outside this module never matches on
//! [`SourceClass`] (or another source enum) and never reads a publisher scope: it calls the
//! function named for the §2.3 row the question belongs to (`scripts/check-private-door.mjs`
//! refuses anything else). `fin-registry` and `fin-node` convert their own source enums to
//! [`SourceClass`] in one `provenance.rs` each and call these.

use crate::manifest::{LOCAL_USER_PACK, PluginId};
use crate::validate::SourceClass;

/// §2.3 "Publisher scopes": why `id` may not come from `source`, if it may not (the reserved
/// scopes are a bundled plugin's only, except `@local`; `@local` is the `local` source's two
/// packs only, and that source admits nothing else; `@dev` is developer mode's only).
pub fn scope_refusal(id: &PluginId, source: SourceClass) -> Option<ScopeRefusal> {
    if source == SourceClass::Local {
        return match (id.is_local_pack(), id.is_local()) {
            (true, _) => None,
            (false, true) => Some(ScopeRefusal::LocalScope),
            (false, false) => Some(ScopeRefusal::LocalPackId),
        };
    }
    if id.is_local() && source == SourceClass::Bundled {
        return Some(ScopeRefusal::LocalReserved);
    }
    if id.is_local() {
        return Some(ScopeRefusal::LocalScope);
    }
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
    /// A reserved publisher (`@finisher`, `@fin`, `@official`, `@system`) outside a bundled
    /// source.
    Reserved,
    /// `@local` other than the `local` source's two packs (reported as `reservedPublisher`).
    LocalScope,
    /// `@dev` outside developer mode.
    Dev,
    /// `@local` from a bundled source: the scope is a person's own (8I).
    LocalReserved,
    /// A `local` source whose id is neither `@local/user` nor `@local/server`.
    LocalPackId,
}

/// §2.3 "What it is": whether `source` admits content plugins only (the `local` packs).
pub fn content_only(source: SourceClass) -> bool {
    source == SourceClass::Local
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

/// §2.3 "Licence refusals": whether a codec backend whose licence is held to the copyleft rules
/// (`licence::codec_needs_copyleft_rules`) may come from `source` (pl §10.1, plan 8H Task 27):
/// only from a registry, where the plan asks for the copyleft acknowledgement and refuses a
/// registry the owner did not add (`fin-registry`); never bundled (no one to acknowledge it),
/// developer mode or local.
pub fn copyleft_codec_admitted(source: SourceClass) -> bool {
    source == SourceClass::Registry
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

/// §2.3 "Key chords": whether the `ui.keybindings` of plugin `id` from `source` may rebind a
/// reserved chord. Only the person's own `@local/user` bindings may (fc §5.5); `@local/server`, every
/// keymap and every other source may not.
pub fn binds_reserved_chords(id: &PluginId, source: SourceClass) -> bool {
    source == SourceClass::Local && id.to_string() == LOCAL_USER_PACK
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
        // A local pack is content only and names no models; the strict answer stands for it.
        SourceClass::Bundled | SourceClass::Local => ModelOrigins::Listed,
        SourceClass::Registry | SourceClass::Dev => ModelOrigins::Any,
    }
}

/// §2.3 "What it is", for the wire and the logs: the source's name.
pub fn name(source: SourceClass) -> &'static str {
    match source {
        SourceClass::Bundled => "bundled",
        SourceClass::Registry => "registry",
        SourceClass::Dev => "dev",
        SourceClass::Local => "local",
    }
}

/// §2.3 "What it is": the class a wire name (`bundled | registry | dev | local`) names; `None` for any
/// other.
pub fn parse(name: &str) -> Option<SourceClass> {
    match name {
        "bundled" => Some(SourceClass::Bundled),
        "registry" => Some(SourceClass::Registry),
        "dev" => Some(SourceClass::Dev),
        "local" => Some(SourceClass::Local),
        _ => None,
    }
}
