//! `asset.add`: registers an asset of any kind under a placeholder-allocated id.
//!
//! Structural (value shapes, plan 4C Decision 25): each kind carries its own fields and no
//! other kind's ([`crate::ops::AssetAdd`]); a `media` or `lottieTemplate` asset has a positive
//! duration (clips need a source range to point into); a `matte` (schema 7) has a duration and
//! a video stream and nothing else; a font names its whole-file SHA-256
//! (64 lowercase hex), a size and at least one face; a LUT has an edge of at least 2; an
//! image or SVG is 1 to [`MAX_IMAGE_DIMENSION`] px a side; a `bin` exists. Policy: a `media` asset has a video or an audio stream.
//!
//! The file (schema 9, arch D40, [`check_file`]): the `location`'s structure
//! ([`AssetLocation::check`], `INVALID_OP {field, reason}`), from a client without the
//! `legacy` root and with an `fp2:` or `blake3:` fingerprint; a `contentHash` is `blake3:`
//! and 64 lowercase hex.

use serde_json::json;

use crate::error::CoreError;
use crate::ids::{IdAlloc, IdKind};
use crate::model::{
    Asset, AssetKind, AssetLocation, MAX_IMAGE_DIMENSION, Project, check_content_hash,
    check_fingerprint_from_client,
};
use crate::ops::util::{OpDiff, invalid_range, not_found, wrong_op};
use crate::ops::{AssetAdd, Bindings, Op};
use crate::rebase::Footprint;
use crate::time::Rational;
use crate::tx::{ChangeKind, Diff, EntityKind};

fn payload(op: &Op) -> Result<&AssetAdd, CoreError> {
    match op {
        Op::AssetAdd(a) => Ok(a),
        _ => Err(wrong_op(op)),
    }
}

pub(crate) fn kind_name(kind: AssetKind) -> &'static str {
    match kind {
        AssetKind::Media => "media",
        AssetKind::Image => "image",
        AssetKind::Svg => "svg",
        AssetKind::LottieTemplate => "lottieTemplate",
        AssetKind::Font => "font",
        AssetKind::Lut => "lut",
        AssetKind::Matte => "matte",
    }
}

fn shape(a: &AssetAdd, why: impl Into<String>, fix: &str) -> CoreError {
    CoreError::new("INVALID_OP", why.into())
        .with_details(json!({ "id": a.id, "kind": kind_name(a.kind) }))
        .with_fix(fix)
}

/// The fields `a` carries, by name.
pub(crate) fn present(a: &AssetAdd) -> Vec<&'static str> {
    [
        ("duration", a.duration.is_some()),
        ("video", a.video.is_some()),
        ("audio", a.audio.is_some()),
        ("image", a.image.is_some()),
        ("lottie", a.lottie.is_some()),
        ("font", a.font.is_some()),
        ("lut", a.lut.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, on)| on.then_some(name))
    .collect()
}

/// The probe fields a kind needs and the ones it allows, by name (in [`present`]'s order).
pub(crate) fn kind_fields(kind: AssetKind) -> (&'static [&'static str], &'static [&'static str]) {
    match kind {
        AssetKind::Media => (&["duration"], &["duration", "video", "audio"]),
        AssetKind::Image | AssetKind::Svg => (&["image"], &["image"]),
        AssetKind::LottieTemplate => (&["duration", "lottie"], &["duration", "lottie"]),
        AssetKind::Font => (&["font"], &["font"]),
        AssetKind::Lut => (&["lut"], &["lut"]),
        // A matte's audio is ignored at probe (plan 6D Decision 22): it carries none.
        AssetKind::Matte => (&["duration", "video"], &["duration", "video"]),
    }
}

/// Checks the op against `project`; on success the op can be applied.
pub(crate) fn validate(project: &Project, op: &Op, bindings: &Bindings) -> Result<(), CoreError> {
    let a = payload(op)?;
    check_file(
        &a.location,
        &a.fingerprint,
        a.content_hash.as_deref(),
        bindings,
    )?;
    check_probe(a)?;
    if let Some(bin) = &a.bin {
        let bin = bindings.resolve(bin)?;
        if !project.bins.contains_key(&bin) {
            return Err(not_found("bin", &bin));
        }
    }
    if bindings.policy() {
        check_streams(a)?;
    }
    bindings.check_new(project, &a.id, IdKind::Asset)
}

/// The file an `asset.add` or `asset.update` names (the module docs): structural, with the
/// client's rules (no `legacy` root, an `fp2:` or `blake3:` fingerprint) when it is not an
/// internal or replay apply, which accept a schema-8 file (`legacy`, `fp1:`). Neither is new
/// input in a merge or pick's re-run of an edit stored at schema 8 or earlier
/// ([`Bindings::schema8_files`]), which accepts one too; the rest of its policy holds.
pub(crate) fn check_file(
    location: &AssetLocation,
    fingerprint: &str,
    content_hash: Option<&str>,
    bindings: &Bindings,
) -> Result<(), CoreError> {
    if bindings.internal() || bindings.schema8_files() {
        location.check()?;
    } else {
        location.check_from_client()?;
        check_fingerprint_from_client(fingerprint)?;
    }
    content_hash.map_or(Ok(()), check_content_hash)
}

