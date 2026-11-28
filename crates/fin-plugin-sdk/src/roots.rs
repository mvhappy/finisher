//! Files by named handle (plugin protocol 1.0; arch D46, #312): a plugin names a file by
//! `(handle, path)`, never by a host path. The host fixes every root at spawn in the
//! environment (`FIN_PLUGIN_ROOT_<SCHEME>`, [`root_env_name`]; owner decision 2026-11-21,
//! option B); the runtime reads them all once, when the plugin starts ([`Roots`]), and nothing
//! this crate exports returns a joined path.
//!
//! The file API is [`Host::open`], [`Host::list`] and [`Host::remove`], the TypeScript SDK's
//! (`roots.ts`) twin. A handle the job's [`PluginContext::handles`] does not list is
//! `PLUGIN_PERMISSION_DENIED {perm: fs, handle}`, as is a write under a read-only one (with
//! `access: readWrite`); a listed handle with no root in the environment is `PLUGIN_PROTOCOL
//! {reason: handleUnknown, handle}`, a root that is relative, missing or not of the handle's
//! kind `{reason: handleRoot, handle}` (both the host's bug); a path the relative-path rule
//! ([`relative_path_ok`]) refuses is `PLUGIN_PROTOCOL {reason: path, why, handle}`; an I/O
//! failure is `PLUGIN_COMMAND_FAILED {reason: io, handle, path}`, never naming the root. `""`
//! names a handle's root only for `list` on a directory handle and `open` on a file handle
//! (any other path under a file handle is `why: fileHandle`). Under `in` and `out` (a cold
//! job's halves) a link at any segment under the root is refused by `open`, `list` and
//! `remove` (`PLUGIN_PROTOCOL {reason: link, handle, path}`; the root itself may be a link,
//! the host's; #447, `open_at.rs`: an `openat` descent on Unix, a walk and a reparse-point
//! check on Windows) and only regular files open; the job files themselves ([`Host::input`], [`Host::output`],
//! feature `files`) are opened under `fin-shm`'s rules. Under `pkg`, `data` and `tmp` the
//! path's lexical containment is the rule and links are followed. Every open is
//! non-blocking until the descriptor is known to be a regular file: a FIFO, socket or device
//! is `{reason: notRegular, handle, path}` (`PLUGIN_PROTOCOL` under `in`/`out`, else
//! `PLUGIN_COMMAND_FAILED`), never waited on.
//!
//! [`PluginContext::handles`]: fin_plugin_api::protocol::PluginContext::handles

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use fin_plugin_api::protocol::PluginError;
use fin_plugin_api::protocol::errors::codes::{
    PLUGIN_COMMAND_FAILED, PLUGIN_PERMISSION_DENIED, PLUGIN_PROTOCOL,
};
use fin_plugin_api::protocol::handles::{
    Handle, HandleAccess, HandleInfo, HandleKind, ROOT_ENV, relative_path_ok, root_env_name,
};

use crate::host::Host;
use crate::open_at::{self, OpenFail};

/// How [`Host::open`] opens a file: `Read`; `Write` creates or truncates it, its parent
/// directories made; `ReadWrite` opens it for both, created (with its parents) when missing.
pub use fin_jobs::FileMode;

/// The handles' roots of this process, read from the spawn environment once. Holds paths but
/// hands none out: [`Roots::handles`] names the handles only, and its `Debug` form too.
#[derive(Clone, Default)]
pub struct Roots {
    roots: BTreeMap<String, PathBuf>,
}

impl fmt::Debug for Roots {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.handles()).finish()
    }
}

/// The handle a root variable names ([`root_env_name`]'s inverse), or `None`.
fn handle_of_env_name(name: &str) -> Option<Handle> {
    let rest = name.strip_prefix(ROOT_ENV)?;
    let text = match rest.split_once('_') {
        None => rest.to_ascii_lowercase(),
        Some((scheme, hex)) => {
            if hex.is_empty() || hex.len() % 2 != 0 || !hex.is_ascii() {
                return None;
            }
            let bytes = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
                .collect::<Option<Vec<u8>>>()?;
            format!(
                "{}:{}",
                scheme.to_ascii_lowercase(),
                String::from_utf8(bytes).ok()?
            )
        }
    };
    let handle: Handle = text.parse().ok()?;
    (root_env_name(&handle) == name).then_some(handle)
}

