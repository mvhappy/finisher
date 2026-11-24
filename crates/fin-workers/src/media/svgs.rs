//! SVG image layers' rasters for `media.look` (6D Decision 13, Task 14). **A look draws an SVG
//! only with a passing `media.svgCheck` of the same bytes** (owner decision 2026-11-15): the host
//! lists the passing checks of the manifest's SVG assets in `in/svg-checks.json`
//! (`fin_media::jobs::SvgChecks`), and an asset whose fingerprint is not listed, or whose bytes'
//! BLAKE3 is not the checked one, is skipped `LAYER_UNAVAILABLE {reason: svgUnchecked}`
//! (retryable unless the listed check is of other bytes: the host starts the check). The check
//! ran [`prepare`] and [`draw`], the same functions, on the same bytes with the same faces (see
//! Fonts) at the largest raster any look can ask for, in a single-use worker that exited; usvg
//! and resvg are deterministic over their inputs, so this conversion recurses no deeper, and
//! allocates no more than that one did, and a raster here is never larger on either axis than the
//! checked one (it is clamped to it).
//!
//! The manifest's file is opened by the no-follow opener (checked against its recorded size and
//! mtime: a changed file is `ORIGINALS_MISSING {reason: changed}`), **sanitised again** by the
//! one pre-pass with the text bound of the faces (`fin_graphics::svg::sanitise_for`: defence in
//! depth, and #130's bound before shaping), converted by `fin-graphics::svg` with those faces
//! only, and rasterised at the ladder size of its effective scale (`fit` base box × transform
//! scale × `out / timeline`; Decision 3). Rasters are cached by (checked BLAKE3, raster size,
//! faces) in [`State`], a faced one reused only while its faces are all still pinned and their
//! bytes here, as a cold conversion finds them (#130 re-review, R3: a stat of each face's file,
//! its bytes kept by `fonts.rs` while it is unchanged), a faceless one (drawn while one of them
//! was not) only while one of them still is not (#584: so a layer missing a face is no new
//! conversion every frame); the parsed tree is not (Decision 14: parsing is cheap, the raster is
//! what is kept).
//!
//! **Fonts** (#275). The frame context carries the project's pins (`Ctx::project`) and the
//! bytes of its font files (`Ctx::fonts`, the worker's font cache and the manifest's font
//! assets, as captions read them). Text is converted with the faces the listed check converted
//! with (`SvgChecked::faces`), all of them pinned by the project and with their bytes there, or
//! with none: never a system, a fallback or an unpinned face, never a face the check did not
//! bound, and never some of the check's faces without the rest. What the drawn layer
//! leaves out is reported as its part skips ([`notes`], through `PictureProvider::notes`):
//! families no pin names (or generic ones) as `FONT_UNPINNED {families}`, and pinned families
//! none of whose faces the text was converted with as `LAYER_UNAVAILABLE {reason: svgUnchecked,
//! families}`: `why: facesRefused` (not retryable; `cause`, `causeReason`) when the host keeps a
//! refusal of a check with one of their faces (`SvgChecked::faces_refused`), `why: faceMissing`
//! (not retryable) when none of their pinned faces has bytes here (the host starts no check
//! without them), else `why: otherFaces` (retryable: the faced check is still to come). The look
//! converts with exactly the faces its check bounded and shaped with or with none: when one of
//! them has no bytes here, the text draws nothing and its pinned families are `faceMissing`;
//! when one of them is no longer pinned (all with bytes here), they are `otherFaces` (#584: the
//! host checks the faces the snapshot pins).

use std::io::Read;

use fin_compositor::{LayerIssue, Picture, RgbaColour, RgbaPicture, base_box};
use fin_core::eval::Layer;
use fin_core::{CoreError, FontPin, Project};
use fin_graphics::svg::{Faces, SvgFacts};
use fin_media::Size;
use fin_media::jobs::{ManifestAsset, SvgFace, SvgFacesRefused};
use fin_text::FontBytes;
use serde_json::json;

use super::open_cache::{missing, open_original_in};
use super::pictures::Ctx;

