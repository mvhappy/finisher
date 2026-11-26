//! Folders for the seam tests (`tests/folder_seam.rs`, plan Tasks 3–5): wrappers around
//! `LocalFolder` ([`Recording`] logs every call it is given; [`Failing`] fails reads,
//! listings and stats once armed) and [`mem_folder::MemFolder`], a second implementation. The wrappers report the wrapped folder's root, so a store accepts them with the default
//! lease authority (`OpenOptions::folder_for`).
#![allow(dead_code)]

pub mod mem_folder;
pub mod mem_lease;

use std::io;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Duration;

use fin_core::CoreError;
use fin_store::folder::{
    FolderKey, Listing, LocalFolder, Meta, Named, PublishError, ReadHow, RootProbes, SegmentStore,
};
use fin_store::storage_kind::StorageKind;

/// One call: the method and the key (`from -> to` for a rename).
pub type Call = (&'static str, String);

/// Runs just before a [`Recording`]'s `publish_replacing` calls its caller's check.
pub type Hook = Box<dyn FnMut() + Send>;

/// A [`LocalFolder`] that logs its calls.
#[derive(Debug)]
pub struct Recording {
    pub inner: LocalFolder,
    log: Mutex<Vec<Call>>,
    /// The bytes last written to each key through `put_once` or `publish_replacing`.
    written: Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
    before_publish: Mutex<Option<HookCell>>,
    on_read: Mutex<Option<ReadHookCell>>,
}

/// Runs on every `read` and `read_through` of a [`Recording`], with the key.
pub type ReadHook = Box<dyn FnMut(&str) + Send>;

/// A [`ReadHook`] (not `Debug`).
pub struct ReadHookCell(ReadHook);

impl std::fmt::Debug for ReadHookCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReadHookCell")
    }
}

/// A [`Hook`] (not `Debug`).
pub struct HookCell(Hook);

impl std::fmt::Debug for HookCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HookCell")
    }
}

impl Recording {
    pub fn local(root: &Path) -> Recording {
        Recording {
            inner: LocalFolder::open(root.to_path_buf()),
            log: Mutex::new(Vec::new()),
            written: Mutex::default(),
            before_publish: Mutex::new(None),
            on_read: Mutex::new(None),
        }
    }

    /// `hook` runs on every read from now on (`None`: no more).
    pub fn on_read(&self, hook: Option<ReadHook>) {
        *self.on_read.lock().unwrap() = hook.map(ReadHookCell);
    }

    fn read_hook(&self, key: &FolderKey) {
        if let Some(ReadHookCell(h)) = self.on_read.lock().unwrap().as_mut() {
            h(key.as_str());
        }
    }

    /// The bytes last written to each key through the trait.
    pub fn written(&self) -> std::collections::BTreeMap<String, Vec<u8>> {
        self.written.lock().unwrap().clone()
    }

    fn wrote(&self, key: &FolderKey, bytes: &[u8]) {
        self.written
            .lock()
            .unwrap()
            .insert(key.as_str().to_owned(), bytes.to_vec());
    }

    pub fn calls(&self) -> Vec<Call> {
        self.log.lock().unwrap().clone()
    }

    /// The keys `method` was called with.
    pub fn keys(&self, method: &str) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|c| c.0 == method)
            .map(|c| c.1)
            .collect()
    }

    /// `hook` runs once, in the next `publish_replacing`, between staging and the check.
    pub fn before_next_publish(&self, hook: Hook) {
        *self.before_publish.lock().unwrap() = Some(HookCell(hook));
    }

    fn note(&self, method: &'static str, key: &FolderKey) {
        self.log
            .lock()
            .unwrap()
            .push((method, key.as_str().to_owned()));
    }
}

