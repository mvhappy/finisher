//! The session's reads for a client store (sub-project 9 Task 6): what changed since the last
//! take, and the entities by id, over the speculative state.
//!
//! [`Mirror`] is a client store in miniature: it holds the flat entities, and follows the session
//! by the protocol alone (read the changed ids again, an id that does not come back is gone,
//! move every other item of a shifted track, keep the project's own part unless the take says it
//! changed). Each step checks it against the full read, so a report that leaves anything out
//! fails here.
#![cfg(not(target_arch = "wasm32"))]

mod pending_support;

use std::collections::BTreeMap;

use fin_core::patch::{Flat, PatchKind, flatten, unflatten};
use fin_core::{
    Applied, AssetAdd, CommittedTx, CoreError, DeleteMode, Edge, EntityKind, FontFormat, FontPin,
    FontPinOp, FontSource, InsertMode, ItemBody, ItemDelete, ItemInsert, ItemTrim, MemIds, Op,
    Project, ProjectSetContentLanguage, Rational, SCHEMA_VERSION, TrimMode, Tx, VideoInfo,
    apply_tx, font_key, new_project,
};
use fin_wasm::core::changes::{self, CHANGES_MAX, Changes, Entities, Ids, TrackShift};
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
        self.record(tx, applied)
    }

    /// Takes `applied` (of `tx`, at the head) as the next revision and returns the record.
    fn record(&mut self, tx: Tx, applied: Applied) -> CommittedTx {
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
fn proposal(tx_id: &str, ops: &impl serde::Serialize) -> String {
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
        let mut carried = None;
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
                let held = self.entities.iter_mut();
                let others = held.filter(|(k, _)| k.0 == "item" && !read.contains(k));
                for (_, e) in others.filter(|(_, e)| e["track"] == shift.track.as_str()) {
                    let start: Rational = e["value"]["start"].as_str().unwrap().parse().unwrap();
                    if start >= shift.from {
                        e["value"]["start"] = json!(start.checked_add(shift.by).unwrap());
                    }
                }
            }
            for k in &read {
                self.entities.remove(k);
            }
            // Every read carries the project's own part; a store takes it when the take says so.
            let held = self.project.take();
            self.load(&s.entities_by_ids(&changes.changed));
            carried = Some(self.project.clone());
            if !changes.project {
                self.project = held;
            }
        }
        let all = serde_json::to_value(s.entities()).unwrap();
        assert_eq!(self.project, all["project"], "the project's own part");
        // Taken or not, the part a read by ids carried is the current one.
        if let Some(carried) = carried {
            assert_eq!(carried, all["project"], "the part a read by ids carried");
        }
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

    // Withdrawn, what it had changed is reported back: c1, the list, and its shift undone.
    s.withdraw("p1").unwrap();
    let withdrawn = m.follow(&mut s);
    assert_eq!(
        withdrawn.changed,
        ids(&[(PatchKind::Track, "t1"), (PatchKind::Item, "c1")])
    );
    assert_eq!(withdrawn.shifts, vec![shift("t1", 0, 4)]);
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
    // A resync is a new session of the snapshot read again: it knows nothing of what the client
    // holds, so its first take says to read everything and names nothing.
    let server = Server::new();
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
    // One item more than a take holds. A link is a field of each item it joins, so one op
    // changes as many items as it lists.
    let mut server = Server::with_items(CHANGES_MAX + 1);
    let (mut s, mut m) = server.session();
    // As many ids as a take holds are named id by id.
    let most: Vec<String> = (1..=CHANGES_MAX).map(|i| format!("c{i}")).collect();
    let link = json!({ "op": "item.link", "id": "$g", "items": most });
    let c = server.commit(ops(json!([link])));
    apply(&mut s, &c);
    let changes = m.follow(&mut s);
    assert_eq!(
        (changes.all, changes.changed.item.len()),
        (false, CHANGES_MAX)
    );
    // One more is past it: the link dissolved, and the last item trimmed.
    let unlink = json!({ "op": "item.unlink", "group": c.bindings["$g"] });
    let mut both = ops(json!([unlink]));
    both.push(trim(
        &format!("c{}", CHANGES_MAX + 1),
        -1,
        TrimMode::Overwrite,
    ));
    let c = server.commit(both);
    apply(&mut s, &c);
    assert!(m.follow(&mut s).all);
}

