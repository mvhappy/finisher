//! Command names across versions (#727, the owner's decisions (a) and (b) on #550): the publish
//! gate against every published version (yanked ones count; a first publish has nothing to
//! compare), and the host's plan against its record (re-pointing on every plan, the window on a
//! registry update against the installed manifest).

use crate::support;

use fin_registry::editor::EditorError;
use fin_registry::package::pack;
use fin_registry::plan::{InstalledPlugin, NameSet, PlanInput, PlanRequest, SourceKind};
use serde_json::{Value, json};
use support::plans::*;
use support::tuf::Reg;

type Cmds<'a> = &'a [(&'a str, &'a [(&'a str, &'a str)])];

/// `@acme/tool` `version` with `commands` (`[name, [(alias, state)]]`).
fn tool(version: &str, commands: Cmds) -> Value {
    let mut m = code("@acme/tool", version, json!([]));
    let list: Vec<Value> = commands
        .iter()
        .map(|(name, aliases)| {
            let a: Vec<Value> = aliases.iter().map(|(n, s)| json!({ "name": n, "state": s })).collect();
            json!({ "name": name, "title": "cmd.title", "args": { "type": "object", "additionalProperties": false }, "aliases": a })
        })
        .collect();
    m["contributes"] = json!({ "commands": list });
    m["hostApi"] = json!("^1.6");
    m["requires"] = json!(["kind:commands", "field:commands[].aliases"]);
    m["messages"] = json!("i18n");
    m["locales"] = json!(["en"]);
    m
}