/// The most raster bytes kept (least recently used out first; the newest always stays).
const CACHE_BYTES: usize = 256 * 1024 * 1024;
/// The largest SVG file read (as the probe's whole-file limit).
pub(super) const READ_LIMIT: u64 = 256 * 1024 * 1024;
/// Intrinsic sizes kept, by the checked bytes' BLAKE3.
const SIZES_KEPT: usize = 256;

/// One cached raster.
struct Raster {
    /// The checked bytes' BLAKE3.
    blake3: String,
    size: Size,
    /// The faces named for it (the check's) and those its text was converted with
    /// (`Faces::loaded`: none when one of them was unpinned or its bytes were not here).
    named: Vec<SvgFace>,
    /// Whether every face named was pinned with its bytes here when it was drawn: it is reused
    /// only while that still holds as it did (a faced raster while its faces are there, a
    /// faceless one while one is not, so a face whose bytes arrive later is drawn).
    here: bool,
    faces: Vec<(String, u32)>,
    /// The font families its text asked for (`svgFonts`).
    families: Vec<String>,
    rgba: Vec<u8>,
}

/// What this source keeps between frames and jobs: each SVG's intrinsic size by its checked
/// bytes' BLAKE3 (so the raster size is known before any parse) and its rasters, most recently
/// used first.
#[derive(Default)]
pub(crate) struct State {
    intrinsic: Vec<(String, Size)>,
    rasters: Vec<Raster>,
    /// The part skips of the last picture given, by its layer's item ([`notes`]).
    notes: Option<(String, Vec<LayerIssue>)>,
    /// How many times [`look_faces`] made the faces to convert with (tests: a warm hit makes none).
    #[cfg(test)]
    faces_made: usize,
}

fn issue(e: CoreError) -> LayerIssue {
    LayerIssue {
        code: e.code.to_string(),
        details: e.details,
    }
}

/// The asset's bytes, read through the no-follow opener.
fn read(asset: &ManifestAsset, ctx: &Ctx<'_>) -> Result<Vec<u8>, LayerIssue> {
    let o = asset
        .original
        .as_ref()
        .ok_or_else(|| missing(&asset.asset, "missing", None))?;
    if o.size > READ_LIMIT {
        return Err(LayerIssue {
            code: "MEDIA_LIMIT".into(),
            details: json!({ "limit": "svgBytes", "value": o.size }),
        });
    }
    let f = open_original_in(o, ctx.confine)
        .map_err(|r| missing(&asset.asset, r.reason, Some(&r.message)))?;
    let mut bytes = Vec::new();
    f.take(READ_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| missing(&asset.asset, "io", Some(&e.to_string())))?;
    Ok(bytes)
}

/// **The one pre-pass** of an SVG with the faces it is converted with, used by `media.svgCheck`
/// and by the look: its facts, or `SVG_UNSAFE`/`SVG_INVALID` (text whose layout with `faces`
/// would take more than `MAX_TEXT_MEMORY` included, before anything is shaped: #130).
pub(super) fn prepare(bytes: &[u8], faces: &Faces) -> Result<SvgFacts, CoreError> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        CoreError::new(
            "SVG_INVALID",
            "the SVG cannot be read: the SVG is not UTF-8",
        )
        .with_details(json!({ "reason": "the SVG is not UTF-8" }))
    })?;
    fin_graphics::svg::sanitise_for(text, faces)
}

/// The faces `named` (sorted) whose bytes `fonts` has: what the check and the look convert with.
pub(super) fn faces_of(fonts: &dyn FontBytes, named: &[SvgFace]) -> Faces {
    Faces::of(fonts, named.iter().map(|f| (f.sha256.as_str(), f.face)))
}

/// What a look converts with: exactly the faces `named` (the check's), or none when any of them
/// is not pinned by `project` or has no bytes here (#130 review, 3, and re-review, R2: the rest
/// alone would select and substitute faces as the check, which bounded and shaped with all of
/// them, never did; the text then draws nothing, as the faceless pass of the same bytes, which
/// the check passed first).
fn look_faces(fonts: &dyn FontBytes, named: &[SvgFace], project: &Project) -> Faces {
    if !all_pinned(named, project) {
        return Faces::none();
    }
    let faces = faces_of(fonts, named);
    if faces.loaded().len() == named.len() {
        faces
    } else {
        Faces::none()
    }
}