impl SegmentStore for Recording {
    fn kind(&self) -> StorageKind {
        self.inner.kind()
    }
    fn local_root(&self) -> Option<&Path> {
        self.inner.local_root()
    }
    fn describe(&self, key: &FolderKey) -> std::path::PathBuf {
        self.inner.describe(key)
    }
    fn put_once(&self, key: &FolderKey, bytes: &[u8]) -> io::Result<()> {
        self.note("put_once", key);
        let r = self.inner.put_once(key, bytes);
        if r.is_ok() {
            self.wrote(key, bytes);
        }
        r
    }
    fn publish_replacing(
        &self,
        key: &FolderKey,
        bytes: &[u8],
        before_publish: &mut dyn FnMut() -> Result<(), CoreError>,
    ) -> Result<(), PublishError> {
        self.note("publish_replacing", key);
        let mut hook = self.before_publish.lock().unwrap().take();
        let mut check = || {
            if let Some(HookCell(h)) = hook.as_mut() {
                h();
            }
            before_publish()
        };
        let r = self.inner.publish_replacing(key, bytes, &mut check);
        if r.is_ok() {
            self.wrote(key, bytes);
        }
        r
    }
    fn read(&self, key: &FolderKey, how: ReadHow) -> io::Result<Vec<u8>> {
        self.note("read", key);
        self.read_hook(key);
        self.inner.read(key, how)
    }
    fn read_through(&self, key: &FolderKey) -> io::Result<u64> {
        self.note("read_through", key);
        self.read_hook(key);
        self.inner.read_through(key)
    }
    fn stat(&self, key: &FolderKey) -> io::Result<Option<Meta>> {
        self.note("stat", key);
        self.inner.stat(key)
    }
    fn identity(&self, key: &FolderKey) -> io::Result<Option<(u64, u128)>> {
        self.note("identity", key);
        self.inner.identity(key)
    }
    fn list(&self, dir: &FolderKey) -> io::Result<Listing> {
        self.note("list", dir);
        self.inner.list(dir)
    }
    fn list_names(&self, dir: &FolderKey, types: bool) -> io::Result<Listing<Named>> {
        self.note("list_names", dir);
        self.inner.list_names(dir, types)
    }
    fn is_dir(&self, dir: &FolderKey) -> bool {
        self.note("is_dir", dir);
        self.inner.is_dir(dir)
    }
    fn remove(&self, key: &FolderKey) -> io::Result<()> {
        self.note("remove", key);
        self.inner.remove(key)
    }
    fn rename_noreplace(&self, from: &FolderKey, to: &FolderKey) -> io::Result<()> {
        self.log
            .lock()
            .unwrap()
            .push(("rename_noreplace", format!("{from} -> {to}")));
        self.inner.rename_noreplace(from, to)
    }
    fn remove_empty_root(&self) -> io::Result<()> {
        self.note("remove_empty_root", &FolderKey::root());
        self.inner.remove_empty_root()
    }
    fn make_dir(&self, dir: &FolderKey) -> io::Result<()> {
        self.note("make_dir", dir);
        self.inner.make_dir(dir)
    }
    fn sync_dir(&self, dir: &FolderKey) -> io::Result<()> {
        self.note("sync_dir", dir);
        self.inner.sync_dir(dir)
    }
    fn refresh_listing(&self, dir: &FolderKey) -> Option<FolderKey> {
        self.note("refresh_listing", dir);
        self.inner.refresh_listing(dir)
    }
    fn validate(&self, dirs: &[FolderKey]) -> io::Result<()> {
        for d in dirs {
            self.note("validate", d);
        }
        self.inner.validate(dirs)
    }
    fn missing_file_retry(&self) -> (Duration, bool) {
        self.inner.missing_file_retry()
    }
    fn refresh_root(&self, left: &mut RootProbes) {
        self.note("refresh_root", &FolderKey::root());
        self.inner.refresh_root(left);
    }
}

