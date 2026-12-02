//! A timing of the seen-rev judgment (arch D41, #303, #609): one rewind-and-judge pass over the
//! largest window judged (`SEEN_WINDOW_MAX` records) and over four times as many, on a large
//! project, for a write with no trims, with 2 and with 40 (each reads its swept range, #789).
//! Ignored: run it by hand,
//! `cargo test --release -p fin-core --test all seen_rev_bench:: -- --ignored --nocapture`.

use crate::common;

use std::time::Instant;

use common::*;
use fin_core::rebase::{Judge, SEEN_WINDOW_MAX, Window, rewind};
use fin_core::{
    ApplyMode, CommittedTx, Edge, InsertMode, ItemBody, ItemInsert, MemIds, Op, ParamSet,
    ParamValue, Project, Rational, TrackAdd, TrackKind, apply_tx_mode,
};

const TRACKS: usize = 20;
const ITEMS: usize = 2000;

fn clip(id: &str, track: &str, at: i64) -> Op {
    ItemInsert {
        id: id.into(),
        track: track.into(),
        at: secs(at),
        duration: secs(10),
        mode: InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: "a1".into(),
            source_in: Rational::zero(),
            speed: secs(1),
        },
    }
    .into()
}

/// 2000 clips of 10 s over 20 video tracks.
fn large() -> Project {
    let mut ops = vec![av_asset("$a", secs(100_000))];
    for t in 0..TRACKS {
        ops.push(
            TrackAdd {
                id: format!("$t{t}"),
                timeline: "tl1".into(),
                kind: TrackKind::Video,
                index: None,
                name: None,
            }
            .into(),
        );
    }
    let p = apply(&project(), ops).project;
    let tracks: Vec<String> = p.timelines[0].tracks[2..]
        .iter()
        .map(|t| t.id.clone())
        .collect();
    let mut ops = Vec::new();
    for k in 0..ITEMS {
        let t = &tracks[k % TRACKS];
        ops.push(clip(&format!("$c{k}"), t, (k / TRACKS) as i64 * 10));
    }
    apply(&p, ops).project
}

#[test]
#[ignore = "a timing, run by hand in release mode"]
fn rewind_and_judge_a_full_window() {
    let base = large();
    for window in [SEEN_WINDOW_MAX, 4 * SEEN_WINDOW_MAX] {
        for trims in [0, 2, 40] {
            time(&base, window, trims);
        }
    }
}

fn time(base: &Project, window: usize, trims: usize) {
    let items: Vec<String> = base.timelines[0]
        .tracks
        .iter()
        .flat_map(|t| t.items.iter().map(|i| i.id.clone()))
        .collect();
    // Bob's records: an opacity change or a trim of the end of some clip.
    let mut head = base.clone();
    let mut ids = MemIds::after(&head);
    let (mut records, mut inverses) = (Vec::new(), Vec::new());
    for r in 0..window {
        let item = &items[(r * 37) % items.len()];
        let op: Op = if r % 2 == 0 {
            ParamSet {
                item: item.clone(),
                path: "opacity".into(),
                value: Some(ParamValue::Number(0.5)),
            }
            .into()
        } else {
            trim(item, Edge::End, secs(-1))
        };
        let mut t = tx(vec![op]);
        t.author = "bob".into();
        t.tx_id = format!("b{r}");
        let a = apply_tx_mode(&head, &t, &mut ids, ApplyMode::Client).unwrap();
        records.push(CommittedTx {
            min_schema_version: None,
            rev: r as u64 + 1,
            tx: t,
            diff: a.diff,
            bindings: a.bindings,
            link: None,
        });
        inverses.push(a.inverse);
        head = a.project;
    }
    // Alice read rev 0 and writes at the head: an overwrite on track 3, an opacity and
    // `trims` ripple trims of the end of some clip.
    let mut ops = vec![
        clip("$x", &base.timelines[0].tracks[3].id, 5),
        ParamSet {
            item: items[1].clone(),
            path: "opacity".into(),
            value: Some(ParamValue::Number(0.3)),
        }
        .into(),
    ];
    for k in 0..trims {
        ops.push(trim(
            &items[(k * 53 + 11) % items.len()],
            Edge::End,
            secs(-1),
        ));
    }
    let mut t = tx(ops);
    t.author = "alice".into();
    t.base_rev = window as u64;
    let own = apply_tx_mode(&head, &t, &mut MemIds::after(&head), ApplyMode::Client)
        .unwrap()
        .diff;
    let w = Window {
        base: &head,
        before: &records,
        after: &[],
        mode: Some(ApplyMode::Client),
        own_copies: &[],
    };
    let inv: Vec<&[Op]> = inverses.iter().map(Vec::as_slice).collect();
    let start = Instant::now();
    let mut judge = Judge::new(&t, &own, &w).unwrap();
    let mut rewound = std::time::Duration::ZERO;
    let mut stepped = std::time::Duration::ZERO;
    let mut last = Instant::now();
    rewind(&t.tx_id, &head, &inv, |i, b, a| {
        rewound += last.elapsed();
        let s = Instant::now();
        let r = judge.step(i, b, a);
        stepped += s.elapsed();
        last = Instant::now();
        r
    })
    .unwrap();
    let found = judge.finish().unwrap();
    let total = start.elapsed();
    // What copying the project once per record would cost (the rewind before #609).
    let c = Instant::now();
    for _ in 0..window {
        std::hint::black_box(head.clone());
    }
    let clones = c.elapsed();
    eprintln!(
        "{window} records, {ITEMS} items on {TRACKS} tracks, {trims} trims: {total:?} in all \
         (rewind {rewound:?}; judge steps {stepped:?}; {window} project clones would take \
         {clones:?}); conflicts: {}",
        found.map_or(0, |c| c.as_slice().len())
    );
}
