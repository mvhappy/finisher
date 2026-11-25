//! A job's inputs by name (#327, arch D38): [`Inputs`] holds where each input the job's
//! documents name is, here, and opens it. Nothing else of a media job names a place.
//!
//! - **Under a host** the places are the binding the host's materialiser wrote,
//!   `in/inputs.local.json` ([`BINDING_FILE`]); every input `in/inputs.json` ([`INPUTS_FILE`])
//!   lists must be bound there (a name without a binding is the host's fault: `JOB_FAILED
//!   {reason: unboundInput, input}`, never a path guess). A file input opens through
//!   `fin-library`'s no-follow opener, checked against the binding's size, mtime and file id
//!   (`ORIGINALS_MISSING {reason: changed}` once they differ); only the file itself is opened
//!   no-follow (the binding is the host's, not the worker's).
//! - **Under `--replay`** (`fin-workers media --replay <jobdir>` without
//!   `--originals-anywhere`) no binding is read, whether or not one is on disk: each listed input
//!   is bound to `<jobdir>/inputs/<scheme>/<hex(id)>` (`<jobdir>/inputs/fonts` for the font
//!   cache), where `hex` is the lowercase hex of the id's UTF-8 bytes (the D46 root-variable
//!   encoding: `.`, `..`, drive and stream syntax and device names cannot occur). Every open is
//!   confined to the job directory with no link followed at any segment: a file is stat'ed and
//!   opened from the job directory through the no-follow opener, with the facts of what is there
//!   (none are trusted from the directory); a directory is walked when bound, and one holding a
//!   link or anything but files and directories is refused (`link`). An input that is not there
//!   is absent (`notFound`), not a fault.
//! - **A directory input** ([`DirInput`]) is read below its path, never with a link followed, by
//!   whatever changed after the bind (#675): a cache entry's files open through `fin-shm`'s
//!   checked open (no link at any segment from the volume root, on every open); the font cache's
//!   through [`DirInput::open_for_read`], which under `--replay` opens by the whole chain from the
//!   job directory, so the directory swapped for a link (or one above it) is refused.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fin_jobs::JobError;
use fin_jobs::worker::JobCtx;
use fin_library::source::NativeSource;
use fin_library::types::EntryType;
use fin_library::{AbsoluteOpenError, Expect, OpenError, RawRel, Source};
use fin_media::jobs::{
    BINDING_FILE, Bound, BoundFile, INPUTS_FILE, InputBinding, InputName, JobInputs,
    MANIFEST_VERSION, RenderManifest, Scheme,
};
use fin_shm::JobDir;
use serde_json::{Value, json};

use super::inputs::{self, MANIFEST_CAP};
use super::open_cache::OpenRefusal;

/// The largest `in/inputs.json` or `in/inputs.local.json` read.
pub const INPUTS_CAP: u64 = 16 << 20;

/// How deep a replayed directory input is walked (a cache entry is flat; the font cache too).
const REPLAY_DIR_DEPTH: usize = 3;

/// A bound file input: what it looked like when bound, and how to open it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileInput {
    pub facts: BoundFile,
    /// Replay: opened from the job directory by this chain. Otherwise from `facts.path`.
    confined: Option<(PathBuf, RawRel)>,
}

fn refuse(reason: &'static str, message: String) -> OpenRefusal {
    OpenRefusal { reason, message }
}

fn open_reason(e: &OpenError) -> &'static str {
    match e {
        OpenError::CloudOnly => "cloudOnly",
        OpenError::Changed => "changed",
        OpenError::NotFound => "notFound",
        OpenError::Escapes => "escapes",
        OpenError::NameSurrogate => "link",
        OpenError::Io(_) => "io",
    }
}

impl FileInput {
    /// A file at `path` (absolute) with the binding's facts.
    pub fn at(facts: BoundFile) -> FileInput {
        FileInput {
            facts,
            confined: None,
        }
    }

    /// The path the file has here (for messages and the warm caches' keys).
    pub fn path(&self) -> &str {
        &self.facts.path
    }

