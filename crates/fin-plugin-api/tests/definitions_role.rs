//! The role schema in Rust (8J Task 7; plugins-first-class §3.2 "Where the schemas live"): every
//! bundled role parses, the refusal corpus is refused field by field with the reason finisherd
//! sees (`test/agent-roles-rust.test.ts` reads the same table), the hash is RFC 8785's, and the
//! type exports a JSON Schema for `@finisher/core-types`.

use crate::definitions_corpus;

use definitions_corpus::{Kind, bundled, cases};
use fin_plugin_api::canonical_sha256;
use fin_plugin_api::definitions::{NEVER_SESSION_SCOPES, ROLE_TOOLS, RoleDefinition, parse_role};

#[test]
fn every_bundled_role_parses_in_rust() {
    let roles = bundled("roles");
    assert_eq!(roles.len(), 7, "the seven bundled roles");
    for (file, text) in roles {
        let parsed = parse_role(&text).unwrap_or_else(|p| panic!("{file}: {p:?}"));
        assert_eq!(format!("{}.json", parsed.definition.name), file);
        assert_eq!(parsed.sha256, canonical_sha256(&text).unwrap(), "{file}");
    }
    let critic = parse_role(&bundled("roles")["critic.json"]).unwrap();
    assert_eq!(critic.definition.critic, Some(true));
}

#[test]
fn role_corpus_refused_with_its_reason() {
    let mut n = 0;
    for c in cases(Kind::Role) {
        let p = parse_role(&c.text).expect_err(&c.label);
        assert_eq!(
            (p.field.as_str(), p.reason.as_str()),
            (c.field.as_str(), c.reason.as_str()),
            "{}: {}",
            c.label,
            p.message
        );
        assert!(!p.message.is_empty(), "{}", c.label);
        n += 1;
    }
    assert!(n >= 20);
}

#[test]
fn role_rule_default_id_refused() {
    let text = definitions_corpus::with_patch(
        Kind::Role,
        serde_json::json!({ "rules": [{ "id": "default.render-long-draft", "effect": "ask", "command": "render" }] }),
    );
    let p = parse_role(&text).unwrap_err();
    assert_eq!(p.field, "rules[0].id");
    assert_eq!(p.reason, "reservedId");
    // A `default` that is not the reserved prefix is a role's own id.
    let ok = definitions_corpus::with_patch(
        Kind::Role,
        serde_json::json!({ "rules": [{ "id": "defaults-off", "effect": "ask", "command": "render" }] }),
    );
    parse_role(&ok).unwrap();
}

#[test]
fn role_skill_may_name_a_pack_topic() {
    // 8J Task 11 (OD9 lifted): `prompt.skills` names a bundled topic by slug or a pack's by its
    // qualified id; whether either exists is checked at use, never here.
    let patch = |skills: serde_json::Value| {
        definitions_corpus::with_patch(
            Kind::Role,
            serde_json::json!({ "prompt": { "text": "t", "skills": skills } }),
        )
    };
    parse_role(&patch(serde_json::json!([
        "timeline-basics",
        "@acme/cuts:rough-cut"
    ])))
    .unwrap();
    for bad in [
        "@acme/cuts",
        "@acme:rough-cut",
        "acme/cuts:rough-cut",
        "@Acme/cuts:rough-cut",
        "@acme/cuts:Rough",
        "@acme/cuts:",
        "@/cuts:a",
        "@acme/cuts:a:b",
        // A publisher of one character is no plugin id (`ContentRef`, as `spawn.roles` reads it).
        "@a/cuts:rough-cut",
    ] {
        let p = parse_role(&patch(serde_json::json!([bad]))).unwrap_err();
        assert_eq!(
            (p.field.as_str(), p.reason.as_str()),
            ("prompt.skills[0]", "pattern"),
            "{bad}"
        );
    }
}

