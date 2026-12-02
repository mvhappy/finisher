//! `fin project recover --import` reading a directory of segments (plan 4B Task 16, S1): the
//! scanner's limits. The rest of `--import` is `recover.rs`'s.

use crate::integration_support;

use std::fs;

use fin_store::RecoverReq;
use integration_support::*;

/// A `.fseg` above the scanner's segment cap is skipped as too large, never read whole.
#[test]
fn import_skips_a_segment_above_the_cap() {
    let e = env();
    let a = e.create("a");
    let mut f = e.open("f");
    let moved = e.root.join("moved");
    fs::create_dir_all(&moved).unwrap();
    let huge = fs::File::create(moved.join("huge.fseg")).unwrap();
    huge.set_len(64 << 20).unwrap();
    let r = f
        .recover(RecoverReq {
            tx_id: "imp".into(),
            author: "test".into(),
            create: None,
            import_dir: Some(moved),
            dismiss: None,
            dry_run: false,
        })
        .unwrap();
    assert_eq!(r.imported, 0);
    assert_eq!(r.skipped_files.len(), 1, "{:?}", r.skipped_files);
    assert!(
        r.skipped_files[0].reason.starts_with("too large"),
        "{:?}",
        r.skipped_files
    );
    drop(a);
}
