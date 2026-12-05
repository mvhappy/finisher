//! The session's reads for a client store (sub-project 9 Task 6): what changed since the last
//! take, and the entities by id, over the speculative state.
//!
//! [`Mirror`] is a client store in miniature: it holds the flat entities, and follows the session
//! by the protocol alone (read the changed ids again, an id that does not come back is gone,
//! move every other item of a shifted track). Each step checks it against the full read, so a
//! report that leaves anything out fails here.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;

use fin_core::patch::{PatchKind, flatten};
use fin_core::{
    AssetAdd, CommittedTx, DeleteMode, Edge, EntityKind, FontFormat, FontPin, FontPinOp,
    FontSource, InsertMode, ItemBody, ItemDelete, ItemInsert, ItemTrim, MemIds, Op, Project,
    Rational, SCHEMA_VERSION, TrimMode, Tx, VideoInfo, apply_tx, font_key, new_project,
};
use fin_wasm::core::changes::{CHANGES_MAX, Changes, Entities, Ids, TrackShift};
use fin_wasm::core::session::Session;
use serde_json::{Value, json};

/// A sampled fingerprint (arch D40).
const FP2: &str = "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f";

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

fn tx(id: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "other".into(),
        branch: "main".into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

fn ops(v: Value) -> Vec<Op> {
    serde_json::from_value(v).unwrap()
}

/// The server: a project at a rev, committing as the store does.
struct Server {
    project: Project,
    rev: u64,
}

impl Server {
    /// A project with an asset `a1` and three 4 s clips on `t1`: `c1` [0, 4), `c2` [4, 8) and
    /// `c3` [8, 12).
    fn new() -> Server {
        let project = new_project("p".into(), "Demo".into(), secs(30)).unwrap();
        let mut s = Server { project, rev: 0 };
        let video = VideoInfo::coded(1920, 1080, secs(30));
        let location = fin_core::AssetLocation::project("media/a.mov");
        let asset = AssetAdd::media("$a", location, secs(600), Some(video), None, FP2);
        s.commit(vec![asset.into()]);
        s.commit(vec![
            clip("$c", 0, InsertMode::Ripple),
            clip("$d", 4, InsertMode::Ripple),
            clip("$e", 8, InsertMode::Ripple),
        ]);
        s
    }

    /// `n` 4 s clips `c1`.. on `t1`, end to end.
    fn with_items(n: usize) -> Server {
        let mut s = Server::new();
        let track = &mut s.project.timelines[0].tracks[0];
        let template = track.items[0].clone();
        track.items = (0..n)
            .map(|i| {
                let mut item = template.clone();
                item.id = format!("c{}", i + 1);
                item.start = secs(4 * i64::try_from(i).unwrap());
                item
            })
            .collect();
        s
    }

    /// Commits `ops` at the head and returns the record.
    fn commit(&mut self, ops: Vec<Op>) -> CommittedTx {
        let tx = tx(&format!("x{}", self.rev + 1), self.rev, ops);
        let applied = apply_tx(&self.project, &tx, &mut MemIds::after(&self.project))
            .unwrap_or_else(|e| panic!("{}: {e:?}", tx.tx_id));
        self.project = applied.project;
        self.rev += 1;
        CommittedTx {
            rev: self.rev,
            tx,
            diff: applied.diff,
            bindings: applied.bindings,
            link: None,
            min_schema_version: None,
        }
    }

    /// A session at the head whose first take (`all`) is already taken, and its mirror.
    fn session(&self) -> (Session, Mirror) {
        let text = serde_json::to_string(&self.project).unwrap();
        let mut s = Session::from_snapshot(&text, self.rev, None).unwrap();
        let mut m = Mirror::default();
        assert!(m.follow(&mut s).all);
        (s, m)
    }
}

/// An insert of a 4 s clip of `a1` on `t1`, from 2 s into the source.
fn clip(id: &str, at: i64, mode: InsertMode) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(4),
        mode,
        body: ItemBody::Clip {
            asset: "a1".into(),
            // Source before the cut, for a transition's handle.
            source_in: secs(2),
            speed: secs(1),
        },
    }
    .into()
}

fn trim(item: &str, by: i64, mode: TrimMode) -> Op {
    ItemTrim {
        item: item.into(),
        edge: Edge::End,
        delta: secs(by),
        mode,
        alone: false,
    }
    .into()
}

fn delete(item: &str, mode: DeleteMode) -> Op {
    ItemDelete {
        item: item.into(),
        mode,
    }
    .into()
}

/// A client's proposal of `ops`.
fn proposal(tx_id: &str, ops: &[Op]) -> String {
    json!({ "txId": tx_id, "author": "me", "branch": "main", "schemaVersion": SCHEMA_VERSION,
            "ops": ops })
    .to_string()
}