impl Roots {
    /// Every root variable in `vars` by its handle; other variables (and names that are not
    /// exactly some handle's [`root_env_name`]) are ignored.
    pub fn from_env<I, K, V>(vars: I) -> Roots
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<OsStr>,
        V: Into<OsString>,
    {
        let mut roots = BTreeMap::new();
        for (name, value) in vars {
            if let Some(handle) = name.as_ref().to_str().and_then(handle_of_env_name) {
                roots.insert(handle.to_string(), PathBuf::from(value.into()));
            }
        }
        Roots { roots }
    }

    /// The roots in this process's environment (read once, at the plugin's start; not unset).
    pub fn from_process_env() -> Roots {
        Roots::from_env(std::env::vars_os())
    }

    /// The handles this process has a root for, sorted.
    pub fn handles(&self) -> impl Iterator<Item = &str> {
        self.roots.keys().map(String::as_str)
    }
}

/// What a directory entry is ([`Host::list`]; a link is not followed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    Link,
    Other,
}

/// One entry of [`Host::list`]: its name and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub kind: EntryKind,
}

/// A file opened by handle ([`Host::open`]): read and written by position, or through
/// [`Read`], [`Write`] and [`Seek`]. Its joined path is not exposed.
#[derive(Debug)]
pub struct HandleFile {
    file: File,
    handle: String,
    path: String,
    mode: FileMode,
}

/// `(handle, path)` of an operation, for its errors.
#[derive(Clone, Copy)]
struct Where<'a> {
    handle: &'a str,
    path: &'a str,
}

impl Where<'_> {
    fn error(self, code: &str, reason: &str, message: String) -> PluginError {
        PluginError::new(code, message)
            .with("reason", reason)
            .with("handle", self.handle)
            .with("path", self.path)
    }

    /// An I/O failure: `PLUGIN_COMMAND_FAILED {reason: io, handle, path}` (an `io::Error`'s
    /// text names no path).
    fn io(self, doing: &str, e: std::io::Error) -> PluginError {
        let msg = format!("{}:{} could not be {doing} ({e})", self.handle, self.path);
        self.error(PLUGIN_COMMAND_FAILED, "io", msg)
    }

    /// A failed listing or removal: a link refused, else I/O (`notRegular` is an open's).
    fn fail(self, doing: &str, e: OpenFail) -> PluginError {
        match e {
            OpenFail::Link => self.link(),
            OpenFail::Io(e) => self.io(doing, e),
            OpenFail::NotRegular => self.io(doing, std::io::ErrorKind::InvalidInput.into()),
        }
    }

    fn link(self) -> PluginError {
        let msg = format!("{}:{} is a link", self.handle, self.path);
        self.error(PLUGIN_PROTOCOL, "link", msg)
    }

    fn mode(self, access: &str, held: &str) -> PluginError {
        PluginError::new(
            PLUGIN_PERMISSION_DENIED,
            format!("{}:{} is open for {held} only", self.handle, self.path),
        )
        .with("perm", "fs")
        .with("handle", self.handle)
        .with("access", access)
    }
}

/// `in` and `out` are a cold job's halves: a link at any segment under the root refused, regular
/// files only.
pub(crate) fn strict(handle: &str) -> bool {
    handle == "in" || handle == "out"
}

/// What an operation does with `""`: `open` takes a file handle's root, `list` a directory
/// handle's, `remove` never the root.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AsRoot {
    File,
    Dir,
    Never,
}

fn protocol(reason: &str, handle: &str, message: String) -> PluginError {
    PluginError::new(PLUGIN_PROTOCOL, message)
        .with("reason", reason)
        .with("handle", handle)
}

