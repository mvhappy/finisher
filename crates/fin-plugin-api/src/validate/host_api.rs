//! The manifest's `hostApi` against the features it uses (audit PLUG-4): a range that admits a
//! 1.x host older than the highest minor in [`FEATURES`] the manifest uses is
//! `PLUGIN_MANIFEST_INVALID {reason: hostApiTooLow, needs, features, admits}`, so a pack never
//! reaches a registry claiming a host it would fail on.

use semver::{Version, VersionReq};

use super::{Invalid, PackageFiles};
use crate::contribution::{FEATURES, Feature};
use crate::manifest::Manifest;

/// Whether a format template file of `m` sets `video.encoder` (6E Task 32). A file that is
/// missing or not JSON is reported by `files` and `content`, not here.
fn template_sets_encoder(m: &Manifest, files: &dyn PackageFiles) -> bool {
    m.contributes
        .format_templates
        .iter()
        .flatten()
        .filter_map(|f| files.read(f))
        .filter_map(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .any(|v| v.pointer("/video/encoder").is_some())
}

/// The features of [`FEATURES`] `m` uses, with their minors.
fn used(m: &Manifest, files: &dyn PackageFiles) -> Vec<(u64, Feature)> {
    let kinds = m.contributes.kinds();
    FEATURES
        .iter()
        .copied()
        .filter(|(_, f)| match f {
            Feature::Kind(k) => kinds.contains(k),
            Feature::Field("hooks[].onTimeout") => m
                .contributes
                .hooks
                .iter()
                .flatten()
                .any(|h| h.on_timeout.is_some()),
            Feature::Field("formatTemplates[].video.encoder") => template_sets_encoder(m, files),
            Feature::Field(other) => unreachable!("no use test for feature {other}"),
        })
        .collect()
}

/// The lowest `1.x` host below `1.<below>` that `req` admits, if any. Patches probed: 0, the
/// largest, and each one a comparator of that minor names (and its neighbours), so exact,
/// tilde and bounded ranges are all caught.
pub(crate) fn lowest_admitted_below(req: &VersionReq, below: u64) -> Option<Version> {
    (0..below).find_map(|minor| {
        let mut patches = vec![0, u64::MAX];
        for c in &req.comparators {
            if c.major == 1 && c.minor == Some(minor) {
                let p = c.patch.unwrap_or(0);
                patches.extend([p.saturating_sub(1), p, p.saturating_add(1)]);
            }
        }
        patches.sort_unstable();
        patches
            .into_iter()
            .map(|p| Version::new(1, minor, p))
            .find(|v| req.matches(v))
    })
}

pub(super) fn check(m: &Manifest, files: &dyn PackageFiles, out: &mut Vec<Invalid>) {
    let used = used(m, files);
    let Some(needs) = used.iter().map(|(minor, _)| *minor).max() else {
        return;
    };
    let Some(admits) = lowest_admitted_below(&m.host_api, needs) else {
        return;
    };
    // What the lowest admitted host lacks.
    let features: Vec<&str> = used
        .iter()
        .filter(|(minor, _)| *minor > admits.minor)
        .map(|(_, f)| f.name())
        .collect();
    let needs = Version::new(1, needs, 0);
    out.push(
        Invalid::manifest(
            "/hostApi",
            "hostApiTooLow",
            format!(
                "hostApi {} admits host {admits}, which lacks {}; declare ^{}.{} or later",
                m.host_api,
                features.join(", "),
                needs.major,
                needs.minor
            ),
        )
        .with("needs", needs.to_string())
        .with("admits", admits.to_string())
        .with("features", features),
    );
}
