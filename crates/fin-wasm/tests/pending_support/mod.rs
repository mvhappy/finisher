//! The server and helpers `pending_rebase.rs` and `pending_props.rs` share: fin-store stands in
//! for the server (as `tests/pending.rs` does), and a state the client predicted is compared with
//! the store's modulo the ids each allocated.
#![allow(dead_code)]

use std::collections::BTreeMap;

use fin_core::{
    AssetAdd, AudioInfo, CaptionBlock, CommittedTx, CoreError, Edge, FontFormat, FontPin,
    FontPinOp, FontSource, InsertMode, ItemBody, ItemInsert, ItemLink, ItemMove, ItemSplit,
    ItemTrim, ItemUnlink, Op, ParamValue, Project, Rational, SCHEMA_VERSION, StyleAdd, StyleSet,
    TrackAdd, TrackKind, TrimMode, Tx, VideoInfo, Word,
};
use fin_store::{CommitOpts, MAIN, Store, StoreError};
use fin_wasm::core::pending::SendForm;
use fin_wasm::core::session::Session;
use serde_json::{Map, Value, json};

pub const GENERATION: &str = r#"{"incarnation":"01jxyz","n":0}"#;

pub fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

/// The server: a store whose `main` holds an A/V asset and three 4 s clips on `t1`, `c1` [0, 4),
/// `c2` [4, 8) and `c3` [8, 12), at rev 2.
pub struct Server {
    _tmp: tempfile::TempDir,
    pub store: Store,
    pub tag: String,
    /// The `baseRev` each own tx was sent with ([`commit_form`]): the store records a rebased
    /// tx at the head it committed over.
    pub sent_base: BTreeMap<String, u64>,
}

impl Server {
    /// A store-minted id: `base` with the store's device tag.
    pub fn id(&self, base: &str) -> String {
        format!("{base}_{}", self.tag)
    }

    /// Commits `ops` as another author's tx at the head.
    pub fn try_foreign(&mut self, tx_id: &str, ops: Vec<Op>) -> Result<CommittedTx, CoreError> {
        self.try_foreign_as("other", tx_id, ops)
    }

    /// Commits `ops` as `author`'s tx at the head (`test`: the user's own second device).
    pub fn try_foreign_as(
        &mut self,
        author: &str,
        tx_id: &str,
        ops: Vec<Op>,
    ) -> Result<CommittedTx, CoreError> {
        let base_rev = self.store.head(MAIN);
        self.try_at(author, tx_id, base_rev, ops)
    }

    /// Commits `ops` as `author`'s tx written at `base_rev` (the store rebases it to the head).
    pub fn try_at(
        &mut self,
        author: &str,
        tx_id: &str,
        base_rev: u64,
        ops: Vec<Op>,
    ) -> Result<CommittedTx, CoreError> {
        self.store
            .commit(Tx {
                tx_id: tx_id.into(),
                author: author.into(),
                branch: MAIN.into(),
                base_rev,
                schema_version: SCHEMA_VERSION,
                args_hash: None,
                via: None,
                seen_rev: None,
                stack: None,
                subject: None,
                ops,
            })
            .map_err(core)
    }

    pub fn foreign(&mut self, tx_id: &str, ops: Vec<Op>) -> CommittedTx {
        self.try_foreign(tx_id, ops)
            .unwrap_or_else(|e| panic!("{tx_id}: {e:?}"))
    }

    pub fn head(&self) -> Project {
        self.store.snapshot(MAIN).unwrap().1
    }

    pub fn rev(&self) -> u64 {
        self.store.head(MAIN)
    }
}

/// A store error as the client sees it on the wire.
pub fn core(e: StoreError) -> CoreError {
    match e {
        StoreError::Core(e) => e,
        other => panic!("the store failed: {other}"),
    }
}