/// Whether `project` pins every face of `named`.
fn all_pinned(named: &[SvgFace], project: &Project) -> bool {
    let pins = &project.fonts.pins;
    named.iter().all(|f| {
        pins.values()
            .any(|p| p.sha256 == f.sha256 && p.face == f.face)
    })
}

/// **The one conversion and raster** of an SVG, after [`prepare`] ran on the same bytes with
/// the same `faces` in this worker, used by `media.svgCheck` and by the look:
/// `fin_graphics::svg::convert_with` those faces, then `raster` at `size`, both on the
/// conversion's 16 MiB thread (usvg converts and resvg renders recursively). Answers the raster
/// and the font families usvg asked for. A panic is `SVG_INVALID`.
pub(super) fn draw(
    bytes: &[u8],
    size: Size,
    faces: &Faces,
) -> Result<(Vec<u8>, Vec<String>), CoreError> {
    fin_graphics::svg::on_convert_stack(|| {
        let c = fin_graphics::svg::convert_with(bytes, faces)?;
        let rgba = fin_graphics::svg::raster(&c.tree, size)?;
        Ok((rgba, c.fonts))
    })
    .unwrap_or_else(|| {
        let reason = "the SVG could not be converted (usvg or resvg failed)";
        Err(
            CoreError::new("SVG_INVALID", format!("the SVG cannot be read: {reason}"))
                .with_details(json!({ "reason": reason })),
        )
    })
}

/// `LAYER_UNAVAILABLE {reason: svgUnchecked}`: no passing `media.svgCheck` of these bytes.
/// `noVerdict` (none listed for the fingerprint) is retryable: the host starts a check for a look
/// that met one. `otherBytes` (the file is not the bytes a listed pass checked) is not: the host
/// lists that pass until the asset's fingerprint changes (plan 6D Decision 29), so a retry meets
/// the same skip, as a template's does (`lotties.rs`).
fn unchecked(asset: &str, why: &str) -> LayerIssue {
    let retryable = why == "noVerdict";
    LayerIssue {
        code: "LAYER_UNAVAILABLE".into(),
        details: json!({ "reason": "svgUnchecked", "asset": asset, "why": why, "retryable": retryable }),
    }
}

/// The scale an SVG of `intrinsic` size is drawn at in the output: its base box over its
/// intrinsic size, times the larger transform scale, times the larger `out / timeline` ratio.
fn effective_scale(intrinsic: Size, l: &Layer, ctx: &Ctx<'_>) -> f64 {
    let fit = base_box(intrinsic, ctx.frame, l.fit).width / f64::from(intrinsic.width.max(1));
    let [sx, sy] = l.transform.scale;
    let out = (f64::from(ctx.out.width) / f64::from(ctx.frame.width.max(1)))
        .max(f64::from(ctx.out.height) / f64::from(ctx.frame.height.max(1)));
    fit * sx.abs().max(sy.abs()) * out
}

/// The asset's bytes when they are the checked ones (`otherBytes` otherwise).
fn read_checked(
    asset: &ManifestAsset,
    ctx: &Ctx<'_>,
    blake3: &str,
    name: &str,
) -> Result<Vec<u8>, LayerIssue> {
    let bytes = read(asset, ctx)?;
    if blake3::hash(&bytes).to_hex().as_str() != blake3 {
        return Err(unchecked(name, "otherBytes"));
    }
    Ok(bytes)
}

/// The faces `checked` (a check's), sorted: all of them, pinned or not (a look converts with
/// exactly these or none: [`look_faces`]).
fn checked_faces(checked: &[SvgFace]) -> Vec<SvgFace> {
    let mut named = checked.to_vec();
    named.sort();
    named.dedup();
    named
}

/// Why a pinned family's text was not drawn (module docs, Fonts).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Undrawn {
    FacesRefused,
    FaceMissing,
    OtherFaces,
}

