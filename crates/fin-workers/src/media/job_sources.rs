//! Where a media job's source is opened from, by name (#327): a project asset's original
//! through the job's manifest and binding, or a library file through its library's binding;
//! `media.proxy`, `media.pcm`, `media.thumbs`, `media.frames` and `media.waveform` share them.

use std::fs::File;

use fin_jobs::JobError;
use fin_jobs::worker::JobCtx;
use fin_library::{Expect, OpenError, RawRel, open_for_read};
use fin_media::jobs::{MANIFEST_VERSION, ManifestAsset, ProxyLibraryFile, RenderManifest};
use fin_shm::JobDir;
use serde_json::json;

use super::Warm;
use super::bound::{Inputs, MANIFEST_FILE};
use super::inputs::{self, MANIFEST_CAP};
use super::open_cache::absent;
use super::proxy::{Fail, item};

/// What to do about a library with no folder on this machine. A stage retries the file after
/// its back-off while it has attempts left, and starts its attempts over once the library is
/// online again with its folder here (#674).
const UNMAPPED_FIX: &str = "map the library's folder on this machine; the file is tried again \
     while it has attempts left, and afresh once the library is back online";

/// Why library `library`'s file is not here, as `FILE_NOT_FOUND` says it: the message and the
/// details (`{library, reason, fix?}`). The reason is the binding's (`notFound` when it gave
/// none); `unmapped`, the host has no folder for the library (#674), carries the way back in
/// `details.fix` (an item error keeps it there; one lifted to the job's error becomes its
/// `fix`), and the stage pump fails such an item rather than rescan it.
fn library_absent(library: &str, why: &str) -> (String, serde_json::Value) {
    match why {
        "unmapped" => (
            format!("library {library} has no folder on this machine"),
            json!({ "library": library, "reason": "unmapped", "fix": UNMAPPED_FIX }),
        ),
        why => (
            format!("library {library}'s file is not on this machine"),
            json!({ "library": library, "reason": why }),
        ),
    }
}

/// A library file (the `proxy540` and `pcm16m` stages) through `fin-library`'s opener: the root,
/// the `Expect` and whether to hydrate are the binding's (`f.input`), the chain the params'.
pub(super) fn open_library(
    ctx: &JobCtx<'_>,
    dir: &JobDir,
    warm: &Warm,
    f: &ProxyLibraryFile,
) -> Result<File, Fail> {
    let invalid = |what: &str| {
        item(
            "JOB_PARAMS_INVALID",
            format!("params.file.{what}: not fin-library's wire form"),
            json!({ "field": format!("file.{what}") }),
        )
    };
    let rel: RawRel = serde_json::from_value(f.rel.clone()).map_err(|_| invalid("rel"))?;
    let bound = Inputs::load(ctx, dir, warm.binding.clone()).map_err(Fail::Job)?;
    let (root, expect, hydrate) = match bound.library(&f.input) {
        Ok(place) => place,
        Err("unboundInput") => return Err(Fail::Job(super::bound::unbound(&f.input))),
        Err(why) => {
            let (message, details) = library_absent(&f.library, why);
            return Err(item("FILE_NOT_FOUND", message, details));
        }
    };
    let expect: Expect = serde_json::from_value(expect.clone()).map_err(|_| {
        Fail::Job(
            JobError::new(
                "JOB_INPUT_INVALID",
                "the binding's expect is not fin-library's",
            )
            .with_details(json!({ "file": fin_media::jobs::BINDING_FILE })),
        )
    })?;
    open_for_read(root, &rel, &expect, hydrate).map_err(|e| {
        let code = match &e {
            OpenError::CloudOnly => "FILE_CLOUD_ONLY",
            OpenError::Changed => "FILE_CHANGED",
            OpenError::NotFound => "FILE_NOT_FOUND",
            OpenError::Escapes | OpenError::NameSurrogate => "INVALID_PATH",
            OpenError::Io(io) if io.kind() == std::io::ErrorKind::NotFound => "FILE_NOT_FOUND",
            OpenError::Io(_) => "ASSET_UNREADABLE",
        };
        item(code, e.to_string(), json!({ "library": f.library }))
    })
}

/// The manifest's entry for `asset` and the job's inputs (every input the manifest names
/// listed); its fingerprint must be `fingerprint` (else `ASSET_CHANGED`).
pub(super) fn manifest_asset(
    ctx: &JobCtx<'_>,
    dir: &JobDir,
    warm: &Warm,
    asset: &str,
    fingerprint: &str,
) -> Result<(ManifestAsset, Inputs), Fail> {
    let manifest: RenderManifest =
        inputs::read_json(ctx, dir, MANIFEST_FILE, MANIFEST_CAP).map_err(Fail::Job)?;
    if manifest.version != MANIFEST_VERSION {
        return Err(Fail::Job(JobError::new(
            "JOB_INPUT_INVALID",
            format!(
                "manifest version {} (this worker reads {MANIFEST_VERSION})",
                manifest.version
            ),
        )));
    }
    let a = manifest.asset(asset).ok_or_else(|| {
        Fail::Job(
            JobError::new(
                "JOB_INPUT_INVALID",
                format!("the manifest does not name asset {asset}"),
            )
            .with_details(json!({ "file": MANIFEST_FILE, "asset": asset })),
        )
    })?;
    if a.fingerprint != fingerprint {
        return Err(item(
            "ASSET_CHANGED",
            format!("asset {asset} is not the content the job was asked for"),
            json!({ "asset": asset, "reason": "fingerprint" }),
        ));
    }
    let bound = Inputs::load(ctx, dir, warm.binding.clone()).map_err(Fail::Job)?;
    manifest.check(bound.list()).map_err(|e| {
        Fail::Job(
            JobError::new(
                "JOB_INPUT_INVALID",
                format!("{MANIFEST_FILE}: {}", e.message),
            )
            .with_details(json!({ "file": MANIFEST_FILE })),
        )
    })?;
    Ok((a.clone(), bound))
}

/// A project asset's original, opened through the manifest and 6A's no-follow opener.
pub(super) fn open_asset(
    ctx: &JobCtx<'_>,
    dir: &JobDir,
    warm: &Warm,
    asset: &str,
    fingerprint: &str,
) -> Result<File, Fail> {
    let (a, bound) = manifest_asset(ctx, dir, warm, asset, fingerprint)?;
    let missing = |reason: &str, message: String| {
        item(
            "ORIGINALS_MISSING",
            message,
            json!({ "asset": asset, "reason": reason }),
        )
    };
    let original = bound.file(&a.input).map_err(|why| {
        let (message, details) = absent(&a.asset, why);
        item("ORIGINALS_MISSING", message, details)
    })?;
    original.open().map_err(|r| missing(r.reason, r.message))
}
