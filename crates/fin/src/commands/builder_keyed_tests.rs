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

/// Planning's project (caption track t3) at rev 1 whose key commits while this attempt plans:
/// `tx.get` answers `Unknown` once, then `committed`; `fonts.plan` and the server's dry-run
/// plan fail as they would against the state that commit made, or the plan answers that commit
/// as the store answers a committed key (`answers`).
struct FontsRace {
    committed: CommittedTx,
    asked: RefCell<usize>,
    /// `fonts.plan` fails (else it plans one stand-in pin, and the dry-run plan is what fails
    /// or answers).
    fonts_fail: bool,
    /// The dry-run plan answers `committed` (else it fails).
    answers: bool,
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
    ) -> Result<Option<CommittedTx>, CoreError> {
        match self.answers {
            true => Ok(Some(self.committed.clone())),
            false => Err(CoreError::new("OVERLAP", "the dry run's plan failed")),
        }
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        *self.asked.borrow_mut() += 1;
        Ok(match *self.asked.borrow() {
            1 => TxLookup::Unknown,
            _ => TxLookup::Committed(Box::new(self.committed.clone())),
        })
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
    fn fonts_plan(&self, _branch: &str, _ops: &[Op]) -> Result<FontPlan, CoreError> {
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
/// nor a batch's `fonts` echoes them (Opus review of fu-l2-fin).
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
        let race = || FontsRace {
            committed: committed.clone(),
            asked: RefCell::default(),
            fonts_fail,
            answers: false,
        };
        // Unkeyed, the failure is the answer.
        let plain = Globals {
            dry_run,
            ..Globals::default()
        };
        let e = write_caption_as(&race(), &plain, batch).unwrap_err();
        assert_eq!(e.code, "OVERLAP", "dry {dry_run}: {e:?}");
        let backend = race();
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
        assert!(doc.get("fonts").is_none(), "{case}");
        let resolved = match batch {
            true => &doc["resolved"][0]["resolved"],
            false => &doc["resolved"],
        };
        assert!(resolved.get("fonts").is_none(), "{case}");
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

/// A keyed `--dry-run` whose key commits after its lookup: the server's plan answers that
/// commit (the store dedupes on the key), which is the answer as a replay, without `dryRun`,
/// with the commit's pins and none of this attempt's (spec 4 §3.11, #601).
#[test]
fn keyed_dry_run_whose_plan_answers_the_commit_replays_it() {
    let hash = args_hash(&[json!({ "cmd": "caption.add", "args": { "text": "Hi" } })]);
    let pin = json!({ "op": "bin.add", "id": "$their_pin", "name": "their pins" });
    let committed: CommittedTx = serde_json::from_value(json!({
        "rev": 2,
        "tx": { "txId": "k", "author": author(), "branch": "main", "baseRev": 1,
                "schemaVersion": fin_core::SCHEMA_VERSION, "argsHash": hash,
                "ops": [pin, caption()] },
        "bindings": { "$their_pin": "bin9", "$cap": "cap1" },
        "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap();
    for batch in [false, true] {
        let backend = FontsRace {
            committed: committed.clone(),
            asked: RefCell::default(),
            fonts_fail: false,
            answers: true,
        };
        let globals = Globals {
            idem_key: Some("k".into()),
            dry_run: true,
            ..Globals::default()
        };
        let doc = write_caption_as(&backend, &globals, batch).unwrap();
        let case = format!("batch {batch}: {doc}");
        assert!(doc.get("dryRun").is_none(), "{case}");
        assert_eq!(doc["rev"], 2, "{case}");
        assert_eq!(doc["txId"], "k", "{case}");
        assert_eq!(doc["bindings"], json!(committed.bindings), "{case}");
        assert!(doc.get("fonts").is_none(), "{case}");
        let resolved = match batch {
            true => &doc["resolved"][0]["resolved"],
            false => &doc["resolved"],
        };
        assert!(resolved.get("fonts").is_none(), "{case}");
        assert_eq!(*backend.asked.borrow(), 2, "{case}");
    }
}

/// A key binds the file a command names, not its bytes (sub-project 4 §3.11, #610): the hash
/// is taken before anything is read, so a retry after the file changed answers the first commit.
#[test]
fn keyed_input_binds_the_path_not_the_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("a.json");
    let p = file.display().to_string();
    let steps = [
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
                style: "preset:bold".into(),
                at: None,
            },
        ))),
        Write::Edit(edit::Edit::Caption(caption::CaptionCmd::Import(
            caption::ImportArgs {
                track: "t3".into(),
                words: None,
                srt: Some(p),
                style: "preset:bold".into(),
                at: None,
            },
        ))),
    ];
    std::fs::write(&file, br#"[{"text":"a","start":0,"end":1}]"#).unwrap();
    let before: Vec<String> = (steps.iter()).map(|s| args_hash(&[input(s)])).collect();
    std::fs::write(&file, br#"[{"text":"other","start":2,"end":3}]"#).unwrap();
    let after: Vec<String> = (steps.iter()).map(|s| args_hash(&[input(s)])).collect();
    assert_eq!(before, after);
}