fn apply(s: &mut Session, c: &CommittedTx) {
    s.apply(&serde_json::to_string(c).unwrap()).unwrap();
}

fn ids(of: &[(PatchKind, &str)]) -> Ids {
    let mut ids = Ids::default();
    for (kind, id) in of {
        ids.of(*kind).push((*id).to_string());
    }
    ids
}

fn shift(track: &str, from: i64, by: i64) -> TrackShift {
    TrackShift {
        track: track.into(),
        from: secs(from),
        by: secs(by),
    }
}

/// A client store in miniature (module docs): the project's own part and each entity as JSON.
#[derive(Default)]
struct Mirror {
    project: Value,
    entities: BTreeMap<(String, String), Value>,
}

fn key(entity: &Value) -> (String, String) {
    let s = |k: &str| entity[k].as_str().unwrap().to_string();
    (s("kind"), s("id"))
}

impl Mirror {
    fn load(&mut self, read: &Entities) {
        let read = serde_json::to_value(read).unwrap();
        self.project = read["project"].clone();
        for e in read["entities"].as_array().unwrap() {
            self.entities.insert(key(e), e.clone());
        }
    }

    /// Takes the session's changes and follows them, then checks the result against the full
    /// read. Returns what was taken.
    fn follow(&mut self, s: &mut Session) -> Changes {
        let changes = s.take_changes();
        if changes.all {
            self.entities.clear();
            self.load(&s.entities());
        } else {
            let read: Vec<(String, String)> = changes
                .changed
                .iter()
                .map(|(kind, id)| key(&json!({ "kind": kind, "id": id })))
                .collect();
            for shift in &changes.shifts {
                for (k, e) in &mut self.entities {
                    let start: Rational =
                        e["value"]["start"].as_str().unwrap_or("0").parse().unwrap();
                    if k.0 == "item"
                        && !read.contains(k)
                        && e["track"] == shift.track.as_str()
                        && start >= shift.from
                    {
                        e["value"]["start"] = json!(start.checked_add(shift.by).unwrap());
                    }
                }
            }
            for k in &read {
                self.entities.remove(k);
            }
            self.load(&s.entities_by_ids(&changes.changed));
        }
        let all = serde_json::to_value(s.entities()).unwrap();
        assert_eq!(self.project, all["project"], "the project's own part");
        let want = all["entities"].as_array().unwrap();
        let want: BTreeMap<_, _> = want.iter().map(|e| (key(e), e.clone())).collect();
        assert_eq!(self.entities, want, "after {changes:?}");
        changes
    }
}

#[test]
fn take_changes_lists_exactly_the_diff_changes_and_shifts() {
    let mut server = Server::new();
    let (mut s, mut m) = server.session();
    // A ripple trim of c1's end: the diff updates c1 and shifts t1 from 4 by -1.
    let c = server.commit(vec![trim("c1", -1, TrimMode::Ripple)]);
    assert_eq!(c.diff.changes.len(), 1, "{:?}", c.diff);
    assert_eq!(c.diff.shifts.len(), 1, "{:?}", c.diff);
    apply(&mut s, &c);
    let changes = m.follow(&mut s);
    assert_eq!(
        changes,
        Changes {
            all: false,
            project: false,
            changed: ids(&[(PatchKind::Item, "c1")]),
            shifts: vec![shift("t1", 4, -1)],
        }
    );
}

/// An op, the entity kind its diff records, and the entities the take names for it.
type Row = (Value, EntityKind, &'static [(PatchKind, &'static str)]);

