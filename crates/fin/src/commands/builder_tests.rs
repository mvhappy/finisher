//! Unit tests of font planning in the `Builder` (plan 4C Decision 35): a write with caption
//! text sends its ops to `fonts.plan` and prepends the answer; offline it plans nothing and says
//! `measured: false`; other writes never ask; planned pins never change `argsHash`.
//!
//! `font.pin` ops arrive with Task 18, so the server's answer here is a stand-in op (a
//! `bin.add`): the Builder prepends whatever `fonts.plan` returns, unread.

use std::cell::RefCell;
use std::path::Path;

use fin_core::{
    BinAdd, CommittedTx, InsertMode, ItemBody, ItemInsert, Op, Rational, Track, TrackKind, Tx,
    new_project,
};

use super::*;
use crate::backend::{FontPlan, Probed, ServerPlan, Snapshot};

/// A project with a caption track `t3`; commits succeed at rev 2. Records the commits sent and
/// how often `fonts.plan` was asked.
struct Planning {
    offline: bool,
    pins: Vec<Op>,
    sent: RefCell<Vec<Tx>>,
    asked: RefCell<usize>,
}

fn planning(offline: bool, pins: Vec<Op>) -> Planning {
    Planning {
        offline,
        pins,
        sent: RefCell::default(),
        asked: RefCell::default(),
    }
}

fn stand_in_pin() -> Op {
    Op::BinAdd(BinAdd {
        id: "$pin".into(),
        name: "pins".into(),
        parent: None,
    })
}

impl Backend for Planning {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        let mut project = new_project("p".into(), "P".into(), Rational::from_int(30))?;
        project.timelines[0]
            .tracks
            .push(Track::new("t3", TrackKind::Caption, "C1"));
        Ok(Snapshot {
            rev: 1,
            project,
            generation: None,
            served_schema: None,
        })
    }
    fn commit(
        &self,
        tx: &Tx,
        _generation: Option<&Value>,
        _opts: &crate::backend::CommitOpts,
    ) -> Result<CommittedTx, CoreError> {
        self.sent.borrow_mut().push(tx.clone());
        Ok(serde_json::from_value(json!({
            "rev": 2, "tx": tx, "bindings": {}, "diff": { "changes": [], "shifts": [] },
        }))
        .unwrap())
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        Ok(TxLookup::Unknown)
    }
    fn project_call(&self, _tag: &str, _payload: Value) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, _path: &Path) -> Result<Probed, CoreError> {
        unreachable!()
    }
    fn create_project(
        &self,
        _dir: &Path,
        _name: &str,
        _rate: Rational,
        _idem: Option<&str>,
    ) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn open_project(&self, _dir: &Path, _relocate: bool) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn dry_run_only(&self) -> bool {
        self.offline
    }
    fn fonts_plan(
        &self,
        _branch: &str,
        _ops: &[Op],
        _floor: Option<u32>,
    ) -> Result<FontPlan, CoreError> {
        *self.asked.borrow_mut() += 1;
        Ok(FontPlan {
            ops: self.pins.clone(),
            notes: vec![json!({ "code": "FONT_NOT_IN_CATALOG", "family": "Nope" })],
        })
    }
}

fn caption() -> Op {
    let body: ItemBody = serde_json::from_value(json!({
        "kind": "caption", "style": "preset:bold",
        "words": [{ "text": "Hi", "start": "0", "end": "1" }],
    }))
    .unwrap();
    ItemInsert {
        id: "$cap".into(),
        track: "t3".into(),
        at: Rational::zero(),
        duration: Rational::from_int(1),
        mode: InsertMode::Overwrite,
        body,
    }
    .into()
}

/// Plans one caption insert (pushed directly: `fin caption` commands arrive with Task 24).
fn write_caption(backend: &Planning, globals: &Globals) -> Result<Value, CoreError> {
    write_caption_on(backend, globals)
}

fn write_caption_on(backend: &dyn Backend, globals: &Globals) -> Result<Value, CoreError> {
    let mut b = Builder::new(backend, globals)?;
    b.inputs
        .push(json!({ "cmd": "caption.add", "args": { "text": "Hi" } }));
    b.push(caption())?;
    b.finish(globals, json!({ "item": "$cap" }))
}

