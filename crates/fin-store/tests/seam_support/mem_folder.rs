//! [`MemFolder`]: a project folder kept in memory (plan Step 5.6, the folder half of Task 8).
//! A test-only second `SegmentStore`: no links, no placeholders, no identities, nothing
//! cached, so nothing to refresh.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use fin_core::CoreError;
use fin_store::folder::{
    FolderKey, Listed, Listing, Meta, Named, PublishError, ReadHow, RootProbes, SegmentStore, What,
};
use fin_store::storage_kind::StorageKind;

#[derive(Debug, Clone)]
enum Node {
    Dir,
    File(Vec<u8>, SystemTime),
}

/// The folder's files in a map; the root is always a directory. `root` names it in messages
/// and entries; `lease_root` is where the lease (not behind its own seam until plan Tasks
/// 6–7) keeps its files on disk.
#[derive(Debug)]
pub struct MemFolder {
    root: PathBuf,
    lease_root: Option<PathBuf>,
    nodes: Mutex<BTreeMap<FolderKey, Node>>,
}

fn not_found(key: &FolderKey) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, format!("{key}: not found"))
}

impl MemFolder {
    /// A folder named `root` in messages, with no lease directory.
    pub fn new(root: &Path) -> MemFolder {
        MemFolder {
            root: root.to_path_buf(),
            lease_root: None,
            nodes: Mutex::new(BTreeMap::new()),
        }
    }

    /// A folder whose lease lives on disk at `lease_root` (reported as `local_root`).
    pub fn with_lease_at(lease_root: &Path) -> MemFolder {
        MemFolder {
            lease_root: Some(lease_root.to_path_buf()),
            ..MemFolder::new(lease_root)
        }
    }

    /// Every file, by key.
    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        self.nodes
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(k, n)| match n {
                Node::File(b, _) => Some((k.as_str().to_owned(), b.clone())),
                Node::Dir => None,
            })
            .collect()
    }

    fn node(&self, key: &FolderKey) -> Option<Node> {
        if key.parent().is_none() {
            return Some(Node::Dir);
        }
        self.nodes.lock().unwrap().get(key).cloned()
    }

    /// `key`'s directory exists (`NotFound` otherwise; a file there is not a directory).
    fn parent_dir(&self, key: &FolderKey) -> io::Result<()> {
        let dir = key
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the folder itself"))?;
        match self.node(&dir) {
            Some(Node::Dir) => Ok(()),
            Some(Node::File(..)) => Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                format!("{dir}: not a directory"),
            )),
            None => Err(not_found(&dir)),
        }
    }

    fn meta(node: &Node) -> Meta {
        match node {
            Node::Dir => Meta {
                what: What::Dir,
                len: 0,
                modified: None,
                placeholder: false,
                identity: None,
            },
            Node::File(b, at) => Meta {
                what: What::File,
                len: b.len() as u64,
                modified: Some(*at),
                placeholder: false,
                identity: None,
            },
        }
    }

    /// The entries directly in `dir`, sorted by name.
    fn children(&self, dir: &FolderKey) -> io::Result<Vec<(FolderKey, Node)>> {
        match self.node(dir) {
            Some(Node::Dir) => {}
            Some(Node::File(..)) => {
                return Err(io::Error::new(
                    io::ErrorKind::NotADirectory,
                    format!("{dir}: not a directory"),
                ));
            }
            None => return Err(not_found(dir)),
        }
        Ok(self
            .nodes
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| k.parent().as_ref() == Some(dir))
            .map(|(k, n)| (k.clone(), n.clone()))
            .collect())
    }
}