/// A [`LocalFolder`] whose reads, listings and stats fail (`ErrorKind::Other`) once armed,
/// and whose `validate` can be made to fail after a number of calls (a link swapped in).
#[derive(Debug)]
pub struct Failing {
    pub inner: LocalFolder,
    armed: AtomicBool,
    /// Armed for reads, listings and stats only: `is_dir` still answers.
    reads_only: AtomicBool,
    /// `validate` calls left before it fails; negative: never fails. Counts every call.
    validations_left: AtomicI64,
    validations: AtomicI64,
    /// A fault on the listings under `.finisher/segments` only ([`Failing::fault_segment_listings`]).
    segment_listings: Mutex<Option<ListingFault>>,
}

/// How [`Failing`] breaks a segment listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListingFault {
    /// The listing fails part way: no entries, and `cut_short` set (the iterator's error).
    CutShort,
    /// The listing fails as a whole (`ErrorKind::Other`).
    Fails,
    /// `validate` of a directory there fails with an error that is not a link (an `lstat`
    /// refused: EACCES, EIO).
    Unvalidated,
    /// Every entry's type cannot be read (`Named::what` is `Some(Err)`: an `lstat` fallback
    /// for DT_UNKNOWN that fails).
    UnknownType,
}

impl Failing {
    pub fn local(root: &Path) -> Failing {
        Failing {
            inner: LocalFolder::open(root.to_path_buf()),
            armed: AtomicBool::new(false),
            reads_only: AtomicBool::new(false),
            validations_left: AtomicI64::new(-1),
            validations: AtomicI64::new(0),
            segment_listings: Mutex::new(None),
        }
    }

    /// Breaks every listing of `.finisher/segments` and below (`None`: whole listings again).
    pub fn fault_segment_listings(&self, fault: Option<ListingFault>) {
        *self.segment_listings.lock().unwrap() = fault;
    }

    fn listing_fault<E>(
        &self,
        dir: &FolderKey,
        l: io::Result<Listing<E>>,
    ) -> io::Result<Listing<E>> {
        let under = dir.to_string().starts_with(".finisher/segments");
        match *self.segment_listings.lock().unwrap() {
            Some(ListingFault::Fails) if under => {
                Err(io::Error::other("the segment listing fails (test)"))
            }
            Some(ListingFault::CutShort) if under => Ok(Listing {
                entries: Vec::new(),
                cut_short: Some(io::Error::other("the segment listing was cut short (test)")),
            }),
            _ => l,
        }
    }

    /// [`ListingFault::UnknownType`] on a typed listing under `.finisher/segments`.
    fn type_fault(&self, dir: &FolderKey, mut l: Listing<Named>) -> Listing<Named> {
        let under = dir.to_string().starts_with(".finisher/segments");
        if under && *self.segment_listings.lock().unwrap() == Some(ListingFault::UnknownType) {
            for e in &mut l.entries {
                if e.what.is_some() {
                    e.what = Some(Err(io::Error::other("the type cannot be read (test)")));
                }
            }
        }
        l
    }

    /// [`ListingFault::Unvalidated`] on a directory under `.finisher/segments`.
    fn validate_fault(&self, dirs: &[FolderKey]) -> io::Result<()> {
        let under = dirs
            .iter()
            .any(|d| d.to_string().starts_with(".finisher/segments"));
        if under && *self.segment_listings.lock().unwrap() == Some(ListingFault::Unvalidated) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        Ok(())
    }

    pub fn arm(&self, on: bool) {
        self.armed.store(on, Ordering::SeqCst);
        self.reads_only.store(false, Ordering::SeqCst);
    }

    /// Arms reads, listings and stats; `is_dir` keeps answering, so a caller gets past its
    /// "is the folder there" check to the reads themselves.
    pub fn arm_reads(&self, on: bool) {
        self.armed.store(on, Ordering::SeqCst);
        self.reads_only.store(on, Ordering::SeqCst);
    }

    /// `validate` succeeds `n` more times, then fails until reset with a negative `n`.
    pub fn fail_validate_after(&self, n: i64) {
        self.validations_left.store(n, Ordering::SeqCst);
    }