/// `path` under `handle` joined to its root, for `write` (`readWrite` access) or not; the
/// refusals of the module's table, in its order.
pub(crate) fn resolve(
    roots: &Roots,
    handles: &BTreeMap<String, HandleInfo>,
    handle: &str,
    path: &str,
    write: bool,
    as_root: AsRoot,
) -> Result<PathBuf, PluginError> {
    let Some(info) = handles.get(handle) else {
        return Err(PluginError::new(
            PLUGIN_PERMISSION_DENIED,
            format!("the job may not use the handle {handle:?}"),
        )
        .with("perm", "fs")
        .with("handle", handle));
    };
    if write && info.access != HandleAccess::ReadWrite {
        return Err(PluginError::new(
            PLUGIN_PERMISSION_DENIED,
            format!("the handle {handle} is read-only for this job"),
        )
        .with("perm", "fs")
        .with("handle", handle)
        .with("access", "readWrite"));
    }
    let Some(base) = roots.roots.get(handle) else {
        let msg = format!("the handle {handle} has no root in this process");
        return Err(protocol("handleUnknown", handle, msg));
    };
    if !base.is_absolute() {
        let msg = format!("the handle {handle}'s root is not absolute");
        return Err(protocol("handleRoot", handle, msg));
    }
    let is_dir = info.kind == HandleKind::Dir;
    let whole = path.is_empty()
        && match as_root {
            AsRoot::File => !is_dir,
            AsRoot::Dir => is_dir,
            AsRoot::Never => false,
        };
    if !whole {
        let why = if is_dir {
            relative_path_ok(path).err().map(|e| e.reason())
        } else {
            Some("fileHandle")
        };
        if let Some(why) = why {
            return Err(protocol(
                "path",
                handle,
                format!("{path:?} is not a path under {handle}"),
            )
            .with("why", why));
        }
    }
    let Ok(st) = std::fs::metadata(base) else {
        let msg = format!("the handle {handle}'s root does not exist");
        return Err(protocol("handleRoot", handle, msg));
    };
    if st.is_dir() != is_dir {
        let kind = if is_dir { "directory" } else { "file" };
        let msg = format!("the handle {handle}'s root is not a {kind}");
        return Err(protocol("handleRoot", handle, msg));
    }
    if whole {
        return Ok(base.clone());
    }
    let full = path.split('/').fold(base.clone(), |p, s| p.join(s));
    // Lexical containment: the rule's segments cannot leave the root; checked all the same.
    if !full.starts_with(base) {
        return Err(
            protocol("path", handle, format!("{path:?} leaves {handle}")).with("why", "dot"),
        );
    }
    Ok(full)
}

impl Host {
    fn resolve_file(
        &self,
        handle: &str,
        path: &str,
        write: bool,
        as_root: AsRoot,
    ) -> Result<PathBuf, PluginError> {
        resolve(
            &self.roots,
            &self.context().handles,
            handle,
            path,
            write,
            as_root,
        )
    }

    /// Opens `path` under `handle` (one `context().handles` lists) in `mode`: `Read`; `Write`
    /// creates or truncates it, its parent directories made; `ReadWrite` opens it for both,
    /// created (with its parents) when missing. Refusals: the module's table.
    pub fn open(
        &self,
        handle: &str,
        path: &str,
        mode: FileMode,
    ) -> Result<HandleFile, PluginError> {
        let w = Where { handle, path };
        let read = mode == FileMode::Read;
        let full = self.resolve_file(handle, path, !read, AsRoot::File)?;
        let strict = strict(handle);
        let doing = if read { "read" } else { "written" };
        let opened = match self.strict_root(handle, path) {
            Some(root) => open_at::open_strict(root, &segments(path), mode),
            None => open_at::open_plain(&full, mode, !read && path.contains('/'), strict),
        };
        let file = match opened {
            Ok(file) => file,
            Err(OpenFail::Link) => return Err(w.link()),
            Err(OpenFail::Io(e)) => return Err(w.io(doing, e)),
            Err(OpenFail::NotRegular) => {
                let code = if strict {
                    PLUGIN_PROTOCOL
                } else {
                    PLUGIN_COMMAND_FAILED
                };
                return Err(w.error(
                    code,
                    "notRegular",
                    format!("{handle}:{path} is not a regular file"),
                ));
            }
        };
        Ok(HandleFile {
            file,
            handle: handle.to_owned(),
            path: path.to_owned(),
            mode,
        })
    }

