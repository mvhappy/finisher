//! Media contributions (plan 8H Task 2), each checked only where the host consumes its kind:
//! - shader entries (`effects`, `transitions`, `generators`): the bare kind minted strict
//!   (`kind_name_strict`, `kindName`), not reserved at the lowest host the pack admits
//!   (`reservedEffectKind`, `reservedTransitionKind`), once among the pack's shader kinds
//!   (`duplicateKind`: pinned specs are keyed by the qualified kind alone), `stageAbi: 1`
//!   (`stageAbi`), its parameters against the pack subset (`paramName`, `duplicateParam`,
//!   `paramType`, `paramBounds`, `paramDefault`; plan 8H Decision 2), its asset inputs
//!   (`assetInput`: at most 4, each a distinct `assetRef` parameter), and a transition's every
//!   pass `same` (`stagePasses`); then stage ABI 1 (plan 8H Task 3, [`crate::stage_abi`]): its
//!   WGSL through `naga` (`stageSource`, `stageBinding`, with the file's line and column), its
//!   passes (`stagePasses`), uniform block (`stageUniform`), textures (`stageTextures`) and an
//!   effect's pad (`stageBounds`);
//! - `luts`: a content name once per pack (`lutName`, `duplicateLut`) and the `.cube` file through
//!   [`ContentChecks::lut_cube`](super::ContentChecks::lut_cube) (`lut`).
//!
//! A missing or unsafe file is the `files` rule's; one that is in the package but cannot be read
//! is `fileUnreadable` here (a WGSL file, a texture, a LUT), never a silent pass.

use std::collections::BTreeSet;

use fin_core::model::kind_name_strict;

use super::{Host, Invalid, PackageFiles};
use crate::contribution::ContributionKind;
use crate::effect_kinds::{reserved_by, transition_reserved_by};
use crate::manifest::Manifest;
use crate::manifest::media::{PassSize, ShaderEntry, qualified_kind};
use crate::stage_abi::{FileRead, STAGE_ABI, StageProblem, StageRole, check_entry};

/// The most asset inputs a shader entry declares (pl §10.4 point 3).
pub const MAX_ASSET_INPUTS: usize = 4;

/// Without a host ([`super::check_manifest`]) the manifest's own fields only: no stage ABI check
/// (it reads the WGSL and textures) and no LUT file.
pub(super) fn check(m: &Manifest, host: Option<Host>, out: &mut Vec<Invalid>) {
    let eaten = super::eaten(host);
    let mut kinds = BTreeSet::new();
    for (key, i, e) in m.contributes.media.shaders() {
        if eaten.contains(&key) {
            let before = out.len();
            shader(m, key, i, e, &mut kinds, out);
            if let Some(h) = host
                && out.len() == before
            {
                stage(m, h.files, key, i, e, out);
            }
        }
    }
    if eaten.contains(&ContributionKind::Luts) {
        luts(m, host, out);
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

/// Stage ABI 1's rules for an entry whose manifest fields passed; a missing file is the files
/// rule's.
fn stage(
    m: &Manifest,
    files: &dyn PackageFiles,
    key: ContributionKind,
    i: usize,
    e: &dyn ShaderEntry,
    out: &mut Vec<Invalid>,
) {
    let at = format!("/contributes/{}/{i}", key.key());
    let (role, bounds) = match key {
        ContributionKind::Effects => (
            StageRole::Effect,
            m.contributes
                .media
                .effects
                .as_ref()
                .and_then(|v| v[i].bounds.as_ref()),
        ),
        ContributionKind::Transitions => (StageRole::Transition, None),
        _ => (StageRole::Generator, None),
    };
    let file = e.wgsl().to_string();
    let bytes = match read(files, &file) {
        FileRead::Missing => return,
        FileRead::Unreadable => {
            out.push(unreadable(&format!("{at}/wgsl"), &file));
            return;
        }
        FileRead::Bytes(b) => b,
    };
    let Ok(source) = String::from_utf8(bytes) else {
        out.push(
            Invalid::manifest(
                &format!("{at}/wgsl"),
                "stageSource",
                format!("{file}: not UTF-8"),
            )
            .with("file", file),
        );
        return;
    };
    if let Err(problems) = check_entry(role, e, bounds, &|path| read(files, path), &source) {
        out.extend(
            problems
                .into_iter()
                .map(|p| stage_invalid(&at, &file, e, p)),
        );
    }
}

/// `files`' bytes of `path`, telling a missing file from one that cannot be read.
fn read(files: &dyn PackageFiles, path: &str) -> FileRead {
    match files.read(path) {
        Some(b) => FileRead::Bytes(b),
        None if files.exists(path) => FileRead::Unreadable,
        None => FileRead::Missing,
    }
}

/// `fileUnreadable`: `file` is in the package, but its bytes could not be read.
fn unreadable(path: &str, file: &str) -> Invalid {
    Invalid::manifest(
        path,
        "fileUnreadable",
        format!("{file} is in the package but cannot be read"),
    )
    .with("file", file)
}

fn stage_invalid(at: &str, file: &str, e: &dyn ShaderEntry, p: StageProblem) -> Invalid {
    let path = format!("{at}{}", p.pointer);
    let message = if p.pointer == "/wgsl" {
        format!(
            "{file}:{}",
            if p.line.is_some() {
                p.message.clone()
            } else {
                format!(" {}", p.message)
            }
        )
    } else {
        p.message.clone()
    };
    let mut inv = Invalid::manifest(&path, p.reason, message).with("kind", e.kind());
    let texture = p
        .pointer
        .strip_prefix("/textures/")
        .and_then(|r| r.strip_suffix("/file"))
        .and_then(|i| i.parse::<usize>().ok())
        .and_then(|i| e.textures().get(i));
    if p.pointer == "/wgsl" {
        inv = inv.with("file", file);
    } else if let Some(t) = texture {
        inv = inv.with("file", t.file.clone());
    }
    if let (Some(line), Some(column)) = (p.line, p.column) {
        inv = inv.with("line", line).with("column", column);
    }
    if let Some(entry) = p.entry {
        inv = inv.with("entry", entry);
    }
    inv
}

fn params(m: &Manifest, at: &str, e: &dyn ShaderEntry, out: &mut Vec<Invalid>) {
    let qualified = qualified_kind(&m.id, e.kind());
    let mut names = BTreeSet::new();
    for (j, p) in e.params().iter().enumerate() {
        let path = format!("{at}/params/{j}");
        if let Err(why) = p.to_spec(&qualified, e.role()) {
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

fn luts(m: &Manifest, host: Option<Host>, out: &mut Vec<Invalid>) {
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
        let Some(Host { files, ctx }) = host else {
            continue;
        };
        let bytes = match read(files, &l.file) {
            FileRead::Missing => continue,
            FileRead::Unreadable => {
                out.push(unreadable(&format!("{at}/file"), &l.file));
                continue;
            }
            FileRead::Bytes(b) => b,
        };
        if let Err(why) = ctx.content_checks.lut_cube(&bytes) {
            out.push(
                Invalid::manifest(&format!("{at}/file"), "lut", format!("{}: {why}", l.file))
                    .with("file", l.file.clone()),
            );
        }
    }
}
