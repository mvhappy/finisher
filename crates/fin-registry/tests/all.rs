//! The integration tests of fin-registry, one binary (#1047): a test binary per file recompiled
//! the same generics at opt-level 3 19 times. Every tests/*.rs is a module here or a [[test]] of
//! its own in Cargo.toml (scripts/check-test-binaries.mjs). Mod lines only.
#[path = "advisories.rs"]
mod advisories;
#[path = "command_names.rs"]
mod command_names;
#[path = "critical_keys.rs"]
mod critical_keys;
#[path = "editor.rs"]
mod editor;
#[path = "fetch.rs"]
mod fetch;
#[path = "host_api_early.rs"]
mod host_api_early;
#[path = "http_transport.rs"]
mod http_transport;
#[path = "key_permissions.rs"]
mod key_permissions;
#[path = "package.rs"]
mod package;
#[path = "plan.rs"]
mod plan;
#[path = "plan_agent_access.rs"]
mod plan_agent_access;
#[path = "plan_agent_content.rs"]
mod plan_agent_content;
#[path = "plan_workflows.rs"]
mod plan_workflows;
#[path = "registry.rs"]
mod registry;
#[path = "search_node.rs"]
mod search_node;
#[path = "search_requires.rs"]
mod search_requires;
#[path = "store.rs"]
mod store;
#[path = "store_tree.rs"]
mod store_tree;
mod support;
#[path = "tuf_attacks.rs"]
mod tuf_attacks;
#[path = "tuf_freshness.rs"]
mod tuf_freshness;
#[path = "tuf_happy.rs"]
mod tuf_happy;
#[path = "tuf_rotation.rs"]
mod tuf_rotation;
