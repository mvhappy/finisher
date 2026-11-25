// Registry names → tool names for a model API or an MCP client (arch D54, #325; agent spec §4.3).
// A registry name (`clip.insert`, `plugin:@pub/name/cmd`) is not a legal tool name, so the
// mapping is part of the contract: fixed and tested here (`tool-names.test.ts`, with
// `crates/fin`'s `registry_names_tests.rs` over the shared `tool-names.vectors.json`), consumed
// by whoever offers commands as tools (nobody yet: the built-in loop has one `fin` tool and
// `fin mcp` is deferred, 7G OD8).
import { FinError } from "./errors.ts";
import { PLUGIN_COMMAND_NAME } from "./plugin-commands.ts";
import { REGISTRY, type Registry, resolveCommand } from "./registry.ts";

/**
 * Our limit. The Anthropic Messages API and MCP take 128 (Claude Code 128 for the whole
 * `mcp__<server>__<tool>`); 48 leaves room for a client that adds a prefix such as
 * `mcp__finisher__` (15 characters) and calls an API capped at 64, such as an OpenAI function.
 */
export const TOOL_NAME_MAX = 48;

/** The grammar every tool name we hand out fits: the model APIs' and MCP's intersection, ≤ 48. */
export const TOOL_NAME = /^[A-Za-z0-9_-]{1,48}$/;

/** A hash of bytes as lower-case hex (the server passes `@finisher/fin-node`'s `blake3Hex`). */
export type HexHash = (bytes: Uint8Array) => string;

/**
 * Characters of `<pub>_<name>_<cmd>` a hashed plugin tool name keeps, less a trailing `_` (so a
 * name never holds `__`, a client's `mcp__<server>__<tool>` delimiter): `x_` + 26 or 25 + `_` + 16
 * = 45 or 44.
 */
const KEEP = 26;
const DIGITS = 16;
const HEX = /^[0-9a-f]{16}/;

function pluginToolName(name: string, hash: HexHash): string {
  // `plugin:@pub/name/cmd`: each part `[a-z0-9-]`, so `_` keeps the parts apart.
  const flat = name.slice("plugin:@".length).replaceAll("/", "_");
  if (flat.length + 2 <= TOOL_NAME_MAX) return `x_${flat}`;
  const hex = hash(new TextEncoder().encode(name));
  if (!HEX.test(hex)) throw new Error(`toolNameOf: the hash of ${name} is not lower-case hex`);
  return `x_${flat.slice(0, KEEP).replace(/_$/, "")}_${hex.slice(0, DIGITS)}`;
}

/**
 * The tool name of a registry name: a built-in command's is its **id** with `.` → `_` (the
 * export's `toolName`; a rename or an alias never changes it); a plugin command
 * `plugin:@pub/name/cmd` is `x_pub_name_cmd` when that fits 48 characters, else
 * `x_<its first 26 characters, less a trailing _>_<the first 16 hex digits of hash(the name's
 * UTF-8)>`. Anything
 * else (a `tool:` or `rpc:` name, an unknown command, the plugin pattern row) has none.
 */
export function toolNameOf(name: string, hash: HexHash, registry: Registry = REGISTRY): string | undefined {
  if (PLUGIN_COMMAND_NAME.test(name)) return pluginToolName(name, hash);
  const r = resolveCommand(name, registry);
  return r.kind === "unknown" ? undefined : r.command.toolName;
}

/**
 * `toolName → registry name` (a built-in's current name) for the commands offered as tools. The
 * reverse is by this table, never by parsing a tool name. Two names with one tool name are refused
 * (`TOOL_NAME_COLLISION`, both names in `details`), as is a name with no tool name.
 */
export function toolTable(names: Iterable<string>, hash: HexHash, registry: Registry = REGISTRY): ReadonlyMap<string, string> {
  const table = new Map<string, string>();
  for (const spelling of names) {
    const tool = toolNameOf(spelling, hash, registry);
    if (tool === undefined) throw new Error(`toolTable: ${spelling} has no tool name`);
    // A built-in by its current name, so its alias is the same command, not a collision.
    const r = resolveCommand(spelling, registry);
    const name = r.kind === "unknown" ? spelling : r.command.name;
    const other = table.get(tool);
    if (other !== undefined && other !== name) {
      throw new FinError({
        code: "TOOL_NAME_COLLISION",
        message: `${other} and ${name} both map to the tool name ${tool}`,
        details: { toolName: tool, names: [other, name] },
      });
    }
    table.set(tool, name);
  }
  return table;
}
