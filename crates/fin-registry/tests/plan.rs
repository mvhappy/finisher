//! Install plans (8A plan Task 8): staging, verification, validation, metadata, warnings and
//! the action against the installed version, and the command spellings an update or downgrade
//! removes (#550).

use crate::support;

use fin_plugin_api::{LicenceClass, Risk};
use fin_registry::plan::{
    InstalledPlugin, PlanAction, PlanInput, PlanRequest, SourceKind, lookalike, plan_digest,
};
use serde_json::json;
use support::listing;
use support::plans::*;

fn codes(p: &fin_registry::plan::InstallPlan) -> Vec<&str> {
    p.warnings.iter().map(|w| w.code.as_str()).collect()
}

#[test]
fn plan_verifies_unpacks_and_validates() {
    let fx = Fx::new();
    let t = fx.target(&content("@acme/pack", "1.0.0"), &default_files());
    let plan = fx.plan_target(t.clone()).unwrap();
    assert_eq!(plan.plugin.id, "@acme/pack");
    assert_eq!(plan.plugin.publisher, "Acme Studio");
    assert_eq!(plan.action, PlanAction::Install);
    assert_eq!(plan.source.kind, SourceKind::Registry);
    assert_eq!(plan.source.registry_id.as_deref(), Some("team"));
    assert_eq!(plan.risk, Risk::Low);
    assert_eq!(plan.target_sha256.as_deref(), Some(t.sha256.as_str()));
    assert_eq!(plan.expires_at, NOW + 10 * 60 * 1000);
    assert_eq!(plan.digest, plan_digest(&plan));
    assert!(plan.warnings.is_empty(), "{:?}", plan.warnings);
    // Staged: the plan and the unpacked tree, nothing else.
    let staged = fx.store.staging_dir().join(&plan.plan_id);
    assert_eq!(
        listing(&fx.store.staging_dir()),
        std::slice::from_ref(&plan.plan_id)
    );
    assert_eq!(listing(&staged), ["pkg", "plan.json"]);
    assert_eq!(fx.store.plan(&plan.plan_id).unwrap(), plan);
    assert_eq!(
        fin_registry::package::tree_hash(&staged.join("pkg")).unwrap(),
        plan.tree_hash
    );

    // A target whose bytes are not the signed ones, longer or shorter, is refused and leaves
    // nothing staged.
    let mut bad = t.clone();
    bad.sha256 = "0".repeat(64);
    let e = fx.plan_target(bad).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.reason()),
        ("TUF_TARGET_MISMATCH", Some("hash"))
    );
    for delta in [-1i64, 1] {
        let mut bad = t.clone();
        bad.length = (bad.length as i64 + delta) as u64;
        let e = fx.plan_target(bad).unwrap_err();
        assert_eq!(
            (e.code.as_str(), e.reason()),
            ("TUF_TARGET_MISMATCH", Some("length"))
        );
    }
    // A manifest that does not validate (a content pack with a permission).
    let mut m = content("@acme/pack", "1.0.1");
    m["permissions"] = json!([{ "perm": "net", "origins": ["https://x.example.org"] }]);
    let e = fx.plan_target(fx.target(&m, &default_files())).unwrap_err();
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID");
    // The package must be the plugin asked for.
    let t2 = fx.target(&content("@acme/other", "1.0.0"), &default_files());
    let req = PlanRequest {
        id: "@acme/pack".into(),
        ..Default::default()
    };
    let e = fx
        .plan(PlanInput::Registry(Box::new(t2)), &req)
        .unwrap_err();
    assert_eq!(e.reason(), Some("idMismatch"));
    assert_eq!(
        listing(&fx.store.staging_dir()),
        std::slice::from_ref(&plan.plan_id)
    );
}

#[test]
fn plan_manifest_must_match_custom_metadata() {
    let fx = Fx::new();
    let base = fx.target(&content("@acme/pack", "1.0.0"), &default_files());
    type Edit = Box<dyn Fn(&mut fin_registry::target::TargetCustom)>;
    let cases: Vec<(&str, Edit)> = vec![
        ("id", Box::new(|c| c.id = "@acme/other".into())),
        ("version", Box::new(|c| c.version = "1.0.1".into())),
        (
            "kind",
            Box::new(|c| c.kind = fin_plugin_api::Lenient::Known(fin_plugin_api::PluginKind::Code)),
        ),
        ("hostApi", Box::new(|c| c.host_api = "^2.0".into())),
        (
            "platforms",
            Box::new(|c| {
                c.platforms = vec![fin_plugin_api::Lenient::Known(
                    fin_plugin_api::Platform::LinuxX64,
                )]
            }),
        ),
        ("license", Box::new(|c| c.license = "Apache-2.0".into())),
        (
            "permissionsDigest",
            Box::new(|c| c.permissions_digest = "0".repeat(64)),
        ),
        (
            "manifestSha256",
            Box::new(|c| c.manifest_sha256 = "0".repeat(64)),
        ),
        ("bytesUnpacked", Box::new(|c| c.bytes_unpacked += 1)),
        // A legacy manifest signed as one with `requires: []` (#428).
        ("requires", Box::new(|c| c.requires = Some(vec![]))),
    ];
    for (field, edit) in cases {
        let mut t = base.clone();
        edit(&mut t.custom);
        let req = PlanRequest {
            id: "@acme/pack".into(),
            ..Default::default()
        };
        let e = fx.plan(PlanInput::Registry(Box::new(t)), &req).unwrap_err();
        assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{field}");
        assert_eq!(e.reason(), Some("metadataMismatch"), "{field}");
        assert_eq!(e.details["field"], json!(field));
    }
    // Permission order is not a mismatch: the digest is order-free.
    let perms = json!([{ "perm": "project:read" }, { "perm": "gpu" }]);
    let mut t = fx.target(&code("@acme/tool", "1.0.0", perms), &default_files());
    let swapped: Vec<fin_plugin_api::Permission> =
        serde_json::from_value(json!([{ "perm": "gpu" }, { "perm": "project:read" }])).unwrap();
    assert_eq!(
        t.custom.permissions_digest,
        fin_registry::target::permissions_digest(&swapped)
    );
    t.custom.permissions_digest = fin_registry::target::permissions_digest(&swapped);
    fx.plan_target(t).unwrap();
}