    /// Opens the file read-only through the no-follow opener, checked against its facts.
    pub fn open(&self) -> Result<File, OpenRefusal> {
        let o = &self.facts;
        let mut wire = json!({ "size": o.size, "mtimeNs": o.mtime_ns });
        if let Some(id) = &o.file_id {
            wire["fileId"] = json!(id);
        }
        let expect: Expect = serde_json::from_value(wire)
            .map_err(|e| refuse("badManifest", format!("{}: {e}", o.path)))?;
        let open = |dir: &Path, rel: &RawRel| {
            fin_library::open_for_read(dir, rel, &expect, false)
                .map_err(|e| refuse(open_reason(&e), e.to_string()))
        };
        if let Some((root, rel)) = &self.confined {
            return open(root, rel);
        }
        // The split the host's check uses too (`fin_library::split_absolute`, #583).
        let (dir, rel) = fin_library::split_absolute(Path::new(&o.path)).map_err(|e| match e {
            AbsoluteOpenError::NoFile => refuse("notAbsolute", format!("{} names no file", o.path)),
            AbsoluteOpenError::NotUtf8 => refuse("badName", format!("{} is not UTF-8", o.path)),
            AbsoluteOpenError::BadName(why) => refuse("badName", format!("{}: {why}", o.path)),
            _ => refuse("notAbsolute", format!("{} is not absolute", o.path)),
        })?;
        open(dir, &rel)
    }
}

/// A bound directory input: where it is, and how a file directly in it is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirInput {
    path: PathBuf,
    /// Replay: the job directory and this directory's chain below it.
    confined: Option<(PathBuf, RawRel)>,
}

impl DirInput {
    /// The directory at `path` (absolute), as the host binds it.
    pub fn at(path: PathBuf) -> DirInput {
        DirInput {
            path,
            confined: None,
        }
    }

    /// The path the directory has here.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Opens the file `name` directly in the directory through `fin-library`'s no-follow
    /// opener, checked against `expect`. Under `--replay` the open is by the whole chain from
    /// the job directory, so no link is followed at any segment below it, the directory's own
    /// included, whatever changed since the bind; otherwise below the bound path.
    pub fn open_for_read(&self, name: &[u8], expect: &Expect) -> Result<File, OpenError> {
        match &self.confined {
            Some((root, rel)) => fin_library::open_for_read(root, &rel.join(name), expect, false),
            None => {
                let rel = RawRel::new(vec![name.to_vec()]).map_err(|_| OpenError::Escapes)?;
                fin_library::open_for_read(&self.path, &rel, expect, false)
            }
        }
    }
}

/// Where one input is.
#[derive(Debug, Clone)]
enum Place {
    File(FileInput),
    Dir(DirInput),
    Library {
        root: PathBuf,
        expect: Value,
        hydrate: bool,
    },
    /// Not here, and why (`None`: not found).
    Absent(Option<String>),
}

/// What [`Inputs::file`] found: the file, or why there is none (the reason the host or the
/// replay gave: `escapes`, `link`, `changed`, `cloudOnly`, …; `None`: not found).
pub type FileLookup<'a> = Result<&'a FileInput, Option<&'a str>>;

/// The job's inputs (module docs). Cheap to clone; a warm worker loads each job's afresh.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    places: Arc<BTreeMap<InputName, Place>>,
    list: Arc<JobInputs>,
}

/// How a job's inputs are bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binding {
    /// The host's `in/inputs.local.json`.
    Local,
    /// `--replay`: from the job directory's `inputs/` (module docs).
    Replay,
}

/// `JOB_FAILED {reason: unboundInput, input}`: the host listed an input and bound none.
pub fn unbound(name: &InputName) -> JobError {
    JobError::new(
        "JOB_FAILED",
        format!("the host bound no place for the job's input {name}"),
    )
    .with_details(json!({ "reason": "unboundInput", "input": name.as_str() }))
}

fn invalid(file: &str, message: String) -> JobError {
    JobError::new("JOB_INPUT_INVALID", format!("{file}: {message}"))
        .with_details(json!({ "file": file }))
}

