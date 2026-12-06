//! Workflows in install plans (plan 8L Tasks 11, 12): an update that adds, changes or removes
//! a workflow is behaviour-changing and lists the diff; an installed manifest install would
//! refuse makes the installed workflows unknown, which holds the update (fail closed).

use crate::support;

use fin_registry::plan::{InstalledPlugin, PlanInput, PlanRequest, SourceKind};
use serde_json::json;
use support::plans::*;

#[test]
fn behaviour_changing_plan_and_workflow_diff() {
    use fin_registry::plan::WorkflowDiff;

    let fx = Fx::new();
    let mut c = ctx(fin_plugin_api::SourceClass::Registry);
    c.features
        .insert(fin_plugin_api::FeatureId::parse("kind:workflows").unwrap());
    c.features
        .insert(fin_plugin_api::FeatureId::parse("kind:profiles").unwrap());
    let mut files = default_files();
    files.push((
        "i18n/en.json",
        br#"{"wf.title": "Workflow", "prof.title": "Profile"}"#.to_vec(),
    ));

    let wf = |name: &str, step_cmd: &str| {
        json!({
            "name": name,
            "title": "wf.title",
            "params": { "type": "object", "additionalProperties": false },
            "steps": [{ "run": step_cmd, "args": {} }]
        })
    };
    let pack_with_wfs = |version: &str, wfs: serde_json::Value| {
        let mut m = content("@acme/wf-pack", version);
        m["hostApi"] = json!("^1.6");
        m["messages"] = json!("i18n");
        m["locales"] = json!(["en"]);
        if wfs.as_array().is_some_and(|a| !a.is_empty()) {
            m["requires"] = json!(["kind:captionStyles", "kind:workflows"]);
            m["contributes"]["workflows"] = wfs;
        } else {
            m["requires"] = json!(["kind:captionStyles"]);
        }
        m
    };

    // First install with two workflows: behaviour_changing is true, workflow_diff lists added.
    let v1 = pack_with_wfs(
        "1.0.0",
        json!([
            wf("auto-cut", "project.status"),
            wf("keep-me", "project.status")
        ]),
    );
    let t1 = fx.target(&v1, &files);
    let req1 = PlanRequest {
        id: "@acme/wf-pack".into(),
        ..Default::default()
    };
    let plan1 = fx
        .plan_with(PlanInput::Registry(Box::new(t1)), &req1, &c)
        .unwrap();
    assert!(plan1.behaviour_changing);
    assert!(!plan1.agent_facing);
    assert_eq!(
        plan1.workflow_diff,
        Some(WorkflowDiff {
            added: vec!["auto-cut".into(), "keep-me".into()],
            changed: Vec::new(),
            removed: Vec::new(),
            installed_unknown: false,
        })
    );

    // Stage the installed v1 manifest on disk under fx.store so update plans diff against it.
    let inst_rel = "store/@acme/wf-pack/1.0.0-a";
    let inst_dir = fx.store.base().join(inst_rel);
    std::fs::create_dir_all(&inst_dir).unwrap();
    std::fs::write(
        inst_dir.join(fin_plugin_api::MANIFEST_FILE),
        serde_json::to_vec(&v1).unwrap(),
    )
    .unwrap();
    let installed = InstalledPlugin {
        id: "@acme/wf-pack".into(),
        version: "1.0.0".into(),
        kind: fin_plugin_api::PluginKind::Content,
        source: SourceKind::Registry,
        registry_id: Some("team".into()),
        permissions: Vec::new(),
        tree_hash: plan1.tree_hash.clone(),
        target_sha256: plan1.target_sha256.clone(),
        dir: inst_rel.into(),
        commands: Vec::new(),
        created: false,
    };

    let update_req = PlanRequest {
        id: "@acme/wf-pack".into(),
        update: true,
        installed: Some(installed.clone()),
        ..Default::default()
    };

    // Update with identical workflows: still behaviour_changing, workflow_diff is None.
    let v_same = pack_with_wfs(
        "1.0.1",
        json!([
            wf("auto-cut", "project.status"),
            wf("keep-me", "project.status")
        ]),
    );
    let plan_same = fx
        .plan_with(
            PlanInput::Registry(Box::new(fx.target(&v_same, &files))),
            &update_req,
            &c,
        )
        .unwrap();
    assert!(plan_same.behaviour_changing);
    assert_eq!(plan_same.workflow_diff, None);

    // Update changing one workflow's step, adding one, removing one.
    let v_diff = pack_with_wfs(
        "1.1.0",
        json!([
            wf("auto-cut", "fonts.status"),
            wf("brand-new", "project.status"),
        ]),
    );
    let plan_diff = fx
        .plan_with(
            PlanInput::Registry(Box::new(fx.target(&v_diff, &files))),
            &update_req,
            &c,
        )
        .unwrap();
    assert!(plan_diff.behaviour_changing);
    assert_eq!(
        plan_diff.workflow_diff,
        Some(WorkflowDiff {
            added: vec!["brand-new".into()],
            changed: vec!["auto-cut".into()],
            removed: vec!["keep-me".into()],
            installed_unknown: false,
        })
    );
    assert_ne!(plan_same.digest, plan_diff.digest);

    // Update removing all workflows: behaviour_changing is false, but workflow_diff shows removals.
    let v_removed = pack_with_wfs("1.2.0", json!([]));
    let plan_removed = fx
        .plan_with(
            PlanInput::Registry(Box::new(fx.target(&v_removed, &files))),
            &update_req,
            &c,
        )
        .unwrap();
    assert!(!plan_removed.behaviour_changing);
    assert_eq!(
        plan_removed.workflow_diff,
        Some(WorkflowDiff {
            added: Vec::new(),
            changed: Vec::new(),
            removed: vec!["auto-cut".into(), "keep-me".into()],
            installed_unknown: false,
        })
    );

    // Another behaviour-changing kind (profiles) also marks behaviour_changing with no workflow_diff.
    let mut prof = content("@acme/prof-pack", "1.0.0");
    prof["hostApi"] = json!("^1.6");
    prof["messages"] = json!("i18n");
    prof["locales"] = json!(["en"]);
    prof["requires"] = json!(["kind:captionStyles", "kind:profiles"]);
    prof["contributes"]["profiles"] = json!([{
        "name": "fast",
        "title": "prof.title",
        "values": {}
    }]);
    let plan_prof = fx
        .plan_with(
            PlanInput::Registry(Box::new(fx.target(&prof, &files))),
            &PlanRequest {
                id: "@acme/prof-pack".into(),
                ..Default::default()
            },
            &c,
        )
        .unwrap();
    assert!(plan_prof.behaviour_changing);
    assert_eq!(plan_prof.workflow_diff, None);
}

