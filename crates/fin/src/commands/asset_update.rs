//! `fin asset update <asset> <file>` (plan 7G Task 10; OD3, OD11, OD12, Decision 11): the asset
//! keeps its id and points at another file, probed by the server as `asset add` probes (a matte
//! asset's file as a matte), linked where it lies or, from the agent workspace, placed into
//! `assets/`. It commits `asset.update` (schema 8); fin-core's refusals are `ASSET_UPDATE_INVALID
//! {asset, reason}` (`kindChanged`, `tooShort`, `slotsMissing`, `sameContent`, `fontPinned`,
//! `streamsMissing`, `frameRateChanged`, `layoutChanged`), as they are. Undo puts the old file
//! back. A file changed on disk at the asset's own path is updated with that path (OD12).
//!
//! **Font pins follow the file (OD11).** An update of a font asset moves each pin naming it to
//! the new file's face; the echo's `fontsMoved` names the moved pins (`keys`, the pins whose
//! `sha256` the update changes) and whether their glyph metrics changed (`metrics`: `unchanged`
//! or `changed`, compared with fin-text where both files are readable here, else `remeasured`):
//! either way the transaction's overflow check measured the captions using them again.

use clap::Args;
use fin_core::{AssetKind, AssetLocation, AssetRoot, CoreError, FontPin, Project};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::Builder;
use super::asset::{probe_file, resolved_of};

/// Point an asset at another file, same id: undo puts the old one back. A font asset's pins
/// move to the new file's faces.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateArgs {
    #[arg(value_name = "aN")]
    pub asset: String,
    /// The new file; `~` expands to the home directory and relative paths resolve against the
    /// working directory. A file in the agent workspace is copied into `assets/` first.
    #[arg(value_name = "path")]
    pub path: String,
}

/// `asset.update`'s command input for `argsHash`: the file canonical, as `asset.add`'s.
pub(super) fn input(a: &UpdateArgs) -> Value {
    let path = crate::paths::resolve_str(&a.path);
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    json!({ "asset": a.asset, "path": path.display().to_string() })
}

pub fn plan(b: &mut Builder<'_>, a: &UpdateArgs) -> Result<Value, CoreError> {
    let id = b.id(&a.asset);
    let old = b.work.assets.get(&id).cloned();
    let matte = old.as_ref().is_some_and(|x| x.kind == AssetKind::Matte);
    let probed = probe_file(b, &a.path, matte)?;
    let mut resolved = resolved_of(&probed);
    resolved["asset"] = json!(a.asset);
    let new_path = probed.path.clone();
    let before = b.work.fonts.pins.clone();
    b.push(probed.into_asset_update(a.asset.clone())?.into())?;
    let moved = moved_pins(&before, &b.work);
    if !moved.is_empty() {
        let dir = crate::backend::project_dir(b.project.as_deref())
            .ok()
            .flatten();
        let old_file = old.and_then(|o| file_here(&dir, &o.location));
        let metrics = metrics(
            &moved,
            &before,
            &b.work.fonts.pins,
            old_file.as_deref(),
            &at(&dir, &new_path),
        );
        resolved["fontsMoved"] = json!({
            "keys": moved,
            "metrics": metrics,
            "note": note(metrics),
        });
    }
    Ok(resolved)
}

/// The pins the update re-pointed: those whose file (`sha256`) or face it changed.
fn moved_pins(before: &BTreeMap<String, FontPin>, after: &Project) -> Vec<String> {
    before
        .iter()
        .filter(|(k, p)| {
            after
                .fonts
                .pins
                .get(*k)
                .is_some_and(|q| q.sha256 != p.sha256 || q.face != p.face)
        })
        .map(|(k, _)| k.clone())
        .collect()
}

/// An asset location as a file here, where fin can tell (`None`: a library or linked folder,
/// which only the server maps): a `project` path below the project folder, a `legacy` one as
/// schema 8 stored it.
fn file_here(dir: &Option<PathBuf>, loc: &AssetLocation) -> Option<PathBuf> {
    match &loc.root {
        AssetRoot::Project => {
            let mut p = dir.clone()?;
            p.extend(loc.path.split('/'));
            Some(p)
        }
        AssetRoot::Legacy => Some(at(dir, &loc.path)),
        AssetRoot::Library { .. } | AssetRoot::Folder { .. } => None,
    }
}

/// A path as a file here: relative ones are the project folder's.
fn at(dir: &Option<PathBuf>, path: &str) -> PathBuf {
    match dir {
        Some(d) if Path::new(path).is_relative() => d.join(path),
        _ => PathBuf::from(path),
    }
}

/// `unchanged` when every moved pin's face measures alike in both files, `changed` when one does
/// not, `remeasured` when a file cannot be read or parsed here.
fn metrics(
    moved: &[String],
    before: &BTreeMap<String, FontPin>,
    after: &BTreeMap<String, FontPin>,
    old: Option<&Path>,
    new: &Path,
) -> &'static str {
    let Some(old) = old else {
        return "remeasured";
    };
    let (Ok(old), Ok(new)) = (std::fs::read(old), std::fs::read(new)) else {
        return "remeasured";
    };
    let mut same = true;
    for k in moved {
        let a = fin_text::face_metrics(&old, before[k].face);
        let b = fin_text::face_metrics(&new, after[k].face);
        match (a, b) {
            (Ok(a), Ok(b)) => same &= a == b,
            _ => return "remeasured",
        }
    }
    if same { "unchanged" } else { "changed" }
}

fn note(metrics: &str) -> &'static str {
    match metrics {
        "unchanged" => {
            "the moved pins' glyph metrics are unchanged; the captions using them were measured again"
        }
        "changed" => {
            "the moved pins' glyph metrics changed: the captions using them were measured again, and their lines may break differently"
        }
        _ => "the captions using the moved faces were measured again by the overflow check",
    }
}