/// The lowercase hex of `id`'s UTF-8 bytes.
pub fn hex(id: &str) -> String {
    id.bytes().map(|b| format!("{b:02x}")).collect()
}

/// `name`'s chain below the job directory under `--replay`.
pub fn replay_rel(name: &InputName) -> RawRel {
    let mut parts = vec![
        b"inputs".to_vec(),
        name.scheme().as_str().as_bytes().to_vec(),
    ];
    if name.scheme() != Scheme::Fonts {
        parts.push(hex(name.id()).into_bytes());
    }
    RawRel::new(parts).expect("hex and scheme names are valid components")
}

impl Inputs {
    /// Inputs of the given places, for tests.
    #[cfg(test)]
    pub(crate) fn of(binding: InputBinding) -> Inputs {
        let list = JobInputs::default();
        let places = binding
            .inputs
            .into_iter()
            .map(|(n, b)| Ok((n, place_of(b)?)))
            .collect::<Result<_, JobError>>()
            .expect("a valid binding");
        Inputs {
            places: Arc::new(places),
            list: Arc::new(list),
        }
    }

    /// Reads `in/inputs.json` and binds each input it lists (module docs).
    pub fn load(ctx: &JobCtx<'_>, dir: &JobDir, how: Binding) -> Result<Inputs, JobError> {
        let list: JobInputs = inputs::read_json(ctx, dir, INPUTS_FILE, INPUTS_CAP)?;
        list.check().map_err(|e| invalid(INPUTS_FILE, e.message))?;
        let places = match how {
            Binding::Local => {
                let b: InputBinding = inputs::read_json(ctx, dir, BINDING_FILE, INPUTS_CAP)?;
                bind_local(&list, b)?
            }
            Binding::Replay => bind_replay(&list, &dir.root),
        };
        Ok(Inputs {
            places: Arc::new(places),
            list: Arc::new(list),
        })
    }

    /// The inputs `in/inputs.json` lists.
    pub fn list(&self) -> &JobInputs {
        &self.list
    }

    fn place(&self, name: &InputName) -> Option<&Place> {
        self.places.get(name)
    }

    /// The file input `name`, or why it is absent. A name with no place, or bound to something
    /// that is not a file, is refused as `unboundInput`.
    pub fn file(&self, name: &InputName) -> FileLookup<'_> {
        match self.place(name) {
            Some(Place::File(f)) => Ok(f),
            Some(Place::Absent(why)) => Err(why.as_deref()),
            _ => Err(Some("unboundInput")),
        }
    }

    /// Opens the file input `name` ([`FileInput::open`]); an absent one is refused with its
    /// reason (`notFound` when none).
    #[cfg(test)]
    pub fn open(&self, name: &InputName) -> Result<File, OpenRefusal> {
        match self.file(name) {
            Ok(f) => f.open(),
            Err(why) => Err(refuse(
                reason_str(why),
                format!("{name} is not on this machine"),
            )),
        }
    }

    /// The directory input `name`, when it is here.
    pub fn dir(&self, name: &InputName) -> Option<&DirInput> {
        match self.place(name) {
            Some(Place::Dir(d)) => Some(d),
            _ => None,
        }
    }

    /// The library file input `name`: the library's root, the `Expect` (wire form) of the file
    /// the job names below it and whether the library hydrates. `Err`: why it is not here, the
    /// binding's reason (`unmapped`: the library has no folder on this machine, #674), else
    /// `notFound`; `unboundInput` for a name bound to nothing or to another kind.
    pub fn library(&self, name: &InputName) -> Result<(&Path, &Value, bool), &str> {
        match self.place(name) {
            Some(Place::Library {
                root,
                expect,
                hydrate,
            }) => Ok((root, expect, *hydrate)),
            Some(Place::Absent(why)) => Err(why.as_deref().unwrap_or("notFound")),
            _ => Err("unboundInput"),
        }
    }
}