#[test]
fn changed_kinds_map_ten_entity_kinds_to_the_read_shape() {
    use EntityKind as E;
    use PatchKind as P;
    let mut server = Server::new();
    // A second video track `t3` with a clip `c4`, for the link.
    server.commit(ops(json!([
        { "op": "track.add", "id": "$t", "timeline": "tl1", "kind": "video" },
        { "op": "item.insert", "id": "$m", "track": "$t", "at": "0", "duration": "4",
          "mode": "ripple", "kind": "clip", "asset": "a1", "sourceIn": "0" }
    ])));
    let (mut s, mut m) = server.session();
    // Each row: an op, the entity kind its diff records, and the entities of the read shape that
    // hold it: one of its own kind, or the owner it is inline in, with the container whose list
    // of ids it joins.
    let rows: [Row; 10] = [
        (
            json!({ "op": "asset.add", "id": "$x", "kind": "image", "name": "still.png",
                    "location": { "root": { "kind": "project" }, "path": "media/still.png" },
                    "fingerprint": FP2, "image": { "width": 64, "height": 64 } }),
            E::Asset,
            &[(P::Asset, "a2")],
        ),
        (
            json!({ "op": "bin.add", "id": "$x", "name": "Shots" }),
            E::Bin,
            &[(P::Bin, "b1")],
        ),
        (
            json!({ "op": "style.add", "id": "$x", "name": "S", "set": { "color": "#ff0000" } }),
            E::Style,
            &[(P::Style, "st1")],
        ),
        (
            json!({ "op": "timeline.add", "id": "$x", "name": "Cut 2", "rate": "30",
                    "resolution": { "width": 1280, "height": 720 } }),
            E::Timeline,
            &[(P::Timeline, "tl2")],
        ),
        (
            json!({ "op": "track.add", "id": "$x", "timeline": "tl1", "kind": "video" }),
            E::Track,
            &[(P::Timeline, "tl1"), (P::Track, "t4")],
        ),
        (
            json!({ "op": "item.insert", "id": "$x", "track": "t1", "at": "12", "duration": "4",
                    "mode": "ripple", "kind": "clip", "asset": "a1", "sourceIn": "0" }),
            E::Item,
            &[(P::Track, "t1"), (P::Item, "c5")],
        ),
        (
            json!({ "op": "transition.set", "id": "$x", "track": "t1", "between": ["c1", "c2"],
                    "kind": "dissolve", "duration": "1" }),
            E::Transition,
            &[(P::Track, "t1")],
        ),
        (
            json!({ "op": "item.link", "id": "$x", "items": ["c1", "c4"] }),
            E::Link,
            &[(P::Item, "c1"), (P::Item, "c4")],
        ),
        (
            json!({ "op": "marker.add", "id": "$x", "timeline": "tl1", "at": "2", "label": "here" }),
            E::Marker,
            &[(P::Timeline, "tl1")],
        ),
        (
            json!({ "op": "effect.add", "item": "c2", "id": "$x", "kind": "blur" }),
            E::Effect,
            &[(P::Item, "c2")],
        ),
    ];
    for (op, kind, want) in rows {
        let c = server.commit(ops(json!([op])));
        assert!(
            c.diff.changes.iter().any(|x| x.kind == kind),
            "{kind:?}: {:?}",
            c.diff
        );
        apply(&mut s, &c);
        let changes = m.follow(&mut s);
        assert_eq!(changes.changed, ids(want), "{kind:?}");
        // Only a timeline joins a list the project's own part holds.
        assert_eq!(changes.project, kind == E::Timeline, "{kind:?}");
    }
    // The eleventh kind is no entity of the read shape: a font pin is in the project's own part.
    let pin = FontPin {
        family: "Inter".into(),
        weight: 400,
        italic: false,
        face: 0,
        sha256: "ab".repeat(32),
        size: 10,
        format: FontFormat::Ttf,
        scripts: vec!["Latn".into()],
        source: FontSource::Catalog {
            entry: "inter".into(),
            style: "400".into(),
            catalog: "2026.11.1".into(),
        },
    };
    let op = FontPinOp {
        key: font_key("Inter", 400, false),
        pin,
        fallback: None,
    };
    let c = server.commit(vec![op.into()]);
    assert!(
        c.diff.changes.iter().any(|x| x.kind == E::Font),
        "{:?}",
        c.diff
    );
    apply(&mut s, &c);
    let changes = m.follow(&mut s);
    assert_eq!((changes.project, changes.changed), (true, Ids::default()));
}

#[test]
fn changes_cover_pending_propose_withdraw_and_rebase() {
    let mut server = Server::new();
    let (mut s, mut m) = server.session();

    // A proposal is reported as its own diff: the ripple delete of c1 is c1, its track's list
    // and one shift.
    s.propose(&proposal("p1", &[delete("c1", DeleteMode::Ripple)]))
        .unwrap();
    let proposed = m.follow(&mut s);
    assert_eq!(
        proposed.changed,
        ids(&[(PatchKind::Track, "t1"), (PatchKind::Item, "c1")])
    );
    assert_eq!(proposed.shifts, vec![shift("t1", 4, -4)]);

    // A record by another author rebases it: what the record changed (c3) is reported too.
    let c = server.commit(vec![trim("c3", -1, TrimMode::Overwrite)]);
    apply(&mut s, &c);
    let rebased = m.follow(&mut s);
    assert_eq!(rebased.changed, ids(&[(PatchKind::Item, "c3")]));

    // Withdrawn, everything it had changed is reported back: c1, the list, and each moved item.
    s.withdraw("p1").unwrap();
    let withdrawn = m.follow(&mut s);
    assert_eq!(
        withdrawn.changed,
        ids(&[
            (PatchKind::Track, "t1"),
            (PatchKind::Item, "c1"),
            (PatchKind::Item, "c2"),
            (PatchKind::Item, "c3"),
        ])
    );
}