impl SegmentStore for MemFolder {
    fn kind(&self) -> StorageKind {
        StorageKind::Local
    }
    fn local_root(&self) -> Option<&Path> {
        self.lease_root.as_deref()
    }
    fn describe(&self, key: &FolderKey) -> PathBuf {
        key.to_path(&self.root)
    }
    fn put_once(&self, key: &FolderKey, bytes: &[u8]) -> io::Result<()> {
        self.parent_dir(key)?;
        let mut nodes = self.nodes.lock().unwrap();
        if nodes.contains_key(key) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{key}: exists"),
            ));
        }
        nodes.insert(key.clone(), Node::File(bytes.to_vec(), SystemTime::now()));
        Ok(())
    }
    fn publish_replacing(
        &self,
        key: &FolderKey,
        bytes: &[u8],
        before_publish: &mut dyn FnMut() -> Result<(), CoreError>,
    ) -> Result<(), PublishError> {
        self.parent_dir(key).map_err(PublishError::Io)?;
        before_publish().map_err(PublishError::Refused)?;
        self.nodes
            .lock()
            .unwrap()
            .insert(key.clone(), Node::File(bytes.to_vec(), SystemTime::now()));
        Ok(())
    }
    fn read(&self, key: &FolderKey, _how: ReadHow) -> io::Result<Vec<u8>> {
        match self.node(key) {
            Some(Node::File(b, _)) => Ok(b),
            Some(Node::Dir) => Err(io::Error::other(format!("{key}: a directory"))),
            None => Err(not_found(key)),
        }
    }
    fn read_through(&self, key: &FolderKey) -> io::Result<u64> {
        self.read(key, ReadHow::Plain).map(|b| b.len() as u64)
    }
    fn stat(&self, key: &FolderKey) -> io::Result<Option<Meta>> {
        Ok(self.node(key).as_ref().map(Self::meta))
    }
    fn identity(&self, _key: &FolderKey) -> io::Result<Option<(u64, u128)>> {
        Ok(None)
    }
    fn list(&self, dir: &FolderKey) -> io::Result<Listing> {
        Ok(Listing {
            entries: self
                .children(dir)?
                .into_iter()
                .map(|(k, n)| Listed {
                    name: k.name().unwrap_or_default().to_owned(),
                    os_name: k.name().unwrap_or_default().into(),
                    key: Some(k),
                    meta: Ok(Self::meta(&n)),
                })
                .collect(),
            cut_short: None,
        })
    }
    fn list_names(&self, dir: &FolderKey, types: bool) -> io::Result<Listing<Named>> {
        Ok(Listing {
            entries: self
                .children(dir)?
                .into_iter()
                .map(|(k, n)| Named {
                    name: k.name().unwrap_or_default().to_owned(),
                    key: Some(k),
                    what: types.then(|| Ok(Self::meta(&n).what)),
                })
                .collect(),
            cut_short: None,
        })
    }
    fn is_dir(&self, dir: &FolderKey) -> bool {
        matches!(self.node(dir), Some(Node::Dir))
    }
    fn remove(&self, key: &FolderKey) -> io::Result<()> {
        let mut nodes = self.nodes.lock().unwrap();
        match nodes.get(key) {
            Some(Node::File(..)) => {
                nodes.remove(key);
                Ok(())
            }
            Some(Node::Dir) => Err(io::Error::other(format!("{key}: a directory"))),
            None => Err(not_found(key)),
        }
    }
    fn rename_noreplace(&self, from: &FolderKey, to: &FolderKey) -> io::Result<()> {
        let mut nodes = self.nodes.lock().unwrap();
        if nodes.contains_key(to) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{to}: exists"),
            ));
        }
        match nodes.remove(from) {
            Some(n @ Node::File(..)) => {
                nodes.insert(to.clone(), n);
                Ok(())
            }
            Some(n) => {
                nodes.insert(from.clone(), n);
                Err(io::Error::other(format!("{from}: a directory")))
            }
            None => Err(not_found(from)),
        }
    }
    fn remove_empty_root(&self) -> io::Result<()> {
        if self.nodes.lock().unwrap().is_empty() {
            Ok(())
        } else {
            Err(io::Error::other("the folder is not empty"))
        }
    }
    fn make_dir(&self, dir: &FolderKey) -> io::Result<()> {
        let mut nodes = self.nodes.lock().unwrap();
        let mut at = FolderKey::root();
        for s in dir.segments_iter() {
            at = at.child(s)?;
            match nodes.get(&at) {
                Some(Node::Dir) => {}
                Some(Node::File(..)) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        format!("{at}: a file"),
                    ));
                }
                None => {
                    nodes.insert(at.clone(), Node::Dir);
                }
            }
        }
        Ok(())
    }
    fn sync_dir(&self, dir: &FolderKey) -> io::Result<()> {
        if self.is_dir(dir) {
            Ok(())
        } else {
            Err(not_found(dir))
        }
    }
    fn refresh_listing(&self, _dir: &FolderKey) -> Option<FolderKey> {
        None
    }
    fn validate(&self, _dirs: &[FolderKey]) -> io::Result<()> {
        Ok(())
    }
    fn missing_file_retry(&self) -> (Duration, bool) {
        (Duration::ZERO, false)
    }
    fn refresh_root(&self, _left: &mut RootProbes) {}
}
