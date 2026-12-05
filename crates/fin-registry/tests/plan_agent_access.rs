//! "Agents may call this plugin unasked" in the install plan (8J Task 2, plugins-first-class
//! §14.0 answer 10): offered when the new version holds `net` or `secrets`, and reset to ask by an
//! update that widens what agents could reach unasked (`net` or `secrets` added, a `net` origin or
//! a `secrets` name added, `secrets` `brokered` → `raw`). The answer is the person's, so it is not
//! part of the digest.

use crate::support;

use fin_registry::plan::{
    AgentAccess, AgentsBase, InstallPlan, InstalledPlugin, PlanInput, PlanRequest, SourceKind,
    plan_digest,
};
use serde_json::{Value, json};
use support::plans::*;

const ID: &str = "@acme/tool";

fn net(origins: &[&str]) -> Value {
    json!({ "perm": "net", "origins": origins })
}

fn secrets(names: &[&str]) -> Value {
    json!({ "perm": "secrets", "names": names, "mode": "brokered" })
}

fn perms(v: Value) -> Vec<fin_plugin_api::Permission> {
    serde_json::from_value(v).unwrap()
}

/// A first install of `@acme/tool` 1.0.0 with `permissions`.
fn install_plan(fx: &Fx, permissions: Value) -> InstallPlan {
    let t = fx.target(&code(ID, "1.0.0", permissions), &default_files());
    fx.plan_target(t).unwrap()
}

/// An update from 1.0.0 (granted `old`, its record `unasked`) to 1.1.0 with `new`.
fn update_plan(fx: &Fx, old: Value, unasked: Option<bool>, new: Value) -> InstallPlan {
    let installed = InstalledPlugin {
        id: ID.into(),
        version: "1.0.0".into(),
        kind: fin_plugin_api::PluginKind::Code,
        source: SourceKind::Registry,
        registry_id: Some("team".into()),
        permissions: perms(old.clone()),
        tree_hash: "0".repeat(64),
        target_sha256: None,
        dir: "store/@acme/tool/x".into(),
        commands: Vec::new(),
        created: false,
    };
    let t = fx.target(&code(ID, "1.1.0", new), &default_files());
    let req = PlanRequest {
        id: ID.into(),
        update: true,
        installed: Some(installed),
        agents: Some(AgentsBase {
            unasked,
            permissions: perms(old),
        }),
        ..Default::default()
    };
    fx.plan(PlanInput::Registry(Box::new(t)), &req).unwrap()
}

#[test]
fn plan_offers_agent_access_for_net_or_secrets() {
    let fx = Fx::new();
    for p in [
        json!([net(&["https://a.example.org"])]),
        json!([{ "perm": "project:read" }, secrets(&["api-key"])]),
    ] {
        let plan = install_plan(&fx, p);
        assert_eq!(
            plan.agent_access,
            Some(AgentAccess {
                offered: true,
                current: None,
                reset: false
            })
        );
        let wire = serde_json::to_value(&plan).unwrap();
        assert_eq!(wire["agentAccess"], json!({ "offered": true }));
    }
}

#[test]
fn plan_omits_it_otherwise() {
    let fx = Fx::new();
    let plan = install_plan(&fx, json!([{ "perm": "project:read" }, { "perm": "gpu" }]));
    assert_eq!(plan.agent_access, None);
    assert!(
        serde_json::to_value(&plan)
            .unwrap()
            .get("agentAccess")
            .is_none()
    );
    // A content pack holds no permissions at all.
    let t = fx.target(&content("@acme/pack", "1.0.0"), &default_files());
    assert_eq!(fx.plan_target(t).unwrap().agent_access, None);
}

#[test]
fn update_adding_net_resets_to_ask() {
    let fx = Fx::new();
    let plan = update_plan(
        &fx,
        json!([secrets(&["api-key"])]),
        Some(true),
        json!([secrets(&["api-key"]), net(&["https://a.example.org"])]),
    );
    assert_eq!(
        plan.agent_access,
        Some(AgentAccess {
            offered: true,
            current: Some(true),
            reset: true
        })
    );
}

#[test]
fn update_adding_origin_resets() {
    let fx = Fx::new();
    let plan = update_plan(
        &fx,
        json!([net(&["https://a.example.org"])]),
        Some(true),
        json!([net(&["https://a.example.org", "https://b.example.org"])]),
    );
    assert!(plan.agent_access.unwrap().reset);
}

#[test]
fn update_adding_secret_name_resets() {
    let fx = Fx::new();
    let plan = update_plan(
        &fx,
        json!([secrets(&["api-key"])]),
        Some(true),
        json!([secrets(&["api-key", "other-key"])]),
    );
    assert!(plan.agent_access.unwrap().reset);
}

#[test]
fn update_secret_to_raw_resets() {
    // The same names, `brokered` → `raw`: the plugin now holds the secret's value itself.
    let fx = Fx::new();
    let plan = update_plan(
        &fx,
        json!([secrets(&["api-key"])]),
        Some(true),
        json!([{ "perm": "secrets", "names": ["api-key"], "mode": "raw" }]),
    );
    assert!(plan.agent_access.unwrap().reset);
    // `raw` → `brokered` narrows: the choice is kept.
    let plan = update_plan(
        &fx,
        json!([{ "perm": "secrets", "names": ["api-key"], "mode": "raw" }]),
        Some(true),
        json!([secrets(&["api-key"])]),
    );
    assert!(!plan.agent_access.unwrap().reset);
}

#[test]
fn update_keeping_grants_keeps_choice() {
    let fx = Fx::new();
    let old = json!([
        net(&["https://a.example.org"]),
        secrets(&["api-key", "other-key"])
    ]);
    // The same grants, and fewer: nothing new is reachable.
    for new in [
        old.clone(),
        json!([net(&["https://a.example.org"]), secrets(&["api-key"])]),
    ] {
        let plan = update_plan(&fx, old.clone(), Some(true), new);
        assert_eq!(
            plan.agent_access,
            Some(AgentAccess {
                offered: true,
                current: Some(true),
                reset: false
            })
        );
    }
    // A widening resets whatever the record is now: it may be set to unasked before approval.
    let plan = update_plan(
        &fx,
        old.clone(),
        Some(false),
        json!([net(&["https://a.example.org", "https://c.example.org"])]),
    );
    let a = plan.agent_access.unwrap();
    assert_eq!((a.current, a.reset), (Some(false), true));
    // An update that drops `net` and `secrets` offers nothing.
    let plan = update_plan(&fx, old, Some(true), json!([{ "perm": "project:read" }]));
    assert_eq!(plan.agent_access, None);
}

#[test]
fn digest_unchanged_by_answer() {
    let fx = Fx::new();
    let plan = update_plan(
        &fx,
        json!([net(&["https://a.example.org"])]),
        Some(true),
        json!([net(&["https://a.example.org"])]),
    );
    assert_eq!(plan.digest, plan_digest(&plan));
    // The record the plan shows, and whether it resets, are the person's, not the package's.
    let mut other = plan.clone();
    other.agent_access = Some(AgentAccess {
        offered: true,
        current: Some(false),
        reset: true,
    });
    assert_eq!(plan_digest(&other), plan.digest);
    other.agent_access = None;
    assert_eq!(plan_digest(&other), plan.digest);
}