#[test]
fn builder_prepends_planned_pins() {
    let backend = planning(false, vec![stand_in_pin()]);
    let doc = write_caption(&backend, &Globals::default()).unwrap();
    assert_eq!(*backend.asked.borrow(), 1);
    let sent = backend.sent.borrow();
    let names: Vec<&str> = sent[0].ops.iter().map(Op::name).collect();
    assert_eq!(
        names,
        ["bin.add", "item.insert"],
        "pins first, then the step"
    );
    let fonts = &doc["resolved"]["fonts"];
    assert_eq!(fonts["planned"].as_array().unwrap().len(), 1);
    assert_eq!(fonts["planned"][0]["op"], "bin.add");
    assert_eq!(fonts["notes"][0]["code"], "FONT_NOT_IN_CATALOG");

    // An online dry run plans too, and shows the pins in its diff.
    let dry = Globals {
        dry_run: true,
        ..Globals::default()
    };
    let doc = write_caption(&planning(false, vec![stand_in_pin()]), &dry).unwrap();
    assert_eq!(doc["dryRun"], true);
    assert_eq!(doc["bindings"]["$pin"], "b1");
}

#[test]
fn planned_pins_do_not_change_args_hash() {
    let globals = Globals {
        idem_key: Some("k".into()),
        ..Globals::default()
    };
    let with = planning(false, vec![stand_in_pin()]);
    let without = planning(false, Vec::new());
    write_caption(&with, &globals).unwrap();
    write_caption(&without, &globals).unwrap();
    let (a, b) = (&with.sent.borrow()[0], &without.sent.borrow()[0]);
    assert_ne!(a.ops.len(), b.ops.len());
    assert!(a.args_hash.is_some());
    assert_eq!(a.args_hash, b.args_hash);
}

#[test]
fn offline_write_plans_no_pins() {
    let backend = planning(true, vec![stand_in_pin()]);
    let doc = write_caption(&backend, &Globals::default()).unwrap();
    assert_eq!(*backend.asked.borrow(), 0);
    assert_eq!(doc["dryRun"], true);
    assert_eq!(
        doc["resolved"]["fonts"],
        json!({ "planned": [], "measured": false })
    );
}

#[test]
fn writes_without_text_never_ask_for_pins() {
    let backend = planning(false, vec![stand_in_pin()]);
    let step = Write::Edit(Edit::Track(track::TrackCmd::Add(track::AddArgs {
        kind: track::TrackKindArg::Video,
        index: None,
        name: None,
    })));
    let doc = write(&backend, &Globals::default(), step).unwrap();
    assert_eq!(*backend.asked.borrow(), 0);
    assert!(doc["resolved"].get("fonts").is_none());
    assert_eq!(backend.sent.borrow()[0].ops.len(), 1);
}

/// Caption cap1 on t3 at rev 1; the server stores each commit in canonical form (a time-form
/// `keyframe.set` becomes the key form, spec §5.12) at rev 2. Counts snapshot reads.
#[derive(Default)]
struct Canonical {
    reads: RefCell<usize>,
}

impl Canonical {
    fn base() -> fin_core::Project {
        let Snapshot { project, .. } = planning(false, Vec::new()).snapshot("main").unwrap();
        let tx = Tx {
            tx_id: "seed".into(),
            author: "fin".into(),
            branch: "main".into(),
            base_rev: 0,
            schema_version: fin_core::SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: vec![caption()],
        };
        let applied =
            fin_core::apply_tx(&project, &tx, &mut fin_core::MemIds::after(&project)).unwrap();
        assert_eq!(applied.bindings["$cap"], "cap1");
        applied.project
    }
}