    /// `validate` calls so far.
    pub fn validations(&self) -> i64 {
        self.validations.load(Ordering::SeqCst)
    }

    fn check(&self) -> io::Result<()> {
        if self.armed.load(Ordering::SeqCst) {
            return Err(io::Error::other("the folder is failing (test)"));
        }
        Ok(())
    }
}

impl SegmentStore for Failing {
    fn kind(&self) -> StorageKind {
        self.inner.kind()
    }
    fn local_root(&self) -> Option<&Path> {
        self.inner.local_root()
    }
    fn describe(&self, key: &FolderKey) -> std::path::PathBuf {
        self.inner.describe(key)
    }
    fn put_once(&self, key: &FolderKey, bytes: &[u8]) -> io::Result<()> {
        self.inner.put_once(key, bytes)
    }
    fn publish_replacing(
        &self,
        key: &FolderKey,
        bytes: &[u8],
        before_publish: &mut dyn FnMut() -> Result<(), CoreError>,
    ) -> Result<(), PublishError> {
        self.inner.publish_replacing(key, bytes, before_publish)
    }
    fn read(&self, key: &FolderKey, how: ReadHow) -> io::Result<Vec<u8>> {
        self.check()?;
        self.inner.read(key, how)
    }
    fn read_through(&self, key: &FolderKey) -> io::Result<u64> {
        self.check()?;
        self.inner.read_through(key)
    }
    fn stat(&self, key: &FolderKey) -> io::Result<Option<Meta>> {
        self.check()?;
        self.inner.stat(key)
    }
    fn identity(&self, key: &FolderKey) -> io::Result<Option<(u64, u128)>> {
        self.check()?;
        self.inner.identity(key)
    }
    fn list(&self, dir: &FolderKey) -> io::Result<Listing> {
        self.check()?;
        self.listing_fault(dir, self.inner.list(dir))
    }
    fn list_names(&self, dir: &FolderKey, types: bool) -> io::Result<Listing<Named>> {
        self.check()?;
        self.listing_fault(dir, self.inner.list_names(dir, types))
            .map(|l| self.type_fault(dir, l))
    }
    fn is_dir(&self, dir: &FolderKey) -> bool {
        (self.reads_only.load(Ordering::SeqCst) || self.check().is_ok()) && self.inner.is_dir(dir)
    }
    fn remove(&self, key: &FolderKey) -> io::Result<()> {
        self.inner.remove(key)
    }
    fn rename_noreplace(&self, from: &FolderKey, to: &FolderKey) -> io::Result<()> {
        self.inner.rename_noreplace(from, to)
    }
    fn remove_empty_root(&self) -> io::Result<()> {
        self.inner.remove_empty_root()
    }
    fn make_dir(&self, dir: &FolderKey) -> io::Result<()> {
        self.inner.make_dir(dir)
    }
    fn sync_dir(&self, dir: &FolderKey) -> io::Result<()> {
        self.inner.sync_dir(dir)
    }
    fn refresh_listing(&self, dir: &FolderKey) -> Option<FolderKey> {
        self.inner.refresh_listing(dir)
    }
    fn validate(&self, dirs: &[FolderKey]) -> io::Result<()> {
        self.validations.fetch_add(1, Ordering::SeqCst);
        let left = self.validations_left.load(Ordering::SeqCst);
        if left == 0 {
            return Err(io::Error::other("a link was swapped in (test)"));
        }
        if left > 0 {
            self.validations_left.fetch_sub(1, Ordering::SeqCst);
        }
        self.validate_fault(dirs)?;
        self.inner.validate(dirs)
    }
    fn missing_file_retry(&self) -> (Duration, bool) {
        self.inner.missing_file_retry()
    }
    fn refresh_root(&self, left: &mut RootProbes) {
        self.inner.refresh_root(left);
    }
}
