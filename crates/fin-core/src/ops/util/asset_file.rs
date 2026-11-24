//! An asset's file parameters, as `asset.update` sets, records and inverts them: the file
//! fields every update sets ([`FILE`]: `location`, `fingerprint` and `contentHash`, absent
//! clearing it) and the probe fields of the asset's kind.

use std::collections::BTreeMap;

use crate::model::{Asset, AssetKind, FontPin};
use crate::ops::asset_add::{kind_fields, present};
use crate::ops::util::OpDiff;
use crate::ops::{AssetAdd, AssetUpdate};
use crate::rebase::Touch;
use crate::tx::EntityKind;

/// The file parameters every update sets, before the kind's probe fields.
pub(crate) const FILE: [&str; 3] = ["location", "fingerprint", "contentHash"];

/// The update as the `asset.add` of `kind` it probed as, for the shared shape checks.
pub(crate) fn as_add(u: &AssetUpdate, kind: AssetKind) -> AssetAdd {
    AssetAdd {
        id: u.id.clone(),
        kind,
        location: u.location.clone(),
        fingerprint: u.fingerprint.clone(),
        content_hash: u.content_hash.clone(),
        duration: u.duration,
        video: u.video.clone(),
        audio: u.audio.clone(),
        image: u.image.clone(),
        lottie: u.lottie.clone(),
        font: u.font.clone(),
        lut: u.lut.clone(),
        bin: None,
    }
}

/// `asset` with the update's file and probe fields (kind, id and bin kept).
pub(crate) fn updated(asset: &Asset, u: &AssetUpdate) -> Asset {
    Asset {
        location: u.location.clone(),
        fingerprint: u.fingerprint.clone(),
        content_hash: u.content_hash.clone(),
        duration: u.duration,
        video: u.video.clone(),
        audio: u.audio.clone(),
        image: u.image.clone(),
        lottie: u.lottie.clone(),
        font: u.font.clone(),
        lut: u.lut.clone(),
        ..asset.clone()
    }
}

/// Records the file parameters and the probe fields of `kind` as changed on asset `id`.
pub(crate) fn record(diff: &mut OpDiff<'_>, id: &str, kind: AssetKind) {
    let (_, allows) = kind_fields(kind);
    for param in FILE.iter().chain(allows) {
        diff.record_path_of(EntityKind::Asset, id, None, param);
    }
}

/// The parameters `u` touches: the file parameters and the probe fields it carries.
pub(crate) fn touches(u: &AssetUpdate) -> Vec<(String, Touch)> {
    let probed = present(&as_add(u, u.kind));
    FILE.into_iter()
        .chain(probed)
        .map(|param| (u.id.clone(), Touch::Param(param.into())))
        .collect()
}

/// The inverse of an update of asset `id`: `before`'s file and probe fields, and the moved
/// pins as they were.
pub(crate) fn inverse(id: String, before: Asset, pins: BTreeMap<String, FontPin>) -> AssetUpdate {
    AssetUpdate {
        id,
        kind: before.kind,
        location: before.location,
        fingerprint: before.fingerprint,
        content_hash: before.content_hash,
        duration: before.duration,
        video: before.video,
        audio: before.audio,
        image: before.image,
        lottie: before.lottie,
        font: before.font,
        lut: before.lut,
        pins,
    }
}
