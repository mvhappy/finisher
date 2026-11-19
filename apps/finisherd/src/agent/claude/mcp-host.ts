// The `finisher` SDK MCP server (plan 7D Decision 10): the one host `finisherd` serves over
// `mcp_message` control requests, as the Agent SDK's in-process servers are served. The launch
// declares it on every OS (`--mcp-config`, type `sdk`); what it lists is the instance's
// `mcpTools`: `approve` on the documented permission-prompt fallback, nothing otherwise. Since
// 7D Task 20 (owner Q-C, 2026-11-18) it serves no shell: Claude Code's own `Bash` runs commands.
//
// - **The handshake** (`handshake`, answered at once by the instance, before and after the
//   first-turn gate): `initialize` (the CLI's `protocolVersion` echoed: verified on 2.1.321, 7D
//   Task 0, "2025-11-25"), every `notifications/*`, `tools/list` of the instance's tools; any
//   other method is JSON-RPC `-32601`, a message for another server an `error` answer.
// - **`tools/call`** (`RequestPort.request`, behind the gate like any CLI request): `approve`
//   (Decision 10's documented fallback) goes to the permissions port (`permissions.ts`); any
//   other name is `-32602` (MCP: an unknown tool).
import type { ProviderEvent } from "@finisher/contracts";
import { MCP_SERVER } from "./launch.ts";
import type { McpReply } from "./protocol.ts";
import type { RequestPort } from "./session.ts";

/** An MCP `tools/call`: a CLI request like `can_use_tool`, never part of the handshake. */
export const isMcpToolCall = (message: unknown): boolean => typeof message === "object" && message !== null && (message as { method?: unknown }).method === "tools/call";

/** JSON with object keys sorted, so the same input matches whatever order its keys came in. */
const stable = (v: unknown): string => {
  if (Array.isArray(v)) return `[${v.map(stable).join(",")}]`;
  if (typeof v === "object" && v !== null) {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o).sort().map((k) => `${JSON.stringify(k)}:${stable(o[k])}`).join(",")}}`;
  }
  return JSON.stringify(v) ?? "null";
};
/** One call as a key: its tool and input. */
export const callKey = (tool: string, input: unknown) => `${tool}\u0000${stable(input)}`;

const MCP_TOOL_SCHEMAS: Readonly<Record<string, { description: string; inputSchema: Record<string, unknown> }>> = {
  approve: {
    description: "Asks Finisher whether a tool call may run.",
    inputSchema: { type: "object", properties: { tool_name: { type: "string" }, input: { type: "object" }, tool_use_id: { type: "string" } }, required: ["tool_name", "input"] },
  },
};

/**
 * The answer to one handshake `mcp_message` for the `finisher` server (module docs): the
 * probe's and every instance's. `tools/call` is the session's (`mcpHost`).
 */
export function mcpReply(serverName: string, message: unknown, mcpTools: readonly string[]): McpReply | { readonly error: string } {
  if (serverName !== MCP_SERVER) return { error: `no MCP server named ${serverName.slice(0, 64)}` };
  const m = (typeof message === "object" && message !== null ? message : {}) as { method?: unknown; id?: unknown; params?: { protocolVersion?: unknown } };
  const id = m.id ?? null;
  const ok = (result: unknown): McpReply => ({ mcp_response: { jsonrpc: "2.0", id, result } });
  const method = typeof m.method === "string" ? m.method : "";
  if (method === "initialize") {
    const protocolVersion = typeof m.params?.protocolVersion === "string" ? m.params.protocolVersion : "2025-11-25";
    return ok({ protocolVersion, capabilities: { tools: {} }, serverInfo: { name: MCP_SERVER, version: "1.0.0" } });
  }
  if (method.startsWith("notifications/")) return { mcp_response: { jsonrpc: "2.0", result: {} } };
  if (method === "tools/list") {
    const prefix = `mcp__${MCP_SERVER}__`;
    const tools = mcpTools.filter((t) => t.startsWith(prefix)).map((t) => t.slice(prefix.length)).filter((t) => Object.hasOwn(MCP_TOOL_SCHEMAS, t));
    return ok({ tools: tools.map((name) => ({ name, ...MCP_TOOL_SCHEMAS[name]! })) });
  }
  return { mcp_response: { jsonrpc: "2.0", id, error: { code: -32601, message: `method not served here: ${method.slice(0, 64)}` } } };
}

/** The host as an instance uses it: a `RequestPort` that also answers the handshake. */
export interface McpHostPort extends RequestPort {
  handshake(serverName: string, message: unknown): McpReply | { readonly error: string };
  /** The turn's `result`: the port forgets the turn's prompts. */
  turnEnded(): readonly ProviderEvent[];
  /** The instance ended. */
  closed(): void;
}

export interface McpHostOptions {
  /** The instance's `mcp__finisher__*` tools (`LaunchPlan.mcpTools`): what `tools/list` names. */
  readonly mcpTools: readonly string[];
}

/** The `finisher` server of one instance, over `port` (its permissions: `claudePermissions()`). */
export function mcpHost(port: RequestPort, o: McpHostOptions): McpHostPort {
  return {
    handshake: (serverName, message) => mcpReply(serverName, message, o.mcpTools),
    request: (id, r) => port.request(id, r),
    respond: (id, a) => port.respond(id, a),
    cancel: (requestId) => port.cancel(requestId),
    ...(port.asked === undefined ? {} : { asked: port.asked }),
    ...(port.approved === undefined ? {} : { approved: port.approved }),
    ...(port.prompted === undefined ? {} : { prompted: port.prompted }),
    ...(port.refused === undefined ? {} : { refused: port.refused }),
    turnEnded: () => [...(port.turnEnded?.() ?? [])],
    closed: () => {},
  };
}
