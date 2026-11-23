//! Registry names in the tool-name grammars (arch D54, #325; agent spec §4.3): a command's id,
//! with `.` → `_`, is its tool name, so the name grammar keeps the mapping injective and inside
//! `^[A-Za-z0-9_-]{1,48}$`; plugin commands take `x_…` (`packages/contracts/src/tool-names.ts`),
//! which no built-in can take. The shared vectors pin the BLAKE3 bytes both sides hash.

use serde_json::Value;

use crate::registry::commands;

/// Our own tool-name limit: room for a client that adds a prefix such as `mcp__finisher__` (15)
/// and calls an API capped at 64, such as an OpenAI function.
const TOOL_NAME_MAX: usize = 48;

fn word(s: &str) -> bool {
    let mut b = s.bytes();
    matches!(b.next(), Some(b'a'..=b'z'))
        && b.all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

/// `^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)?$`: no `_`, so `.` → `_` is injective.
fn registry_name(s: &str) -> bool {
    match s.split_once('.') {
        Some((a, b)) => word(a) && word(b),
        None => word(s),
    }
}

fn tool_name(s: &str) -> bool {
    (1..=TOOL_NAME_MAX).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

#[test]
fn names_and_ids_fit_the_registry_name_grammar() {
    for c in commands() {
        assert!(registry_name(c.name), "{} breaks the name grammar", c.name);
        assert!(registry_name(c.id()), "{}: id {} breaks it", c.name, c.id());
        for a in c.aliases {
            assert!(
                registry_name(a.name),
                "{}: alias {} breaks it",
                c.name,
                a.name
            );
        }
    }
}

#[test]
fn groups_fit_the_tool_name_grammar_and_none_is_x() {
    let groups = commands().map(|c| c.group).chain(["plugin-command"]);
    for g in groups {
        assert!(word(g) && tool_name(g), "group {g} breaks the grammar");
        assert_ne!(g, "x", "x_ is the plugin commands' tool-name prefix");
    }
}

#[test]
fn every_command_has_a_distinct_tool_name_from_its_id() {
    let mut seen = std::collections::BTreeMap::new();
    for c in commands() {
        let t = c.tool_name();
        assert_eq!(t, c.id().replace('.', "_"), "{}", c.name);
        assert!(
            tool_name(&t),
            "{}: {t} breaks the tool-name grammar",
            c.name
        );
        assert!(
            !t.starts_with("x_"),
            "{}: x_ is the plugin commands'",
            c.name
        );
        if let Some(other) = seen.insert(t.clone(), c.name) {
            panic!("{} and {other} share the tool name {t}", c.name);
        }
    }
}

#[test]
fn the_export_carries_tool_names_and_the_pattern_row_none() {
    let reg = crate::commands::schema_registry::registry();
    for row in reg["commands"].as_array().unwrap() {
        let dynamic = row.get("dynamic") == Some(&Value::Bool(true));
        assert_eq!(row.get("toolName").is_none(), dynamic, "{}", row["name"]);
    }
}

/// Both sides hash the same bytes: the full digest of each vector is BLAKE3 over the name's
/// UTF-8, a built-in's tool name is its row's, a long plugin name ends in the digest's first 16.
#[test]
fn the_shared_vectors_hold() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/contracts/src/tool-names.vectors.json"
    );
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for v in doc["vectors"].as_array().unwrap() {
        let name = v["name"].as_str().unwrap();
        let tool = v["toolName"].as_str().unwrap();
        let digest = blake3::hash(name.as_bytes()).to_hex().to_string();
        assert_eq!(v["blake3"].as_str().unwrap(), digest, "{name}");
        assert!(tool_name(tool), "{name}: {tool}");
        if let Some(rest) = name.strip_prefix("plugin:") {
            let flat = rest.trim_start_matches('@').replace('/', "_");
            if flat.len() + 2 <= TOOL_NAME_MAX {
                assert_eq!(tool, format!("x_{flat}"), "{name}");
            } else {
                assert_eq!(
                    tool,
                    format!("x_{}_{}", flat[..26].trim_end_matches('_'), &digest[..16]),
                    "{name}"
                );
            }
        } else {
            let c = commands().find(|c| c.name == name).unwrap();
            assert_eq!(tool, c.tool_name(), "{name}");
        }
    }
}
