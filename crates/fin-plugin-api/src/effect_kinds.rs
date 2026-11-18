//! Which bare effect kinds a pack may not declare (spec 8 §10.4 as amended by audit PLUG-7).
//!
//! Built-in kinds are reserved by the host-API minor that added them, not as "every kind
//! `fin-core` has": a pack is checked against the names reserved at the lowest host its
//! `hostApi` admits, so a built-in added later never invalidates a pack that was valid when it
//! was signed or pinned (its kinds are qualified, `@pub/name:kind`, so they cannot collide).
//! Effect packs (`effects`, batch 8H) are not consumed yet; 8H's validation calls
//! [`reserved_by`]. A batch that adds a built-in kind to `fin-core` lists it here at the
//! minor it takes (the test `every_built_in_effect_kind_is_reserved` fails until it does).

use semver::{Version, VersionReq};

use crate::contribution::HOST_API;
use crate::validate::host_api::lowest_admitted_below;

/// `(minor, kind)`: host API `1.<minor>` is the first that reserves the built-in `kind`.
pub const RESERVED_EFFECT_KINDS: &[(u64, &str)] = &[
    (0, "colorAdjust"),
    (0, "lut"),
    (0, "blur"),
    (0, "eq"),
    (0, "compressor"),
    (0, "gate"),
    (0, "deEsser"),
];

/// The minor whose reservations bind a pack declaring `host_api`: that of the lowest 1.x host
/// the range admits, or this host's when it admits none up to this one.
fn binding_minor(host_api: &VersionReq) -> u64 {
    lowest_admitted_below(host_api, HOST_API.1 + 1).map_or(HOST_API.1, |v: Version| v.minor)
}

fn reserved_in(table: &[(u64, &'static str)], host_api: &VersionReq, kind: &str) -> bool {
    let minor = binding_minor(host_api);
    table.iter().any(|(m, k)| *m <= minor && *k == kind)
}

/// Whether a pack declaring `hostApi` `host_api` may not declare the bare effect `kind`
/// (`PLUGIN_MANIFEST_INVALID {reason: reservedEffectKind}` in 8H's validation).
pub fn reserved_by(host_api: &VersionReq, kind: &str) -> bool {
    reserved_in(RESERVED_EFFECT_KINDS, host_api, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(s: &str) -> VersionReq {
        s.parse().unwrap()
    }

    #[test]
    fn a_kind_reserved_later_does_not_bind_an_older_pack() {
        // As if host API 1.2 had added a built-in `glow`.
        let table = &[(0, "blur"), (2, "glow")];
        assert!(reserved_in(table, &req("^1.0"), "blur"));
        for older in ["^1.0", "^1.1", ">=1.1.4, <2"] {
            assert!(!reserved_in(table, &req(older), "glow"), "{older}");
        }
        for newer in ["^1.2", ">=1.3"] {
            assert!(reserved_in(table, &req(newer), "glow"), "{newer}");
        }
        assert!(!reserved_in(table, &req("^1.0"), "sparkle"));
    }

    #[test]
    fn a_range_above_this_host_is_bound_by_this_hosts_reservations() {
        let table = &[(0, "blur"), (HOST_API.1, "now")];
        let above = req(&format!("^1.{}", HOST_API.1 + 1));
        assert!(reserved_in(table, &above, "blur"));
        assert!(reserved_in(table, &above, "now"));
    }
}
