// A `finisherd` in a child process for the Claude Code crash tests (plan 7D Task 10, after 7A's
// SIGKILLed child server): `node claude-crash-child.ts <serverData> <projectDir> <point>
// [slowCallMs]` serves `<serverData>` (its `settings.json` names the fake CLI) with the agent
// profile not ready (`direct` mode), creates a project, starts a Claude Code session, waits for
// `<point>` and prints one JSON line `{"type":"point","sessionId","projectId"}`; then it waits to
// be killed. `slowCallMs` holds each `toolCall` node's append that long first (a server slow to
// store what the CLI announced). Points: `toolCall`, `toolResult` (the node is stored),
// `callRead` (the runtime read a `tool_use` 500 ms ago and has not stored its node yet: a long
// `slowCallMs`), `tx` (the session committed) or a file name under the session's workspace (the
// fake's shell wrote it), these two only once the `toolCall` node is stored as well. The Codex
// crash tests (plan 7E Task 13) start a Codex session instead: `FIN_CRASH_HARNESS=codex` and its
// model in `FIN_CRASH_MODEL` (the binary is `FIN_CODEX_BIN`, the user's home `HOME`).
import { existsSync } from "node:fs";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect } from "effect";
import type { AgentCore } from "../../src/agent/core.ts";
import { serve, StderrLogger } from "../../src/server.ts";
import { setSandboxStatusSource } from "../../src/sandbox/status.ts";
import { addAsset, commit, connectProved, ok, type ServerInfo, tx } from "./ndjson-client.ts";
import { deadline } from "./hang-guard.ts";

const [serverData, projectDir, point, slow] = process.argv.slice(2) as [string, string, string, string | undefined];
const slowCallMs = Number(slow ?? 0);
setSandboxStatusSource(() => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } }));

let core: AgentCore | undefined;
/** When the runtime read a `tool_use` and began storing its `toolCall` node (`slowCallMs`), and how many nodes the session had then. */
let callReadAt: number | undefined;
let nodesAtRead = 0;
/**
 * `slowCallMs` > 0: each `toolCall` append waits that long first. This wrapper is in front of
 * the store's own per-session queue, so the store would not keep a later append behind the held
 * one; the order holds because the runtime awaits each append in the session's order.
 */
function slowCalls(c: AgentCore): AgentCore {
  if (!(slowCallMs > 0)) return c;
  const append = c.store.appendNode.bind(c.store);
  c.store.appendNode = async (n) => {
    if (n.kind === "toolCall") {
      if (callReadAt === undefined) {
        callReadAt = Date.now();
        nodesAtRead = c.store.nodes(n.sessionId, 1, 1000).length;
      }
      await new Promise((r) => setTimeout(r, slowCallMs));
    }
    return append(n);
  };
  return c;
}
let ready!: (i: ServerInfo) => void;
const info = new Promise<ServerInfo>((r) => (ready = r));
Effect.runFork(
  serve({ serverData, onAgentCore: (c) => (core = slowCalls(c)), agents: { timers: false }, onReady: (i) => ready(i as ServerInfo) }).pipe(Effect.provide(StderrLogger)),
);
const local = await connectProved({ info: await info, serverData }, "local");
const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: projectDir, name: "P", rate: "30" })).projectId;
ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
const harness = process.env.FIN_CRASH_HARNESS ?? "claudeCode";
const model = process.env.FIN_CRASH_MODEL;
const s = ok<{ sessionInfo: Session }>(await local.call("agent.session.start", { projectId, harness, prompt: "trim c1", ...(model === undefined ? {} : { model }) })).sessionInfo;

// A `tx` or a file point is reached once the call's `toolCall` node is stored too: the CLI runs
// the shell as soon as it wrote the `tool_use` line, while the server reads that line and stores
// the node in its own time (the session's order), so on a loaded server the shell's file, or the
// commit of its `fin`, can come first. Killed then, the server never knew of the call, which is
// not the crash these points stand for (a call stored, then its shell or commit).
const has = (kind: string) => core!.store.nodes(s.id, 1, 1000).some((n) => n.kind === kind);
const reached = (): boolean => {
  if (point === "toolCall" || point === "toolResult") return has(point);
  if (point === "callRead") {
    if (callReadAt === undefined) return false;
    // Nothing of the session may be stored while its call is held (the prompt after it waits in
    // the session's order); held 500 ms past the read, a prompt answered or carded early shows.
    const later = core!.store.nodes(s.id, 1, 1000).slice(nodesAtRead);
    if (later.length > 0) throw new Error(`claude-crash-child: stored before the held toolCall: ${later.map((n) => n.kind).join(", ")}`);
    return Date.now() - callReadAt >= 500;
  }
  if (point === "tx") return core!.store.txsOfSession(s.id).length > 0 && has("toolCall");
  return existsSync(join(projectDir, "workspace", s.id, point)) && has("toolCall");
};
const end = deadline(30_000);
while (!reached()) {
  if (Date.now() > end) throw new Error(`claude-crash-child: ${point} not reached`);
  await new Promise((r) => setTimeout(r, 20));
}
process.stdout.write(`${JSON.stringify({ type: "point", sessionId: s.id, projectId })}\n`);
setInterval(() => {}, 60_000);
