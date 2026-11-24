//! `agent.toolCall`, version 2 (arch D51; agent spec §12.2, "Design (2026-11-23, #322)"): the
//! entry in the provider-neutral shape of the `toolCall` node (§3.2). `tool` is the node's kind
//! (`AGENT_TOOLS`), `commands` the registry ids of the `fin` commands the call runs (in order, at
//! most [`MAX_TOOL_COMMANDS`]), `opaque` a shell line that may run `fin` in a way not read
//! statically. `argsHash` is unchanged from version 1: the hash of the raw input, so joins over
//! entries of both versions hold. The `args` content is `{commands: [{id, argv, args?}], raw:
//! {tool, input}}`.
//!
//! **Version 1** (`{tool, command?, ...}`, 7A) stays readable: [`AgentToolCallV1`] is a read-only
//! kind of the registry (`kinds.rs` `LEGACY_KINDS`), and the stored-entry read upcasts it
//! ([`AgentToolCallV1::upcast`]): no command → `commands: []`, one → `[it]`, `opaque: false`; its
//! `args` content (the raw input) is kept as stored, inline, as a blob or absent: nothing is
//! invented.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Body;
use super::agent::Provenance;
use crate::events::approx::approx_struct;
use crate::events::class::{Content, Hashed, IdRef, StoredName};
pub use crate::events::names::MAX_TOOL_COMMANDS;
use crate::events::names::{self, CLI_COMMANDS};

/// `agent.toolCall` (v2): the agent called a tool. `callId` is the `FIN_CALL` its `fin` run
/// carries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentToolCall {
    pub call_id: IdRef,
    pub turn_id: IdRef,
    // The call's kind (`AGENT_TOOLS`): the `toolCall` node's `kind`.
    #[serde(deserialize_with = "names::stored_agent_tool")]
    pub tool: StoredName,
    // The registry ids (`CLI_COMMANDS`) of the `fin` commands the call runs, in order; at most
    // `MAX_TOOL_COMMANDS`, checked when read (not a schema `maxItems`: the TypeScript generator
    // would write a 17-member tuple union).
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "names::stored_cli_commands"
    )]
    pub commands: Vec<StoredName>,
    // A shell line that may run `fin` in a way not read statically.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub opaque: bool,
    pub args_hash: Hashed,
    // The session's provenance (the agent-trace store's copy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Provenance")]
    pub provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Content<Body>", extend("x-fin-content" = "toolArgs"))]
    pub args: Option<Content<Body>>,
}
approx_struct!(AgentToolCall {
    call_id,
    turn_id,
    tool,
    commands,
    opaque,
    args_hash,
    provenance,
    args
});

/// `agent.toolCall` v1 as stored (read only): `command` names the `fin` command guessed from
/// the argv; `args` is the raw input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentToolCallV1 {
    pub call_id: IdRef,
    pub turn_id: IdRef,
    #[serde(deserialize_with = "names::stored_agent_tool")]
    pub tool: StoredName,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "stored_cli_command_opt"
    )]
    #[schemars(with = "StoredName")]
    pub command: Option<StoredName>,
    pub args_hash: Hashed,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Provenance")]
    pub provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Content<Body>", extend("x-fin-content" = "toolArgs"))]
    pub args: Option<Content<Body>>,
}

impl AgentToolCallV1 {
    /// The entry as v2 (module docs).
    pub fn upcast(self) -> AgentToolCall {
        AgentToolCall {
            call_id: self.call_id,
            turn_id: self.turn_id,
            tool: self.tool,
            commands: self.command.into_iter().collect(),
            opaque: false,
            args_hash: self.args_hash,
            provenance: self.provenance,
            args: self.args,
        }
    }
}

fn stored_cli_command_opt<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<StoredName>, D::Error> {
    Option::<String>::deserialize(d)?
        .map(|s| StoredName::read(&s, &CLI_COMMANDS).map_err(serde::de::Error::custom))
        .transpose()
}