fn files() -> Vec<(&'static str, Vec<u8>)> {
    let mut f = default_files();
    f.push(("i18n/en.json", br#"{"cmd.title": "A command"}"#.to_vec()));
    f
}

/// The details are what the catalogue's typed row takes.
fn typed(code: &str, details: &serde_json::Map<String, Value>) {
    let row = fin_errors::find(code).unwrap();
    assert_eq!(
        (row.check)(&Value::Object(details.clone())),
        Ok(()),
        "{details:?}"
    );
}

struct Gate {
    r: Reg,
    key: fin_registry::editor::SigningKey,
}

impl Gate {
    fn new() -> Gate {
        let mut r = Reg::new(None);
        let key = r.publisher("acme");
        Gate { r, key }
    }

    fn publish(&mut self, version: &str, commands: Cmds) -> Result<(), EditorError> {
        self.publish_removing(version, commands, &[])
    }

    /// Publishes with `removes` declared (`fin-plugin registry publish --removes`, #747).
    fn publish_removing(
        &mut self,
        version: &str,
        commands: Cmds,
        removes: &[&str],
    ) -> Result<(), EditorError> {
        let fx_dir = self.r.tmp.path().join(format!("src-{version}"));
        let m = serde_json::to_vec(&tool(version, commands)).unwrap();
        let mut all: Vec<(&str, &[u8])> = vec![("finisher-plugin.json", &m)];
        let f = files();
        all.extend(f.iter().map(|(p, b)| (*p, b.as_slice())));
        support::write_tree(&fx_dir, &all);
        let out = self.r.tmp.path().join(format!("tool-{version}.finpkg"));
        pack(&fx_dir, &["bin/tool".to_string()], &out).unwrap();
        let removes = removes.iter().map(|r| r.to_string()).collect();
        self.r
            .b
            .publish_removing(&out, &self.key, &removes)
            .map(|_| ())
    }
}

#[test]
fn the_publish_gate_compares_with_every_published_version() {
    let mut g = Gate::new();
    // A first publish has nothing to compare: any names.
    g.publish("1.0.0", &[("tidy", &[("clean", "live")]), ("sort", &[])])
        .unwrap();
    // A rename keeping the old name live, in a minor.
    g.publish(
        "1.1.0",
        &[
            ("sweep", &[("tidy", "live"), ("clean", "live")]),
            ("sort", &[]),
        ],
    )
    .unwrap();
    // A plain rename (`sort` gone, `order` new) is `noAlias`, and in a minor too early (#747).
    let e = g
        .publish(
            "1.2.0",
            &[
                ("sweep", &[("tidy", "live"), ("clean", "live")]),
                ("order", &[]),
            ],
        )
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_RENAMED");
    assert_eq!(e.details["from"], "1.1.0");
    assert_eq!(
        e.details["changes"],
        json!([
            { "reason": "noAlias", "name": "sort", "command": "order" },
            { "reason": "removedEarly", "name": "sort", "command": "sort" }
        ])
    );
    typed(&e.code, &e.details);
    assert!(e.fix.is_some());
    // Retiring `clean` in a minor is too early; at 2.0.0 it may.
    let e = g
        .publish(
            "1.2.0",
            &[
                ("sweep", &[("tidy", "live"), ("clean", "retired")]),
                ("sort", &[]),
            ],
        )
        .unwrap_err();
    assert_eq!(e.details["changes"][0]["reason"], "retiredEarly");
    g.publish(
        "2.0.0",
        &[
            ("sweep", &[("tidy", "retired"), ("clean", "retired")]),
            ("sort", &[]),
        ],
    )
    .unwrap();
    // Giving `clean` to `sort` re-points it, whichever version is compared.
    let e = g
        .publish(
            "2.1.0",
            &[
                ("sweep", &[("tidy", "retired")]),
                ("sort", &[("clean", "live")]),
            ],
        )
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_REPOINTED");
    assert_eq!(
        e.details["names"],
        json!([{ "name": "clean", "command": "sort", "was": "sweep" }])
    );
    typed(&e.code, &e.details);
    // A backport below every later version is held to re-pointing only.
    g.publish("1.0.1", &[("tidy", &[("clean", "live")]), ("sort", &[])])
        .unwrap();
    let e = g
        .publish("1.0.2", &[("tidy", &[]), ("sort", &[("clean", "live")])])
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_REPOINTED");
}

#[test]
fn a_yanked_version_is_still_history() {
    let mut g = Gate::new();
    g.publish("1.0.0", &[("tidy", &[])]).unwrap();
    g.publish("1.1.0", &[("tidy", &[("z", "live")]), ("sort", &[])])
        .unwrap();
    g.r.b
        .yank(
            "@acme/tool",
            &semver::Version::parse("1.1.0").unwrap(),
            &g.key,
        )
        .unwrap();
    // `z` names `tidy` in the yanked 1.1.0: it cannot be given to `sort`.
    let e = g
        .publish("1.2.0", &[("tidy", &[]), ("sort", &[("z", "live")])])
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_REPOINTED");
    // The version before is the yanked 1.1.0: dropping its alias `z` is refused too.
    let e = g
        .publish("1.2.0", &[("tidy", &[]), ("sort", &[])])
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_RENAMED");
    assert_eq!(e.details["from"], "1.1.0");
    assert_eq!(e.details["changes"][0]["reason"], "dropped");
}

fn installed(fx: &Fx, version: &str, commands: Cmds) -> InstalledPlugin {
    // The installed version's manifest in the store, where the plan reads it.
    let dir = format!("store/@acme/tool/{version}");
    let at = fx.plugins().join(&dir);
    std::fs::create_dir_all(&at).unwrap();
    std::fs::write(
        at.join("finisher-plugin.json"),
        serde_json::to_vec(&tool(version, commands)).unwrap(),
    )
    .unwrap();
    InstalledPlugin {
        id: "@acme/tool".into(),
        version: version.into(),
        kind: fin_plugin_api::PluginKind::Code,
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

fn set(command: &str, spellings: &[&str]) -> NameSet {
    NameSet {
        command: command.into(),
        spellings: spellings.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn the_host_plan_refuses_re_pointing_and_holds_an_update_to_the_window() {
    let fx = Fx::new();
    let f = files();
    let plan = |next: Cmds,
                version: &str,
                from: Option<InstalledPlugin>,
                sets: Vec<NameSet>,
                downgrade: bool| {
        let t = fx.target(&tool(version, next), &f);
        let req = PlanRequest {
            id: "@acme/tool".into(),
            update: from.is_some(),
            installed: from,
            command_sets: sets,
            allow_downgrade: downgrade,
            version: downgrade.then(|| semver::Version::parse(version).unwrap()),
            ..Default::default()
        };
        fx.plan(PlanInput::Registry(Box::new(t)), &req)
    };
    let recorded = || vec![set("a", &["a", "z"]), set("c", &["c"])];
    // After an uninstall (nothing installed), the record still refuses `z` for `c`.
    let e = plan(
        &[("a", &[]), ("c", &[("z", "live")])],
        "2.0.0",
        None,
        recorded(),
        false,
    )
    .unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_REPOINTED");
    assert_eq!(
        e.details["names"],
        json!([{ "name": "z", "command": "c", "was": "a" }])
    );
    typed(&e.code, &e.details);
    assert!(
        plan(
            &[("a", &[("z", "live")]), ("c", &[])],
            "2.0.0",
            None,
            recorded(),
            false
        )
        .is_ok()
    );
    // An update retiring `z` in a minor, or dropping it: the window against the installed manifest.
    let from = || installed(&fx, "1.0.0", &[("a", &[("z", "live")]), ("c", &[])]);
    let e = plan(
        &[("a", &[("z", "retired")]), ("c", &[])],
        "1.1.0",
        Some(from()),
        recorded(),
        false,
    )
    .unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_RENAMED");
    assert_eq!(
        (
            e.details["from"].clone(),
            e.details["changes"][0]["reason"].clone()
        ),
        (json!("1.0.0"), json!("retiredEarly"))
    );
    typed(&e.code, &e.details);
    assert_eq!(
        plan(
            &[("a", &[]), ("c", &[])],
            "1.1.0",
            Some(from()),
            recorded(),
            false
        )
        .unwrap_err()
        .details["changes"][0]["reason"],
        "dropped"
    );
    assert!(
        plan(
            &[("a", &[("z", "retired")]), ("c", &[])],
            "2.0.0",
            Some(from()),
            recorded(),
            false
        )
        .is_ok()
    );
    // A removed command alone, even in a minor, is the plan's warning, not a refusal (#747 holds
    // removals at the publish gate only); a downgrade is not held to the window.
    assert!(
        plan(
            &[("a", &[("z", "live")])],
            "1.1.0",
            Some(from()),
            recorded(),
            false
        )
        .is_ok()
    );
    let newer = installed(&fx, "2.0.0", &[("a", &[("z", "retired")]), ("c", &[])]);
    assert!(
        plan(
            &[("a", &[("z", "live")]), ("c", &[])],
            "1.5.0",
            Some(newer),
            recorded(),
            true
        )
        .is_ok()
    );
}

#[test]
fn a_backport_must_let_the_next_higher_version_follow_it() {
    let mut g = Gate::new();
    g.publish("1.0.0", &[("a", &[])]).unwrap();
    g.publish("2.0.0", &[("a", &[])]).unwrap();
    // 1.1.0 renames `a` to `b` (keeping `a` live); 2.0.0 names `a` again and drops `b`, so a
    // host on 1.1.0 could never update to 2.0.0.
    let e = g.publish("1.1.0", &[("b", &[("a", "live")])]).unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_RENAMED");
    assert_eq!(e.details["from"], "2.0.0");
    assert_eq!(
        e.details["changes"],
        json!([{ "reason": "dropped", "name": "b", "command": "a" }])
    );
    typed(&e.code, &e.details);
    g.publish("1.1.0", &[("a", &[])]).unwrap();
}

#[test]
fn a_backport_is_held_to_the_removal_window_against_the_next_version() {
    // The next version lacks a command the backport adds: it would go in a minor.
    let mut g = Gate::new();
    g.publish("1.0.0", &[("tidy", &[])]).unwrap();
    g.publish("1.2.0", &[("tidy", &[])]).unwrap();
    let e = g
        .publish("1.1.0", &[("tidy", &[]), ("scrub", &[])])
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_RENAMED");
    assert_eq!(e.details["from"], "1.2.0");
    assert_eq!(
        e.details["changes"],
        json!([{ "reason": "removedEarly", "name": "scrub", "command": "scrub" }])
    );
    typed(&e.code, &e.details);
    g.publish("1.1.0", &[("tidy", &[])]).unwrap();
    // A first version published below one that lacks its command.
    let mut g = Gate::new();
    g.publish("1.1.0", &[("sort", &[])]).unwrap();
    let e = g
        .publish("1.0.0", &[("sort", &[]), ("tidy", &[])])
        .unwrap_err();
    assert_eq!(
        e.details["changes"],
        json!([{ "reason": "removedEarly", "name": "tidy", "command": "tidy" }])
    );
    // Below a major that lacks it, the removal is in the window.
    g.publish("2.0.0", &[("sort", &[])]).unwrap();
    let mut g = Gate::new();
    g.publish("2.0.0", &[("sort", &[])]).unwrap();
    g.publish("1.0.0", &[("sort", &[]), ("tidy", &[])]).unwrap();
}

#[test]
fn a_retired_name_is_never_revived_across_versions() {
    let mut g = Gate::new();
    g.publish("1.0.0", &[("tidy", &[("x", "retired")]), ("sort", &[])])
        .unwrap();
    // `tidy` removed with its names (a removal alone is allowed in a major), then brought back
    // with `x` live.
    g.publish("2.0.0", &[("sort", &[])]).unwrap();
    let e = g
        .publish("2.1.0", &[("sort", &[]), ("tidy", &[("x", "live")])])
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_RENAMED");
    assert_eq!(
        e.details["changes"],
        json!([{ "reason": "revived", "name": "x", "command": "tidy" }])
    );
    g.publish("2.1.0", &[("sort", &[]), ("tidy", &[("x", "retired")])])
        .unwrap();
}

#[test]
fn a_rename_without_an_alias_offers_the_alias_or_a_declared_removal() {
    let mut g = Gate::new();
    g.publish("1.0.0", &[("tidy", &[])]).unwrap();
    let e = g.publish("2.0.0", &[("sweep", &[])]).unwrap_err();
    assert_eq!(e.details["changes"][0]["reason"], "noAlias");
    let fix = e.fix.as_deref().unwrap();
    assert!(fix.contains("as an alias"), "{fix}");
    assert!(fix.contains("--removes <name>"), "{fix}");
}

#[test]
fn a_declared_removal_passes_only_where_a_retire_does() {
    let mut g = Gate::new();
    g.publish("1.0.0", &[("tidy", &[]), ("sort", &[])]).unwrap();
    let swept: Cmds = &[("sort", &[]), ("sweep", &[])];
    // In a minor: too early, declared or not.
    let e = g.publish_removing("1.1.0", swept, &["tidy"]).unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_RENAMED");
    assert_eq!(
        e.details["changes"],
        json!([{ "reason": "removedEarly", "name": "tidy", "command": "tidy" }])
    );
    typed(&e.code, &e.details);
    // A plain removal (no new command) in a minor is too early as well.
    let e = g.publish("1.1.0", &[("sort", &[])]).unwrap_err();
    assert_eq!(e.details["changes"][0]["reason"], "removedEarly");
    // The wrong set: `sort` did not go, `tidy` (undeclared) went while `sweep` came.
    let e = g.publish_removing("2.0.0", swept, &["sort"]).unwrap_err();
    assert_eq!(
        e.details["changes"],
        json!([
            { "reason": "noAlias", "name": "tidy", "command": "sweep" },
            { "reason": "notRemoved", "name": "sort", "command": "sort" }
        ])
    );
    typed(&e.code, &e.details);
    // Undeclared in a major while a new command appears: still `noAlias`.
    let e = g.publish("2.0.0", swept).unwrap_err();
    assert_eq!(
        e.details["changes"],
        json!([{ "reason": "noAlias", "name": "tidy", "command": "sweep" }])
    );
    // Declared exactly, in a major: published.
    g.publish_removing("2.0.0", swept, &["tidy"]).unwrap();
    // The removed name is history: it cannot come back for another command.
    let e = g
        .publish("2.1.0", &[("sort", &[("tidy", "live")]), ("sweep", &[])])
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_COMMAND_REPOINTED");
    // Nothing before it, nothing to remove.
    let mut first = Gate::new();
    let e = first
        .publish_removing("1.0.0", &[("tidy", &[])], &["tidy"])
        .unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
    assert_eq!(e.details["reason"], "noVersionBefore");
}
