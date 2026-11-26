//! Keyed retries in the `Builder` (#385, #386, #387): a caption import answered from the log
//! echoes the commit; a failure of `fonts.plan` or the dry run's plan looks the key up again; an
//! unhashed commit and a retry that cannot plan are not compared. A key binds the path a command
//! names, not its bytes (#610).

use super::*;

/// Planning's project (caption track t3) at rev 2, where the key already committed `committed`.
struct Imported {
    committed: CommittedTx,
}

impl Backend for Imported {
    fn snapshot(&self, branch: &str) -> Result<Snapshot, CoreError> {
        let mut s = planning(false, Vec::new()).snapshot(branch)?;
        s.rev = 2;
        Ok(s)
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
        Ok(TxLookup::Committed(Box::new(self.committed.clone())))
    }
    fn project_call(&self, _tag: &str, _payload: Value) -> Result<Value, CoreError> {
        Err(CoreError::new("SERVER_UNAVAILABLE", "no listing"))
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
    /// What the head lacks, as `Planning` says; no pins (the commit holds them).
    fn fonts_plan(
        &self,
        _branch: &str,
        ops: &[Op],
        floor: Option<u32>,
    ) -> Result<FontPlan, CoreError> {
        assert!(ops.is_empty(), "a replay plans no ops");
        assert_eq!(floor, None, "a replay asks with no floor");
        Ok(FontPlan {
            ops: Vec::new(),
            notes: vec![json!({ "code": "FONT_NOT_IN_CATALOG", "family": "Nope" })],
        })
    }
}

/// A keyed `caption import` answered from the log echoes the commit's blocks, items and words,
/// not the retry's fresh import of a transcript rewritten since (`argsHash` covers the path,
/// not the content): every `items` entry is a placeholder the commit bound (#385).
#[test]
fn keyed_caption_import_retry_echoes_the_commit() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("w.json");
    let words = |groups: &[(f64, usize)]| {
        let list: Vec<Value> = (groups.iter())
            .flat_map(|&(at, n)| {
                (0..n).map(move |k| {
                    let s = at + k as f64 * 0.5;
                    json!({ "text": "w", "start": s, "end": s + 0.4 })
                })
            })
            .collect();
        std::fs::write(&file, Value::Array(list).to_string()).unwrap();
    };
    let step = Write::Edit(Edit::Caption(caption::CaptionCmd::Import(
        caption::ImportArgs {
            track: "t3".into(),
            words: Some(file.display().to_string()),
            srt: None,
            from_transcript: None,
            range: None,
            style: "preset:bold".into(),
            at: None,
        },
    )));
    let globals = Globals {
        idem_key: Some("k-import".into()),
        ..Globals::default()
    };
    // The first attempt: 3 words in 2 blocks.
    words(&[(0.0, 2), (10.0, 1)]);
    let first = planning(false, Vec::new());
    let planned = write(&first, &globals, step.clone()).unwrap();
    assert_eq!(planned["resolved"]["blocks"], 2, "{planned}");
    let tx = first.sent.borrow()[0].clone();
    let committed: CommittedTx = serde_json::from_value(json!({
        "rev": 2, "tx": tx, "bindings": { "$cap1": "cap1", "$cap2": "cap2" },
        "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap();
    // Rewritten: 5 words in 3 blocks. The retry answers the commit.
    words(&[(0.0, 1), (10.0, 2), (20.0, 2)]);
    let doc = write(&Imported { committed }, &globals, step).unwrap();
    let r = &doc["resolved"];
    assert_eq!(doc["rev"], 2, "{doc}");
    assert_eq!(r["blocks"], 2, "{doc}");
    assert_eq!(r["words"], 3, "{doc}");
    assert_eq!(r["items"], json!(["$cap1", "$cap2"]), "{doc}");
    for item in r["items"].as_array().unwrap() {
        assert!(
            doc["bindings"].get(item.as_str().unwrap()).is_some(),
            "{doc}"
        );
    }
}

/// What the server's dry-run plan answers.
#[derive(Clone, Copy, Debug)]
enum Answer {
    /// It fails (`OVERLAP`), as it would against the state the key's commit made.
    Fails,
    /// `committed`, as the store answers a committed key, marked `deduped` as a server
    /// announcing `tx.commit.dryRun.deduped` marks it (`None`: an older server's, unmarked).
    Commit(Option<bool>),
    /// No server plan (a server without `tx.commit.dryRun`): `fin` applies the tx locally.
    Local,
}

/// Planning's project (caption track t3) at rev 1 whose key commits while this attempt plans:
/// `tx.get` answers `Unknown` once, then `later` (`committed`, or a failure); `fonts.plan` and
/// the server's dry-run plan fail as they would against the state that commit made, or the plan
/// answers that commit as the store answers a committed key (`answer`).
struct FontsRace {
    committed: CommittedTx,
    asked: RefCell<usize>,
    /// `fonts.plan` fails (else it plans one stand-in pin, and the dry-run plan is what fails
    /// or answers).
    fonts_fail: bool,
    answer: Answer,
    /// What `tx.get` answers after its first `Unknown`.
    later: fn(&CommittedTx) -> Result<TxLookup, CoreError>,
}

fn race(committed: &CommittedTx, fonts_fail: bool, answer: Answer) -> FontsRace {
    FontsRace {
        committed: committed.clone(),
        asked: RefCell::default(),
        fonts_fail,
        answer,
        later: |c| Ok(TxLookup::Committed(Box::new(c.clone()))),
    }
}

impl Backend for FontsRace {
    fn snapshot(&self, branch: &str) -> Result<Snapshot, CoreError> {
        planning(false, Vec::new()).snapshot(branch)
    }
    fn commit(
        &self,
        _tx: &Tx,
        _generation: Option<&Value>,
        _opts: &crate::backend::CommitOpts,
    ) -> Result<CommittedTx, CoreError> {
        unreachable!("a committed key is never sent again")
    }
    fn plan_commit(
        &self,
        _tx: &Tx,
        _generation: Option<&Value>,
        _opts: &crate::backend::CommitOpts,
    ) -> Result<Option<ServerPlan>, CoreError> {
        match self.answer {
            Answer::Fails => Err(CoreError::new("OVERLAP", "the dry run's plan failed")),
            Answer::Commit(deduped) => Ok(Some(ServerPlan {
                commit: self.committed.clone(),
                deduped,
            })),
            Answer::Local => Ok(None),
        }
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        *self.asked.borrow_mut() += 1;
        match *self.asked.borrow() {
            1 => Ok(TxLookup::Unknown),
            _ => (self.later)(&self.committed),
        }
    }
    /// `branch.list`: the one branch, `main` (a commit on another branch is refused, D3).
    fn project_call(&self, tag: &str, _payload: Value) -> Result<Value, CoreError> {
        match tag {
            "branch.list" => Ok(json!({ "branches": [
                { "id": "main", "name": "main", "display": "main", "state": "active" },
            ] })),
            _ => Err(CoreError::new("SERVER_UNAVAILABLE", "no listing")),
        }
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
        _branch: &str,
        _ops: &[Op],
        _floor: Option<u32>,
    ) -> Result<FontPlan, CoreError> {
        match self.fonts_fail {
            true => Err(CoreError::new("OVERLAP", "fonts.plan failed")),
            false => Ok(FontPlan {
                ops: vec![stand_in_pin()],
                notes: Vec::new(),
            }),
        }
    }
}

/// The caption write of `write_caption_on`, as a batch's one step when `batch` (its echo a
/// list, its fonts on the document).
fn write_caption_as(
    backend: &dyn Backend,
    globals: &Globals,
    batch: bool,
) -> Result<Value, CoreError> {
    if !batch {
        return write_caption_on(backend, globals);
    }
    let mut b = Builder::new(backend, globals)?;
    b.inputs
        .push(json!({ "cmd": "caption.add", "args": { "text": "Hi" } }));
    b.push(caption())?;
    let line = json!({ "line": 1, "cmd": "caption.add", "resolved": { "item": "$cap" } });
    b.finish(globals, json!([line]))
}

/// A keyed write whose `fonts.plan` fails (a commit) or whose server dry-run plan fails (a
/// `--dry-run`, which plans no pins offline only) looks its key up again: committed
/// meanwhile, that commit is the answer, not the failure (#386). The pins this attempt
/// planned before its dry-run plan failed are not that commit's: neither `resolved.fonts`
/// nor a batch's `fonts` echoes them (Opus review of fu-l2-fin), only the commit's own (none
/// here; nothing at all when `fonts.plan` fails, #682).
#[test]
fn keyed_fonts_plan_or_dry_plan_error_looks_again() {
    let hash = args_hash(&[json!({ "cmd": "caption.add", "args": { "text": "Hi" } })]);
    let committed: CommittedTx = serde_json::from_value(json!({
        "rev": 2,
        "tx": { "txId": "k", "author": author(), "branch": "main", "baseRev": 1,
                "schemaVersion": fin_core::SCHEMA_VERSION, "argsHash": hash,
                "ops": [caption()] },
        "bindings": { "$cap": "cap1" },
        "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap();
    let cases = [(false, true), (true, true), (true, false)];
    for ((dry_run, fonts_fail), batch) in cases.into_iter().flat_map(|c| [(c, false), (c, true)]) {
        let fresh = || race(&committed, fonts_fail, Answer::Fails);
        // Unkeyed, the failure is the answer.
        let plain = Globals {
            dry_run,
            ..Globals::default()
        };
        let e = write_caption_as(&fresh(), &plain, batch).unwrap_err();
        assert_eq!(e.code, "OVERLAP", "dry {dry_run}: {e:?}");
        let backend = fresh();
        let globals = Globals {
            idem_key: Some("k".into()),
            dry_run,
            ..Globals::default()
        };
        let doc = write_caption_as(&backend, &globals, batch)
            .unwrap_or_else(|e| panic!("dry {dry_run}, fonts {fonts_fail}: {e:?}"));
        assert_eq!(doc["rev"], 2, "{doc}");
        assert_eq!(doc["txId"], "k", "{doc}");
        assert!(doc.get("dryRun").is_none(), "{doc}");
        let case = format!("dry {dry_run}, fonts {fonts_fail}, batch {batch}: {doc}");
        let fonts = match batch {
            true => doc.get("fonts"),
            false => doc["resolved"].get("fonts"),
        };
        let theirs = json!({ "planned": [], "notes": [] });
        assert_eq!(fonts, (!fonts_fail).then_some(&theirs), "{case}");
        let resolved = match batch {
            true => &doc["steps"][0]["resolved"],
            false => &doc["resolved"],
        };
        assert!(batch || doc.get("fonts").is_none(), "{case}");
        assert!(!batch || resolved.get("fonts").is_none(), "{case}");
        assert_eq!(*backend.asked.borrow(), 2);
    }
}

/// A key committed by a client that records no `argsHash`, retried by a command that cannot
/// be planned now (`c9` is not in the project): the ops cannot be compared, so the answer stays
/// `IDEM_KEY_REUSED` (fail closed) but says the command could not be compared, not that it is
/// a different one (#387).
#[test]
fn unhashed_commit_and_unplanned_retry_is_not_compared() {
    let committed: CommittedTx = serde_json::from_value(json!({
        "rev": 2,
        "tx": { "txId": "k", "author": author(), "branch": "main", "baseRev": 1,
                "schemaVersion": fin_core::SCHEMA_VERSION,
                "ops": [{ "op": "keyframe.set", "item": "c9", "path": "opacity",
                          "key": "kf1", "at": "1", "value": 0.5, "interp": { "type": "linear" } }] },
        "bindings": {},
        "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap();
    assert!(committed.tx.args_hash.is_none());
    let step = Write::Edit(Edit::Keyframe(keyframe::KeyframeCmd::Set(
        keyframe::SetArgs {
            item: "c9".into(),
            path: "opacity".into(),
            at: Some("1s".into()),
            key: None,
            value: "0.5".into(),
            interp: None,
        },
    )));
    let globals = Globals {
        idem_key: Some("k".into()),
        ..Globals::default()
    };
    let e = write(&Imported { committed }, &globals, step).unwrap_err();
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{e:?}");
    assert_eq!(e.details["compared"], false, "{e:?}");
    assert_eq!(e.details["txId"], "k", "{e:?}");
    assert!(e.message.contains("could not be compared"), "{e:?}");
    assert!(
        e.fix.as_deref().unwrap_or_default().contains("fin log k"),
        "{e:?}"
    );
}

/// The commit the caption write's key `k` made at rev 2 on `main` (by this author, with this
/// command's `argsHash`), its ops `ops`.
fn committed_k(ops: Value, bindings: Value) -> CommittedTx {
    let hash = args_hash(&[json!({ "cmd": "caption.add", "args": { "text": "Hi" } })]);
    serde_json::from_value(json!({
        "rev": 2,
        "tx": { "txId": "k", "author": author(), "branch": "main", "baseRev": 1,
                "schemaVersion": fin_core::SCHEMA_VERSION, "argsHash": hash, "ops": ops },
        "bindings": bindings,
        "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap()
}

fn keyed_dry_run() -> Globals {
    Globals {
        idem_key: Some("k".into()),
        dry_run: true,
        ..Globals::default()
    }
}

/// A key binds the file a command names, not its bytes (sub-project 4 §3.11, #610): the hash
/// is taken before anything is read, so a retry after the file changed answers the first commit.
#[test]
fn keyed_input_binds_the_path_not_the_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("a.json");
    let steps = path_steps(&file.display().to_string());
    std::fs::write(&file, br#"[{"text":"a","start":0,"end":1}]"#).unwrap();
    let before: Vec<String> = (steps.iter()).map(|s| args_hash(&[input(s)])).collect();
    std::fs::write(&file, br#"[{"text":"other","start":2,"end":3}]"#).unwrap();
    let after: Vec<String> = (steps.iter()).map(|s| args_hash(&[input(s)])).collect();
    assert_eq!(before, after);
}

/// A retry after the named file is gone hashes what it hashed while the file existed, through a
/// symlinked folder too (macOS `/tmp`, a symlinked project folder; #622).
#[cfg(unix)]
#[test]
fn keyed_input_survives_the_file_going_away_behind_a_symlink() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir(tmp.path().join("real")).unwrap();
    std::os::unix::fs::symlink(tmp.path().join("real"), tmp.path().join("link")).unwrap();
    let file = tmp.path().join("link/a.json");
    let steps = path_steps(&file.display().to_string());
    std::fs::write(&file, br#"[{"text":"a","start":0,"end":1}]"#).unwrap();
    let before: Vec<String> = (steps.iter()).map(|s| args_hash(&[input(s)])).collect();
    std::fs::remove_file(&file).unwrap();
    let after: Vec<String> = (steps.iter()).map(|s| args_hash(&[input(s)])).collect();
    assert_eq!(before, after);
}

/// The four inputs that hash a named file: `asset.add`, `asset.update`, `caption.import
/// --words` and `--srt`.
fn path_steps(p: &str) -> [Write; 4] {
    let p = p.to_string();
    [
        Write::AssetAdd(asset::AddArgs {
            path: p.clone(),
            matte: false,
        }),
        Write::AssetUpdate(asset_update::UpdateArgs {
            asset: "a1".into(),
            path: p.clone(),
        }),
        Write::Edit(edit::Edit::Caption(caption::CaptionCmd::Import(
            caption::ImportArgs {
                track: "t3".into(),
                words: Some(p.clone()),
                srt: None,
                from_transcript: None,
                range: None,
                style: "preset:bold".into(),
                at: None,
            },
        ))),
        Write::Edit(edit::Edit::Caption(caption::CaptionCmd::Import(
            caption::ImportArgs {
                track: "t3".into(),
                words: None,
                srt: Some(p),
                from_transcript: None,
                range: None,
                style: "preset:bold".into(),
                at: None,
            },
        ))),
    ]
}

/// A keyed `--dry-run` whose key commits after its lookup: the server's plan answers that
/// commit (the store dedupes on the key), which is the answer as a replay, without `dryRun`,
/// with the commit's pins and none of this attempt's (spec 4 §3.11, #601). A server that marks
/// it (`deduped: true`, #617) is believed with no second `tx.get`; an older one's unmarked
/// answer is told from a plan by looking the key up again.
#[test]
fn keyed_dry_run_whose_plan_answers_the_commit_replays_it() {
    let pin = json!({ "op": "bin.add", "id": "$their_pin", "name": "their pins" });
    let committed = committed_k(
        json!([pin, caption()]),
        json!({ "$their_pin": "bin9", "$cap": "cap1" }),
    );
    for (deduped, lookups) in [(None, 2), (Some(true), 1)] {
        for batch in [false, true] {
            let backend = race(&committed, false, Answer::Commit(deduped));
            let doc = write_caption_as(&backend, &keyed_dry_run(), batch).unwrap();
            let case = format!("deduped {deduped:?}, batch {batch}: {doc}");
            assert!(doc.get("dryRun").is_none(), "{case}");
            assert_eq!(doc["rev"], 2, "{case}");
            assert_eq!(doc["txId"], "k", "{case}");
            assert_eq!(doc["bindings"], json!(committed.bindings), "{case}");
            // The commit's font pins (none: its stand-in is no `font.pin`), never this
            // attempt's stand-in (#682).
            let (fonts, other) = match batch {
                true => (doc.get("fonts"), doc["steps"][0]["resolved"].get("fonts")),
                false => (doc["resolved"].get("fonts"), doc.get("fonts")),
            };
            assert_eq!(
                fonts,
                Some(&json!({ "planned": [], "notes": [] })),
                "{case}"
            );
            assert!(other.is_none(), "{case}");
            assert_eq!(*backend.asked.borrow(), lookups, "{case}");
        }
    }
}

/// A plan a server marks as one (`deduped` absent under `tx.commit.dryRun.deduped`) is the
/// answer with no second `tx.get`, and so is the local plan of a server that does not plan (the
/// apply path): only the lookup before planning asks (#617).
#[test]
fn a_marked_plan_or_a_local_apply_asks_no_second_lookup() {
    let planned = committed_k(json!([caption()]), json!({ "$cap": "cap1_x" }));
    for answer in [Answer::Commit(Some(false)), Answer::Local] {
        for batch in [false, true] {
            let backend = race(&planned, false, answer);
            let doc = write_caption_as(&backend, &keyed_dry_run(), batch).unwrap();
            let case = format!("{answer:?}, batch {batch}: {doc}");
            assert_eq!(doc["dryRun"], true, "{case}");
            assert_eq!(doc["txId"], "k", "{case}");
            assert_eq!(*backend.asked.borrow(), 1, "{case}");
        }
    }
}

/// A commit found after the plan (the plan's own marked answer, or the second lookup's of an
/// older server's unmarked one) is refused as the first lookup would refuse it: another
/// author's (#305), another command's (`argsHash`) or another branch's (D3) is
/// `IDEM_KEY_REUSED`, never this attempt's answer (#617).
#[test]
fn a_commit_found_after_the_plan_by_another_author_command_or_branch_is_refused() {
    let base = committed_k(json!([caption()]), json!({ "$cap": "cap1" }));
    let mut theirs = base.clone();
    theirs.tx.author = "someone-else".into();
    let mut other_command = base.clone();
    other_command.tx.args_hash = Some(args_hash(&[json!({ "cmd": "track.add" })]));
    let mut other_branch = base.clone();
    other_branch.tx.branch = "br9".into();
    let cases = [
        ("author", theirs, "requestedAuthor"),
        ("command", other_command, "txId"),
        ("branch", other_branch, "requestedBranch"),
    ];
    STAMPED.set(Some(false));
    for (what, committed, detail) in cases {
        for deduped in [None, Some(true)] {
            let backend = race(&committed, false, Answer::Commit(deduped));
            let e = write_caption_as(&backend, &keyed_dry_run(), false).unwrap_err();
            let case = format!("another {what}, deduped {deduped:?}: {e:?}");
            assert_eq!(e.code, "IDEM_KEY_REUSED", "{case}");
            assert!(e.details.get(detail).is_some(), "{case}");
            let lookups = if deduped.is_some() { 1 } else { 2 };
            assert_eq!(*backend.asked.borrow(), lookups, "{case}");
        }
    }
    STAMPED.set(None);
}

/// An older server's unmarked plan answer whose second lookup fails: on the transport, the
/// plan stands (the degraded case a marking server avoids); set aside, `TX_SET_ASIDE` is the
/// answer. Either way the key is looked up twice, never a third time (#617).
#[test]
fn a_failed_second_lookup_after_an_unmarked_plan() {
    let committed = committed_k(json!([caption()]), json!({ "$cap": "cap1" }));
    let mut lost = race(&committed, false, Answer::Commit(None));
    lost.later = |_| {
        Err(CoreError::new(
            "SERVER_UNAVAILABLE",
            "the connection dropped",
        ))
    };
    let doc = write_caption_as(&lost, &keyed_dry_run(), false).unwrap();
    assert_eq!(doc["dryRun"], true, "{doc}");
    assert_eq!(*lost.asked.borrow(), 2);
    let mut aside = race(&committed, false, Answer::Commit(None));
    aside.later = |_| {
        Ok(TxLookup::SetAside(
            json!({ "txId": "k", "reason": "REWOUND" }),
        ))
    };
    let e = write_caption_as(&aside, &keyed_dry_run(), false).unwrap_err();
    assert_eq!(e.code, "TX_SET_ASIDE", "{e:?}");
    assert_eq!(*aside.asked.borrow(), 2);
}

/// A dry-run plan that fails, and whose lookup then fails too (`TX_SET_ASIDE`) or finds another
/// command's commit: that answer stands, with no third `tx.get` (#617: the plan's failure is
/// looked up once, not again by `answer_or`).
#[test]
fn a_failed_plan_looks_its_key_up_once() {
    let committed = committed_k(json!([caption()]), json!({ "$cap": "cap1" }));
    let mut aside = race(&committed, false, Answer::Fails);
    aside.later = |_| {
        Ok(TxLookup::SetAside(
            json!({ "txId": "k", "reason": "REWOUND" }),
        ))
    };
    let e = write_caption_as(&aside, &keyed_dry_run(), false).unwrap_err();
    assert_eq!(e.code, "TX_SET_ASIDE", "{e:?}");
    assert_eq!(*aside.asked.borrow(), 2);
    let mut other_command = committed.clone();
    other_command.tx.args_hash = Some(args_hash(&[json!({ "cmd": "track.add" })]));
    let backend = race(&other_command, false, Answer::Fails);
    let e = write_caption_as(&backend, &keyed_dry_run(), false).unwrap_err();
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{e:?}");
    assert_eq!(*backend.asked.borrow(), 2);
}

#[path = "builder_replay_fonts_tests.rs"]
mod replay_fonts;