    /// The entries of the directory `path` under `handle` (`""`: its root), sorted by name.
    pub fn list(&self, handle: &str, path: &str) -> Result<Vec<DirEntry>, PluginError> {
        let w = Where { handle, path };
        let full = self.resolve_file(handle, path, false, AsRoot::Dir)?;
        let mut out = match self.strict_root(handle, path) {
            Some(root) => open_at::list_strict(root, &segments(path)),
            None => open_at::list_plain(&full).map_err(OpenFail::Io),
        }
        .map_err(|e| w.fail("listed", e))?;
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    /// Removes `path` under `handle`: a file, a link (not what it points to) or a directory
    /// with all it holds. Never the root itself.
    pub fn remove(&self, handle: &str, path: &str) -> Result<(), PluginError> {
        let w = Where { handle, path };
        let full = self.resolve_file(handle, path, true, AsRoot::Never)?;
        match self.strict_root(handle, path) {
            Some(root) => open_at::remove_strict(root, &segments(path)),
            None => open_at::remove_plain(&full).map_err(OpenFail::Io),
        }
        .map_err(|e| w.fail("removed", e))
    }

    /// The root of a strict handle (`in`, `out`) whose `path` is under it (not `""`), for an
    /// operation [`resolve`] has passed: a link at any segment below it is refused.
    fn strict_root(&self, handle: &str, path: &str) -> Option<&Path> {
        (strict(handle) && !path.is_empty())
            .then(|| self.roots.roots.get(handle).map(PathBuf::as_path))
            .flatten()
    }
}

/// A path's segments (the relative-path rule's `/`).
fn segments(path: &str) -> Vec<&str> {
    path.split('/').collect()
}

impl HandleFile {
    /// The handle it was opened under.
    pub fn handle(&self) -> &str {
        &self.handle
    }

    /// Its path relative to the handle's root (`""` for a file handle's own file).
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn mode(&self) -> FileMode {
        self.mode
    }

    fn at(&self) -> Where<'_> {
        Where {
            handle: &self.handle,
            path: &self.path,
        }
    }

    /// Its size now.
    pub fn size(&self) -> Result<u64, PluginError> {
        Ok(self
            .file
            .metadata()
            .map_err(|e| self.at().io("read", e))?
            .len())
    }

    /// Up to `length` bytes at `offset` (fewer at the end of the file).
    pub fn read_at(&mut self, offset: u64, length: usize) -> Result<Vec<u8>, PluginError> {
        if self.mode == FileMode::Write {
            return Err(self.at().mode("read", "writing"));
        }
        let mut buf = Vec::new();
        self.file
            .seek(SeekFrom::Start(offset))
            .and_then(|_| (&mut self.file).take(length as u64).read_to_end(&mut buf))
            .map_err(|e| self.at().io("read", e))?;
        Ok(buf)
    }

    /// All of it.
    pub fn read_all(&mut self) -> Result<Vec<u8>, PluginError> {
        let size = self.size()?;
        self.read_at(0, usize::try_from(size).unwrap_or(usize::MAX))
    }

    /// Flushes it to disk.
    pub(crate) fn sync(&self) -> Result<(), PluginError> {
        crate::durable::sync_file(&self.file).map_err(|e| self.at().io("written", e))
    }

    /// Writes all of `bytes` at `offset` (the file grows as needed).
    pub fn write_at(&mut self, offset: u64, bytes: &[u8]) -> Result<(), PluginError> {
        if self.mode == FileMode::Read {
            return Err(self.at().mode("readWrite", "reading"));
        }
        self.file
            .seek(SeekFrom::Start(offset))
            .and_then(|_| self.file.write_all(bytes))
            .map_err(|e| self.at().io("written", e))
    }
}

impl Read for HandleFile {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.file.read(buf)
    }
}

impl Write for HandleFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.file.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Seek for HandleFile {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(pos)
    }
}