/// The value shapes of what probing found (the module docs), shared with `asset.update`: the
/// kind's fields, a positive duration, a font's digest and faces, a LUT's edge, an image's
/// size.
pub(crate) fn check_probe(a: &AssetAdd) -> Result<(), CoreError> {
    let (needs, allows) = kind_fields(a.kind);
    let kind = kind_name(a.kind);
    let has = present(a);
    if let Some(field) = has.iter().find(|f| !allows.contains(f)) {
        return Err(shape(
            a,
            format!("a {kind} asset carries no {field}"),
            "send only the fields of the asset's kind (probe the file again)",
        ));
    }
    if let Some(field) = needs.iter().find(|f| !has.contains(f)) {
        return Err(shape(
            a,
            format!("a {kind} asset needs {field}"),
            "probe the file again",
        ));
    }
    if let Some(d) = a.duration
        && !d.is_positive()
    {
        return Err(invalid_range(
            "asset duration must be positive",
            json!({ "duration": d }),
            "probe the file again; a media asset has a positive duration",
        ));
    }
    if let Some(f) = &a.font {
        let hex = f.sha256.len() == 64
            && f.sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !hex || f.size == 0 || f.faces.is_empty() {
            return Err(shape(
                a,
                "a font asset needs its whole-file sha256 (64 lowercase hex), its size and a face",
                "probe the font file again",
            ));
        }
    }
    if let Some(l) = &a.lut
        && l.size < 2
    {
        return Err(invalid_range(
            "a LUT has an edge of at least 2",
            json!({ "size": l.size, "min": 2 }),
            "probe the .cube file again",
        ));
    }
    if let Some(i) = &a.image {
        let side = 1..=MAX_IMAGE_DIMENSION;
        if !side.contains(&i.width) || !side.contains(&i.height) {
            return Err(invalid_range(
                "an image is 1 to 32768 px a side",
                json!({ "width": i.width, "height": i.height, "max": MAX_IMAGE_DIMENSION }),
                "probe the file again; scale a larger image down first",
            ));
        }
    }
    Ok(())
}

/// Policy: a media asset has a video or an audio stream.
pub(crate) fn check_streams(a: &AssetAdd) -> Result<(), CoreError> {
    if a.kind == AssetKind::Media && a.video.is_none() && a.audio.is_none() {
        return Err(shape(
            a,
            "a media asset has a video or an audio stream",
            "probe the file again",
        ));
    }
    Ok(())
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    validate(project, op, bindings)?;
    let a = payload(op)?;
    let id = bindings.create(project, &a.id, IdKind::Asset, ids)?;
    let bin = a.bin.as_deref().map(|b| bindings.resolve(b)).transpose()?;
    let asset = Asset {
        id: id.clone(),
        kind: a.kind,
        location: a.location.clone(),
        fingerprint: a.fingerprint.clone(),
        content_hash: a.content_hash.clone(),
        bin,
        duration: a.duration,
        video: a.video.clone(),
        audio: a.audio.clone(),
        image: a.image.clone(),
        lottie: a.lottie.clone(),
        font: a.font.clone(),
        lut: a.lut.clone(),
    };
    project.assets.insert(id.clone(), asset);
    diff.record(EntityKind::Asset, &id, ChangeKind::Added);
    Ok(vec![Op::AssetRemove { id }])
}

/// Creates the asset (using its bin); binds no track.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::AssetAdd(a) = op {
        f.creates.push(a.id.clone());
        // A removal's inverse (a literal id) puts the entity back with every field.
        f.puts_back(&a.id);
        f.uses.extend(a.bin.clone());
    }
    f
}

/// No timeline positions.
pub(crate) fn positions_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// No item-relative values.
pub(crate) fn offsets_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// The op's inverse is one op.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The wire name.
pub(crate) const NAME: &str = "asset.add";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably: the new id and the bin.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::AssetAdd(a) => {
            let AssetAdd { id, bin, .. } = &mut **a;
            let mut out = vec![id];
            out.extend(bin.as_mut());
            out
        }
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::AssetAdd(a) => {
            let mut out = vec![a.id.as_str()];
            out.extend(a.bin.as_deref());
            out
        }
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(op: &Op) -> Option<&str> {
    match op {
        Op::AssetAdd(a) => Some(a.id.as_str()).filter(|id| id.starts_with('$')),
        _ => None,
    }
}
