//! `asset.hash` (schema 9, arch D40, plan arch-schema9 Task 8 point 3): sets an asset's
//! `contentHash`, the whole-file BLAKE3 the server computed after the asset was added (a file
//! too large to hash at probe). The server sends it as the system author.
//!
//! Structural: the asset exists (`NOT_FOUND`); `contentHash` is `blake3:` and 64 lowercase hex
//! (`INVALID_OP {field: "contentHash", reason: "hashFormat"}`); the asset's fingerprint is the
//! op's `fingerprint`, so the hash is of the file the asset names (`ASSET_CHANGED {asset,
//! reason: "fingerprint", expected, actual}`, as a worker guards a job). Only an inverse may
//! leave `contentHash` out, clearing it (`INVALID_OP {field: "contentHash", reason:
//! "missing"}` from a client). Policy: a hash the asset already has is refused `INVALID_OP
//! {reason: "unchanged"}`, so nothing is committed (as `asset.reprobe` answers `unchanged`).
//! The diff records the asset's `contentHash` parameter; the inverse is an `asset.hash`
//! carrying the previous value (absent included) and the same fingerprint.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::{Project, check_content_hash};
use crate::ops::util::{OpDiff, not_found, wrong_op};
use crate::ops::{Bindings, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::{Diff, EntityKind};

/// The parameter the op sets.
const CONTENT_HASH: &str = "contentHash";

/// `asset.hash`: asset `id`, whose fingerprint is `fingerprint`, has the whole-file hash
/// `contentHash`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetHash {
    pub id: String,
    /// The asset's fingerprint the hash was computed for (`ASSET_CHANGED` otherwise).
    pub fingerprint: String,
    /// `blake3:` and 64 lowercase hex; absent only in an inverse (the asset had none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
}

impl From<AssetHash> for Op {
    fn from(op: AssetHash) -> Op {
        Op::AssetHash(op)
    }
}

fn payload(op: &Op) -> Result<&AssetHash, CoreError> {
    match op {
        Op::AssetHash(h) => Ok(h),
        _ => Err(wrong_op(op)),
    }
}

fn invalid(id: &str, why: String, reason: &str, fix: &str) -> CoreError {
    CoreError::new("INVALID_OP", why)
        .with_details(json!({ "op": NAME, "asset": id, "field": CONTENT_HASH, "reason": reason }))
        .with_fix(fix)
}

/// Checks the op against `project` (the asset id resolved): the checks of the module docs.
fn validate(
    project: &Project,
    h: &AssetHash,
    id: &str,
    bindings: &Bindings,
) -> Result<(), CoreError> {
    match &h.content_hash {
        Some(hash) => check_content_hash(hash)?,
        None if !bindings.internal() => {
            return Err(invalid(
                id,
                format!("asset.hash of {id} carries no contentHash"),
                "missing",
                "send the file's whole BLAKE3 as `blake3:<64 hex>`",
            ));
        }
        None => {}
    }
    let asset = project
        .assets
        .get(id)
        .ok_or_else(|| not_found("asset", id))?;
    if asset.fingerprint != h.fingerprint {
        return Err(CoreError::new(
            "ASSET_CHANGED",
            format!("asset {id} names another file than the one hashed"),
        )
        .with_details(json!({ "asset": id, "reason": "fingerprint",
                              "expected": h.fingerprint, "actual": asset.fingerprint }))
        .with_fix("hash the file the asset names now"));
    }
    if bindings.policy() && asset.content_hash == h.content_hash {
        return Err(invalid(
            id,
            format!("asset {id} already has this content hash"),
            "unchanged",
            "nothing to do: the asset already has this hash",
        ));
    }
    Ok(())
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    _ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let h = payload(op)?;
    let id = bindings.resolve(&h.id)?;
    validate(project, h, &id, bindings)?;
    let asset = project
        .assets
        .get_mut(&id)
        .ok_or_else(|| not_found("asset", &id))?;
    let before = std::mem::replace(&mut asset.content_hash, h.content_hash.clone());
    diff.record_path_of(EntityKind::Asset, &id, None, CONTENT_HASH);
    Ok(vec![
        AssetHash {
            id,
            fingerprint: h.fingerprint.clone(),
            content_hash: before,
        }
        .into(),
    ])
}

/// Sets the asset's `contentHash`.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::AssetHash(h) = op {
        f.touches
            .push((h.id.clone(), Touch::Param(CONTENT_HASH.into())));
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

/// The inverse is one `asset.hash`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The wire name.
pub(crate) const NAME: &str = "asset.hash";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::AssetHash(h) => vec![&mut h.id],
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::AssetHash(h) => vec![h.id.as_str()],
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
