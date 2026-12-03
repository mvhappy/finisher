//! Media contributions (plan 8H Task 2), each checked only where the host consumes its kind:
//! - shader entries (`effects`, `transitions`, `generators`): the bare kind minted strict
//!   (`kind_name_strict`, `kindName`), not reserved at the lowest host the pack admits
//!   (`reservedEffectKind`, `reservedTransitionKind`), once among the pack's shader kinds
//!   (`duplicateKind`: pinned specs are keyed by the qualified kind alone), `stageAbi: 1`
//!   (`stageAbi`), its parameters against the pack subset (`paramName`, `duplicateParam`,
//!   `paramType`, `paramBounds`, `paramDefault`; plan 8H Decision 2), its asset inputs
//!   (`assetInput`: at most 4, each a distinct `assetRef` parameter), and a transition's every
//!   pass `same` (`stagePasses`);
//! - `luts`: a content name once per pack (`lutName`, `duplicateLut`) and the `.cube` file through
//!   [`ContentChecks::lut_cube`](super::ContentChecks::lut_cube) (`lut`).
//!
//! A missing or unsafe file is the `files` rule's.

use std::collections::BTreeSet;

use fin_core::model::kind_name_strict;

use super::{Invalid, PackageFiles, ValidateCtx};
use crate::contribution::{ContributionKind, consumable};
use crate::effect_kinds::{reserved_by, transition_reserved_by};
use crate::manifest::Manifest;
use crate::manifest::media::{PassSize, ShaderEntry, qualified_kind};
use crate::stage_abi::STAGE_ABI;

/// The most asset inputs a shader entry declares (pl §10.4 point 3).
pub const MAX_ASSET_INPUTS: usize = 4;

pub(super) fn check(
    m: &Manifest,
    files: &dyn PackageFiles,
    ctx: &ValidateCtx,
    out: &mut Vec<Invalid>,
) {
    let eaten = consumable(&ctx.features);
    let mut kinds = BTreeSet::new();
    for (key, i, e) in m.contributes.media.shaders() {
        if eaten.contains(&key) {
            shader(m, key, i, e, &mut kinds, out);
        }
    }
    if eaten.contains(&ContributionKind::Luts) {
        luts(m, files, ctx, out);
    }
}

fn shader(
    m: &Manifest,
    key: ContributionKind,
    i: usize,
    e: &dyn ShaderEntry,
    kinds: &mut BTreeSet<String>,
    out: &mut Vec<Invalid>,
) {
    let at = format!("/contributes/{}/{i}", key.key());
    let kind = e.kind();
    let requires = m.requires.as_deref().unwrap_or_default();
    let refuse = |reason: &str, message: String| {
        Invalid::manifest(&format!("{at}/kind"), reason, message).with("kind", kind)
    };
    if kind.contains(':') || !kind_name_strict(kind) {
        out.push(refuse(
            "kindName",
            format!("{kind:?} is not a bare kind: [a-z][A-Za-z0-9]{{0,63}}"),
        ));
    } else if key == ContributionKind::Effects && reserved_by(requires, kind) {
        out.push(refuse(
            "reservedEffectKind",
            format!("{kind} is a built-in effect kind"),
        ));
    } else if key == ContributionKind::Transitions && transition_reserved_by(requires, kind) {
        out.push(refuse(
            "reservedTransitionKind",
            format!("{kind} is a built-in transition kind"),
        ));
    } else if !kinds.insert(kind.to_string()) {
        out.push(refuse(
            "duplicateKind",
            format!("the pack declares kind {kind} twice"),
        ));
    }
    if e.stage_abi() != STAGE_ABI {
        out.push(
            Invalid::manifest(
                &format!("{at}/stageAbi"),
                "stageAbi",
                format!("stageAbi {} is not supported ({STAGE_ABI})", e.stage_abi()),
            )
            .with("kind", kind),
        );
    }
    params(m, &at, e, out);
    inputs(&at, e, out);
    if key == ContributionKind::Transitions {
        for (j, p) in e.passes().unwrap_or_default().iter().enumerate() {
            if p.size != PassSize::Same {
                out.push(
                    Invalid::manifest(
                        &format!("{at}/passes/{j}/size"),
                        "stagePasses",
                        format!(
                            "pass {}: every pass of a transition is `same` (frame-sized)",
                            p.entry
                        ),
                    )
                    .with("entry", p.entry.clone()),
                );
            }
        }
    }
}

fn params(m: &Manifest, at: &str, e: &dyn ShaderEntry, out: &mut Vec<Invalid>) {
    let qualified = qualified_kind(&m.id, e.kind());
    let mut names = BTreeSet::new();
    for (j, p) in e.params().iter().enumerate() {
        let path = format!("{at}/params/{j}");
        if let Err(why) = p.to_spec(&qualified) {
            out.push(
                Invalid::manifest(&path, why.reason, why.message).with("param", p.name.clone()),
            );
        } else if !names.insert(p.name.as_str()) {
            out.push(
                Invalid::manifest(
                    &path,
                    "duplicateParam",
                    format!("parameter {} is declared twice", p.name),
                )
                .with("param", p.name.clone()),
            );
        }
    }
}

fn inputs(at: &str, e: &dyn ShaderEntry, out: &mut Vec<Invalid>) {
    let list = e.inputs();
    if list.len() > MAX_ASSET_INPUTS {
        out.push(
            Invalid::manifest(
                &format!("{at}/inputs"),
                "assetInput",
                format!("{} asset inputs; at most {MAX_ASSET_INPUTS}", list.len()),
            )
            .with("count", list.len())
            .with("max", MAX_ASSET_INPUTS),
        );
        return;
    }
    let mut seen = BTreeSet::new();
    for (j, input) in list.iter().enumerate() {
        let asset = e
            .params()
            .iter()
            .any(|p| p.name == input.name && p.ty == "assetRef");
        let why = if !asset {
            Some(format!(
                "{} is not an assetRef parameter of this entry",
                input.name
            ))
        } else if !seen.insert(input.name.as_str()) {
            Some(format!("{} is an input twice", input.name))
        } else {
            None
        };
        if let Some(why) = why {
            out.push(
                Invalid::manifest(&format!("{at}/inputs/{j}"), "assetInput", why)
                    .with("param", input.name.clone()),
            );
        }
    }
}

fn luts(m: &Manifest, files: &dyn PackageFiles, ctx: &ValidateCtx, out: &mut Vec<Invalid>) {
    let mut names = BTreeSet::new();
    for (i, l) in m.contributes.media.luts.iter().flatten().enumerate() {
        let at = format!("/contributes/luts/{i}");
        if !crate::content_ref::is_content_name(&l.name) {
            out.push(
                Invalid::manifest(
                    &format!("{at}/name"),
                    "lutName",
                    format!("{:?} is not a LUT name: [a-z0-9][a-z0-9-]{{0,63}}", l.name),
                )
                .with("name", l.name.clone()),
            );
        } else if !names.insert(l.name.as_str()) {
            out.push(
                Invalid::manifest(
                    &format!("{at}/name"),
                    "duplicateLut",
                    format!("LUT {} is listed twice", l.name),
                )
                .with("name", l.name.clone()),
            );
        }
        let Some(bytes) = files.read(&l.file) else {
            continue;
        };
        if let Err(why) = ctx.content_checks.lut_cube(&bytes) {
            out.push(
                Invalid::manifest(&format!("{at}/file"), "lut", format!("{}: {why}", l.file))
                    .with("file", l.file.clone()),
            );
        }
    }
}