#[test]
fn take_changes_clears() {
    let mut server = Server::new();
    let (mut s, mut m) = server.session();
    let c = server.commit(vec![trim("c1", -1, TrimMode::Ripple)]);
    apply(&mut s, &c);
    assert_ne!(m.follow(&mut s), Changes::default());
    assert_eq!(s.take_changes(), Changes::default());
}

#[test]
fn resync_reports_all() {
    let mut server = Server::new();
    let (mut s, _) = server.session();
    let c = server.commit(vec![trim("c1", -1, TrimMode::Ripple)]);
    apply(&mut s, &c);
    // The client reads the branch again: the new session says nothing of what it holds is known.
    let text = serde_json::to_string(&server.project).unwrap();
    let mut again = Session::from_snapshot(&text, server.rev, None).unwrap();
    let all = Changes {
        all: true,
        ..Changes::default()
    };
    assert_eq!(again.take_changes(), all);
}

#[test]
fn changes_past_the_cap_report_all() {
    let server = Server::with_items(CHANGES_MAX + 2);
    let (mut s, mut m) = server.session();
    s.propose(&proposal("p1", &[delete("c1", DeleteMode::Ripple)]))
        .unwrap();
    assert_eq!(m.follow(&mut s).shifts.len(), 1);
    // Withdrawn, each of the other items moved back: more ids than a take holds.
    s.withdraw("p1").unwrap();
    assert!(m.follow(&mut s).all);
}

#[test]
fn entities_json_matches_patch_flatten() {
    let server = Server::new();
    let (s, _) = server.session();
    let flat = flatten(&server.project);
    let want = json!({
        "project": flat.project,
        "entities": flat.entities.values().collect::<Vec<_>>(),
    });
    assert_eq!(serde_json::to_value(s.entities()).unwrap(), want);
    assert_eq!(want["entities"].as_array().unwrap().len(), 7);
}

#[test]
fn entities_by_ids_matches_entities() {
    let server = Server::new();
    let (s, _) = server.session();
    let all = s.entities();
    // Every entity alone, then all of them, then an id nothing holds.
    let mut every = Ids::default();
    for e in &all.entities {
        let one = ids(&[(e.kind(), e.id())]);
        assert_eq!(s.entities_by_ids(&one).entities, vec![e.clone()]);
        every.of(e.kind()).push(e.id().to_string());
    }
    assert_eq!(s.entities_by_ids(&every), all);
    let none = s.entities_by_ids(&ids(&[(PatchKind::Item, "c9")]));
    assert_eq!(none.entities, vec![]);
    assert_eq!(none.project, all.project);
}

#[test]
fn reads_reflect_speculative_state() {
    let server = Server::new();
    let (mut s, mut m) = server.session();
    s.propose(&proposal("p1", &[delete("c2", DeleteMode::Lift)]))
        .unwrap();
    m.follow(&mut s);
    // The committed state still holds c2; the reads are of the state the queue draws.
    assert!(
        flatten(s.project())
            .entities
            .contains_key(&(PatchKind::Item, "c2".into()))
    );
    let c2 = ids(&[(PatchKind::Item, "c2")]);
    assert_eq!(s.entities_by_ids(&c2).entities, vec![]);
    assert!(s.entities().entities.iter().all(|e| e.id() != "c2"));
}

#[test]
fn non_ripple_trim_at_5000_items_reports_one_change() {
    let mut server = Server::with_items(5000);
    let (mut s, mut m) = server.session();
    let c = server.commit(vec![trim("c2500", -1, TrimMode::Overwrite)]);
    apply(&mut s, &c);
    let changes = m.follow(&mut s);
    assert_eq!(changes.changed, ids(&[(PatchKind::Item, "c2500")]));
    assert_eq!(changes.shifts, vec![]);
}

#[test]
fn ripple_delete_at_5000_items_reports_one_change_and_one_shift() {
    let mut server = Server::with_items(5000);
    let (mut s, mut m) = server.session();
    // c2 is [4, 8): the 4,998 items after it move, and none of them is reported.
    let c = server.commit(vec![delete("c2", DeleteMode::Ripple)]);
    apply(&mut s, &c);
    let changes = m.follow(&mut s);
    // The one change, with the list of ids it left (its track's).
    assert_eq!(
        changes.changed,
        ids(&[(PatchKind::Track, "t1"), (PatchKind::Item, "c2")])
    );
    assert_eq!(changes.shifts, vec![shift("t1", 8, -4)]);
}