/// The job's `in/manifest.json` (this build's version), its inputs bound ([`Inputs::load`] as
/// `warm` binds them) with every input the manifest names listed, and the warm worker's open
/// sources reading them from now on.
pub(crate) fn manifest_and_inputs(
    ctx: &JobCtx<'_>,
    dir: &JobDir,
    warm: &mut super::Warm,
) -> Result<RenderManifest, JobError> {
    let manifest: RenderManifest = inputs::read_json(ctx, dir, MANIFEST_FILE, MANIFEST_CAP)?;
    if manifest.version != MANIFEST_VERSION {
        return Err(JobError::new(
            "JOB_INPUT_INVALID",
            format!(
                "manifest version {} (this worker reads {MANIFEST_VERSION})",
                manifest.version
            ),
        )
        .with_details(json!({ "file": MANIFEST_FILE, "version": manifest.version })));
    }
    let bound = load_into(ctx, dir, warm)?;
    manifest
        .check(bound.list())
        .map_err(|e| invalid(MANIFEST_FILE, e.message))?;
    Ok(manifest)
}

/// The job's inputs bound as `warm` binds them; the warm worker's open sources read them from
/// now on.
pub(crate) fn load_into(
    ctx: &JobCtx<'_>,
    dir: &JobDir,
    warm: &mut super::Warm,
) -> Result<Inputs, JobError> {
    let bound = Inputs::load(ctx, dir, warm.binding.clone())?;
    warm.sources.set_inputs(bound.clone());
    Ok(bound)
}

/// `in/manifest.json`, relative to the job directory.
pub const MANIFEST_FILE: &str = "in/manifest.json";

/// A static reason for an absence (`notFound` when none; an unknown one is `io`).
#[cfg(test)]
fn reason_str(why: Option<&str>) -> &'static str {
    match why {
        None => "notFound",
        Some(r) => [
            "escapes",
            "link",
            "changed",
            "cloudOnly",
            "unmapped",
            "io",
            "notFound",
            "unboundInput",
        ]
        .into_iter()
        .find(|k| *k == r)
        .unwrap_or("io"),
    }
}

fn place_of(b: Bound) -> Result<Place, JobError> {
    Ok(match b {
        Bound::Present(f) => Place::File(FileInput::at(f)),
        Bound::PresentDir { dir } => {
            let dir = PathBuf::from(dir);
            if !dir.is_absolute() {
                return Err(invalid(BINDING_FILE, "a directory is not absolute".into()));
            }
            Place::Dir(DirInput::at(dir))
        }
        Bound::LibraryFile {
            root,
            expect,
            hydrate,
        } => {
            let root = PathBuf::from(root);
            if !root.is_absolute() {
                return Err(invalid(
                    BINDING_FILE,
                    "a library root is not absolute".into(),
                ));
            }
            Place::Library {
                root,
                expect,
                hydrate,
            }
        }
        Bound::Absent { reason } => Place::Absent(reason),
    })
}

/// The binding's place of each listed input, of the input's kind.
fn bind_local(
    list: &JobInputs,
    mut b: InputBinding,
) -> Result<BTreeMap<InputName, Place>, JobError> {
    if b.version != fin_media::jobs::BINDING_VERSION {
        return Err(invalid(
            BINDING_FILE,
            format!(
                "version {}, this worker reads {}",
                b.version,
                fin_media::jobs::BINDING_VERSION
            ),
        ));
    }
    let mut out = BTreeMap::new();
    for input in &list.inputs {
        let bound = b
            .inputs
            .remove(&input.name)
            .ok_or_else(|| unbound(&input.name))?;
        let place = place_of(bound)?;
        let fits = matches!(
            (&place, input.name.scheme()),
            (Place::Absent(_), _)
                | (Place::File(_), Scheme::Asset | Scheme::Font)
                | (Place::Dir(_), Scheme::Cache | Scheme::Fonts)
                | (Place::Library { .. }, Scheme::Library)
        );
        if !fits {
            return Err(invalid(
                BINDING_FILE,
                format!("{} is bound as another kind of input", input.name),
            ));
        }
        out.insert(input.name.clone(), place);
    }
    Ok(out)
}

/// Each listed input at its replay place (module docs).
fn bind_replay(list: &JobInputs, root: &Path) -> BTreeMap<InputName, Place> {
    let src = NativeSource::new(root);
    list.inputs
        .iter()
        .map(|i| (i.name.clone(), replay_place(&src, root, &i.name)))
        .collect()
}