/// What a drawn SVG's text left out (its part skips): the families no pin names (generic ones
/// always) as `FONT_UNPINNED {families}`, and the pinned ones none of whose pinned faces it was
/// converted with (`loaded`) as `LAYER_UNAVAILABLE {reason: svgUnchecked, why}`, one per `why`
/// ([`Undrawn`]: `refused` the listed check's kept refusal of faces, `dropped` the faces named
/// for it but not converted with because one of them had no bytes, `fonts` the bytes here).
fn text_issues(
    asset: &str,
    families: &[String],
    loaded: &[(String, u32)],
    project: &Project,
    refused: Option<&SvgFacesRefused>,
    dropped: &[SvgFace],
    fonts: &dyn FontBytes,
) -> Vec<LayerIssue> {
    let pins: Vec<FontPin> = project.fonts.pins.values().cloned().collect();
    let unpinned = fin_graphics::svg::unpinned(families, &pins);
    let undrawn: Vec<&String> = families
        .iter()
        .filter(|f| !unpinned.contains(f))
        .filter(|f| {
            !pins.iter().any(|p| {
                p.family == **f && loaded.iter().any(|(s, i)| *s == p.sha256 && *i == p.face)
            })
        })
        .collect();
    let why = |family: &str| {
        let mut of = pins.iter().filter(|p| p.family == family);
        let named = |p: &FontPin| {
            refused.is_some_and(|r| {
                r.faces
                    .iter()
                    .any(|f| f.sha256 == p.sha256 && f.face == p.face)
            })
        };
        let was_dropped = |p: &FontPin| {
            dropped
                .iter()
                .any(|f| f.sha256 == p.sha256 && f.face == p.face)
        };
        if of.clone().any(named) {
            Undrawn::FacesRefused
        } else if of.clone().any(was_dropped) || of.all(|p| fonts.get(&p.sha256).is_none()) {
            Undrawn::FaceMissing
        } else {
            Undrawn::OtherFaces
        }
    };
    let undrawn: Vec<(&String, Undrawn)> = undrawn.into_iter().map(|f| (f, why(f))).collect();
    let mut out = Vec::new();
    if !unpinned.is_empty() {
        out.push(LayerIssue {
            code: "FONT_UNPINNED".into(),
            details: json!({ "asset": asset, "families": unpinned }),
        });
    }
    for kind in [
        Undrawn::FacesRefused,
        Undrawn::FaceMissing,
        Undrawn::OtherFaces,
    ] {
        let families: Vec<&String> = undrawn
            .iter()
            .filter(|(_, w)| *w == kind)
            .map(|(f, _)| *f)
            .collect();
        if families.is_empty() {
            continue;
        }
        let why = match kind {
            Undrawn::FacesRefused => "facesRefused",
            Undrawn::FaceMissing => "faceMissing",
            Undrawn::OtherFaces => "otherFaces",
        };
        let mut details = json!({
            "reason": "svgUnchecked", "why": why, "asset": asset,
            "families": families, "retryable": kind == Undrawn::OtherFaces,
        });
        if let (Undrawn::FacesRefused, Some(r)) = (kind, refused) {
            details["cause"] = json!(r.code);
            if let Some(reason) = &r.reason {
                details["causeReason"] = json!(reason);
            }
        }
        out.push(LayerIssue {
            code: "LAYER_UNAVAILABLE".into(),
            details,
        });
    }
    out
}

/// The part skips of the picture `picture` last gave `l` (once: they are taken).
pub(super) fn notes(s: &mut State, l: &Layer) -> Vec<LayerIssue> {
    match s.notes.take() {
        Some((item, notes)) if item == l.item => notes,
        other => {
            s.notes = other;
            Vec::new()
        }
    }
}

