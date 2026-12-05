//! Codec backends (pl §10.1; plan 8H Task 27, judge ruling 15).
//!
//! Checked whenever a manifest lists `codecBackends`, consumable or not, so a package is told
//! every problem at once; a host that does not consume the kind still refuses it by presence
//! (`content`). Every problem is `PLUGIN_MANIFEST_INVALID {path, reason, …}`:
//! - `contentCodecBackends`: a content pack lists backends (they are code);
//! - `codecBackendId`: not `[a-z][a-z0-9-]{0,31}`; `duplicateCodecBackend`: an id listed twice;
//! - `muxUnsupported`: a backend names `mux`, in any form (reserved, ruling 15);
//! - `codecBackendEmpty`: it decodes, encodes and demuxes nothing;
//! - `codecName`, `codecProfile`, `codecBitDepth`, `codecChroma`: a decode or encode entry's
//!   codec (`[a-z][A-Za-z0-9]{0,31}`), profile (1 to 64 visible characters), bit depths (at least
//!   one, each 1 to 16) or chroma (at least one);
//! - `codecContainer`: a demuxed container not `[a-z][a-z0-9]{0,15}`;
//! - `permissionMissing {needs: media:file}`: it demuxes (a per-job read grant of the source
//!   file) without `media:file`, a high permission;
//! - `seekCostMissing`: it decodes or demuxes with no `seekCost`;
//! - the backend's `licence`, classed by its worst term (`licence::classify_worst`):
//!   `licenceNonCommercial {license, class}` everywhere; `copyleftCodecSource {license, class}`
//!   for a copyleft or unknown one from any source but a registry
//!   (`provenance::copyleft_codec_admitted`); `licenceCopyleft` for a weak copyleft one in a
//!   bundled plugin (`provenance::strict_licences`, as the manifest's own licence).

use std::collections::BTreeSet;

use super::Invalid;
use super::ValidateCtx;
use crate::licence::{LicenceClass, classify_worst, codec_needs_copyleft_rules};
use crate::manifest::media::MAX_BIT_DEPTH;
use crate::manifest::{CodecBackendCaps, Manifest, PluginKind};
use crate::provenance;