#[test]
fn entities_json_matches_patch_flatten() {
    let server = Server::new();
    let (s, _) = server.session();
    let read = s.entities();
    // In a patch's order (kind, then id), and what a client rebuilds from it is the project.
    let keys: Vec<_> = read.entities.iter().map(|e| (e.kind(), e.id())).collect();
    use PatchKind as P;
    let want = [
        (P::Asset, "a1"),
        (P::Timeline, "tl1"),
        (P::Track, "t1"),
        (P::Track, "t2"),
        (P::Item, "c1"),
        (P::Item, "c2"),
        (P::Item, "c3"),
    ];
    assert_eq!(keys, want);
    let entities = read.entities.iter().cloned();
    let flat = Flat {
        project: read.project.clone(),
        entities: entities
            .map(|e| ((e.kind(), e.id().to_string()), e))
            .collect(),
    };
    assert_eq!(unflatten(&flat).unwrap(), server.project);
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
fn ripple_delete_at_5000_items_reports_the_item_its_track_and_one_shift() {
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

/// The ripple delete of `c2` of [`Server::with_items`], proposed as `p1` and followed.
fn pending_ripple(s: &mut Session, m: &mut Mirror) {
    s.propose(&proposal("p1", &[delete("c2", DeleteMode::Ripple)]))
        .unwrap();
    assert_eq!(m.follow(s).shifts, vec![shift("t1", 8, -4)]);
}

/// What taking a pending ripple delete of `c2` out again reports: the item, its track's list,
/// and one shift back for the 4,998 items after it.
fn ripple_undone() -> Changes {
    Changes {
        all: false,
        project: false,
        changed: ids(&[(PatchKind::Track, "t1"), (PatchKind::Item, "c2")]),
        shifts: vec![shift("t1", 4, 4)],
    }
}

#[test]
fn withdrawn_ripple_at_5000_items_reports_one_shift_back() {
    let server = Server::with_items(5000);
    let (mut s, mut m) = server.session();
    pending_ripple(&mut s, &mut m);
    s.withdraw("p1").unwrap();
    assert_eq!(m.follow(&mut s), ripple_undone());
}

#[test]
fn rejected_ripple_at_5000_items_reports_one_shift_back() {
    let server = Server::with_items(5000);
    let (mut s, mut m) = server.session();
    pending_ripple(&mut s, &mut m);
    s.mark_sent("p1").unwrap();
    let refusal = CoreError::new("CONFLICT", "refused by the server");
    s.reject("p1", refusal).unwrap();
    assert_eq!(m.follow(&mut s), ripple_undone());
}

/// Two pending ripples of [`Server::with_items`], each followed: `p1` inserts a clip `$n` at
/// 4 s, and `p2` trims that clip's end, so `p2` names an entity of `p1` and goes when `p1` does.
/// Returns the clip's speculative id.
fn dependent_ripples(s: &mut Session, m: &mut Mirror) -> String {
    let inserted = s
        .propose(&proposal("p1", &[clip("$n", 4, InsertMode::Ripple)]))
        .unwrap();
    assert_eq!(m.follow(s).shifts, vec![shift("t1", 4, 4)]);
    let mut op = serde_json::to_value(trim("$n", -1, TrimMode::Ripple)).unwrap();
    op["item"] = json!({ "pending": "p1", "placeholder": "$n" });
    s.propose(&proposal("p2", &[op])).unwrap();
    assert_eq!(m.follow(s).shifts, vec![shift("t1", 8, -1)]);
    inserted.bindings["$n"].clone()
}

/// What taking both of [`dependent_ripples`] out reports: the clip `n`, its track's list, and
/// for the 4,999 items after it the trim's shift back, then the insert's.
fn ripples_undone(n: &str) -> Changes {
    Changes {
        all: false,
        project: false,
        changed: ids(&[(PatchKind::Track, "t1"), (PatchKind::Item, n)]),
        shifts: vec![shift("t1", 7, 1), shift("t1", 8, -4)],
    }
}

#[test]
fn withdrawn_ripple_with_a_dependent_ripple_at_5000_items_reports_both_shifts_back() {
    let server = Server::with_items(5000);
    let (mut s, mut m) = server.session();
    let n = dependent_ripples(&mut s, &mut m);
    s.withdraw("p1").unwrap();
    assert_eq!(s.pending(), vec![]);
    assert_eq!(m.follow(&mut s), ripples_undone(&n));
}

#[test]
fn rejected_ripple_with_a_dependent_ripple_at_5000_items_reports_both_shifts_back() {
    let server = Server::with_items(5000);
    let (mut s, mut m) = server.session();
    let n = dependent_ripples(&mut s, &mut m);
    s.mark_sent("p1").unwrap();
    let refusal = CoreError::new("CONFLICT", "refused by the server");
    s.reject("p1", refusal).unwrap();
    assert_eq!(s.pending(), vec![]);
    assert_eq!(m.follow(&mut s), ripples_undone(&n));
}

#[test]
fn judged_ripple_reports_its_shift_back() {
    use pending_support as ps;
    let mut server = ps::server();
    let mut s = ps::stamped(&server);
    let mut m = Mirror::default();
    assert!(m.follow(&mut s).all);
    let (t1, c1) = ("t1", server.id("c1"));
    s.propose(&ps::proposal("p1", &[ps::op(ps::delete(&c1))]))
        .unwrap();
    assert_eq!(m.follow(&mut s).shifts, vec![shift(t1, 4, -4)]);
    // Another author blurs c1: the server would refuse p1 for it, so the session drops it.
    let blur = json!({ "op": "effect.add", "item": c1, "id": "$f", "kind": "blur" });
    server.foreign("f1", ops(json!([blur])));
    ps::catch_up(&mut s, &server);
    assert_eq!(s.pending(), vec![]);
    // c1 is back, blurred, and c2 and c3 move back with one shift.
    assert_eq!(
        m.follow(&mut s),
        Changes {
            all: false,
            project: false,
            changed: ids(&[(PatchKind::Track, t1), (PatchKind::Item, c1.as_str())]),
            shifts: vec![shift(t1, 0, 4)],
        }
    );
}

#[test]
fn foreign_ripple_over_a_pending_tx_at_5000_items_reports_one_shift() {
    let mut server = Server::with_items(5000);
    let (mut s, mut m) = server.session();
    // A pending trim far down the track: it is drawn before and after the record.
    s.propose(&proposal("p1", &[trim("c4000", -1, TrimMode::Overwrite)]))
        .unwrap();
    m.follow(&mut s);
    let c = server.commit(vec![delete("c2", DeleteMode::Ripple)]);
    apply(&mut s, &c);
    assert_eq!(
        m.follow(&mut s),
        Changes {
            all: false,
            project: false,
            changed: ids(&[(PatchKind::Track, "t1"), (PatchKind::Item, "c2")]),
            shifts: vec![shift("t1", 8, -4)],
        }
    );
}

#[test]
fn own_record_of_a_drawn_ripple_reports_nothing() {
    let mut server = Server::with_items(5000);
    let (mut s, mut m) = server.session();
    pending_ripple(&mut s, &mut m);
    let form = s.mark_sent("p1").unwrap();
    // The server commits it as sent: the state the queue drew is the committed one now.
    let applied = apply_tx(
        &server.project,
        &form.tx,
        &mut MemIds::after(&server.project),
    )
    .unwrap();
    let c = server.record(form.tx, applied);
    apply(&mut s, &c);
    assert_eq!(s.pending(), vec![]);
    assert_eq!(m.follow(&mut s), Changes::default());
}

#[test]
fn remeasured_queue_reports_what_it_dropped() {
    use pending_support as ps;
    let mut server = ps::server();
    ps::with_captions(&mut server);
    // A text size at which the caption below fits no line, once anything measures it.
    server.foreign("x04", vec![ps::text_size(&server, ps::TOO_BIG)]);
    let mut s = ps::session(&server);
    let mut m = Mirror::default();
    assert!(m.follow(&mut s).all);
    let caption = ps::op(ps::caption(&server, "$k", 0, "abcdefghijkl"));
    let k = s.propose(&ps::proposal("p1", &[caption])).unwrap().bindings["$k"].clone();
    let t3 = server.id("t3");
    let drawn = ids(&[
        (PatchKind::Track, t3.as_str()),
        (PatchKind::Item, k.as_str()),
    ]);
    assert_eq!(m.follow(&mut s).changed, drawn);
    // Measured, the caption overflows: the tx is dropped and its caption is gone again.
    s.set_measurer(Some(Box::new(ps::measurer())));
    assert_eq!(s.pending(), vec![]);
    assert_eq!(m.follow(&mut s).changed, drawn);
}

#[test]
fn entities_by_ids_reads_the_state_now_not_the_one_last_taken() {
    fn read(s: &Session, id: &str) -> Vec<String> {
        let read = s.entities_by_ids(&ids(&[(PatchKind::Item, id)]));
        let json = |e| serde_json::to_string(e).unwrap();
        read.entities.iter().map(json).collect()
    }
    let mut server = Server::new();
    let (mut s, mut m) = server.session();
    let c = server.commit(vec![trim("c2", -1, TrimMode::Overwrite)]);
    apply(&mut s, &c);
    // The take names c2 where it is: the second item of t1.
    assert_eq!(m.follow(&mut s).changed, ids(&[(PatchKind::Item, "c2")]));
    // Not taken: c1 leaves, so the second item of t1 is c3 now.
    let c = server.commit(vec![delete("c1", DeleteMode::Lift)]);
    apply(&mut s, &c);
    let c2 = r#"{"kind":"item","id":"c2","track":"t1","value":{"id":"c2","start":"4","duration":"3","kind":"clip","asset":"a1","sourceIn":"2"}}"#;
    assert_eq!(read(&s, "c2"), [c2]);
    // A pending delete takes c2 out, and the take names it gone.
    s.propose(&proposal("p1", &[delete("c2", DeleteMode::Lift)]))
        .unwrap();
    m.follow(&mut s);
    assert_eq!(read(&s, "c2"), [""; 0]);
    // Withdrawn and not taken: c2 is read again, though the last take named it gone.
    s.withdraw("p1").unwrap();
    assert_eq!(read(&s, "c2"), [c2]);
    m.follow(&mut s);
}

/// `n` lifted deletes of the items from `c{from}` on, as one transaction.
fn lift(from: usize, n: usize) -> Vec<Op> {
    let items = (from..from + n).map(|i| delete(&format!("c{i}"), DeleteMode::Lift));
    items.collect()
}

#[test]
fn a_long_run_of_deleted_items_names_only_them_and_their_track() {
    let mut server = Server::with_items(200);
    let (mut s, mut m) = server.session();
    // 70 items in a row leave: the 121 after them are still where they were, and not named.
    let c = server.commit(lift(10, 70));
    apply(&mut s, &c);
    let changes = m.follow(&mut s);
    assert_eq!(changes.changed.track, ["t1"]);
    assert_eq!(changes.changed.item.len(), 70, "{:?}", changes.changed);
}

#[test]
fn an_item_moved_to_another_track_is_read_on_it() {
    let mut server = Server::new();
    server.commit(ops(json!([
        { "op": "track.add", "id": "$t", "timeline": "tl1", "kind": "video" }
    ])));
    let (mut s, mut m) = server.session();
    let c = server.commit(ops(json!([
        { "op": "item.move", "item": "c2", "track": "t3", "at": "0", "mode": "overwrite" }
    ])));
    apply(&mut s, &c);
    let changes = m.follow(&mut s);
    let moved = [
        (PatchKind::Track, "t1"),
        (PatchKind::Track, "t3"),
        (PatchKind::Item, "c2"),
    ];
    assert_eq!(changes.changed, ids(&moved));
    let read = s.entities_by_ids(&ids(&[(PatchKind::Item, "c2")]));
    assert_eq!(
        serde_json::to_value(&read.entities).unwrap()[0]["track"],
        "t3"
    );
}

#[test]
fn ids_decode_with_the_kinds_given() {
    let some = changes::ids(r#"{"item":["c1","c2"],"track":["t1"]}"#).unwrap();
    assert_eq!(
        some,
        ids(&[
            (PatchKind::Track, "t1"),
            (PatchKind::Item, "c1"),
            (PatchKind::Item, "c2")
        ])
    );
    // What a take gives decodes to itself.
    let taken = serde_json::to_string(&some).unwrap();
    assert_eq!(changes::ids(&taken).unwrap(), some);
}

#[test]
fn ids_that_do_not_decode_are_invalid_format() {
    let bad = [
        r#"{"clip":["c1"]}"#,
        r#"{"item":"c1"}"#,
        r#"["c1"]"#,
        // A list of the kinds' lists is no object of them.
        r#"[["a1"],[],[],[],[],[]]"#,
        "{",
    ];
    for bad in bad {
        let e = changes::ids(bad).unwrap_err();
        assert_eq!(e.code, "INVALID_FORMAT", "{bad}: {e:?}");
        assert_eq!(e.details["what"], "ids", "{bad}: {e:?}");
    }
}

/// `project.setContentLanguage`: `tag`, or unset.
fn language(tag: Option<&str>) -> Op {
    ProjectSetContentLanguage {
        language: tag.map(Into::into),
    }
    .into()
}

/// A take that says the project's own part changed, and names nothing to read by id.
fn project_alone() -> Changes {
    Changes {
        project: true,
        ..Changes::default()
    }
}

/// The content language a read by ids gives: it carries the project's own part, whatever it
/// names.
fn language_read(s: &Session) -> Option<String> {
    s.entities_by_ids(&Ids::default()).project.content_language
}

#[test]
fn a_committed_content_language_reports_the_project_alone() {
    let mut server = Server::new();
    let (mut s, mut m) = server.session();
    let c = server.commit(vec![language(Some("uk"))]);
    // The diff names the member by its key under the kind `project`: no entity to read by id.
    let named: Vec<_> = c.diff.changes.iter().map(|x| (x.kind, &*x.id)).collect();
    assert_eq!(named, [(EntityKind::Project, "contentLanguage")]);
    apply(&mut s, &c);
    assert_eq!(m.follow(&mut s), project_alone());
}

#[test]
fn a_read_by_ids_carries_the_content_language() {
    let mut server = Server::new();
    let (mut s, _) = server.session();
    assert_eq!(language_read(&s), None);
    // What a store reads when a take says `project`: the part holds the member.
    let c = server.commit(vec![language(Some("uk"))]);
    apply(&mut s, &c);
    assert_eq!(language_read(&s).as_deref(), Some("uk"));
}

#[test]
fn another_authors_content_language_over_a_pending_tx_reports_the_project_alone() {
    let mut server = Server::new();
    let (mut s, mut m) = server.session();
    // A pending trim: the record rebases it, and it is drawn before and after.
    s.propose(&proposal("p1", &[trim("c3", -1, TrimMode::Overwrite)]))
        .unwrap();
    m.follow(&mut s);
    let c = server.commit(vec![language(Some("uk"))]);
    apply(&mut s, &c);
    assert_eq!(s.pending().len(), 1);
    assert_eq!(m.follow(&mut s), project_alone());
}

/// A content language `uk` proposed as `p1` and followed.
fn pending_language(s: &mut Session, m: &mut Mirror) {
    s.propose(&proposal("p1", &[language(Some("uk"))])).unwrap();
    assert_eq!(m.follow(s), project_alone());
}

#[test]
fn a_pending_content_language_reports_the_project_alone() {
    let server = Server::new();
    let (mut s, mut m) = server.session();
    pending_language(&mut s, &mut m);
    // The committed state holds none: the take is of the state the queue draws.
    assert_eq!(s.project().content_language, None);
}

#[test]
fn a_rebased_pending_content_language_is_not_reported_again() {
    let mut server = Server::new();
    let (mut s, mut m) = server.session();
    pending_language(&mut s, &mut m);
    // Another author's trim rebases it: the store holds the language it draws already.
    let c = server.commit(vec![trim("c3", -1, TrimMode::Overwrite)]);
    apply(&mut s, &c);
    assert_eq!(s.pending().len(), 1);
    assert_eq!(
        m.follow(&mut s),
        Changes {
            changed: ids(&[(PatchKind::Item, "c3")]),
            ..Changes::default()
        }
    );
}

#[test]
fn another_authors_content_language_drops_a_pending_one_and_reports_the_project_again() {
    let mut server = Server::new();
    let (mut s, mut m) = server.session();
    pending_language(&mut s, &mut m);
    // The same member set by another author: the pending tx conflicts and is dropped, and the
    // language the store holds for it is not the one drawn now.
    let c = server.commit(vec![language(Some("de"))]);
    apply(&mut s, &c);
    assert_eq!(s.pending(), vec![]);
    assert_eq!(m.follow(&mut s), project_alone());
    assert_eq!(s.speculative().content_language.as_deref(), Some("de"));
}

#[test]
fn a_withdrawn_content_language_reports_the_project_back() {
    let server = Server::new();
    let (mut s, mut m) = server.session();
    pending_language(&mut s, &mut m);
    s.withdraw("p1").unwrap();
    assert_eq!(m.follow(&mut s), project_alone());
    assert_eq!(s.speculative().content_language, None);
}

#[test]
fn a_refused_content_language_reports_the_project_back() {
    let server = Server::new();
    let (mut s, mut m) = server.session();
    pending_language(&mut s, &mut m);
    s.mark_sent("p1").unwrap();
    let refusal = CoreError::new("CONFLICT", "refused by the server");
    s.reject("p1", refusal).unwrap();
    assert_eq!(s.pending(), vec![]);
    assert_eq!(m.follow(&mut s), project_alone());
    assert_eq!(s.speculative().content_language, None);
}

#[test]
fn an_unset_content_language_reports_the_project_alone() {
    let mut server = Server::new();
    server.commit(vec![language(Some("uk"))]);
    let (mut s, mut m) = server.session();
    // Unset is the member removed: the same entry, `updated`, and the same take.
    let c = server.commit(vec![language(None)]);
    assert_eq!(c.diff.changes[0].kind, EntityKind::Project);
    apply(&mut s, &c);
    assert_eq!(m.follow(&mut s), project_alone());
    assert_eq!(s.speculative().content_language, None);
}

#[test]
fn a_content_language_and_an_item_changed_between_two_takes_are_both_reported() {
    let mut server = Server::new();
    let (mut s, mut m) = server.session();
    // The language first: the item's record after it must not take the project's flag back.
    for op in [language(Some("uk")), trim("c1", -1, TrimMode::Overwrite)] {
        let c = server.commit(vec![op]);
        apply(&mut s, &c);
    }
    assert_eq!(
        m.follow(&mut s),
        Changes {
            project: true,
            changed: ids(&[(PatchKind::Item, "c1")]),
            ..Changes::default()
        }
    );
}