impl Backend for Canonical {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        *self.reads.borrow_mut() += 1;
        Ok(Snapshot {
            rev: 1,
            project: Canonical::base(),
            generation: None,
            served_schema: None,
        })
    }
    fn commit(
        &self,
        tx: &Tx,
        _generation: Option<&Value>,
        _opts: &crate::backend::CommitOpts,
    ) -> Result<CommittedTx, CoreError> {
        let stored = fin_core::canonicalize(&Canonical::base(), tx)?;
        assert_ne!(
            stored.ops, tx.ops,
            "the server's form differs from the sent one"
        );
        Ok(serde_json::from_value(json!({
            "rev": 2, "tx": stored, "bindings": {}, "diff": { "changes": [], "shifts": [] },
        }))
        .unwrap())
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        Ok(TxLookup::Unknown)
    }
    fn project_call(&self, _tag: &str, _payload: Value) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, _path: &Path) -> Result<Probed, CoreError> {
        unreachable!()
    }
    fn create_project(
        &self,
        _dir: &Path,
        _name: &str,
        _rate: Rational,
        _idem: Option<&str>,
    ) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn open_project(&self, _dir: &Path, _relocate: bool) -> Result<Value, CoreError> {
        unreachable!()
    }
}

/// A fresh commit the server stored in canonical form is still this plan's commit: its echo
/// is kept as planned, with no second snapshot read (review #48 follow-up).
#[test]
fn a_canonicalized_fresh_commit_keeps_the_planned_echo() {
    let backend = Canonical::default();
    let step = Write::Edit(Edit::Keyframe(keyframe::KeyframeCmd::Set(
        keyframe::SetArgs {
            item: "cap1".into(),
            path: "opacity".into(),
            at: Some("0".into()),
            key: None,
            value: "0.5".into(),
            interp: None,
        },
    )));
    let doc = write(&backend, &Globals::default(), step).unwrap();
    assert_eq!(*backend.reads.borrow(), 1, "{doc}");
    assert_eq!(doc["resolved"]["at"], "0", "{doc}");
}

/// An empty project at rev 1 whose key commits while this attempt plans: `tx.get` answers
/// `Unknown` once, then `committed`. Nothing is ever sent.
struct Racing {
    committed: CommittedTx,
    asked: RefCell<usize>,
}

impl Backend for Racing {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        Ok(Snapshot {
            rev: 1,
            project: new_project("p".into(), "P".into(), Rational::from_int(30))?,
            generation: None,
            served_schema: None,
        })
    }
    fn commit(
        &self,
        _tx: &Tx,
        _generation: Option<&Value>,
        _opts: &crate::backend::CommitOpts,
    ) -> Result<CommittedTx, CoreError> {
        unreachable!("a committed key is never sent again")
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        *self.asked.borrow_mut() += 1;
        Ok(match *self.asked.borrow() {
            1 => TxLookup::Unknown,
            _ => TxLookup::Committed(Box::new(self.committed.clone())),
        })
    }
    fn project_call(&self, _tag: &str, _payload: Value) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, _path: &Path) -> Result<Probed, CoreError> {
        unreachable!()
    }
    fn create_project(
        &self,
        _dir: &Path,
        _name: &str,
        _rate: Rational,
        _idem: Option<&str>,
    ) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn open_project(&self, _dir: &Path, _relocate: bool) -> Result<Value, CoreError> {
        unreachable!()
    }
}

/// A keyed write whose plan fails (bad input, or a step that cannot plan) looks its key up
/// once more before answering the failure: committed meanwhile, that commit is the answer.
#[test]
fn keyed_plan_error_looks_again() {
    let set = |at: Option<&str>| {
        Write::Edit(Edit::Keyframe(keyframe::KeyframeCmd::Set(
            keyframe::SetArgs {
                item: "c9".into(),
                path: "opacity".into(),
                at: at.map(Into::into),
                key: None,
                value: "0.5".into(),
                interp: None,
            },
        )))
    };
    // No --at or --key: USAGE; c9 is not in the project: NOT_FOUND.
    for (step, code) in [(set(None), "USAGE"), (set(Some("1s")), "NOT_FOUND")] {
        let hash = args_hash(&[input(&step)]);
        let committed: CommittedTx = serde_json::from_value(json!({
            "rev": 2,
            "tx": { "txId": "k", "author": author(), "branch": "main", "baseRev": 1,
                    "schemaVersion": fin_core::SCHEMA_VERSION, "argsHash": hash,
                    "ops": [{ "op": "keyframe.set", "item": "c9", "path": "opacity",
                              "key": "kf1", "at": "1", "value": 0.5, "interp": { "type": "linear" } }] },
            "bindings": {},
            "diff": { "changes": [], "shifts": [] },
        }))
        .unwrap();
        let plain = Racing {
            committed: committed.clone(),
            asked: RefCell::default(),
        };
        let e = write(&plain, &Globals::default(), step.clone()).unwrap_err();
        assert_eq!(e.code, code, "{e:?}");
        let backend = Racing {
            committed,
            asked: RefCell::default(),
        };
        let globals = Globals {
            idem_key: Some("k".into()),
            ..Globals::default()
        };
        let doc = write(&backend, &globals, step).unwrap_or_else(|e| panic!("{code}: {e:?}"));
        assert_eq!(doc["rev"], 2, "{doc}");
        assert_eq!(doc["resolved"]["key"], "kf1", "{doc}");
        assert_eq!(*backend.asked.borrow(), 2);
    }
}

