//! The hook protocol's types (7F plan Task 1, Decisions 1 and 2): a hook answers exactly one of
//! `allow`, `block {reason}` and `context {text}` (no `modify`: spec §9.1), the events are the
//! thirteen of spec §9.1 without `PreOp`/`PostOp`, each in the class Decision 1 gives it, and
//! a request is protocol version 1.

use fin_core::events::payloads::{AgentMode, Harness};
use fin_plugin_api::protocol::hook::{
    HOOK_PROTOCOL_VERSION, HookClass, HookEvent, HookProject, HookReply, HookRequest, HookRun,
    HookSession, PluginHookProject, PluginHookRequest,
};
use serde_json::{Value, json};

fn reply(v: Value) -> Result<HookReply, serde_json::Error> {
    serde_json::from_value(v)
}

#[test]
fn reply_shapes_round_trip() {
    let cases = [
        (json!({"reply": "allow"}), HookReply::Allow {}),
        (
            json!({"reply": "block", "reason": "no trims on Fridays"}),
            HookReply::Block {
                reason: "no trims on Fridays".into(),
            },
        ),
        (
            json!({"reply": "context", "text": "the style guide says…"}),
            HookReply::Context {
                text: "the style guide says…".into(),
            },
        ),
    ];
    for (v, want) in cases {
        let got = reply(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"));
        assert_eq!(got, want);
        assert_eq!(serde_json::to_value(&got).unwrap(), v);
    }
}

#[test]
fn modify_reply_does_not_decode() {
    for v in [
        json!({"reply": "modify"}),
        json!({"reply": "modify", "payload": {"a": 1}}),
    ] {
        assert!(reply(v.clone()).is_err(), "{v}");
    }
}

#[test]
fn unknown_reply_field_refused() {
    for v in [
        json!({"reply": "allow", "reason": "x"}),
        json!({"reply": "block", "reason": "x", "text": "y"}),
        json!({"reply": "context", "text": "y", "payload": {}}),
        // A missing field, a wrong case and no tag are refused too.
        json!({"reply": "block"}),
        json!({"reply": "Allow"}),
        json!({"reason": "x"}),
    ] {
        assert!(reply(v.clone()).is_err(), "{v}");
    }
}

#[test]
fn event_names_are_pascal_case_and_complete() {
    let names: Vec<String> = HookEvent::ALL
        .iter()
        .map(|e| {
            serde_json::to_value(e)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    // `name()` and `from_name()` agree with serde (manifests and permissions use them).
    for (e, n) in HookEvent::ALL.iter().zip(&names) {
        assert_eq!(e.name(), n);
        assert_eq!(HookEvent::from_name(n), Some(*e));
    }
    assert_eq!(HookEvent::from_name("PreOp"), None);
    assert_eq!(
        names,
        [
            "SessionStart",
            "SessionEnd",
            "UserPrompt",
            "PreCommand",
            "PostCommand",
            "BranchReady",
            "PreMerge",
            "PostMerge",
            "PreRender",
            "PostRender",
            "JobDone",
            "Approval",
            "Notification",
        ]
    );
    for (e, n) in HookEvent::ALL.iter().zip(&names) {
        assert_eq!(serde_json::from_value::<HookEvent>(json!(n)).unwrap(), *e);
    }
    for cut in ["PreOp", "PostOp", "preCommand"] {
        assert!(
            serde_json::from_value::<HookEvent>(json!(cut)).is_err(),
            "{cut}"
        );
    }
}

#[test]
fn classes_are_decision_1() {
    use HookClass::*;
    use HookEvent::*;
    for e in HookEvent::ALL {
        let want = match e {
            UserPrompt | PreCommand | PreMerge | BranchReady | PreRender => BlockingBefore,
            PostCommand => BlockingAfter,
            SessionStart => Awaited,
            SessionEnd | PostMerge | PostRender | JobDone | Approval | Notification => Observe,
        };
        assert_eq!(e.class(), want, "{e:?}");
    }
}

#[test]
fn pre_merge_and_pre_render_default_to_block() {
    // `PreRender` too (owner, 2026-11-15; 6E owner question 10): a command hook's default.
    for e in HookEvent::ALL {
        assert_eq!(
            e.default_on_timeout_blocks(),
            e == HookEvent::PreMerge || e == HookEvent::PreRender,
            "{e:?}"
        );
    }
}

#[test]
fn plugin_handlers_fail_closed_on_every_blocking_event() {
    // A plugin handler's default (owner, 2026-11-15): every `BlockingBefore` event blocks.
    for e in HookEvent::ALL {
        assert_eq!(
            e.plugin_default_on_timeout_blocks(),
            e.class() == HookClass::BlockingBefore,
            "{e:?}"
        );
    }
}

#[test]
fn request_v_is_1() {
    assert_eq!(HOOK_PROTOCOL_VERSION, 1);
    let req = HookRequest::new(
        HookEvent::PreCommand,
        Some(HookSession {
            id: "01J00000000000000000000000".into(),
            role: "editor".into(),
            mode: AgentMode::Draft.into(),
            harness: Harness::Fake.into(),
            root_branch: Some("main".into()),
        }),
        Some(HookProject {
            id: "01J00000000000000000000001".into(),
            dir: Some("/projects/demo".into()),
        }),
        json!({"rpc": "item.trim"}),
    );
    assert_eq!(req.v, 1);
    let v = serde_json::to_value(&req).unwrap();
    assert_eq!(
        v,
        json!({
            "event": "PreCommand",
            "v": 1,
            "session": {
                "id": "01J00000000000000000000000",
                "role": "editor",
                "mode": "draft",
                "harness": "fake",
                "rootBranch": "main"
            },
            "project": {"id": "01J00000000000000000000001", "dir": "/projects/demo"},
            "payload": {"rpc": "item.trim"}
        })
    );
    assert_eq!(serde_json::from_value::<HookRequest>(v).unwrap(), req);

    // Without a session (`UserPrompt` before `agent.session.start` opens one), no key.
    let bare = HookRequest::new(
        HookEvent::JobDone,
        None,
        Some(HookProject {
            id: "p".into(),
            dir: Some("/p".into()),
        }),
        Value::Null,
    );
    let v = serde_json::to_value(&bare).unwrap();
    assert!(v.get("session").is_none(), "{v}");

    // A server-scoped event (a call or a job that names no project): no `project` key, and a
    // request without one decodes.
    let server = HookRequest::new(
        HookEvent::PreCommand,
        None,
        None,
        json!({"rpc": "auth.whoami"}),
    );
    let v = serde_json::to_value(&server).unwrap();
    assert!(v.get("project").is_none(), "{v}");
    assert_eq!(
        serde_json::from_value::<HookRequest>(json!({"event": "JobDone", "v": 1, "payload": null}))
            .unwrap()
            .project,
        None
    );
    assert_eq!(serde_json::from_value::<HookRequest>(v).unwrap(), server);

    // A plugin handler's job params carry the same request, without the folder (#439).
    let run = HookRun {
        handler: "onPreCommand".into(),
        request: req.clone().into(),
    };
    let v = serde_json::to_value(&run).unwrap();
    assert_eq!(v["handler"], "onPreCommand");
    assert_eq!(v["request"]["v"], 1);
    assert_eq!(serde_json::from_value::<HookRun>(v).unwrap(), run);
}

#[test]
fn a_plugin_request_is_the_command_request_without_dir() {
    // Owner decision 2026-11-23 (#439): no absolute host path reaches a plugin. The plugin's
    // request is the command hook's with `project.dir` dropped, and nothing else changed.
    let session = HookSession {
        id: "s1".into(),
        role: "editor".into(),
        mode: AgentMode::Draft.into(),
        harness: Harness::Fake.into(),
        root_branch: Some("main".into()),
    };
    let project = HookProject {
        id: "p1".into(),
        dir: Some("/projects/demo".into()),
    };
    let cmd = HookRequest::new(
        HookEvent::PreCommand,
        Some(session),
        Some(project),
        json!({"rpc": "item.trim", "n": [1, 2]}),
    );
    let mut want = serde_json::to_value(&cmd).unwrap();
    assert_eq!(want["project"]["dir"], "/projects/demo");
    want["project"].as_object_mut().unwrap().remove("dir");
    let plugin = PluginHookRequest::from(cmd.clone());
    assert_eq!(serde_json::to_value(&plugin).unwrap(), want);
    assert_eq!(plugin.project, Some(PluginHookProject { id: "p1".into() }));
    // A server-scoped request maps to one without a project.
    let server = HookRequest::new(HookEvent::JobDone, None, None, Value::Null);
    let v = serde_json::to_value(PluginHookRequest::from(server.clone())).unwrap();
    assert_eq!(v, serde_json::to_value(&server).unwrap());
    assert!(v.get("project").is_none(), "{v}");

    // A command hook's request decodes with and without `dir`; without, none is written back.
    let with: HookRequest = serde_json::from_value(
        json!({"event": "PreCommand", "v": 1, "project": {"id": "p1", "dir": "/d"}, "payload": {}}),
    )
    .unwrap();
    assert_eq!(with.project.unwrap().dir.as_deref(), Some("/d"));
    let bare = json!({"event": "PreCommand", "v": 1, "project": {"id": "p1"}, "payload": {}});
    let without: HookRequest = serde_json::from_value(bare.clone()).unwrap();
    assert_eq!(without.project.as_ref().unwrap().dir, None);
    assert_eq!(serde_json::to_value(&without).unwrap(), bare);

    // A plugin ignores an older host's `dir`: decoded, never kept or written back.
    let old: PluginHookRequest = serde_json::from_value(
        json!({"event": "PreCommand", "v": 1, "project": {"id": "p1", "dir": "/d"}, "payload": {}}),
    )
    .unwrap();
    assert_eq!(old.project, Some(PluginHookProject { id: "p1".into() }));
    assert_eq!(serde_json::to_value(&old).unwrap(), bare);
}

#[test]
fn reply_limits_after_stripping_control_characters() {
    use fin_plugin_api::protocol::hook::{MAX_BLOCK_REASON_BYTES, MAX_CONTEXT_TEXT_BYTES};
    assert_eq!(
        (MAX_BLOCK_REASON_BYTES, MAX_CONTEXT_TEXT_BYTES),
        (1024, 16 * 1024)
    );
    let block = |r: String| HookReply::Block { reason: r };
    let context = |t: String| HookReply::Context { text: t };
    // At the limit passes; one byte over is refused, never truncated.
    assert_eq!(
        block("r".repeat(1024)).checked(),
        Ok(block("r".repeat(1024)))
    );
    let e = block("r".repeat(1025)).checked().unwrap_err();
    assert_eq!((e.field, e.bytes, e.max), ("reason", 1025, 1024));
    assert_eq!(
        context("t".repeat(16384)).checked(),
        Ok(context("t".repeat(16384)))
    );
    let e = context("t".repeat(16385)).checked().unwrap_err();
    assert_eq!((e.field, e.bytes, e.max), ("text", 16385, 16384));
    // UTF-8 bytes, not characters: 512 two-byte characters fit, 513 do not.
    assert!(block("é".repeat(512)).checked().is_ok());
    assert!(block("é".repeat(513)).checked().is_err());
    // Control characters (C0 but `\n` and `\t`, DEL, C1) are stripped first, and kept out.
    let noisy = format!("{}\u{1b}\u{7f}\u{85}\r\0", "r".repeat(1024));
    assert_eq!(noisy.len(), 1024 + 6);
    assert_eq!(block(noisy).checked(), Ok(block("r".repeat(1024))));
    assert_eq!(
        context("a\n\tb\u{7}c".into()).checked(),
        Ok(context("a\n\tbc".into()))
    );
    // `\n` and `\t` count.
    assert!(
        context(format!("{}\n", "t".repeat(16384)))
            .checked()
            .is_err()
    );
    assert_eq!(HookReply::Allow {}.checked(), Ok(HookReply::Allow {}));
}

#[test]
fn a_newer_harness_or_mode_decodes() {
    // Review of Batch W part 2 (PLUG-1): a host that adds a harness or a session mode must not
    // fail an older plugin's hook decode, or every blocking hook it guards fails closed. The
    // protocol's own types keep a value they do not know, as sent.
    use fin_plugin_api::protocol::hook::{HookHarness, HookMode};
    let req = |harness: &str, mode: &str| {
        json!({
            "event": "PreCommand", "v": 1,
            "session": { "id": "s1", "role": "editor", "mode": mode, "harness": harness },
            "payload": {},
        })
    };
    let r: HookRequest = serde_json::from_value(req("gemini", "review")).unwrap();
    let s = r.session.unwrap();
    assert_eq!(s.harness, HookHarness::Other("gemini".into()));
    assert_eq!(s.mode, HookMode::Other("review".into()));
    let r: HookRequest = serde_json::from_value(req("codex", "plan")).unwrap();
    let s = r.session.unwrap();
    assert_eq!(s.harness, HookHarness::Known(Harness::Codex));
    assert_eq!(s.mode, HookMode::Known(AgentMode::Plan));
    // Both write back exactly as sent.
    let sent = req("gemini", "review");
    let r: HookRequest = serde_json::from_value(sent.clone()).unwrap();
    assert_eq!(serde_json::to_value(&r).unwrap(), sent);
    // A value that is not a string is still refused.
    assert!(
        serde_json::from_value::<HookRequest>(
            req("x", "plan").tap(|v| v["session"]["harness"] = json!(3))
        )
        .is_err()
    );
}

trait Tap: Sized {
    fn tap(self, f: impl FnOnce(&mut Self)) -> Self;
}

impl Tap for Value {
    fn tap(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}