fn id_ok(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 32
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn codec_ok(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 32
        && b[0].is_ascii_lowercase()
        && b.iter().all(u8::is_ascii_alphanumeric)
}

fn container_ok(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 16
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

fn profile_ok(s: &str) -> bool {
    (1..=64).contains(&s.chars().count()) && s.chars().all(|c| c.is_ascii_graphic())
}

pub(super) fn check(m: &Manifest, ctx: Option<&ValidateCtx>, out: &mut Vec<Invalid>) {
    let Some(backends) = &m.contributes.codec_backends else {
        return;
    };
    if m.kind == PluginKind::Content && !backends.is_empty() {
        out.push(Invalid::manifest(
            "/contributes/codecBackends",
            "contentCodecBackends",
            "a content pack has no codec backends",
        ));
    }
    let media_file = m.permissions.iter().any(|p| p.key() == "media:file");
    let mut ids = BTreeSet::new();
    for (i, b) in backends.iter().enumerate() {
        let base = format!("/contributes/codecBackends/{i}");
        if !id_ok(&b.id) {
            out.push(Invalid::manifest(
                &format!("{base}/id"),
                "codecBackendId",
                format!(
                    "{:?} is not a codec backend id [a-z][a-z0-9-]{{0,31}}",
                    b.id
                ),
            ));
        } else if !ids.insert(b.id.as_str()) {
            out.push(Invalid::manifest(
                &format!("{base}/id"),
                "duplicateCodecBackend",
                format!("codec backend {} is listed twice", b.id),
            ));
        }
        if b.mux.is_some() {
            out.push(Invalid::manifest(
                &format!("{base}/mux"),
                "muxUnsupported",
                format!(
                    "codec backend {}: mux is reserved; muxing is the host's (judge ruling 15)",
                    b.id
                ),
            ));
        }
        if b.decode.is_empty() && b.encode.is_empty() && b.demux.is_empty() {
            out.push(Invalid::manifest(
                &base,
                "codecBackendEmpty",
                format!(
                    "codec backend {} decodes, encodes and demuxes nothing",
                    b.id
                ),
            ));
        }
        for (dir, list) in [("decode", &b.decode), ("encode", &b.encode)] {
            for (j, c) in list.iter().enumerate() {
                caps(c, &format!("{base}/{dir}/{j}"), out);
            }
        }
        for (k, c) in b.demux.iter().enumerate() {
            if !container_ok(c) {
                out.push(Invalid::manifest(
                    &format!("{base}/demux/{k}"),
                    "codecContainer",
                    format!("{c:?} is not a container name [a-z][a-z0-9]{{0,15}}"),
                ));
            }
        }
        if !b.demux.is_empty() && !media_file {
            out.push(
                Invalid::manifest(
                    &format!("{base}/demux"),
                    "permissionMissing",
                    format!(
                        "codec backend {} demuxes, which needs the permission media:file",
                        b.id
                    ),
                )
                .with("needs", "media:file"),
            );
        }
        if b.seek_cost.is_none() && !(b.decode.is_empty() && b.demux.is_empty()) {
            out.push(Invalid::manifest(
                &format!("{base}/seekCost"),
                "seekCostMissing",
                format!(
                    "codec backend {} decodes or demuxes: declare its seekCost",
                    b.id
                ),
            ));
        }
        licence(&b.id, &b.licence, &format!("{base}/licence"), ctx, out);
    }
}

fn caps(c: &CodecBackendCaps, at: &str, out: &mut Vec<Invalid>) {
    if !codec_ok(&c.codec) {
        out.push(Invalid::manifest(
            &format!("{at}/codec"),
            "codecName",
            format!("{:?} is not a codec name [a-z][A-Za-z0-9]{{0,31}}", c.codec),
        ));
    }
    for (k, p) in c.profiles.iter().enumerate() {
        if !profile_ok(p) {
            out.push(Invalid::manifest(
                &format!("{at}/profiles/{k}"),
                "codecProfile",
                format!("{p:?} is not a profile name (1 to 64 visible ASCII characters)"),
            ));
        }
    }
    if c.bit_depths.is_empty() {
        out.push(Invalid::manifest(
            &format!("{at}/bitDepths"),
            "codecBitDepth",
            "declare at least one bit depth",
        ));
    }
    for (k, d) in c.bit_depths.iter().enumerate() {
        if !(1..=MAX_BIT_DEPTH).contains(d) {
            out.push(Invalid::manifest(
                &format!("{at}/bitDepths/{k}"),
                "codecBitDepth",
                format!("a bit depth is 1 to {MAX_BIT_DEPTH}, not {d}"),
            ));
        }
    }
    if c.chroma.is_empty() {
        out.push(Invalid::manifest(
            &format!("{at}/chroma"),
            "codecChroma",
            "declare at least one chroma format",
        ));
    }
}

/// Without a source ([`super::check_manifest`]) only what every source refuses: a
/// non-commercial licence.
fn licence(id: &str, spdx: &str, path: &str, ctx: Option<&ValidateCtx>, out: &mut Vec<Invalid>) {
    let class = classify_worst(spdx);
    let source = ctx.map(|c| c.source);
    let reason = if class == LicenceClass::NonCommercial {
        Some("licenceNonCommercial")
    } else if codec_needs_copyleft_rules(spdx)
        && source.is_some_and(|s| !provenance::copyleft_codec_admitted(s))
    {
        Some("copyleftCodecSource")
    } else if class == LicenceClass::WeakCopyleft && source.is_some_and(provenance::strict_licences)
    {
        Some("licenceCopyleft")
    } else {
        None
    };
    if let Some(reason) = reason {
        out.push(
            Invalid::manifest(
                path,
                reason,
                format!(
                    "codec backend {id}: licence {spdx:?} ({class:?}) is not accepted from here; \
                     a copyleft or unknown backend comes only from a registry the owner added, \
                     with the copyleft acknowledgement"
                ),
            )
            .with("license", spdx.to_string())
            .with(
                "class",
                serde_json::to_value(class).expect("a class serialises"),
            ),
        );
    }
}
