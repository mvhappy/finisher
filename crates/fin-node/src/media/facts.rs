//! The pre-submit facts of an export (plan 6E Task 7a, Decision 9): `renderFacts` reads them
//! before any `media.render` job exists, and the kind's `prepare` (Task 7b) reads them again at
//! the rev preflight checked. Nothing here touches napi, so `tests/render_facts.rs` includes this
//! module natively; `render_facts.rs` is the napi call.
//!
//! - [`read`] (under the store lock): the project at the head, or at a given rev
//!   (`Store::project_at`, `REV_UNAVAILABLE` when the store cannot reconstruct it), and its
//!   folder. Nothing else is done holding the store.
//! - [`facts`] (off the lock): the range against the timeline (`RenderRange::of`:
//!   `INVALID_RANGE` empty, negative or past the end; `[0, end)` by default), what it reaches
//!   (`eval::range::references` with the server's measurer, so captions are measured once per
//!   block and the unmeasured ones listed), and each original's state, fast fingerprint and
//!   shallow probe ([`original`]).
//!
//! **Writes nothing:** no job directory, no cache, no store write (`project_at` replays in
//! memory; diffs a seeded rebuild left pending are not filled here). **A cloud-only placeholder
//! is never read:** it is recognised from the attributes of a stat that follows no link, before
//! any open (as 5D's probe does), and `fin_library::open_for_read` with `hydrate: false` is the
//! only open of an original, which refuses one again. The same holds one level up: an
//! original's directory whose own attributes say its listing is not local (a dataless or
//! recall-on-open directory, 5D Decision 13) is `cloudOnly` and is never opened or listed,
//! since a lookup inside it would populate it. And before the first open the process's
//! dataless materialisation is turned off (5D Decision 6, [`deny_dataless`]): `finisherd`
//! opens originals here, so on macOS an access the checks miss fails instead of downloading.
//!
//! **The one write it can cause** is not its own: a caption block whose font bytes are not on
//! this machine makes the server's shared measurer ask the font manager for them, which may
//! fetch them in the background into `<server-data>/fonts/` (4C Decision 34), as any eval
//! does. That is accepted; the facts still list the block as unmeasured.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use fin_core::eval::range::references;
use fin_core::layout::TextMeasurer;
use fin_core::view::timeline_end;
use fin_core::{Asset, AssetKind, CoreError, Project, Rational};
use fin_library::placeholder::attrs_of;
use fin_library::types::{Expect, OpenError};
use fin_media::export::facts::{
    AudioCodecFact, CodecFact, OriginalFact, OriginalState, RangeFacts, RenderFacts, VideoCodecFact,
};
use fin_media::jobs::RenderRange;
use fin_probe::FileMeta;
use fin_store::Store;
use serde_json::json;

use super::locate::{CHANGED, CLOUD_ONLY, ESCAPES, LINK, Located, locate};

/// What [`read`] takes from the store.
pub struct Read {
    pub branch: String,
    pub rev: u64,
    /// The `txHash` of the record at `rev` (`None` at rev 0).
    pub tx_hash: Option<String>,
    pub project: Project,
    pub project_dir: PathBuf,
}

/// The project on `branch` at `rev` (the head when `None`) and its folder.
pub fn read(store: &Store, branch: &str, rev: Option<u64>) -> Result<Read, CoreError> {
    // The head is read as a rev too, so its record's hash comes with it.
    let rev = rev.unwrap_or_else(|| store.head(branch));
    let (project, tx_hash) = store.project_and_hash_at(branch, rev)?;
    Ok(Read {
        branch: branch.to_owned(),
        rev,
        tx_hash,
        project,
        project_dir: store.project_dir().to_path_buf(),
    })
}

/// The facts of `[from, to)` (default `[0, end)`) of `timeline` in `r`. Errors: `NOT_FOUND`
/// (the timeline), `INVALID_RANGE`, `TIME_OVERFLOW`, and `references`' own.
pub fn facts(
    r: &Read,
    timeline: &str,
    from: Option<Rational>,
    to: Option<Rational>,
    m: Option<&dyn TextMeasurer>,
) -> Result<RenderFacts, CoreError> {
    deny_dataless()?;
    let tl = r
        .project
        .timelines
        .iter()
        .find(|t| t.id == timeline)
        .ok_or_else(|| {
            CoreError::new("NOT_FOUND", format!("timeline {timeline} does not exist"))
                .with_details(json!({ "id": timeline, "kind": "timeline" }))
                .with_fix("use the id of an existing timeline")
        })?;
    let end = timeline_end(tl)?;
    let (from, to) = (from.unwrap_or_else(Rational::zero), to.unwrap_or(end));
    let range = RenderRange::of(from, to, tl.rate, end)?;
    let refs = references(&r.project, timeline, from, to, m)?;
    let mut originals = Vec::with_capacity(refs.assets.len());
    let mut codecs = Vec::new();
    for id in &refs.assets {
        let (fact, codec) = original(&r.project_dir, id, r.project.assets.get(id));
        originals.push(fact);
        codecs.extend(codec);
    }
    Ok(RenderFacts {
        branch: r.branch.clone(),
        rev: r.rev,
        tx_hash: r.tx_hash.clone(),
        timeline: timeline.to_owned(),
        resolution: tl.resolution,
        range: RangeFacts::new(&range, end),
        refs,
        originals,
        codecs,
    })
}

fn fact(asset: &str, kind: Option<AssetKind>, state: OriginalState) -> OriginalFact {
    OriginalFact {
        asset: asset.to_owned(),
        kind,
        state,
        fingerprint: None,
        fingerprint_matches: None,
        probe_error: None,
    }
}