/// [`Server`] with asset `a1` (video and audio) and clips `c1`..`c3` on `t1`.
pub fn server() -> Server {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::create(
        &tmp.path().join("server-data"),
        &tmp.path().join("p"),
        "Demo",
        secs(30),
        None,
    )
    .unwrap();
    let mut s = Server {
        _tmp: tmp,
        store,
        tag: String::new(),
        sent_base: BTreeMap::new(),
    };
    let video = VideoInfo::coded(1920, 1080, secs(30));
    let audio = AudioInfo {
        sample_rate: 48_000,
        channels: 2,
    };
    let asset = AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project("media/a.mov"),
        secs(600),
        Some(video),
        Some(audio),
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    );
    s.foreign("x01", vec![asset.into()]);
    s.tag = s.store.namespace().map_or_else(
        || fin_core::ids::device_tag(s.store.project_id(), s.store.server_id(), 0),
        |(_, t)| t,
    );
    let a1 = s.id("a1");
    s.foreign(
        "x02",
        vec![
            clip(&a1, "$c", 0, 4),
            clip(&a1, "$d", 4, 4),
            clip(&a1, "$e", 8, 4),
        ],
    );
    assert_eq!(s.store.head(MAIN), 2);
    s
}

/// A ripple insert of a clip of `asset` on `t1`.
pub fn clip(asset: &str, id: &str, at: i64, dur: i64) -> Op {
    clip_on(asset, id, "t1", at, dur, InsertMode::Ripple)
}

pub fn clip_on(asset: &str, id: &str, track: &str, at: i64, dur: i64, mode: InsertMode) -> Op {
    ItemInsert {
        id: id.into(),
        track: track.into(),
        at: secs(at),
        duration: secs(dur),
        mode,
        body: ItemBody::Clip {
            asset: asset.into(),
            source_in: secs(0),
            speed: secs(1),
        },
    }
    .into()
}

/// A ripple trim of `item`'s end by `by` seconds.
pub fn trim(item: &str, by: i64) -> Op {
    ItemTrim {
        item: item.into(),
        edge: Edge::End,
        delta: secs(by),
        mode: TrimMode::Ripple,
        alone: false,
    }
    .into()
}

pub fn delete(item: &str) -> Op {
    serde_json::from_value(json!({"op": "item.delete", "item": item, "mode": "ripple"})).unwrap()
}

pub fn op(o: Op) -> Value {
    serde_json::to_value(o).unwrap()
}

/// `op` with its `field` naming the entity `placeholder` of the pending tx `tx_id`.
pub fn naming(mut op: Value, field: &str, tx_id: &str, placeholder: &str) -> Value {
    op[field] = json!({ "pending": tx_id, "placeholder": placeholder });
    op
}

/// What the client proposes: a tx without `baseRev` or `argsHash` (the core's).
pub fn proposal(tx_id: &str, ops: &[Value]) -> String {
    json!({
        "txId": tx_id,
        "author": "test",
        "branch": MAIN,
        "schemaVersion": SCHEMA_VERSION,
        "ops": ops,
    })
    .to_string()
}

/// The session of the server's head, with a generation.
pub fn session(s: &Server) -> Session {
    let (rev, project) = s.store.snapshot(MAIN).unwrap();
    let json = serde_json::to_string(&project).unwrap();
    Session::from_snapshot(&json, rev, Some(GENERATION)).unwrap()
}

/// The session of the server's head at the store's own generation, stamped `test` (the
/// proposals' author, as the server would stamp it): it sends `seenRev` and judges (#599).
pub fn stamped(s: &Server) -> Session {
    let (rev, project) = s.store.snapshot(MAIN).unwrap();
    let json = serde_json::to_string(&project).unwrap();
    let g = s.store.generation_token(MAIN);
    let g = json!({ "incarnation": g.incarnation, "n": g.n }).to_string();
    let mut sess = Session::from_snapshot(&json, rev, Some(&g)).unwrap();
    sess.set_author(Some("test")).unwrap();
    sess
}

/// Commits a send form as `tx.commit` does: with its `seenGeneration` when it carries one (the
/// fake [`GENERATION`] of [`session`] is never compared).
pub fn commit_form(s: &mut Server, form: SendForm) -> Result<CommittedTx, CoreError> {
    let seen_generation = form.seen_generation.map(|g| fin_store::Generation {
        incarnation: g.incarnation,
        n: g.n,
    });
    let opts = CommitOpts {
        expect_rev: None,
        seen_generation,
        active_only: false,
    };
    s.sent_base.insert(form.tx.tx_id.clone(), form.tx.base_rev);
    s.store.commit_expecting(form.tx, None, &opts).map_err(core)
}

