//! The folder snapshots a rebuild offers as seeds (`.finisher/snapshots/<branch>/*.fsnap`,
//! spec §3.4). Only files that verify, whose name, directory and header agree, that belong
//! to this project, name the genesis the rebuild starts from (`genesisHash`) and whose
//! state upcasts are offered; whether one seeds is decided against
//! the resolved chain (`import::apply`, step 3).

use crate::folder::{FolderKey, ReadHow, SegmentStore, What};
use crate::import::Seed;
use crate::names::{SnapName, hash12};
use crate::scan::SNAPSHOT_CAP;
use crate::snapfile;

pub(super) fn read(folder: &dyn SegmentStore, project_id: &str, genesis_hash: &str) -> Vec<Seed> {
    let mut out = vec![];
    // Never through a link (`crate::reserved`): a linked `snapshots/` or branch directory
    // offers nothing.
    for dir in folder.subdirs(&FolderKey::snapshots_root()) {
        let Some(branch) = dir.name().map(str::to_owned) else {
            continue;
        };
        if folder.validate(std::slice::from_ref(&dir)).is_err() {
            continue;
        }
        let Ok(files) = folder.list_names(&dir, false) else {
            continue;
        };
        for f in files.entries {
            let Some(key) = f.key else {
                continue;
            };
            let Some(name) = key.name().and_then(SnapName::parse) else {
                continue;
            };
            let Ok(Some(meta)) = folder.stat(&key) else {
                continue;
            };
            if meta.what != What::File || meta.len > SNAPSHOT_CAP {
                continue;
            }
            // Reading a placeholder downloads it; a first read that times out is retried.
            let Ok(bytes) = folder.read(&key, ReadHow::Hydrating) else {
                continue;
            };
            let Ok(snap) = snapfile::decode(&bytes) else {
                continue;
            };
            let h = &snap.header;
            if h.branch != branch
                || h.project_id != project_id
                || h.seq != name.seq()
                || hash12(&snap.hash) != Some(name.hash12())
                || h.min_reader_version > snapfile::READER_VERSION
                || h.genesis_hash != genesis_hash
            {
                continue;
            }
            let Some(value) = snapfile::body_value(&snap) else {
                continue;
            };
            // A newer snapshot (`NEWER_FORMAT`) is derived data: passed over like a damaged one,
            // and the records replay instead (arch D39).
            let Ok(project) = fin_core::upcast_snapshot(value) else {
                continue;
            };
            if project.id != project_id {
                continue;
            }
            out.push(Seed {
                branch: branch.clone(),
                seq: h.seq,
                tx_hash: h.tx_hash.clone(),
                project,
            });
        }
    }
    out
}
