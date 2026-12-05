//! The install plan shows agent-facing content and hook policies (8J Task 14; plugins-first-class
//! §3.2 "A pack role's `tools.allow`, `models`, `budget` and `spawn` are printed with the plan",
//! §9's `blockingHooks {handlers}` and `addsAgentContext {events}`): a pack's roles, saved prompts
//! and skills are listed with what a person decides on (a role's tools, models, budget, spawn,
//! ceiling and whether it declares the critic), an update carries a text diff of every
//! agent-facing file, a code plugin's blocking handlers are listed with their failure policy, and
//! the digest binds all of it.

use crate::support;

use fin_plugin_api::features::Feature;
use fin_plugin_api::{ContributionKind as K, SourceClass, ValidateCtx};
use fin_registry::plan::{
    InstallPlan, InstalledPlugin, PlanAction, PlanInput, PlanRequest, SourceKind, plan_digest,
};
use serde_json::{Value, json};
use support::plans::*;

const ID: &str = "@acme/agents";

/// A host that consumes the three agent-content kinds (as 8J Tasks 9 to 11 make it).
fn consuming() -> ValidateCtx<'static> {
    let mut c = ctx(SourceClass::Registry);
    c.features
        .extend([K::Roles, K::Prompts, K::Skills].map(|k| Feature::Kind(k).id()));
    c
}

fn role(name: &str, text: &str, extra: Value) -> Vec<u8> {
    let mut v = json!({
        "name": name,
        "title": "Editor",
        "prompt": { "text": text, "skills": ["timeline-basics"] },
        "modeCeiling": "auto",
        "defaultMode": "draft",
        "models": { "builtin": "a/b" },
        "rules": [],
        "tools": { "allow": ["fin", "Read"] },
        "budget": { "tokens": 1000 },
        "spawn": { "roles": ["helper"], "maxChildren": 2 },
    });
    for (k, x) in extra.as_object().unwrap() {
        if x.is_null() {
            v.as_object_mut().unwrap().remove(k);
        } else {
            v[k] = x.clone();
        }
    }
    serde_json::to_vec_pretty(&v).unwrap()
}

fn prompt(template: &str) -> Vec<u8> {
    serde_json::to_vec_pretty(&json!({
        "name": "make-shorts",
        "title": "Make short clips",
        "role": "editor",
        "mode": "draft",
        "template": template,
        "params": [],
        "budget": { "tokens": 500, "wallMs": 60000 },
    }))
    .unwrap()
}

fn skill(body: &str) -> Vec<u8> {
    format!(
        "---\nslug: timeline-basics\ntitle: Timeline basics\nsummary: How the timeline works.\nversion: 1\n---\n\n{body}\n"
    )
    .into_bytes()
}

fn pack_manifest(version: &str) -> Value {
    let mut m = content(ID, version);
    m["contributes"] = json!({
        "roles": ["roles/editor.json"],
        "prompts": ["prompts/make-shorts.json"],
        "skills": ["skills/timeline-basics.md"],
    });
    m["requires"] = json!(["kind:roles", "kind:prompts", "kind:skills"]);
    m
}