/// Turns the process's dataless materialisation off, once (5D Decision 6; a no-op off macOS).
/// A process where it cannot be turned off opens no original: `IO_ERROR`.
pub fn deny_dataless() -> Result<(), CoreError> {
    static DENIED: OnceLock<Result<(), String>> = OnceLock::new();
    DENIED
        .get_or_init(|| {
            fin_library::process::deny_dataless_materialisation().map_err(|e| e.to_string())
        })
        .clone()
        .map_err(|e| {
            CoreError::new(
                "IO_ERROR",
                format!("dataless materialisation cannot be turned off: {e}"),
            )
            .with_details(json!({ "reason": "datalessPolicy" }))
        })
}

fn refused(e: &OpenError) -> OriginalState {
    match e {
        OpenError::CloudOnly => OriginalState::CloudOnly,
        OpenError::NotFound => OriginalState::Missing,
        OpenError::NameSurrogate => OriginalState::Link,
        OpenError::Escapes => OriginalState::Escapes,
        // The file moved between its stat and its open (6A's `changed`).
        OpenError::Changed => OriginalState::Changed,
        OpenError::Io(_) => OriginalState::Io,
    }
}

/// The state of asset `id`'s original (`asset`, absent from the project: `missing`), its fast
/// fingerprint and, for a media original, what its shallow probe says it holds. The original is
/// found as the job manifests find it ([`super::locate`]): inside the project a link at any
/// component is `link` here already, so a render that passes its facts is granted the file its
/// worker opens.
pub fn original(
    project_dir: &Path,
    id: &str,
    asset: Option<&Asset>,
) -> (OriginalFact, Option<CodecFact>) {
    let Some(a) = asset else {
        return (fact(id, None, OriginalState::Missing), None);
    };
    let kind = Some(a.kind);
    let found = match locate(project_dir, &a.path) {
        Ok(found) => found,
        Err(why) => return (fact(id, kind, state_of(why)), None),
    };
    match open(&found) {
        Ok(file) => read_original(id, a, &found.path, file),
        Err(state) => (fact(id, kind, state), None),
    }
}

/// A refusal of [`locate`] as a state (`None`: no regular file can be there).
fn state_of(why: Option<&str>) -> OriginalState {
    match why {
        Some(ESCAPES) => OriginalState::Escapes,
        Some(LINK) => OriginalState::Link,
        Some(CLOUD_ONLY) => OriginalState::CloudOnly,
        Some(CHANGED) => OriginalState::Changed,
        Some(_) => OriginalState::Io,
        None => OriginalState::Missing,
    }
}

/// Opens the file `found` names through the library's opener, or the state that stops it. A
/// placeholder flagged by its attributes is never opened.
fn open(found: &Located) -> Result<File, OriginalState> {
    match (&found.leaf, found.expect()) {
        (Some(e), _) if attrs_of(e.entry_type, e.attrs).is_some() => Err(OriginalState::CloudOnly),
        (Some(_), Some(expect)) => {
            fin_library::open_for_read(&found.root, &found.rel, &expect, false)
                .map_err(|e| refused(&e))
        }
        // Nothing there: the opener tells a stub listed for it (cloud-only) from a file that is
        // gone, without reading anything.
        _ => {
            let none = Expect {
                size: 0,
                mtime_ns: 0,
                file_id: None,
                dev: None,
            };
            match fin_library::open_for_read(&found.root, &found.rel, &none, false) {
                Err(OpenError::CloudOnly) => Err(OriginalState::CloudOnly),
                Err(OpenError::NameSurrogate) => Err(OriginalState::Link),
                _ => Err(OriginalState::Missing),
            }
        }
    }
}

/// The fingerprint (and, for media, the shallow probe) of an opened original, from that handle.
fn read_original(
    id: &str,
    a: &Asset,
    path: &Path,
    mut file: File,
) -> (OriginalFact, Option<CodecFact>) {
    let io = || (fact(id, Some(a.kind), OriginalState::Io), None);
    let Ok(meta) = file.metadata() else {
        return io();
    };
    let meta = FileMeta::of(&meta);
    let (fingerprint, probe) = if a.kind == AssetKind::Media {
        let out = fin_probe::probe_reader(&mut file, meta, path);
        (out.fingerprint, Some(out.probe))
    } else {
        (fin_probe::fingerprint_reader(&mut file, meta).ok(), None)
    };
    let Some(fingerprint) = fingerprint else {
        return io();
    };
    let mut f = fact(id, Some(a.kind), OriginalState::Ok);
    f.fingerprint_matches = Some(fingerprint == a.fingerprint);
    f.fingerprint = Some(fingerprint);
    let codec = match probe {
        Some(Ok(p)) => p.media.map(|m| CodecFact {
            asset: id.to_owned(),
            container: m.container,
            video: m.video.map(|v| VideoCodecFact {
                codec: v.codec,
                profile: v.profile,
            }),
            audio: m.audio.map(|a| AudioCodecFact { codec: a.codec }),
        }),
        Some(Err(e)) => {
            f.probe_error = Some(e.code);
            None
        }
        None => None,
    };
    (f, codec)
}

#[cfg(test)]
mod tests {
    use super::refused;
    use fin_library::types::OpenError;
    use fin_media::export::facts::OriginalState;

    #[test]
    fn opener_refusals_map_to_states() {
        let io = || OpenError::Io(std::io::Error::other("x"));
        let rows = [
            (OpenError::CloudOnly, OriginalState::CloudOnly),
            (OpenError::NotFound, OriginalState::Missing),
            (OpenError::NameSurrogate, OriginalState::Link),
            (OpenError::Escapes, OriginalState::Escapes),
            (OpenError::Changed, OriginalState::Changed),
            (io(), OriginalState::Io),
        ];
        for (e, want) in rows {
            assert_eq!(refused(&e), want, "{e:?}");
        }
    }
}