#[test]
fn plan_refuses_a_signed_requires_that_differs_from_the_manifest() {
    // #428: a registry cannot sign a smaller set than the package declares, nor "legacy" for a
    // package with `requires`.
    let fx = Fx::new();
    let mut m = content("@acme/pack", "1.0.0");
    m["requires"] = json!(["kind:captionStyles"]);
    let base = fx.target(&m, &default_files());
    let id = |s: &str| fin_plugin_api::FeatureId::parse(s).unwrap();
    assert_eq!(base.custom.requires, Some(vec![id("kind:captionStyles")]));
    let signed = [
        None,
        Some(vec![]),
        Some(vec![id("call:log"), id("kind:captionStyles")]),
    ];
    for s in signed {
        let mut t = base.clone();
        t.custom.requires = s.clone();
        let e = fx.plan_target(t).unwrap_err();
        assert_eq!(e.reason(), Some("metadataMismatch"), "{s:?}");
        assert_eq!(e.details["field"], json!("requires"), "{s:?}");
    }
    fx.plan_target(base).unwrap();
}

#[test]
fn plan_warns_on_lookalike_id() {
    let known: Vec<String> = ["@finisher/captions-basic", "@acme/pack", "@acme/modern"]
        .map(String::from)
        .into();
    for (id, similar) in [
        ("@finisher/captions-basik", Some("@finisher/captions-basic")),
        ("@flnisher/captions-basic", Some("@finisher/captions-basic")),
        ("@finisher/captionsbasic", Some("@finisher/captions-basic")),
        ("@acme/pak", Some("@acme/pack")),
        ("@acme/modem", Some("@acme/modern")),
        ("@acme/rnodern", Some("@acme/modern")),
        ("@acme/pack", None),
        ("@other/thing", None),
    ] {
        assert_eq!(lookalike(id, &known), similar, "{id}");
    }
    let fx = Fx::new();
    let t = fx.target(&content("@acme/pak", "1.0.0"), &default_files());
    let req = PlanRequest {
        id: "@acme/pak".into(),
        known_ids: known.clone(),
        ..Default::default()
    };
    let plan = fx.plan(PlanInput::Registry(Box::new(t)), &req).unwrap();
    assert_eq!(codes(&plan), ["lookalikeId"]);
    assert_eq!(plan.warnings[0].details["similar"], json!("@acme/pack"));
}

#[test]
fn plan_flags_copyleft_and_refuses_noncommercial() {
    let fx = Fx::new();
    for (spdx, class, warning) in [
        ("GPL-3.0-only", LicenceClass::Copyleft, Some("copyleft")),
        ("MPL-2.0", LicenceClass::WeakCopyleft, Some("copyleft")),
        ("MIT OR GPL-3.0-only", LicenceClass::Permissive, None),
        (
            "LicenseRef-acme",
            LicenceClass::Unknown,
            Some("licenceUnknown"),
        ),
    ] {
        let mut m = content("@acme/pack", "1.0.0");
        m["license"] = json!(spdx);
        let plan = fx.plan_target(fx.target(&m, &default_files())).unwrap();
        assert_eq!(plan.licence.class, class, "{spdx}");
        assert_eq!(codes(&plan).first().copied(), warning, "{spdx}");
    }
    let mut m = content("@acme/pack", "1.0.0");
    m["license"] = json!("CC-BY-NC-4.0");
    let e = fx.plan_target(fx.target(&m, &default_files())).unwrap_err();
    assert_eq!(e.reason(), Some("licenceNonCommercial"));
}

/// The model licence gate's registry half (plan 8C Decision 9): a model off pl §18.2's list is
/// a `modelLicence` warning in the plan, not a refusal.
#[test]
fn plan_warns_for_models_off_the_licence_list() {
    let fx = Fx::new();
    let mut files = default_files();
    files.push((
        "i18n/en.json",
        br#"{"model.tiny": "Finds things"}"#.to_vec(),
    ));
    let models = |license: &str| {
        json!([{ "id": "tiny", "url": "https://models.example.org/tiny.onnx", "sha256": "0".repeat(64),
                 "bytes": 1, "license": license, "purpose": "model.tiny" }])
    };
    let mut m = code("@acme/tool", "1.0.0", json!([]));
    m["messages"] = json!("i18n");
    m["locales"] = json!(["en"]);
    m["models"] = models("OpenRAIL-M");
    let plan = fx.plan_target(fx.target(&m, &files)).unwrap();
    let w = plan
        .warnings
        .iter()
        .find(|w| w.code == "modelLicence")
        .expect("warned");
    assert_eq!(w.details["model"], json!("tiny"));
    assert_eq!(w.details["license"], json!("OpenRAIL-M"));
    m["models"] = models("Apache-2.0");
    let plan = fx.plan_target(fx.target(&m, &files)).unwrap();
    assert!(
        !codes(&plan).contains(&"modelLicence"),
        "{:?}",
        codes(&plan)
    );
}

#[test]
fn plan_refuses_incompatible_host_api_platform_and_node() {
    let fx = Fx::new();
    let mut m = content("@acme/pack", "1.0.0");
    m["hostApi"] = json!("^2.0");
    let e = fx.plan_target(fx.target(&m, &default_files())).unwrap_err();
    assert_eq!(e.code, "PLUGIN_HOST_API");

    let mut m = code("@acme/tool", "1.0.0", json!([]));
    m["platforms"] = json!(["win32-x64"]);
    m["runtime"] = json!({ "type": "native", "exec": { "win32-x64": "bin/tool" } });
    let e = fx.plan_target(fx.target(&m, &default_files())).unwrap_err();
    assert_eq!(e.code, "PLUGIN_PLATFORM");

    let mut m = code("@acme/tool", "1.0.0", json!([]));
    m["runtime"] = json!({ "type": "node", "main": "dist/plugin.mjs", "node": ">=99.0" });
    let mut files = default_files();
    files.push(("dist/plugin.mjs", b"export {}".to_vec()));
    let t = fx.target(&m, &files);
    let req = PlanRequest {
        id: "@acme/tool".into(),
        ..Default::default()
    };
    let mut ctx = ctx(fin_plugin_api::SourceClass::Registry);
    ctx.node = Some(semver::Version::new(24, 22, 2));
    let e = fin_registry::plan::make_plan(
        PlanInput::Registry(Box::new(t)),
        &fx.store,
        &req,
        &ctx,
        &fx.host,
        &fin_registry::FixedClock::at_ms(NOW),
    )
    .unwrap_err();
    assert_eq!(e.code, "PLUGIN_NODE_VERSION");
}