#[path = "builder_keyed_tests.rs"]
mod keyed;

/// [`Planning`] whose snapshot comes off the wire at model `served` ([`Snapshot::from_served`],
/// as `Online::snapshot` reads it); records the [`CommitOpts`] of each commit and the floor each
/// `fonts.plan` was sent with.
struct Behind {
    inner: Planning,
    served: u32,
    opts: RefCell<Vec<crate::backend::CommitOpts>>,
    floors: RefCell<Vec<Option<u32>>>,
}

impl Backend for Behind {
    fn snapshot(&self, branch: &str) -> Result<Snapshot, CoreError> {
        let base = self.inner.snapshot(branch)?;
        let mut project = serde_json::to_value(&base.project).unwrap();
        project["schemaVersion"] = json!(self.served);
        Ok(Snapshot::from_served(json!({ "rev": base.rev, "project": project })).unwrap())
    }
    fn commit(
        &self,
        tx: &Tx,
        generation: Option<&Value>,
        opts: &crate::backend::CommitOpts,
    ) -> Result<CommittedTx, CoreError> {
        self.opts.borrow_mut().push(opts.clone());
        self.inner.commit(tx, generation, opts)
    }
    fn tx_get(&self, tx_id: &str) -> Result<TxLookup, CoreError> {
        self.inner.tx_get(tx_id)
    }
    fn project_call(&self, _tag: &str, _payload: Value) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, _path: &Path) -> Result<Probed, CoreError> {
        unreachable!()
    }
    fn create_project(
        &self,
        _dir: &Path,
        _name: &str,
        _rate: Rational,
        _idem: Option<&str>,
    ) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn open_project(&self, _dir: &Path, _relocate: bool) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn fonts_plan(
        &self,
        branch: &str,
        ops: &[Op],
        floor: Option<u32>,
    ) -> Result<FontPlan, CoreError> {
        self.floors.borrow_mut().push(floor);
        self.inner.fonts_plan(branch, ops, floor)
    }
}

/// Review finding 1 (#720): the floor `fin` sends comes from the version the server served its
/// snapshot at, read off the wire before anything upcasts it: a server one step behind gets
/// `floor_for(SCHEMA_VERSION)` in the commit's opts and in `fonts.plan`; one at this build's
/// version gets none. After a breaking last step (schema 11, #724) that floor is `None` too.
#[test]
fn a_server_behind_gets_the_floor_with_the_commit_and_the_font_plan() {
    let floor = fin_core::upgrade::floor_for(fin_core::SCHEMA_VERSION);
    for (served, want) in [
        (fin_core::SCHEMA_VERSION - 1, floor),
        (fin_core::SCHEMA_VERSION, None),
    ] {
        let backend = Behind {
            inner: planning(false, Vec::new()),
            served,
            opts: RefCell::default(),
            floors: RefCell::default(),
        };
        assert_eq!(
            backend.snapshot("main").unwrap().served_schema,
            Some(served)
        );
        write_caption_on(&backend, &Globals::default()).unwrap();
        let opts = backend.opts.borrow();
        assert_eq!(opts.len(), 1, "{served}");
        assert_eq!(opts[0].min_schema_version, want, "{served}");
        assert_eq!(*backend.floors.borrow(), [want], "{served}");
    }
}