type Files = Vec<(&'static str, Vec<u8>)>;

fn pack_files(role_text: &str, template: &str, body: &str) -> Files {
    vec![
        ("roles/editor.json", role("editor", role_text, json!({}))),
        ("prompts/make-shorts.json", prompt(template)),
        ("skills/timeline-basics.md", skill(body)),
    ]
}

fn plan_of(fx: &Fx, manifest: &Value, files: &Files, req: &PlanRequest) -> InstallPlan {
    let t = fx.target(manifest, files);
    fx.plan_with(PlanInput::Registry(Box::new(t)), req, &consuming())
        .unwrap_or_else(|e| panic!("{e:?}"))
}

fn install_req() -> PlanRequest {
    PlanRequest {
        id: ID.into(),
        ..Default::default()
    }
}

/// `version` of the pack in the store, where an update's plan reads it, as the installed row.
fn installed(fx: &Fx, version: &str, manifest: &Value, files: &Files) -> InstalledPlugin {
    let dir = format!("store/@acme/agents/{version}");
    let at = fx.plugins().join(&dir);
    for (path, bytes) in files {
        let p = at.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
    std::fs::write(
        at.join("finisher-plugin.json"),
        serde_json::to_vec(manifest).unwrap(),
    )
    .unwrap();
    InstalledPlugin {
        id: ID.into(),
        version: version.into(),
        kind: fin_plugin_api::PluginKind::Content,
        source: SourceKind::Registry,
        registry_id: Some("team".into()),
        permissions: Vec::new(),
        tree_hash: "0".repeat(64),
        target_sha256: None,
        dir,
        commands: Vec::new(),
        created: false,
    }
}

fn update_from(fx: &Fx, old: InstalledPlugin) -> PlanRequest {
    let _ = fx;
    PlanRequest {
        id: ID.into(),
        update: true,
        installed: Some(old),
        ..Default::default()
    }
}

#[test]
fn plan_lists_role_tools_models_budget_spawn() {
    let fx = Fx::new();
    let plan = plan_of(
        &fx,
        &pack_manifest("1.0.0"),
        &pack_files("Edit.", "Find clips.", "Use tracks."),
        &install_req(),
    );
    let wire = serde_json::to_value(&plan).unwrap();
    let c = &wire["agentContent"];
    assert_eq!(
        c["roles"],
        json!([{
            "id": "@acme/agents:editor",
            "title": "Editor",
            "critic": false,
            "tools": ["fin", "Read"],
            "models": { "builtin": "a/b" },
            "budget": { "tokens": 1000 },
            "spawn": { "roles": ["helper"], "maxChildren": 2 },
            "modeCeiling": "auto",
        }]),
        "{wire}"
    );
    assert_eq!(
        c["prompts"],
        json!([{
            "id": "@acme/agents:make-shorts",
            "role": "editor",
            "mode": "draft",
            "budget": { "tokens": 500, "wallMs": 60000 },
        }]),
        "{wire}"
    );
    assert_eq!(
        c["skills"],
        json!([{ "id": "@acme/agents:timeline-basics", "title": "Timeline basics" }]),
        "{wire}"
    );
    // A first install has nothing to compare with.
    assert!(c.get("diff").is_none(), "{wire}");
    assert!(plan.agent_facing);

    // A role without a spawn list says nothing of one, and a pack without agent content has no
    // `agentContent` at all.
    let fx = Fx::new();
    let mut files = pack_files("Edit.", "Find clips.", "Use tracks.");
    files[0].1 = role("editor", "Edit.", json!({ "spawn": null }));
    let plan = plan_of(&fx, &pack_manifest("1.0.0"), &files, &install_req());
    let wire = serde_json::to_value(&plan).unwrap();
    assert!(
        wire["agentContent"]["roles"][0].get("spawn").is_none(),
        "{wire}"
    );
    let plain = Fx::new();
    let t = plain.target(&content("@acme/plain", "1.0.0"), &default_files());
    let req = PlanRequest {
        id: "@acme/plain".into(),
        ..Default::default()
    };
    let plan = plain
        .plan_with(PlanInput::Registry(Box::new(t)), &req, &consuming())
        .unwrap();
    assert!(plan.agent_content.is_none());
    assert!(
        serde_json::to_value(&plan)
            .unwrap()
            .get("agentContent")
            .is_none()
    );
}

#[test]
fn plan_says_critic_in_words() {
    // The plan states what a role declares, never a name's meaning: `critic` is the declaration
    // (8J Task 5), so a role called `critic` that does not declare it is not one, and a role of
    // another name that does is.
    let fx = Fx::new();
    let mut files = pack_files("Review.", "Find clips.", "Use tracks.");
    files[0].1 = role("reviewer", "Review.", json!({ "critic": true }));
    files.push(("roles/critic.json", role("critic", "Review.", json!({}))));
    let mut m = pack_manifest("1.0.0");
    m["contributes"]["roles"] = json!(["roles/editor.json", "roles/critic.json"]);
    let plan = plan_of(&fx, &m, &files, &install_req());
    let roles = plan.agent_content.unwrap().roles;
    let flags: Vec<(&str, bool)> = roles.iter().map(|r| (r.id.as_str(), r.critic)).collect();
    assert_eq!(
        flags,
        [
            ("@acme/agents:reviewer", true),
            ("@acme/agents:critic", false)
        ]
    );
}

#[test]
fn update_plan_text_diff() {
    let fx = Fx::new();
    let old_files = pack_files("Edit.", "Find clips.", "Use tracks.");
    let old = installed(&fx, "1.0.0", &pack_manifest("1.0.0"), &old_files);
    // The role's text and the skill change, the prompt does not, and a second skill is added.
    let mut files = pack_files("Edit with care.", "Find clips.", "Use tracks and bins.");
    files.push((
        "skills/trims.md",
        b"---\nslug: trims\ntitle: Trims\nsummary: Trimming.\nversion: 1\n---\n\nTrim.\n".to_vec(),
    ));
    let mut m = pack_manifest("1.1.0");
    m["contributes"]["skills"] = json!(["skills/timeline-basics.md", "skills/trims.md"]);
    let plan = plan_of(&fx, &m, &files, &update_from(&fx, old));
    assert_eq!(plan.action, PlanAction::Update);
    let diff = plan.agent_content.unwrap().diff.expect("a diff");
    // A changed file: both headers, the changed lines with their context.
    assert!(
        diff.contains("--- roles/editor.json\n+++ roles/editor.json\n"),
        "{diff}"
    );
    assert!(diff.contains("-    \"text\": \"Edit.\"\n"), "{diff}");
    assert!(
        diff.contains("+    \"text\": \"Edit with care.\"\n"),
        "{diff}"
    );
    assert!(
        diff.contains("-Use tracks.\n+Use tracks and bins.\n"),
        "{diff}"
    );
    // An added file is a diff against nothing.
    assert!(
        diff.contains("--- /dev/null\n+++ skills/trims.md\n"),
        "{diff}"
    );
    // An unchanged file is not in it.
    assert!(!diff.contains("prompts/make-shorts.json"), "{diff}");

    // A file the new version no longer lists is a diff to nothing.
    let fx = Fx::new();
    let old = installed(&fx, "1.0.0", &pack_manifest("1.0.0"), &old_files);
    let mut m = pack_manifest("1.1.0");
    m["contributes"]["skills"] = json!([]);
    let mut files = pack_files("Edit.", "Find clips.", "unused");
    files.pop();
    let plan = plan_of(&fx, &m, &files, &update_from(&fx, old));
    let diff = plan.agent_content.unwrap().diff.expect("a diff");
    assert!(
        diff.contains("--- skills/timeline-basics.md\n+++ /dev/null\n"),
        "{diff}"
    );
    assert!(diff.contains("-Use tracks.\n"), "{diff}");

    // Nothing agent-facing changed: no diff, though the content is still listed.
    let fx = Fx::new();
    let old = installed(&fx, "1.0.0", &pack_manifest("1.0.0"), &old_files);
    let plan = plan_of(
        &fx,
        &pack_manifest("1.1.0"),
        &old_files,
        &update_from(&fx, old),
    );
    let c = plan.agent_content.unwrap();
    assert!(c.diff.is_none());
    assert_eq!(c.roles.len(), 1);
}

#[test]
fn update_plan_diff_of_a_whole_rewrite_is_complete() {
    // A skill rewritten from the first line to the last: every old line removed, every new line
    // added (the aligner's size cap has its own unit test, `textdiff.rs`).
    let fx = Fx::new();
    let big = |tag: &str| -> String {
        (0..300)
            .map(|i| format!("{tag} line {i}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let old_files = pack_files("Edit.", "Find clips.", &big("old"));
    let old = installed(&fx, "1.0.0", &pack_manifest("1.0.0"), &old_files);
    let files = pack_files("Edit.", "Find clips.", &big("new"));
    let plan = plan_of(&fx, &pack_manifest("1.1.0"), &files, &update_from(&fx, old));
    let diff = plan.agent_content.unwrap().diff.unwrap();
    assert!(diff.contains("-old line 0\n"), "{}", &diff[..200]);
    assert!(diff.contains("+new line 299\n"));
}

#[test]
fn update_diff_over_a_megabyte_is_a_stub_and_still_needs_approval() {
    // Four roles whose 150 000-character text is rewritten: about 1.2 MiB of diff, past what a
    // plan carries. The plan says so and lists the files and their sizes; it is still
    // agent-facing, so the update is not automatic, and the stub is part of the digest.
    let fx = Fx::new();
    let names = ["r1", "r2", "r3", "r4"];
    let pack = |version: &str| {
        let mut m = pack_manifest(version);
        m["contributes"] = json!({ "roles": names.map(|n| format!("roles/{n}.json")) });
        m["requires"] = json!(["kind:roles"]);
        m
    };
    let files = |ch: char| -> Files {
        // Hex of a xorshift stream: the package reader refuses what compresses past 200:1.
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15 ^ u64::from(ch);
        let text: String = (0..150_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                char::from_digit((x % 16) as u32, 16).unwrap()
            })
            .collect();
        [
            ("roles/r1.json", "r1"),
            ("roles/r2.json", "r2"),
            ("roles/r3.json", "r3"),
            ("roles/r4.json", "r4"),
        ]
        .map(|(path, n)| (path, role(n, &text, json!({}))))
        .to_vec()
    };
    let old = installed(&fx, "1.0.0", &pack("1.0.0"), &files('a'));
    let plan = plan_of(&fx, &pack("1.1.0"), &files('b'), &update_from(&fx, old));
    let c = plan.agent_content.clone().unwrap();
    assert!(c.diff_too_large);
    // The true size of the full diff, not of the summary that stands for it.
    let total = c.diff_bytes.expect("diffBytes with diffTooLarge");
    assert!(total > fin_registry::plan::MAX_DIFF_BYTES as u64, "{total}");
    let diff = c.diff.unwrap();
    assert!(
        diff.contains(&format!("The text diff is {total} bytes")),
        "{diff}"
    );
    assert!(diff.len() < 1024, "{} bytes", diff.len());
    assert!(diff.contains("4 agent-facing file(s) changed"), "{diff}");
    assert!(diff.contains("roles/r1.json: "), "{diff}");
    assert!(diff.contains(" bytes -> "), "{diff}");
    assert!(plan.agent_facing);
    assert_eq!(plan.digest, plan_digest(&plan));
    let wire = serde_json::to_value(&plan).unwrap();
    assert_eq!(wire["agentContent"]["diffTooLarge"], json!(true));
    assert_eq!(wire["agentContent"]["diffBytes"], json!(total));
}

#[test]
fn agent_facing_update_never_auto() {
    // An update of a pack that contributes agent-facing content is `agentFacing`, so the host
    // never installs it unasked (§5.3; `autoUpdatable` reads the flag): whatever else is quiet
    // about it, a permissive licence and no permission change among them.
    let fx = Fx::new();
    let old_files = pack_files("Edit.", "Find clips.", "Use tracks.");
    let old = installed(&fx, "1.0.0", &pack_manifest("1.0.0"), &old_files);
    let plan = plan_of(
        &fx,
        &pack_manifest("1.1.0"),
        &pack_files("Edit.", "Find clips.", "Use tracks."),
        &update_from(&fx, old),
    );
    assert_eq!(plan.action, PlanAction::Update);
    assert!(plan.agent_facing);
    assert!(plan.permissions.is_empty());
    assert!(plan.diff.added.is_empty() && plan.diff.widened.is_empty() && !plan.diff.risk_up);
    assert_eq!(plan.licence.class, fin_plugin_api::LicenceClass::Permissive);
    assert!(
        serde_json::to_value(&plan).unwrap()["agentFacing"]
            .as_bool()
            .unwrap()
    );
}

/// `@acme/guard` 1.0.0, a code plugin with `hooks`, observing every event they name.
fn hooked(hooks: Value) -> Value {
    let mut events: Vec<String> = hooks
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["event"].as_str().unwrap().to_string())
        .collect();
    events.sort();
    events.dedup();
    let mut m = code(
        "@acme/guard",
        "1.0.0",
        json!([{ "perm": "hooks:observe", "hooks": events }]),
    );
    m["contributes"] = json!({ "hooks": hooks });
    m["hostApi"] = json!("^1.3");
    m["requires"] = json!(["kind:hooks", "field:hooks[].onTimeout"]);
    m
}

fn hooked_plan(hooks: Value) -> InstallPlan {
    let fx = Fx::new();
    let t = fx.target(&hooked(hooks), &default_files());
    let req = PlanRequest {
        id: "@acme/guard".into(),
        ..Default::default()
    };
    fx.plan(PlanInput::Registry(Box::new(t)), &req)
        .unwrap_or_else(|e| panic!("{e:?}"))
}

fn warning(plan: &InstallPlan, code: &str) -> Option<Value> {
    plan.warnings
        .iter()
        .find(|w| w.code == code)
        .map(|w| Value::Object(w.details.clone()))
}

#[test]
fn blocking_hooks_warning_with_policy() {
    let plan = hooked_plan(json!([
        { "event": "PreCommand", "handler": "lint" },
        { "event": "PreMerge", "handler": "guard", "onTimeout": "allow" },
        { "event": "UserPrompt", "handler": "tidy", "onTimeout": "allow" },
        { "event": "PostCommand", "handler": "log" },
        { "event": "SessionStart", "handler": "hello" },
        { "event": "JobDone", "handler": "done" },
    ]));
    // Each handler on an event that refuses the action, in manifest order, with the policy a
    // failure follows: absent means `block` on every such event (owner, 2026-11-15), and `allow`
    // marks an advisory one, except on PreMerge and PreRender, which block whatever the handler
    // declares (the policy listed is the one the host applies). PostCommand cannot undo its
    // command, SessionStart and the observe events ignore a block: none of them is listed.
    assert_eq!(
        warning(&plan, "blockingHooks"),
        Some(json!({ "handlers": [
            { "event": "PreCommand", "handler": "lint", "onTimeout": "block" },
            { "event": "PreMerge", "handler": "guard", "onTimeout": "block" },
            { "event": "UserPrompt", "handler": "tidy", "onTimeout": "allow" },
        ]}))
    );
    // A plugin whose handlers cannot refuse anything has no such warning.
    let quiet = hooked_plan(json!([{ "event": "JobDone", "handler": "done" }]));
    assert_eq!(warning(&quiet, "blockingHooks"), None);
    // Nor does a content pack.
    let fx = Fx::new();
    let plan = plan_of(
        &fx,
        &pack_manifest("1.0.0"),
        &pack_files("Edit.", "Find clips.", "Use tracks."),
        &install_req(),
    );
    assert_eq!(warning(&plan, "blockingHooks"), None);
}

#[test]
fn adds_agent_context_warning() {
    let plan = hooked_plan(json!([
        { "event": "UserPrompt", "handler": "a" },
        { "event": "SessionStart", "handler": "b" },
        { "event": "UserPrompt", "handler": "c" },
        { "event": "JobDone", "handler": "d" },
    ]));
    // Any handler may answer `context`, which the host puts in front of an agent beside a
    // person's words: the warning names each event once, in the host's event order.
    assert_eq!(
        warning(&plan, "addsAgentContext"),
        Some(json!({ "events": ["SessionStart", "UserPrompt", "JobDone"] }))
    );
    let fx = Fx::new();
    let t = fx.target(&code("@acme/quiet", "1.0.0", json!([])), &default_files());
    let req = PlanRequest {
        id: "@acme/quiet".into(),
        ..Default::default()
    };
    let plan = fx.plan(PlanInput::Registry(Box::new(t)), &req).unwrap();
    assert_eq!(warning(&plan, "addsAgentContext"), None);
    assert_eq!(warning(&plan, "blockingHooks"), None);
}

#[test]
fn digest_binds_agent_content() {
    let fx = Fx::new();
    let a = plan_of(
        &fx,
        &pack_manifest("1.0.0"),
        &pack_files("Edit.", "Find clips.", "Use tracks."),
        &install_req(),
    );
    assert_eq!(a.digest, plan_digest(&a));
    // The listed content is part of what the person approves: changing any of it changes the
    // digest (a plan whose `agentContent` was edited after it was made fails `commit`).
    let mut b = a.clone();
    b.agent_content.as_mut().unwrap().roles[0]
        .tools
        .push("Bash".into());
    assert_ne!(plan_digest(&b), a.digest);
    let mut c = a.clone();
    c.agent_content.as_mut().unwrap().roles[0].critic = true;
    assert_ne!(plan_digest(&c), a.digest);
    let mut d = a.clone();
    d.agent_content = None;
    assert_ne!(plan_digest(&d), a.digest);
    // A different role text is a different tree and so a different digest.
    let e = plan_of(
        &fx,
        &pack_manifest("1.0.0"),
        &pack_files("Edit differently.", "Find clips.", "Use tracks."),
        &install_req(),
    );
    assert_ne!(e.digest, a.digest);
    // `commit` refuses a staged plan whose content was changed on disk.
    let staged = fx.store.staging_dir().join(&a.plan_id).join("plan.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&staged).unwrap()).unwrap();
    v["agentContent"]["roles"][0]["tools"] = json!(["fin", "Read", "Bash"]);
    std::fs::write(&staged, serde_json::to_vec(&v).unwrap()).unwrap();
    let refused = fx
        .store
        .commit(&a.plan_id, &a.digest, &Default::default(), NOW)
        .unwrap_err();
    assert_eq!(refused.code, "PLAN_MISMATCH", "{refused:?}");
}