/// Applies the server's items after the session's rev, up to and including `to`; before the
/// record of the session's sent tx, checks that its prediction equals the record's result.
pub fn catch_up_to(sess: &mut Session, s: &Server, to: u64) {
    let items: Vec<CommittedTx> = s.store.ops_since(MAIN, sess.rev()).unwrap();
    for c in items.into_iter().filter(|c| c.rev <= to) {
        let sent = sess
            .sent_prediction()
            .map(|p| (p.tx_id.to_string(), p.project.clone(), p.bindings.clone()));
        let rev = sess.apply(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(rev, c.rev);
        if let Some((tx_id, predicted, bindings)) = sent
            && tx_id == c.tx.tx_id
        {
            assert_same(&predicted, &bindings, sess.project(), &c.bindings, &tx_id);
        }
    }
}

/// [`catch_up_to`] the server's head.
pub fn catch_up(sess: &mut Session, s: &Server) {
    catch_up_to(sess, s, u64::MAX);
}

/// Sends `tx_id` as the sender would: marks it sent and has the server commit the form
/// `mark_sent` returned; the server's refusal is returned.
pub fn try_send(sess: &mut Session, s: &mut Server, tx_id: &str) -> Result<CommittedTx, CoreError> {
    let form = sess.mark_sent(tx_id).unwrap();
    commit_form(s, form)
}

pub fn send(sess: &mut Session, s: &mut Server, tx_id: &str) -> CommittedTx {
    try_send(sess, s, tx_id).unwrap_or_else(|e| panic!("{tx_id}: {e:?}"))
}

/// Sends and commits every pending tx in order, catching up after each, and checks the end
/// state: nothing pending, the committed state the server's head.
pub fn drain(sess: &mut Session, s: &mut Server) {
    catch_up(sess, s);
    let expect = drawn(sess);
    while let Some(row) = sess.pending().first().cloned() {
        // A sent one the server has not answered yet: its frozen form, as a retry would.
        if row.state == fin_wasm::core::pending::State::Queued {
            send(sess, s, &row.tx_id);
        } else {
            let form = sess.send_form(&row.tx_id).unwrap();
            commit_form(s, form).unwrap_or_else(|e| panic!("{}: {e:?}", row.tx_id));
        }
        catch_up(sess, s);
    }
    assert_converged(sess, s);
    assert_drawn_committed(expect, sess, s);
}

/// What a caught-up session draws: the speculative state and each pending tx's speculative
/// bindings (`None` while one is not drawn).
pub struct Drawn {
    pub project: Project,
    pub bindings: BTreeMap<String, BTreeMap<String, String>>,
}

pub fn drawn(sess: &Session) -> Option<Drawn> {
    let mut bindings = BTreeMap::new();
    for row in sess.pending() {
        let b = sess.pending_bindings(&row.tx_id)?.clone();
        bindings.insert(row.tx_id, b);
    }
    Some(Drawn {
        project: sess.speculative().clone(),
        bindings,
    })
}

/// Once every tx drawn in `expect` was committed with no foreign record in between, the store's
/// head is the state that was drawn (modulo the ids each allocated): the queue drawn is what the
/// store commits (#585). Reads the session's events.
pub fn assert_drawn_committed(expect: Option<Drawn>, sess: &mut Session, s: &Server) {
    let Some(expect) = expect else { return };
    let ev = events(sess);
    let mut spec = BTreeMap::new();
    let mut real = BTreeMap::new();
    for e in ev.as_array().unwrap() {
        let tx_id = e["txId"].as_str().unwrap();
        let Some(b) = expect.bindings.get(tx_id) else {
            continue;
        };
        assert_ne!(e["type"], "dropped", "{tx_id} was drawn, then dropped: {e}");
        if e["type"] == "resolved" {
            for (ph, id) in e["bindings"].as_object().unwrap() {
                if let Some(mine) = b.get(ph) {
                    let key = format!("{tx_id}{ph}");
                    spec.insert(key.clone(), mine.clone());
                    real.insert(key, id.as_str().unwrap().to_string());
                }
            }
        }
    }
    assert_same(&expect.project, &spec, &s.head(), &real, "the drawn queue");
}

pub fn assert_converged(sess: &Session, s: &Server) {
    assert_eq!(states(sess), json!([]));
    assert_eq!(sess.rev(), s.rev());
    assert_eq!(sess.project(), &s.head());
    assert!(std::ptr::eq(sess.speculative(), sess.project()));
}

pub fn events(sess: &mut Session) -> Value {
    serde_json::to_value(sess.take_events()).unwrap()
}

/// The events of `kind`, by txId (and `because`, for a drop).
pub fn of_type(ev: &Value, kind: &str) -> Vec<String> {
    ev.as_array()
        .unwrap()
        .iter()
        .filter(|e| e["type"] == kind)
        .map(|e| match e["because"].as_str() {
            Some(b) => format!("{}<{b}", e["txId"].as_str().unwrap()),
            None => e["txId"].as_str().unwrap().to_string(),
        })
        .collect()
}

pub fn states(sess: &Session) -> Value {
    let rows = serde_json::to_value(sess.pending()).unwrap();
    rows.as_array()
        .unwrap()
        .iter()
        .map(|r| json!([r["txId"], r["state"]]))
        .collect()
}

/// `(id, start, duration)` of every item on `track`, as seconds strings.
pub fn spans(p: &Project, track: &str) -> Vec<(String, String, String)> {
    let tl = &p.timelines[0];
    let t = tl.tracks.iter().find(|t| t.id == track).unwrap();
    t.items
        .iter()
        .map(|i| (i.id.clone(), i.start.to_string(), i.duration.to_string()))
        .collect()
}

/// Asserts that `predicted` (bindings `spec`, the client's ids) equals `real` (bindings `real_b`,
/// the store's) once each placeholder's client id is renamed to the store's.
pub fn assert_same(
    predicted: &Project,
    spec: &BTreeMap<String, String>,
    real: &Project,
    real_b: &BTreeMap<String, String>,
    what: &str,
) {
    let renames: BTreeMap<&str, &str> = spec
        .iter()
        .filter_map(|(ph, id)| Some((id.as_str(), real_b.get(ph)?.as_str())))
        .collect();
    let got = rename(serde_json::to_value(predicted).unwrap(), &renames);
    let want = serde_json::to_value(real).unwrap();
    assert!(
        got == want,
        "{what}: the prediction differs from the store's result\n got: {got}\nwant: {want}"
    );
}

/// `v` with every id in `renames` (as a whole string, or as a `.`, `#` or `/` separated segment
/// of one, in values and keys) renamed.
pub fn rename(v: Value, renames: &BTreeMap<&str, &str>) -> Value {
    let s = |x: &str| -> String {
        if let Some(to) = renames.get(x) {
            return (*to).to_string();
        }
        let mut out = String::new();
        let mut seg = String::new();
        for ch in x.chars() {
            if matches!(ch, '.' | '#' | '/') {
                out.push_str(renames.get(seg.as_str()).copied().unwrap_or(&seg));
                out.push(ch);
                seg.clear();
            } else {
                seg.push(ch);
            }
        }
        out.push_str(renames.get(seg.as_str()).copied().unwrap_or(&seg));
        out
    };
    match v {
        Value::String(x) => Value::String(s(&x)),
        Value::Array(a) => Value::Array(a.into_iter().map(|x| rename(x, renames)).collect()),
        Value::Object(m) => Value::Object(
            m.into_iter()
                .map(|(k, x)| (s(&k), rename(x, renames)))
                .collect::<Map<String, Value>>(),
        ),
        other => other,
    }
}

pub fn split(item: &str, offset: i64, id: &str) -> Op {
    ItemSplit {
        item: item.into(),
        offset: secs(offset),
        id: id.into(),
    }
    .into()
}

pub fn move_to(item: &str, track: &str, at: i64, mode: InsertMode) -> Op {
    ItemMove {
        item: item.into(),
        track: track.into(),
        at: secs(at),
        mode,
    }
    .into()
}

pub fn link(items: &[&str], id: &str) -> Op {
    ItemLink {
        items: items.iter().map(|s| (*s).to_string()).collect(),
        id: id.into(),
    }
    .into()
}

pub fn unlink(group: &str) -> Op {
    ItemUnlink {
        group: group.into(),
        items: None,
    }
    .into()
}

/// The pinned face key project style `st1` uses (its default: Inter 700).
pub const INTER: &str = "Inter|700|normal";

/// A caption size at which a 12-character word fits no line of the server's project.
pub const TOO_BIG: f64 = 600.0;

/// Adds caption track `t3`, style `st1` and Inter 700 pinned (the fake measurer has every face).
pub fn with_captions(s: &mut Server) {
    let pin = FontPin {
        family: "Inter".into(),
        weight: 700,
        italic: false,
        face: 0,
        sha256: "a".repeat(64),
        size: 1000,
        format: FontFormat::Ttf,
        scripts: vec!["Latn".into()],
        source: FontSource::Catalog {
            entry: "inter".into(),
            style: "bold".into(),
            catalog: "2026.11.1".into(),
        },
    };
    s.foreign(
        "x03",
        vec![
            TrackAdd {
                id: "$t".into(),
                timeline: "tl1".into(),
                kind: TrackKind::Caption,
                index: None,
                name: None,
            }
            .into(),
            StyleAdd {
                id: "$st".into(),
                name: "Mine".into(),
                from: None,
                set: BTreeMap::new(),
                safe_area: None,
                origin: None,
            }
            .into(),
            FontPinOp {
                key: INTER.into(),
                pin,
                fallback: None,
            }
            .into(),
        ],
    );
}

/// A 2 s caption on `t3` at `at` (overwrite), one word per whitespace-separated part.
pub fn caption(s: &Server, id: &str, at: i64, text: &str) -> Op {
    let words = text
        .split_whitespace()
        .zip(0i64..)
        .map(|(t, i)| Word {
            text: t.into(),
            start: Rational::new(i, 10).unwrap(),
            end: Rational::new(i + 1, 10).unwrap(),
        })
        .collect();
    ItemInsert {
        id: id.into(),
        track: s.id("t3"),
        at: secs(at),
        duration: secs(2),
        mode: InsertMode::Overwrite,
        body: ItemBody::Caption {
            block: CaptionBlock {
                words,
                style: s.id("st1"),
                overrides: BTreeMap::new(),
                source: None,
            },
        },
    }
    .into()
}

/// `style.set` of `st1`'s text size.
pub fn text_size(s: &Server, px: f64) -> Op {
    StyleSet {
        style: s.id("st1"),
        path: "text.size".into(),
        value: Some(ParamValue::Number(px)),
    }
    .into()
}

/// The fake measurer: every character 0.5 em, every face present.
pub fn measurer() -> fin_core::layout::testing::FakeMeasurer {
    fin_core::layout::testing::FakeMeasurer::default()
}

/// Whether own record `c` (of `log`, `s`'s records) has the shape of #599's accepted
/// degradation (fin-core's `Mapping`): the store rebased it (it was sent at a `baseRev` below
/// `c.rev - 1`), and another author's record between that base and it changes an item one of
/// its range-removing ops (a negative shift) changes, such as a move of the range it deletes
/// (`own_record_removing_a_moved_range_drops_what_lies_there`).
pub fn removes_moved(s: &Server, c: &CommittedTx, log: &[CommittedTx]) -> bool {
    let Some(&base) = s.sent_base.get(&c.tx.tx_id) else {
        return false;
    };
    let ops: std::collections::BTreeSet<u32> = (c.diff.shifts.iter())
        .filter(|x| x.by.is_negative())
        .map(|x| x.op)
        .collect();
    let removed: std::collections::BTreeSet<&str> = (c.diff.changes.iter())
        .filter(|x| ops.contains(&x.op))
        .map(|x| x.id.as_str())
        .collect();
    let between = |o: &&CommittedTx| o.rev > base && o.rev < c.rev;
    base + 1 < c.rev
        && (log.iter().filter(between))
            .filter(|o| o.tx.author != c.tx.author)
            .any(|o| (o.diff.changes.iter()).any(|x| removed.contains(x.id.as_str())))
}