#[test]
fn plan_refuses_unconsumable_kind() {
    let fx = Fx::new();
    let mut m = content("@acme/pack", "1.0.0");
    // `rubrics` stays unconsumable until sub-project 10 (fc §8.1); `skills`, `roles` and
    // `prompts` are typed manifest fields since 8J Task 8.
    m["contributes"]["rubrics"] = json!([{ "file": "styles/bold.json" }]);
    let e = fx.plan_target(fx.target(&m, &default_files())).unwrap_err();
    assert_eq!(e.code, "PLUGIN_CONTRIBUTION_UNSUPPORTED");
    assert_eq!(e.details["kind"], json!("rubrics"));
}

#[test]
fn plan_reports_staleness() {
    let fx = Fx::new();
    let mut t = fx.target(&content("@acme/pack", "1.0.0"), &default_files());
    t.stale_days = Some(3);
    t.custom.yanked = true;
    let plan = fx.plan_target(t).unwrap();
    assert_eq!(plan.registry_stale_days, Some(3));
    assert_eq!(codes(&plan), ["yanked", "registryStale"]);
    assert_eq!(plan.warnings[1].details["days"], json!(3));
}

#[test]
fn third_party_code_is_high_risk_and_warned_first() {
    let fx = Fx::new();
    let mut m = code("@acme/tool", "1.0.0", json!([{ "perm": "project:read" }]));
    m["license"] = json!("GPL-3.0-only");
    let plan = fx.plan_target(fx.target(&m, &default_files())).unwrap();
    assert_eq!(plan.risk, Risk::High);
    assert_eq!(codes(&plan), ["thirdPartyCode", "copyleft"]);
    assert_eq!(plan.warnings[0].details["confined"], json!(false));
    assert_eq!(plan.permissions[0].risk, Risk::Low);
    // Plan 7C Task 7: where the job host applies the `plugin` profile, the warning says so (it
    // stays high risk) and the digest differs.
    let confined = fx
        .plan(
            PlanInput::Registry(Box::new(fx.target(&m, &default_files()))),
            &PlanRequest {
                id: "@acme/tool".into(),
                plugin_confined: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(confined.risk, Risk::High);
    assert_eq!(confined.warnings[0].details["confined"], json!(true));
    assert_ne!(confined.digest, plan.digest);
    // Bundled code is not third-party.
    let src = fx.bundled(
        &code("@finisher/tool", "1.0.0", json!([])),
        &default_files(),
    );
    let req = PlanRequest {
        id: "@finisher/tool".into(),
        ..Default::default()
    };
    let plan = fx.plan(src, &req).unwrap();
    assert_eq!(
        (plan.risk, plan.source.kind),
        (Risk::Low, SourceKind::Bundled)
    );
    assert!(plan.warnings.is_empty());
}

#[test]
fn bundled_tree_must_match_its_hash() {
    let fx = Fx::new();
    let PlanInput::Bundled { dir, .. } =
        fx.bundled(&content("@finisher/pack", "1.0.0"), &default_files())
    else {
        unreachable!()
    };
    let req = PlanRequest {
        id: "@finisher/pack".into(),
        ..Default::default()
    };
    let src = PlanInput::Bundled {
        dir,
        tree_hash: "0".repeat(64),
        rest_hash: None,
    };
    let e = fx.plan(src, &req).unwrap_err();
    assert_eq!(e.code, "PLUGIN_BUNDLED_MISMATCH");
    assert!(listing(&fx.store.staging_dir()).is_empty());
}

/// An unverified build's native package (8C Decision 18): the staged copy's platform-free hash
/// must be the compiled-in one as well, whatever whole hash the folder gave.
#[test]
fn bundled_staged_copy_must_match_its_rest_hash() {
    let fx = Fx::new();
    let PlanInput::Bundled { dir, tree_hash, .. } =
        fx.bundled(&content("@finisher/pack", "1.0.0"), &default_files())
    else {
        unreachable!()
    };
    let req = PlanRequest {
        id: "@finisher/pack".into(),
        ..Default::default()
    };
    let bad = PlanInput::Bundled {
        dir: dir.clone(),
        tree_hash: tree_hash.clone(),
        rest_hash: Some("0".repeat(64)),
    };
    assert_eq!(
        fx.plan(bad, &req).unwrap_err().code,
        "PLUGIN_BUNDLED_MISMATCH"
    );
    assert!(listing(&fx.store.staging_dir()).is_empty());
    let rest = fin_registry::package::rest_hash(&dir).unwrap();
    let good = PlanInput::Bundled {
        dir,
        tree_hash,
        rest_hash: Some(rest),
    };
    fx.plan(good, &req).unwrap();
}

/// The staged copy is re-hashed against the compiled-in hash: a named executable without its
/// execute bit in the shipped tree stages differently and is refused.
#[cfg(unix)]
#[test]
fn bundled_staged_copy_must_match() {
    let fx = Fx::new();
    let m = code("@finisher/tool", "1.0.0", json!([]));
    let dir = fx.tree(&m, &default_files());
    let tree_hash = fin_registry::package::tree_hash(&dir).unwrap();
    let req = PlanRequest {
        id: "@finisher/tool".into(),
        ..Default::default()
    };
    let e = fx
        .plan(
            PlanInput::Bundled {
                dir: dir.clone(),
                tree_hash,
                rest_hash: None,
            },
            &req,
        )
        .unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.reason()),
        ("PLUGIN_BUNDLED_MISMATCH", Some("treeHash"))
    );
    assert!(listing(&fx.store.staging_dir()).is_empty());
    set_exec(&dir.join("bin/tool"));
    let tree_hash = fin_registry::package::tree_hash(&dir).unwrap();
    fx.plan(
        PlanInput::Bundled {
            dir,
            tree_hash,
            rest_hash: None,
        },
        &req,
    )
    .unwrap();
}

