//! #509: an index row never stands over another commit's files after a power loss. The index is
//! SQLite WAL with `synchronous=NORMAL`: a power loss keeps a prefix of its transactions, so a
//! lost gc delete takes the later commit's insert with it. The commit makes the index durable
//! before it places files; the test takes the main database file alone (every unsynced WAL
//! frame lost) at that point, as the worst state a power loss can leave.

#![allow(dead_code)]
#![allow(clippy::disallowed_methods)]

#[path = "../src/analysis/adopt.rs"]
mod adopt;
mod analysis_support;
#[path = "../src/analysis/commit.rs"]
mod commit;
#[path = "../src/analysis/index.rs"]
mod index;
#[path = "../src/analysis/retain.rs"]
mod retain;
#[path = "../src/analysis/store.rs"]
mod store;

use std::fs;

use analysis_support::*;
use fin_core::analysis::BuiltinArtifactKind;

#[test]
fn a_lost_delete_cannot_stand_over_a_recommit() {
    let fx = Fx::new();
    let r = recipe("fp:1", 1);
    let id = r.artifact_ref(BuiltinArtifactKind::Transcript).to_string();
    let (mut cache, _) = fx.open(None);
    let mut x = fx.job("j1", &r, &transcript_bytes(3));
    x.projects = vec!["p1".into()];
    cache.commit(&x).unwrap();
    drop(cache);
    // The gc's delete sits in the WAL; the next commit of the ref writes other bytes.
    let (mut cache, _) = fx.open(None);
    assert_eq!(cache.gc(Some(0)).unwrap().evicted, 1);
    let db = fx.root().join("index.db");
    let copy = fx.data.join("index.db.at-place");
    let (from, to) = (db.clone(), copy.clone());
    cache.faults.before_place = Some(Box::new(move || {
        fs::copy(&from, &to).unwrap();
    }));
    let mut y = fx.job("j2", &r, &transcript_bytes(4));
    y.projects = vec!["p2".into()];
    cache.commit(&y).unwrap();
    drop(cache);
    // The power loss: the main file as it was when the pair was placed, no WAL.
    fs::copy(&copy, &db).unwrap();
    for ext in ["-wal", "-shm"] {
        let _ = fs::remove_file(fx.root().join(format!("index.db{ext}")));
    }
    let (mut cache, adopted) = fx.open(None);
    assert_eq!((adopted.adopted, adopted.dropped), (1, 0));
    let got = cache.get(&id, None).unwrap().unwrap();
    assert_eq!(
        (got.content_blake3.as_str(), got.bytes),
        (y.content_blake3.as_str(), y.bytes)
    );
    assert!(cache.get(&id, Some("p1")).unwrap().is_none());
    assert!(cache.projects_of(&id).unwrap().is_empty());
    // A recommit of the old bytes answers the entry the files hold.
    let again = cache.commit(&x).unwrap();
    assert!(again.existed);
    assert_eq!(again.entry.content_blake3, y.content_blake3);
}

#[test]
fn the_commits_own_delete_is_durable_before_it_places_files() {
    // Row X whose files went: the commit deletes it, then places Y (pins the sync after that
    // delete, not before it).
    let fx = Fx::new();
    let r = recipe("fp:1", 1);
    let artifact = r.artifact_ref(BuiltinArtifactKind::Transcript);
    let id = artifact.to_string();
    let (mut cache, _) = fx.open(None);
    let mut x = fx.job("j1", &r, &transcript_bytes(3));
    x.projects = vec!["p1".into()];
    cache.commit(&x).unwrap();
    drop(cache);
    let (mut cache, _) = fx.open(None);
    fs::remove_file(cache.file_of(&artifact)).unwrap();
    fs::remove_file(cache.meta_of(&artifact)).unwrap();
    let db = fx.root().join("index.db");
    let copy = fx.data.join("index.db.at-place");
    let (from, to) = (db.clone(), copy.clone());
    cache.faults.before_place = Some(Box::new(move || {
        fs::copy(&from, &to).unwrap();
    }));
    let y = fx.job("j2", &r, &transcript_bytes(4));
    assert!(!cache.commit(&y).unwrap().existed);
    drop(cache);
    fs::copy(&copy, &db).unwrap();
    for ext in ["-wal", "-shm"] {
        let _ = fs::remove_file(fx.root().join(format!("index.db{ext}")));
    }
    let (mut cache, adopted) = fx.open(None);
    assert_eq!((adopted.adopted, adopted.dropped), (1, 0));
    assert_eq!(
        cache.get(&id, None).unwrap().unwrap().content_blake3,
        y.content_blake3
    );
    assert!(cache.projects_of(&id).unwrap().is_empty());
}