pub(super) fn picture<'a>(
    s: &'a mut State,
    ctx: &Ctx<'_>,
    l: &Layer,
) -> Result<Picture<'a>, LayerIssue> {
    s.notes = None;
    let src = l
        .source
        .as_ref()
        .ok_or_else(|| missing(&l.item, "noSource", None))?;
    let asset = ctx
        .manifest
        .asset(&src.asset)
        .ok_or_else(|| missing(&src.asset, "notInManifest", None))?;
    let fp = asset.fingerprint.as_str();
    let check = ctx
        .svg_checks
        .of(fp)
        .ok_or_else(|| unchecked(&src.asset, "noVerdict"))?;
    // The faces: the check's, all of them or none (their bytes are read only to draw).
    let named = checked_faces(&check.faces);
    // Both caches are keyed by the checked bytes' BLAKE3, so whatever they hold was drawn from
    // the bytes this job's check names.
    let key = check.blake3.as_str();
    // What this frame converts with, as a cold conversion finds it ([`look_faces`]), made only
    // when something is converted.
    let mut faces: Option<Faces> = None;
    // The intrinsic size: kept, else from this read's pre-pass (with the faces: the raster is
    // drawn from the same read).
    let mut read_now: Option<Vec<u8>> = None;
    let intrinsic = match s.intrinsic.iter().find(|(k, _)| k == key) {
        Some(&(_, size)) => size,
        None => {
            let bytes = read_checked(asset, ctx, key, &src.asset)?;
            #[cfg(test)]
            {
                s.faces_made += 1;
            }
            let f = faces.insert(look_faces(ctx.fonts.bytes(), &named, ctx.project));
            let size = prepare(&bytes, f).map_err(issue)?.size;
            if s.intrinsic.len() == SIZES_KEPT {
                s.intrinsic.remove(0);
            }
            s.intrinsic.push((key.to_string(), size));
            read_now = Some(bytes);
            size
        }
    };
    // Never larger than the checked raster on either axis.
    let size = fin_graphics::svg::raster_size(intrinsic, effective_scale(intrinsic, l, ctx));
    let size = Size::new(
        size.width.min(check.raster.width),
        size.height.min(check.raster.height),
    );
    // A cached raster of these bytes and size, drawn with every face named, while all of them
    // are still pinned and their bytes here (#130 re-review, R3: a font file removed or replaced
    // between jobs or frames is drawn no more). Their bytes are the ones it was drawn with (the
    // same SHA-256), so a conversion now would load the same faces; the font sources give kept
    // bytes after a stat of their file (`fonts.rs`), so a hit reads and parses no font. A
    // faceless one while one of them is still unpinned or without bytes (#584): a conversion now
    // would load none.
    let pinned = all_pinned(&named, ctx.project);
    let here = pinned
        && named
            .iter()
            .all(|f| ctx.fonts.bytes().get(&f.sha256).is_some());
    let cached = s
        .rasters
        .iter()
        .position(|r| r.blake3 == key && r.size == size && r.named == named && r.here == here);
    let raster = match cached {
        Some(i) => s.rasters.remove(i),
        None => {
            let faces = faces.unwrap_or_else(|| {
                #[cfg(test)]
                {
                    s.faces_made += 1;
                }
                look_faces(ctx.fonts.bytes(), &named, ctx.project)
            });
            let bytes = match read_now {
                Some(read) => read,
                None => {
                    let b = read_checked(asset, ctx, key, &src.asset)?;
                    prepare(&b, &faces).map_err(issue)?;
                    b
                }
            };
            let (rgba, families) = draw(&bytes, size, &faces).map_err(issue)?;
            Raster {
                blake3: key.to_string(),
                size,
                faces: faces.loaded().to_vec(),
                // What it was drawn with, not the sources a moment before (#584 review): a face
                // gone, replaced or unreadable between the two makes a faceless raster.
                here: faces.loaded().len() == named.len(),
                named,
                families,
                rgba,
            }
        }
    };
    let notes = text_issues(
        &src.asset,
        &raster.families,
        &raster.faces,
        ctx.project,
        check.faces_refused.as_ref(),
        // Dropped for a face without bytes (`faceMissing`); for an unpinned one, the families
        // are as the faces the snapshot pins find them (#584).
        if raster.faces.len() == raster.named.len() || !pinned {
            &[][..]
        } else {
            &raster.named[..]
        },
        ctx.fonts.bytes(),
    );
    s.notes = Some((l.item.clone(), notes));
    s.rasters.insert(0, raster);
    let mut kept = 0;
    s.rasters.retain(|r| {
        let first = kept == 0;
        kept += r.rgba.len();
        first || kept <= CACHE_BYTES
    });
    let r = &s.rasters[0];
    Ok(Picture::Rgba(RgbaPicture {
        size: r.size,
        data: &r.rgba,
        colour: RgbaColour::Rec709Encoded,
        display: intrinsic,
    }))
}

#[cfg(test)]
#[path = "svgs_tests.rs"]
mod tests;