#[test]
fn update_and_downgrade_against_the_installed_version() {
    let fx = Fx::new();
    let installed = |version: &str| InstalledPlugin {
        id: "@acme/tool".into(),
        version: version.into(),
        kind: fin_plugin_api::PluginKind::Code,
        source: SourceKind::Registry,
        registry_id: Some("team".into()),
        permissions: serde_json::from_value(json!([{ "perm": "project:read" }])).unwrap(),
        tree_hash: "0".repeat(64),
        target_sha256: None,
        dir: "store/@acme/tool/x".into(),
        commands: Vec::new(),
        created: false,
    };
    let perms = json!([{ "perm": "project:read" }, { "perm": "net", "origins": ["https://a.example.org"] }]);
    let t = fx.target(&code("@acme/tool", "1.1.0", perms), &default_files());
    let mut req = PlanRequest {
        id: "@acme/tool".into(),
        installed: Some(installed("1.0.0")),
        ..Default::default()
    };
    let e = fx
        .plan(PlanInput::Registry(Box::new(t.clone())), &req)
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_ALREADY_INSTALLED");
    req.update = true;
    let plan = fx
        .plan(PlanInput::Registry(Box::new(t.clone())), &req)
        .unwrap();
    assert_eq!(
        (plan.action, plan.from.as_deref()),
        (PlanAction::Update, Some("1.0.0"))
    );
    assert_eq!(plan.diff.added.len(), 1);
    assert!(plan.diff.permissions_widen());

    req.installed = Some(installed("1.1.0"));
    assert_eq!(
        fx.plan(PlanInput::Registry(Box::new(t.clone())), &req)
            .unwrap_err()
            .code,
        "PLUGIN_ALREADY_INSTALLED"
    );
    req.installed = Some(installed("2.0.0"));
    let e = fx
        .plan(PlanInput::Registry(Box::new(t.clone())), &req)
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_DOWNGRADE_REFUSED");
    // A downgrade needs a person naming the exact version.
    req.allow_downgrade = true;
    let e = fx
        .plan(PlanInput::Registry(Box::new(t.clone())), &req)
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_DOWNGRADE_REFUSED");
    req.version = Some(semver::Version::new(1, 2, 0));
    let e = fx
        .plan(PlanInput::Registry(Box::new(t.clone())), &req)
        .unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.reason()),
        ("PLUGIN_MANIFEST_INVALID", Some("versionMismatch"))
    );
    req.version = Some(semver::Version::new(1, 1, 0));
    let plan = fx
        .plan(PlanInput::Registry(Box::new(t.clone())), &req)
        .unwrap();
    assert_eq!(plan.action, PlanAction::Downgrade);
    // Naming the version alone does not downgrade.
    req.allow_downgrade = false;
    let e = fx.plan(PlanInput::Registry(Box::new(t)), &req).unwrap_err();
    assert_eq!(e.code, "PLUGIN_DOWNGRADE_REFUSED");
}

#[test]
fn catalog_id_taken_refused() {
    let mut fx = Fx::new();
    fx.host.taken.insert("acme-sans".into());
    let t = fx.target(&fonts("@acme/fonts"), &default_files());
    let e = fx.plan_target(t).unwrap_err();
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID");
    assert_eq!(e.reason(), Some("catalogIdTaken"));
    assert_eq!(e.details["entry"], json!("acme-sans"));
    assert_eq!(e.details["rule"], json!("catalogIdTaken"));
    // Free ids plan; an id repeated inside the pack is refused too.
    fx.host.taken.clear();
    fx.plan_target(fx.target(&fonts("@acme/fonts"), &default_files()))
        .unwrap();
    let mut files = default_files();
    files[1].1 = br#"{"entries": [{"id": "a"}, {"id": "a"}]}"#.to_vec();
    let e = fx
        .plan_target(fx.target(&fonts("@acme/fonts"), &files))
        .unwrap_err();
    assert_eq!(e.reason(), Some("catalogIdTaken"));
}