#[test]
fn unreadable_installed_manifest_fails_closed() {
    let fx = Fx::new();
    let files = default_files();

    // Installed manifest missing on disk (e.g. `storeMissing` row): updating to a version with no
    // workflows must fail closed rather than treating prior workflows as empty.
    let missing_installed = InstalledPlugin {
        id: "@acme/pack".into(),
        version: "1.0.0".into(),
        kind: fin_plugin_api::PluginKind::Content,
        source: SourceKind::Registry,
        registry_id: Some("team".into()),
        permissions: Vec::new(),
        tree_hash: "0".repeat(64),
        target_sha256: None,
        dir: "store/@acme/pack/1.0.0-missing".into(),
        commands: Vec::new(),
        created: false,
    };
    let v2 = content("@acme/pack", "1.1.0");
    let plan_missing = fx
        .plan(
            PlanInput::Registry(Box::new(fx.target(&v2, &files))),
            &PlanRequest {
                id: "@acme/pack".into(),
                update: true,
                installed: Some(missing_installed),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        plan_missing.behaviour_changing,
        "missing installed manifest must mark update behaviour_changing"
    );
    assert_eq!(
        plan_missing.workflow_diff,
        Some(fin_registry::plan::WorkflowDiff {
            installed_unknown: true,
            ..Default::default()
        }),
        "missing installed manifest must populate workflow_diff.installed_unknown"
    );

    // Corrupt (unparseable JSON) installed manifest also fails closed.
    let corrupt_rel = "store/@acme/pack/1.0.0-corrupt";
    let corrupt_dir = fx.store.base().join(corrupt_rel);
    std::fs::create_dir_all(&corrupt_dir).unwrap();
    std::fs::write(
        corrupt_dir.join(fin_plugin_api::MANIFEST_FILE),
        b"{not valid json",
    )
    .unwrap();
    let corrupt_installed = InstalledPlugin {
        id: "@acme/pack".into(),
        version: "1.0.0".into(),
        kind: fin_plugin_api::PluginKind::Content,
        source: SourceKind::Registry,
        registry_id: Some("team".into()),
        permissions: Vec::new(),
        tree_hash: "0".repeat(64),
        target_sha256: None,
        dir: corrupt_rel.into(),
        commands: Vec::new(),
        created: false,
    };
    let plan_corrupt = fx
        .plan(
            PlanInput::Registry(Box::new(fx.target(&v2, &files))),
            &PlanRequest {
                id: "@acme/pack".into(),
                update: true,
                installed: Some(corrupt_installed),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        plan_corrupt.behaviour_changing,
        "corrupt installed manifest must mark update behaviour_changing"
    );
    assert_eq!(
        plan_corrupt.workflow_diff,
        Some(fin_registry::plan::WorkflowDiff {
            installed_unknown: true,
            ..Default::default()
        }),
        "corrupt installed manifest must populate workflow_diff.installed_unknown"
    );

    // Valid JSON that is not a full manifest of this plugin also fails closed, never "no
    // workflows": `{}`, one missing a required field, one carrying workflows but no `version`,
    // and a valid manifest of another plugin.
    let mut no_version = content("@acme/pack", "1.0.0");
    no_version.as_object_mut().unwrap().remove("version");
    let mut wf_no_version = no_version.clone();
    wf_no_version["contributes"]["workflows"] = json!([{
        "name": "auto-cut",
        "title": "wf.title",
        "params": { "type": "object", "additionalProperties": false },
        "steps": [{ "run": "project.status", "args": {} }]
    }]);
    let other_id = content("@acme/other", "1.0.0");
    // A complete manifest of this plugin whose workflows sit under a key install refuses
    // (`contributes.workflow`): unsupported, so unknown rather than "no workflows".
    let mut typo_key = content("@acme/pack", "1.0.0");
    typo_key["contributes"]["workflow"] = json!([{
        "name": "auto-cut",
        "title": "wf.title",
        "params": { "type": "object", "additionalProperties": false },
        "steps": [{ "run": "project.status", "args": {} }]
    }]);
    // Manifests that parse but that install refuses on grounds of the manifest alone, on any
    // host and from any source: `plan_ok`'s manifest below with build metadata in its version,
    // and one naming a workflow twice.
    let build_metadata = content("@acme/pack", "1.0.0+local");
    let wf = json!({
        "name": "auto-cut",
        "title": "wf.title",
        "params": { "type": "object", "additionalProperties": false },
        "steps": [{ "run": "project.status", "args": {} }]
    });
    let mut duplicate_workflow = content("@acme/pack", "1.0.0");
    duplicate_workflow["contributes"]["workflows"] = json!([wf.clone(), wf]);
    for (label, doc) in [
        ("empty", json!({})),
        ("buildMetadata", build_metadata),
        ("duplicateWorkflow", duplicate_workflow),
        ("unsupportedContributesKey", typo_key),
        ("noVersion", no_version),
        ("workflowsNoVersion", wf_no_version),
        ("otherPlugin", other_id),
    ] {
        let rel = format!("store/@acme/pack/1.0.0-{label}");
        let dir = fx.store.base().join(&rel);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(fin_plugin_api::MANIFEST_FILE),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
        let installed = InstalledPlugin {
            id: "@acme/pack".into(),
            version: "1.0.0".into(),
            kind: fin_plugin_api::PluginKind::Content,
            source: SourceKind::Registry,
            registry_id: Some("team".into()),
            permissions: Vec::new(),
            tree_hash: "0".repeat(64),
            target_sha256: None,
            dir: rel.clone(),
            commands: Vec::new(),
            created: false,
        };
        let plan = fx
            .plan(
                PlanInput::Registry(Box::new(fx.target(&v2, &files))),
                &PlanRequest {
                    id: "@acme/pack".into(),
                    update: true,
                    installed: Some(installed),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(
            plan.behaviour_changing,
            "{label}: must be behaviour_changing"
        );
        assert_eq!(
            plan.workflow_diff,
            Some(fin_registry::plan::WorkflowDiff {
                installed_unknown: true,
                ..Default::default()
            }),
            "{label}: must be installed_unknown"
        );
    }

    // The installed manifest that is a full manifest of this plugin with no workflows compares
    // as an empty set: no workflow diff, and the update is not held for it.
    let ok_rel = "store/@acme/pack/1.0.0-ok";
    let ok_dir = fx.store.base().join(ok_rel);
    std::fs::create_dir_all(&ok_dir).unwrap();
    std::fs::write(
        ok_dir.join(fin_plugin_api::MANIFEST_FILE),
        serde_json::to_vec(&content("@acme/pack", "1.0.0")).unwrap(),
    )
    .unwrap();
    let plan_ok = fx
        .plan(
            PlanInput::Registry(Box::new(fx.target(&v2, &files))),
            &PlanRequest {
                id: "@acme/pack".into(),
                update: true,
                installed: Some(InstalledPlugin {
                    id: "@acme/pack".into(),
                    version: "1.0.0".into(),
                    kind: fin_plugin_api::PluginKind::Content,
                    source: SourceKind::Registry,
                    registry_id: Some("team".into()),
                    permissions: Vec::new(),
                    tree_hash: "0".repeat(64),
                    target_sha256: None,
                    dir: ok_rel.into(),
                    commands: Vec::new(),
                    created: false,
                }),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!plan_ok.behaviour_changing);
    assert_eq!(plan_ok.workflow_diff, None);
}