#[test]
fn ts_and_rust_role_hash_equal() {
    // The hash is the canonical form's: a key-reordered, re-spaced copy hashes the same.
    for (file, text) in bundled("roles") {
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let reordered = definitions_corpus::reversed_keys(&v);
        assert_ne!(reordered, text);
        assert_eq!(
            parse_role(&reordered).unwrap().sha256,
            parse_role(&text).unwrap().sha256,
            "{file}"
        );
    }
}

#[test]
fn role_schema_exports_json_schema() {
    let schema = schemars::schema_for!(RoleDefinition);
    let v = serde_json::to_value(&schema).unwrap();
    assert_eq!(v["additionalProperties"], false);
    let props = v["properties"].as_object().unwrap();
    for k in [
        "name",
        "title",
        "prompt",
        "modeCeiling",
        "defaultMode",
        "models",
        "rules",
        "tools",
        "budget",
        "spawn",
        "critic",
    ] {
        assert!(props.contains_key(k), "{k}");
    }
    let required: Vec<&str> = v["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert!(!required.contains(&"spawn") && !required.contains(&"critic"));
    assert_eq!(props["name"]["pattern"], "^[a-z][a-z0-9]*(-[a-z0-9]+)*$");
}

#[test]
fn role_vocabularies() {
    for t in [
        "fin",
        "workspace_read",
        "workspace_write",
        "workspace_list",
        "Read",
        "Edit",
        "Write",
        "Grep",
        "Glob",
        "Bash",
        "WebFetch",
        "WebSearch",
    ] {
        assert!(ROLE_TOOLS.contains(&t), "{t}");
    }
    // Mirrored from the contracts' scope table (`scripts/registries/role-scopes.mjs`).
    for s in [
        "agent.approve",
        "plugin.install",
        "review.decide",
        "branch.protected",
    ] {
        assert!(NEVER_SESSION_SCOPES.contains(&s), "{s}");
    }
    assert!(!NEVER_SESSION_SCOPES.contains(&"agent.run"));
}

/// 8J Task 9 (plugins-first-class §3.2): a spawn entry is a local name or another pack's
/// qualified id, checked at use; anything else is refused at parse.
#[test]
fn spawn_roles_local_or_qualified() {
    let with = |roles: serde_json::Value| {
        parse_role(&definitions_corpus::with_patch(
            Kind::Role,
            serde_json::json!({ "spawn": { "roles": roles } }),
        ))
    };
    with(serde_json::json!([
        "helper",
        "@finisher/agents:fixer",
        "@someone/pack:a-b"
    ]))
    .unwrap();
    for bad in [
        "Helper",
        "@finisher/agents:",
        "@finisher:fixer",
        "finisher/agents:fixer",
        "@a/b:c:d",
        "@x/agents:fixer",
    ] {
        let p = with(serde_json::json!(["helper", bad])).expect_err(bad);
        assert_eq!(
            (p.field.as_str(), p.reason.as_str()),
            ("spawn.roles[1]", "pattern"),
            "{bad}"
        );
    }
}

/// finisherd's `KNOWN_TOOLS` (`agent/roles.ts`, the tool names its adapters map) is this crate's
/// `ROLE_TOOLS`, both ways: a tool one side knows and the other refuses would be a role that loads
/// here and fails there, or the reverse.
#[test]
fn role_tools_match_finisherd_known_tools() {
    let path = format!(
        "{}/../../apps/finisherd/src/agent/roles.ts",
        env!("CARGO_MANIFEST_DIR")
    );
    let ts = std::fs::read_to_string(path).unwrap();
    let start = ts
        .find("export const KNOWN_TOOLS")
        .expect("KNOWN_TOOLS in roles.ts");
    let set = &ts[start..start + ts[start..].find("]);").expect("the set's end")];
    let mut known: Vec<&str> = set.split('"').skip(1).step_by(2).collect();
    let mut rust: Vec<&str> = ROLE_TOOLS.to_vec();
    known.sort();
    rust.sort();
    assert_eq!(known, rust);
}