/// Review M1: a plan whose registry is not where the installed version came from carries a
/// `registryChanged` warning, and it is part of the digest.
#[test]
fn registry_changed_is_a_warning_in_the_digest() {
    let fx = Fx::new();
    let t = fx.target(&content("@acme/pack", "1.0.0"), &default_files());
    let plain = fx
        .plan(
            PlanInput::Registry(Box::new(t.clone())),
            &PlanRequest {
                id: "@acme/pack".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let changed = fx
        .plan(
            PlanInput::Registry(Box::new(t)),
            &PlanRequest {
                id: "@acme/pack".into(),
                registry_changed: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(plain.warnings.iter().all(|w| w.code != "registryChanged"));
    assert!(changed.warnings.iter().any(|w| w.code == "registryChanged"));
    assert_ne!(plain.digest, changed.digest);
}

/// `@acme/tool` `version` with `commands` (`[name, [aliases as (name, state)]]`).
fn with_commands(version: &str, commands: &[(&str, &[(&str, &str)])]) -> serde_json::Value {
    let mut m = code("@acme/tool", version, json!([]));
    let list: Vec<serde_json::Value> = commands
        .iter()
        .map(|(name, aliases)| {
            let mut c = json!({ "name": name, "title": "cmd.title", "args": { "type": "object", "additionalProperties": false } });
            if !aliases.is_empty() {
                c["aliases"] = aliases.iter().map(|(n, s)| json!({ "name": n, "state": s })).collect();
            }
            c
        })
        .collect();
    m["contributes"] = json!({ "commands": list });
    m["hostApi"] = json!("^1.6");
    m["requires"] = json!(["kind:commands", "field:commands[].aliases"]);
    m["messages"] = json!("i18n");
    m["locales"] = json!(["en"]);
    m
}

#[test]
fn a_plan_warns_of_command_spellings_it_removes() {
    let fx = Fx::new();
    let mut files = default_files();
    files.push(("i18n/en.json", br#"{"cmd.title": "A command"}"#.to_vec()));
    let installed = |version: &str, commands: &[&str]| InstalledPlugin {
        id: "@acme/tool".into(),
        version: version.into(),
        kind: fin_plugin_api::PluginKind::Code,
        source: SourceKind::Registry,
        registry_id: Some("team".into()),
        permissions: Vec::new(),
        tree_hash: "0".repeat(64),
        target_sha256: None,
        dir: "store/@acme/tool/x".into(),
        commands: commands.iter().map(|c| c.to_string()).collect(),
        created: false,
    };
    let plan_against = |manifest: serde_json::Value, from: InstalledPlugin, downgrade: bool| {
        let version = semver::Version::parse(manifest["version"].as_str().unwrap()).unwrap();
        let t = fx.target(&manifest, &files);
        let req = PlanRequest {
            id: "@acme/tool".into(),
            update: true,
            installed: Some(from),
            allow_downgrade: downgrade,
            version: downgrade.then_some(version),
            ..Default::default()
        };
        fx.plan(PlanInput::Registry(Box::new(t)), &req).unwrap()
    };
    let warned = |plan: &fin_registry::plan::InstallPlan, code: &str| {
        plan.warnings
            .iter()
            .find(|w| w.code == code)
            .map(|w| w.details["names"].clone())
    };
    let removed = |plan: &fin_registry::plan::InstallPlan| warned(plan, "commandsRemoved");
    let retired = |plan: &fin_registry::plan::InstallPlan| warned(plan, "commandsRetired");

    // A rename keeping the old name as a live alias warns nothing.
    let plan = plan_against(
        with_commands("1.1.0", &[("tidy", &[("clean", "live")]), ("sort", &[])]),
        installed("1.0.0", &["clean", "sort"]),
        false,
    );
    assert_eq!(
        (removed(&plan), retired(&plan)),
        (None, None),
        "{:?}",
        codes(&plan)
    );
    // As a retired alias: not removed, but it stops running (`commandsRetired`).
    let plan = plan_against(
        with_commands("1.1.0", &[("tidy", &[("clean", "retired")]), ("sort", &[])]),
        installed("1.0.0", &["clean", "sort"]),
        false,
    );
    assert_eq!(removed(&plan), None);
    assert_eq!(retired(&plan), Some(json!(["clean"])));
    // A live alias turning retired in the next version.
    let plan = plan_against(
        with_commands(
            "1.1.1",
            &[("tidy", &[("clean", "retired"), ("neat", "live")])],
        ),
        installed("1.1.0", &["tidy", "clean", "neat"]),
        false,
    );
    assert_eq!(
        (removed(&plan), retired(&plan)),
        (None, Some(json!(["clean"])))
    );
    // A rename without an alias, and a dropped command: both named, sorted.
    let plan = plan_against(
        with_commands("1.1.0", &[("tidy", &[])]),
        installed("1.0.0", &["sort", "clean", "tidy-up"]),
        false,
    );
    assert_eq!(plan.action, PlanAction::Update);
    assert_eq!(removed(&plan), Some(json!(["clean", "sort", "tidy-up"])));
    // A dropped live alias counts too.
    let plan = plan_against(
        with_commands("1.2.0", &[("tidy", &[])]),
        installed("1.1.0", &["tidy", "clean"]),
        false,
    );
    assert_eq!(removed(&plan), Some(json!(["clean"])));
    // A downgrade to a version before a command existed.
    let plan = plan_against(
        with_commands("0.9.0", &[("tidy", &[])]),
        installed("1.0.0", &["tidy", "sort"]),
        true,
    );
    assert_eq!(plan.action, PlanAction::Downgrade);
    assert_eq!(removed(&plan), Some(json!(["sort"])));
    // No installed commands: nothing to remove.
    let plan = plan_against(with_commands("1.3.0", &[]), installed("1.0.0", &[]), false);
    assert_eq!(removed(&plan), None);
}

#[test]
fn plan_warns_preview_api() {
    // fc §3.14, §9 (plan 8K Task 1): a pack contributing preview kinds says so in `preview`, and
    // its plan warns `previewApi {kinds}`, in `ContributionKind::ALL`'s order. No host consumes a `ui.*` kind yet, so the
    // host here is one that consumes two (as a later 8K task's will).
    use fin_plugin_api::ContributionKind;
    use fin_plugin_api::features::Feature;
    let fx = Fx::new();
    let mut m = content("@acme/pack", "1.0.0");
    m["contributes"]["ui"] = json!({ "themes": [], "panels": [] });
    m["preview"] = json!(["ui.themes", "ui.panels"]);
    m["requires"] = json!([
        "kind:captionStyles",
        "kind:ui.themes",
        "kind:ui.panels",
        "field:preview"
    ]);
    let mut c = ctx(fin_plugin_api::SourceClass::Registry);
    c.features.extend(
        [ContributionKind::UiThemes, ContributionKind::UiPanels].map(|k| Feature::Kind(k).id()),
    );
    let t = fx.target(&m, &default_files());
    let req = PlanRequest {
        id: "@acme/pack".into(),
        ..Default::default()
    };
    let plan = fx
        .plan_with(PlanInput::Registry(Box::new(t)), &req, &c)
        .unwrap();
    assert_eq!(codes(&plan), ["previewApi"]);
    assert_eq!(
        plan.warnings[0].details["kinds"],
        json!(["ui.themes", "ui.panels"])
    );
    // A pack with no preview kind is not warned (`plan_verifies_unpacks_and_validates`), and this
    // host refuses the same pack, since it consumes neither kind.
    let t = fx.target(&m, &default_files());
    let e = fx.plan_target(t).unwrap_err();
    assert_eq!(e.code, "PLUGIN_HOST_API", "{e:?}");
}

#[test]
fn plan_warns_low_contrast() {
    // fc §5.6, §9 (plan 8K Task 4): a theme whose resolved tokens fall below WCAG AA emits a
    // `lowContrast {theme, roles}` plan warning; an AA-compliant theme emits none.
    use fin_plugin_api::ContributionKind;
    use fin_plugin_api::features::Feature;
    let fx = Fx::new();
    let mut c = ctx(fin_plugin_api::SourceClass::Registry);
    c.features
        .insert(Feature::Kind(ContributionKind::UiThemes).id());
    let req = PlanRequest {
        id: "@acme/pack".into(),
        ..Default::default()
    };

    let mut bad = content("@acme/pack", "1.0.0");
    bad["contributes"]["ui"] = json!({
        "themes": [{
            "name": "murky",
            "base": "dark",
            "tokens": { "bg-surface": "#181b22", "fg-primary": "#333845" }
        }]
    });
    bad["preview"] = json!(["ui.themes"]);
    bad["requires"] = json!(["kind:captionStyles", "kind:ui.themes", "field:preview"]);
    let t = fx.target(&bad, &default_files());
    let plan = fx
        .plan_with(PlanInput::Registry(Box::new(t)), &req, &c)
        .unwrap();
    let lc = plan
        .warnings
        .iter()
        .find(|w| w.code == "lowContrast")
        .expect("lowContrast warning present");
    assert_eq!(lc.details["theme"], json!("murky"));
    let roles = lc.details["roles"].as_array().unwrap();
    assert!(roles.contains(&json!("fg-primary")), "{roles:?}");

    // An AA-compliant theme emits only `previewApi`, no `lowContrast`.
    let mut good = bad.clone();
    good["contributes"]["ui"] = json!({
        "themes": [{
            "name": "crisp",
            "base": "dark",
            "tokens": { "bg-surface": "#181b22", "fg-primary": "#f0f2f7" }
        }]
    });
    let t = fx.target(&good, &default_files());
    let plan = fx
        .plan_with(PlanInput::Registry(Box::new(t)), &req, &c)
        .unwrap();
    assert_eq!(codes(&plan), ["previewApi"]);
}

#[test]
fn plan_warns_ui_only_sole() {
    // Plan 8K Decision 5 / fc §5.15: a read-only no-net `ui`-only command emits `uiOnlySole
    // {command}` in the install plan when no analyzer or slot exposes its data.
    let fx = Fx::new();
    let mut m = code("@acme/tool", "1.0.0", json!([]));
    m["contributes"] = json!({
        "commands": [{
            "name": "inspect-ui",
            "title": "cmd.title",
            "args": { "type": "object", "additionalProperties": false },
            "writes": false,
            "audience": ["ui"]
        }]
    });
    m["hostApi"] = json!("^1.6");
    m["requires"] = json!(["kind:commands", "field:commands[].audience"]);
    m["messages"] = json!("i18n");
    m["locales"] = json!(["en"]);
    let mut files = default_files();
    files.push(("i18n/en.json", br#"{"cmd.title": "Inspect"}"#.to_vec()));
    let t = fx.target(&m, &files);
    let plan = fx.plan_target(t).unwrap();
    let sole = plan
        .warnings
        .iter()
        .find(|w| w.code == "uiOnlySole")
        .expect("uiOnlySole warning");
    assert_eq!(sole.details["command"], json!("inspect-ui"));
}

/// A native code plugin from a registry with one codec backend licensed `licence` (the
/// manifest's own `license` stays MIT): plan 8H Task 27.
fn codec_plugin(licence: &str) -> serde_json::Value {
    let mut m = code("@acme/codecs", "1.0.0", json!([{ "perm": "media:file" }]));
    m["requires"] = json!(["kind:codecBackends"]);
    m["contributes"] = json!({ "codecBackends": [{
        "id": "av",
        "decode": [{ "codec": "h264", "profiles": ["high"], "bitDepths": [8], "chroma": ["yuv420"] }],
        "demux": ["mp4"],
        "priority": 0,
        "bitExact": false,
        "seekCost": "keyframe",
        "licence": licence,
    }]});
    m
}

/// The plan context with `kind:codecBackends` (Task 31 announces it).
fn codec_ctx(source: fin_plugin_api::SourceClass) -> fin_plugin_api::ValidateCtx<'static> {
    let mut c = ctx(source);
    c.features
        .insert(fin_plugin_api::FeatureId::parse("kind:codecBackends").unwrap());
    c
}

/// Adds a TUF registry as `id` to the store's server data, as `fin plugin registry add` does.
fn add_registry(fx: &Fx, reg: &support::tuf::Reg, id: &str) {
    use fin_registry::registry::{Registry, RegistryConfig, RootSource};
    let sha = fin_registry::tuf::sha256_hex(&reg.b.first_root_bytes().unwrap());
    let cfg = RegistryConfig {
        id: id.into(),
        path: reg.repo.clone(),
        root_sha256: sha.clone(),
    };
    Registry::add(fx.plugins(), cfg, RootSource::Sha256(sha)).unwrap();
}

/// Plans `m` from registry `registry_id`.
fn plan_codec(
    fx: &Fx,
    m: &serde_json::Value,
    registry_id: &str,
) -> Result<fin_registry::plan::InstallPlan, fin_registry::RegistryError> {
    let mut t = fx.target(m, &default_files());
    t.registry_id = registry_id.into();
    // As the TUF client hands it over: the root of the registry that verified it.
    t.root_sha256 =
        fin_registry::registry::Registry::added_root(fx.plugins(), registry_id).unwrap_or_default();
    let req = PlanRequest {
        id: t.custom.id.clone(),
        ..Default::default()
    };
    fx.plan_with(
        PlanInput::Registry(Box::new(t)),
        &req,
        &codec_ctx(fin_plugin_api::SourceClass::Registry),
    )
}

/// Every way a copyleft codec backend could hide: a copyleft id in any form, under `OR` or
/// `AND`, a case variant or an unknown id (classed by its worst term), behind a permissive
/// manifest `license`.
const COPYLEFT_TRICKS: &[&str] = &[
    "GPL-3.0-only",
    "GPL-2.0-or-later",
    "LGPL-2.1+",
    "AGPL-3.0-only",
    "MIT OR GPL-3.0-only",
    "(MIT AND GPL-2.0-only)",
    "(MIT OR Apache-2.0) AND LGPL-2.1-only",
    "gpl-3.0-only",
    "LicenseRef-ffmpeg",
    "",
];

#[test]
fn copyleft_backend_needs_acknowledgement() {
    use fin_registry::plan::Accept;
    let reg = support::tuf::Reg::new(None);
    for spdx in COPYLEFT_TRICKS {
        let fx = Fx::new();
        add_registry(&fx, &reg, "team");
        let plan = plan_codec(&fx, &codec_plugin(spdx), "team").unwrap();
        // The manifest's licence is MIT; the plan is copyleft because of its backend, and shows it.
        assert_eq!(plan.licence.spdx, "MIT", "{spdx}");
        assert_eq!(plan.licence.class, LicenceClass::Copyleft, "{spdx}");
        let v = serde_json::to_value(&plan).unwrap();
        assert_eq!(
            v["licence"]["backends"][0]["id"],
            json!("av"),
            "{spdx}: {v:#}"
        );
        assert_eq!(v["licence"]["backends"][0]["spdx"], json!(spdx), "{spdx}");
        assert!(
            codes(&plan).contains(&"copyleft"),
            "{spdx}: {:?}",
            codes(&plan)
        );
        // Approving without the copyleft acknowledgement is refused.
        let no = Accept {
            copyleft: false,
            third_party_code: true,
        };
        let e = fx
            .store
            .commit(&plan.plan_id, &plan.digest, &no, NOW)
            .unwrap_err();
        assert_eq!(e.code, "COPYLEFT_NOT_ACCEPTED", "{spdx}: {e:?}");
        let yes = Accept {
            copyleft: true,
            third_party_code: true,
        };
        fx.store
            .commit(&plan.plan_id, &plan.digest, &yes, NOW)
            .unwrap();
    }
    // A permissive backend under a permissive manifest needs no acknowledgement, from any
    // registry; its licence is still shown.
    let fx = Fx::new();
    let plan = plan_codec(&fx, &codec_plugin("BSD-3-Clause OR MIT"), "elsewhere").unwrap();
    assert_eq!(plan.licence.class, LicenceClass::Permissive);
    let v = serde_json::to_value(&plan).unwrap();
    assert_eq!(v["licence"]["backends"][0]["class"], json!("permissive"));
    assert!(!codes(&plan).contains(&"copyleft"));
}

#[test]
fn copyleft_backend_only_from_owner_registry() {
    let reg = support::tuf::Reg::new(None);
    let fx = Fx::new();
    add_registry(&fx, &reg, "team");
    let m = codec_plugin("GPL-2.0-or-later");
    assert!(plan_codec(&fx, &m, "team").is_ok());
    // A registry id the owner never added, spoofed spellings of the added one, and a config
    // whose own id is not its folder's.
    std::fs::create_dir_all(fx.plugins().join("registries/forged")).unwrap();
    std::fs::write(
        fx.plugins().join("registries/forged/registry.json"),
        serde_json::to_vec(&json!({
            "id": "team", "kind": "local", "path": reg.repo,
            "trust": { "rootSha256": "00".repeat(32) },
        }))
        .unwrap(),
    )
    .unwrap();
    for id in [
        "other",
        "Team",
        "TEAM",
        "team ",
        " team",
        "team/",
        "../team",
        "registries/team",
        "",
        "forged",
    ] {
        let e = plan_codec(&fx, &m, id).unwrap_err();
        assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{id:?}: {e:?}");
        assert_eq!(e.reason(), Some("copyleftCodecSource"), "{id:?}: {e:?}");
        assert_eq!(
            e.details["path"],
            json!("/contributes/codecBackends/0/licence"),
            "{id:?}"
        );
    }
    // Every trick is held to the same rule.
    for spdx in COPYLEFT_TRICKS {
        let e = plan_codec(&fx, &codec_plugin(spdx), "other").unwrap_err();
        assert_eq!(e.reason(), Some("copyleftCodecSource"), "{spdx}: {e:?}");
    }
    // A bundled copy is refused at validation: no registry, and no one to acknowledge it.
    let src = fx.bundled(&m, &default_files());
    let req = PlanRequest {
        id: "@acme/codecs".into(),
        ..Default::default()
    };
    let e = fx
        .plan_with(src, &req, &codec_ctx(fin_plugin_api::SourceClass::Bundled))
        .unwrap_err();
    let all = serde_json::to_string(&e.details).unwrap();
    assert!(all.contains("copyleftCodecSource"), "{e:?}");
    // A permissive backend comes from any registry.
    assert!(plan_codec(&fx, &codec_plugin("MIT"), "other").is_ok());
}

const BOTH: fin_registry::plan::Accept = fin_registry::plan::Accept {
    copyleft: true,
    third_party_code: true,
};

/// Review of 5b7e5bcb4, blocker 1: the native commit re-checks the registry a copyleft codec
/// plan came from. Removed after the plan, the commit is refused even with both
/// acknowledgements and the plan's own digest.
#[test]
fn copyleft_codec_commit_refused_after_registry_removed() {
    use fin_registry::registry::Registry;
    let reg = support::tuf::Reg::new(None);
    let fx = Fx::new();
    add_registry(&fx, &reg, "team");
    let plan = plan_codec(&fx, &codec_plugin("GPL-3.0-only"), "team").unwrap();
    Registry::remove(fx.plugins(), "team").unwrap();
    let e = fx
        .store
        .commit(&plan.plan_id, &plan.digest, &BOTH, NOW)
        .unwrap_err();
    assert_eq!(e.reason(), Some("copyleftCodecSource"), "{e:?}");
    assert!(fx.store.installed_manifests().is_empty());
}

/// Blocker 1, second case: another registry added later under the same id (another trust root)
/// is not the one the plan was made against.
#[test]
fn copyleft_codec_commit_refused_after_registry_replaced() {
    use fin_registry::registry::Registry;
    let first = support::tuf::Reg::new(None);
    let second = support::tuf::Reg::new(None);
    let fx = Fx::new();
    add_registry(&fx, &first, "team");
    let plan = plan_codec(&fx, &codec_plugin("GPL-3.0-only"), "team").unwrap();
    Registry::remove(fx.plugins(), "team").unwrap();
    add_registry(&fx, &second, "team");
    let e = fx
        .store
        .commit(&plan.plan_id, &plan.digest, &BOTH, NOW)
        .unwrap_err();
    assert_eq!(e.reason(), Some("copyleftCodecSource"), "{e:?}");
    assert!(fx.store.installed_manifests().is_empty());
    // A permissive codec plan is not tied to its registry.
    let fx = Fx::new();
    let plan = plan_codec(&fx, &codec_plugin("MIT"), "elsewhere").unwrap();
    fx.store
        .commit(&plan.plan_id, &plan.digest, &BOTH, NOW)
        .unwrap();
}

/// Blocker 2: declining a plan made copyleft by a backend names the backend's licence and id,
/// not the manifest's.
#[test]
fn copyleft_refusal_names_the_backend() {
    let reg = support::tuf::Reg::new(None);
    let fx = Fx::new();
    add_registry(&fx, &reg, "team");
    let plan = plan_codec(&fx, &codec_plugin("GPL-3.0-only"), "team").unwrap();
    let no = fin_registry::plan::Accept {
        copyleft: false,
        third_party_code: true,
    };
    let e = fx
        .store
        .commit(&plan.plan_id, &plan.digest, &no, NOW)
        .unwrap_err();
    assert_eq!(e.code, "COPYLEFT_NOT_ACCEPTED");
    assert_eq!(e.details["spdx"], json!("GPL-3.0-only"), "{e:?}");
    assert_eq!(e.details["backend"], json!("av"), "{e:?}");
    // A plugin copyleft by its own licence still names that one, with no backend.
    let mut m = codec_plugin("MIT");
    m["license"] = json!("GPL-2.0-only");
    let plan = plan_codec(&fx, &m, "team").unwrap();
    let e = fx
        .store
        .commit(&plan.plan_id, &plan.digest, &no, NOW)
        .unwrap_err();
    assert_eq!(e.details["spdx"], json!("GPL-2.0-only"), "{e:?}");
    assert!(e.details.get("backend").is_none(), "{e:?}");
}

/// An update whose backend moves from MIT to GPL needs the copyleft acknowledgement again.
#[test]
fn codec_backend_update_to_gpl_needs_acknowledgement() {
    let reg = support::tuf::Reg::new(None);
    let fx = Fx::new();
    add_registry(&fx, &reg, "team");
    let v1 = plan_codec(&fx, &codec_plugin("MIT"), "team").unwrap();
    let no = fin_registry::plan::Accept {
        copyleft: false,
        third_party_code: true,
    };
    let installed = fx.store.commit(&v1.plan_id, &v1.digest, &no, NOW).unwrap();
    let mut m = codec_plugin("GPL-3.0-only");
    m["version"] = json!("1.1.0");
    let mut t = fx.target(&m, &default_files());
    t.registry_id = "team".into();
    t.root_sha256 = fin_registry::registry::Registry::added_root(fx.plugins(), "team").unwrap();
    let req = PlanRequest {
        id: "@acme/codecs".into(),
        update: true,
        installed: Some(installed),
        ..Default::default()
    };
    let v2 = fx
        .plan_with(
            PlanInput::Registry(Box::new(t)),
            &req,
            &codec_ctx(fin_plugin_api::SourceClass::Registry),
        )
        .unwrap();
    assert_eq!(v2.action, PlanAction::Update);
    assert_eq!(v2.licence.class, LicenceClass::Copyleft);
    let e = fx
        .store
        .commit(&v2.plan_id, &v2.digest, &no, NOW)
        .unwrap_err();
    assert_eq!(e.code, "COPYLEFT_NOT_ACCEPTED", "{e:?}");
    fx.store
        .commit(&v2.plan_id, &v2.digest, &BOTH, NOW)
        .unwrap();
}

/// Re-review of fe26f356c: the root a copyleft codec plan records is the one that verified the
/// package. A registry replaced under the same id between verification and planning (root A
/// verified, B added since) refuses the plan rather than recording B.
#[test]
fn copyleft_codec_plan_refused_when_registry_replaced_after_verification() {
    use fin_registry::registry::Registry;
    let first = support::tuf::Reg::new(None);
    let second = support::tuf::Reg::new(None);
    let fx = Fx::new();
    add_registry(&fx, &first, "team");
    let mut t = fx.target(&codec_plugin("GPL-3.0-only"), &default_files());
    t.registry_id = "team".into();
    t.root_sha256 = Registry::added_root(fx.plugins(), "team").unwrap();
    // The replacement lands after the TUF client verified the target under A.
    Registry::remove(fx.plugins(), "team").unwrap();
    add_registry(&fx, &second, "team");
    let req = PlanRequest {
        id: "@acme/codecs".into(),
        ..Default::default()
    };
    let e = fx
        .plan_with(
            PlanInput::Registry(Box::new(t.clone())),
            &req,
            &codec_ctx(fin_plugin_api::SourceClass::Registry),
        )
        .unwrap_err();
    assert_eq!(e.reason(), Some("copyleftCodecSource"), "{e:?}");
    // With the registry that verified it back in place, it plans and records A's root.
    Registry::remove(fx.plugins(), "team").unwrap();
    add_registry(&fx, &first, "team");
    let plan = fx
        .plan_with(
            PlanInput::Registry(Box::new(t.clone())),
            &req,
            &codec_ctx(fin_plugin_api::SourceClass::Registry),
        )
        .unwrap();
    assert_eq!(
        plan.source.registry_root_sha256.as_deref(),
        Some(t.root_sha256.as_str())
    );
}
