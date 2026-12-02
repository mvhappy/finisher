//! Replay property (spec §4.6 prop 5; plan 4B Task 20, widened by its review): a generated log
//! written through the store, with edits by several authors, branches forked at the head, at a
//! checkpoint or at an earlier seq, archiving and restoring, undos, redos, `undo --to`,
//! checkpoints, merges and cherry-picks in any direction (into the parent, a child or a
//! sibling), reverts, and partial imports by a follower along the way. Replaying each branch
//! from its first snapshot (`apply_committed`) gives its live head; the writer verifies; and the
//! follower, after a last import, has the same heads, branch index, `merged` states and undo
//! stacks, and verifies. Branches are on their own logs (U2 stage 2, spec 4 §4.9.6 "Done"): no
//! `branch` or `branchSet` record sits on any log but its own branch's, in either database or
//! in the folder's segments (foreign archives excepted).
//!
//! The log also carries 4C ops (overwrite inserts, every trim mode, slip, split, ripple and
//! overwrite moves across tracks, slide, links, transitions, params, effects, keyframes,
//! captions, styles) and font pins (catalog and asset, with the same-hash re-pin).
//!
//! 16 cases by default (about 5 s in a debug build); `PROPTEST_CASES=300` for a stress run.

use crate::integration_support;
use crate::props_common;

use fin_core::AssetKind;
use fin_store::{MAIN, Store};
use integration_support as is;
use props_common::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(config(16))]
    #[test]
    fn replay_and_export_import_roundtrip(
        mut acts in prop::collection::vec(act(), 4..26),
        at in any::<prop::sample::Index>(),
        cp in 0usize..4,
    ) {
        // Every log has a branch, a checkpoint somewhere and a merge of the first branch into
        // its parent at the end.
        acts.insert(0, Act::Branch { from: 0, at: 0 });
        acts.insert(1 + at.index(acts.len()), Act::Checkpoint { b: cp });
        acts.push(Act::Merge { from: 1, into: 5, skip: true });
        let e = is::env();
        let s = setup(&e);
        let mut run = Script {
            s,
            branches: vec![MAIN.to_string()],
            n: 0,
            merges: vec![],
            kinds: Default::default(),
        };
        // The follower, opened at the first partial import.
        let mut f0: Option<Store> = None;
        for act in &acts {
            run.step(act)?;
            if matches!(act, Act::Sync) {
                e.flush(&mut run.s);
                let f = f0.get_or_insert_with(|| e.open("f"));
                e.poll(f);
            }
        }
        let mut s = run.s;
        assert_replays(&s)?;
        assert_own_logs(&s, &e.dir)?;
        prop_assert_eq!(is::bare_minted_id(&s), None);
        let v = s.verify();
        prop_assert!(v.ok, "{v:?}");

        e.flush(&mut s);
        let mut f = f0.unwrap_or_else(|| e.open("f"));
        e.poll(&mut f);
        prop_assert_eq!(heads(&f), heads(&s));
        assert_replays(&f)?;
        assert_own_logs(&f, &e.dir)?;
        prop_assert_eq!(is::bare_minted_id(&f), None);
        for b in s.branches(true).unwrap() {
            for a in AUTHORS {
                prop_assert_eq!(
                    f.undo_stacks(&b.id, &fin_core::history::stack_key(a)).unwrap(),
                    s.undo_stacks(&b.id, &fin_core::history::stack_key(a)).unwrap(),
                    "stacks of {} on {}", a, b.id
                );
            }
        }
        let v = f.verify();
        prop_assert!(v.ok, "{v:?}");
    }
}

/// Op kinds the generated edits must reach (checked over a fixed-seed run).
const KINDS: &[&str] = &[
    "item.insert",
    "item.delete",
    "item.trim",
    "item.slip",
    "item.split",
    "item.move",
    "item.slide",
    "item.link",
    "item.unlink",
    "transition.set",
    "transition.remove",
    "param.set",
    "effect.add",
    "effect.move",
    "effect.remove",
    "keyframe.set",
    "keyframe.remove",
    "caption.setText",
    "caption.split",
    "caption.merge",
    "caption.setStyle",
    "style.add",
    "style.set",
    "font.pin",
    "asset.add",
];

/// The generator reaches the 4C ops, font pins and a font asset: a fixed-seed run of 32
/// scripts of edits through the store commits every listed kind, and the genesis itself pins
/// fonts from a catalog and from an asset.
#[test]
fn generator_reaches_4c_ops_font_pins_and_font_asset() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::{Config, TestRunner};
    let mut runner = TestRunner::new_with_rng(
        Config::default(),
        proptest::test_runner::TestRng::from_seed(
            proptest::test_runner::RngAlgorithm::ChaCha,
            &[7; 32],
        ),
    );
    let strat = prop::collection::vec(act(), 24..40);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..32 {
        let acts = strat.new_tree(&mut runner).unwrap().current();
        let e = is::env();
        let s = setup(&e);
        let head = s.snapshot(MAIN).unwrap().1;
        assert!(head.fonts.pins.len() >= 2, "{:?}", head.fonts);
        assert!(head.assets.values().any(|a| a.kind == AssetKind::Font));
        let mut run = Script {
            s,
            branches: vec![MAIN.to_string()],
            n: 0,
            merges: vec![],
            kinds: Default::default(),
        };
        for act in &acts {
            if matches!(act, Act::Edit { .. }) {
                run.step(act).unwrap();
            }
        }
        seen.extend(run.kinds);
    }
    for kind in KINDS {
        assert!(seen.contains(*kind), "never generated {kind}; saw {seen:?}");
    }
}

/// Regression: with no clips (or no video track) the move and link arms indexed an empty
/// collection (`k2 % 0`) instead of yielding no op.
#[test]
fn realise_without_clips_or_video_tracks_yields_no_op() {
    let e = is::env();
    let s = setup(&e);
    let mut p = s.snapshot(MAIN).unwrap().1;
    p.timelines[0]
        .tracks
        .iter_mut()
        .for_each(|t| t.items.clear());
    for what in [13, 14, 15, 17] {
        assert!(
            realise(&p, what, 3, 5, 1, 0).is_none(),
            "empty items, arm {what}"
        );
    }
    p.timelines[0].tracks.clear();
    for what in [13, 14, 15, 17] {
        assert!(
            realise(&p, what, 3, 5, 1, 0).is_none(),
            "no tracks, arm {what}"
        );
    }
}