fn absent(reason: Option<&str>) -> Place {
    Place::Absent(reason.map(str::to_owned))
}

/// The entry at `rel` below the source's root, stat'ed with no link followed at any segment:
/// `Err(Some("link"))` for a link on the way or there, `Err(None)` when nothing is there.
fn stat_at(
    src: &NativeSource,
    rel: &RawRel,
) -> Result<fin_library::RawEntry, Option<&'static str>> {
    let (name, parents) = rel.components().split_last().ok_or(None)?;
    let mut walked: Vec<Vec<u8>> = Vec::new();
    for c in parents {
        let dir = src
            .open_dir(&RawRel::new(walked.clone()).map_err(|_| None)?)
            .map_err(|_| None)?;
        match src.stat_child(&dir, c) {
            Ok(Some(e)) if e.entry_type == EntryType::Dir => {}
            Ok(Some(e)) if e.entry_type == EntryType::Symlink => return Err(Some("link")),
            _ => return Err(None),
        }
        walked.push(c.to_vec());
    }
    let dir = src
        .open_dir(&RawRel::new(walked).map_err(|_| None)?)
        .map_err(|_| None)?;
    match src.stat_child(&dir, name) {
        Ok(Some(e)) if e.entry_type == EntryType::Symlink => Err(Some("link")),
        Ok(Some(e)) => Ok(e),
        _ => Err(None),
    }
}

/// Whether the directory at `rel` holds only files and directories, down to `depth`.
fn tree_ok(src: &NativeSource, rel: &RawRel, depth: usize) -> Result<(), &'static str> {
    let dir = src.open_dir(rel).map_err(|_| "io")?;
    for e in src.read_dir(&dir).map_err(|_| "io")? {
        match e.entry_type {
            EntryType::File => {}
            EntryType::Dir if depth > 0 => tree_ok(src, &rel.join(&e.name), depth - 1)?,
            EntryType::Symlink => return Err("link"),
            _ => return Err("io"),
        }
    }
    Ok(())
}

fn replay_place(src: &NativeSource, root: &Path, name: &InputName) -> Place {
    let rel = replay_rel(name);
    let entry = match stat_at(src, &rel) {
        Ok(e) => e,
        Err(why) => return absent(why),
    };
    match (name.scheme(), entry.entry_type) {
        (Scheme::Asset | Scheme::Font, EntryType::File) => {
            let path = rel.components().iter().fold(root.to_path_buf(), |p, c| {
                p.join(String::from_utf8_lossy(c).as_ref())
            });
            // The facts as the opener's `Expect` encodes them.
            let wire = serde_json::to_value(Expect {
                size: entry.size,
                mtime_ns: entry.mtime_ns,
                file_id: entry.file_id.clone(),
                dev: None,
            })
            .unwrap_or_default();
            let facts = BoundFile {
                path: path.to_string_lossy().into_owned(),
                size: entry.size,
                mtime_ns: entry.mtime_ns.to_string(),
                file_id: wire["fileId"].as_str().map(str::to_owned),
            };
            Place::File(FileInput {
                facts,
                confined: Some((root.to_path_buf(), rel)),
            })
        }
        (Scheme::Cache | Scheme::Fonts, EntryType::Dir) => {
            match tree_ok(src, &rel, REPLAY_DIR_DEPTH) {
                Ok(()) => Place::Dir(DirInput {
                    path: rel.components().iter().fold(root.to_path_buf(), |p, c| {
                        p.join(String::from_utf8_lossy(c).as_ref())
                    }),
                    confined: Some((root.to_path_buf(), rel)),
                }),
                Err(why) => absent(Some(why)),
            }
        }
        // `--replay` runs looks and renders, which name no library file.
        _ => absent(None),
    }
}

#[cfg(test)]
#[path = "bound_fixtures.rs"]
mod fixtures;
#[cfg(test)]
pub(crate) use fixtures::inputs_for;

#[cfg(test)]
#[path = "bound_tests.rs"]
mod tests;
