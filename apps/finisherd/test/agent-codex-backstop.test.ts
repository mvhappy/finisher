// The stray-call backstop for Codex (plan 7E Task 10; auto-modes plan AM-3, AM-4, AM-17, Q4(a)):
// `codex/backstop.ts` over decoded `item/completed` notifications, in both modes. The session
// cases through `fake-codex` are in `agent-codex-session.test.ts`.
import { FinError } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import { Effect } from "effect";
import { argvOf, type Asked, CodexBackstop } from "../src/agent/codex/backstop.ts";
import { type Callback, codexPermissions, CodexItems } from "../src/agent/codex/permissions.ts";
import type { CodexMode } from "../src/agent/codex/launch.ts";
import { decodeNotification, decodeServerRequest } from "../src/agent/codex/rpc.ts";

const T = "01a1d879-9522-7233-8cfb-c561a1b84de0";
const U = "01a1d879-95aa-7233-8cfb-c561a1b84de1";

function completed(item: Record<string, unknown>) {
  const n = decodeNotification("item/completed", { item, threadId: T, turnId: U, completedAtMs: 2 });
  if (n instanceof FinError || n.method !== "item/completed") throw new Error("not an item");
  return n.params.item;
}
const cmd = (id: string, status = "completed", command = "touch x") => completed({ type: "commandExecution", id, command, commandActions: [], cwd: "/w", status, source: "agent", exitCode: 0 });
const patch = (id: string, status = "completed") => completed({ type: "fileChange", id, status, changes: [{ path: "a.txt", kind: { type: "add" }, diff: "x\n" }] });

/** A port asked once about each of `asked` (a patch for an `fc` id, `patch`'s add of `a.txt`) that allowed `allowed`. */
const port = (asked: string[] = [], allowed: string[] = []) => ({
  callbacks: (id: string): Callback[] =>
    asked.includes(id)
      ? [id.startsWith("fc") ? { approvalId: null, kind: "patch", allowed: allowed.includes(id), paths: ["a.txt"], shown: [JSON.stringify(["a.txt", null, "add", "x\n"])] } : { approvalId: null, kind: "command", allowed: allowed.includes(id) }]
      : [],
});
const ALL = { commands: true, patches: true, webSearch: true };
const make = (mode: CodexMode, p: Asked = port(), tools = ALL, knownSafe?: (argv: readonly string[]) => boolean, items?: CodexItems) =>
  new CodexBackstop({ mode, tools, asked: p, ...(knownSafe === undefined ? {} : { knownSafe }), ...(items === undefined ? {} : { items }) });
const harness = (id: string) => ({ events: [{ type: "harnessDecision", providerId: id, decision: "allow", by: "harness" }] });

describe("the backstop per AM-4", () => {
  test("file_change_without_answered_approval_kills_instance: manual mode only", () => {
    expect(make("manual").completed(patch("fc1"))).toEqual({ stray: { tool: "apply_patch", itemId: "fc1", why: "unapproved" } });
    expect(make("manual").completed(cmd("c1"))).toEqual({ stray: { tool: "shell", itemId: "c1", why: "unapproved" } });
  });

  test("auto_file_change_in_workspace_is_harness_decided: no request, no review, no kill", () => {
    expect(make("auto").completed(patch("fc2"))).toEqual(harness("fc2"));
    expect(make("auto").completed(cmd("c2"))).toEqual(harness("c2"));
  });

  test("item_completed_after_finisher_declined_kills, in both modes", () => {
    for (const mode of ["auto", "manual"] as const) {
      expect(make(mode, port(["fc3"])).completed(patch("fc3")), mode).toEqual({ stray: { tool: "apply_patch", itemId: "fc3", why: "notAllowed" } });
      expect(make(mode, port(["c3"])).completed(cmd("c3")), mode).toEqual({ stray: { tool: "shell", itemId: "c3", why: "notAllowed" } });
    }
  });

  test("item_completed_while_request_pending_kills: asked and not (yet) allowed is not allowed", () => {
    // The port reports a waiting request as asked and not allowed.
    expect(make("manual", port(["c4"])).completed(cmd("c4", "failed"))).toEqual({ stray: { tool: "shell", itemId: "c4", why: "notAllowed" } });
  });

  test("an allowed call completes quietly in both modes; a declined or unfinished item is no completion", () => {
    for (const mode of ["auto", "manual"] as const) {
      expect(make(mode, port(["c5"], ["c5"])).completed(cmd("c5", "failed"))).toEqual({ events: [] });
      expect(make(mode, port(["fc5"])).completed(patch("fc5", "declined"))).toEqual({ events: [] });
      expect(make(mode).completed(cmd("c6", "inProgress"))).toEqual({ events: [] });
    }
  });

  test("a status this pin does not know is a completion (fail closed)", () => {
    expect(make("manual").completed(cmd("c7", "brandNewStatus"))).toEqual({ stray: { tool: "shell", itemId: "c7", why: "unapproved" } });
  });

  test("a call outside the launch is stray even when allowed", () => {
    const none = { commands: false, patches: false, webSearch: false };
    expect(make("auto", port(["c8"], ["c8"]), none).completed(cmd("c8"))).toEqual({ stray: { tool: "shell", itemId: "c8", why: "outsideLaunch" } });
    expect(make("auto", port(), none).completed(patch("fc8"))).toEqual({ stray: { tool: "apply_patch", itemId: "fc8", why: "outsideLaunch" } });
    expect(make("auto", port(), none).completed(completed({ type: "webSearch", id: "ws8", query: "q" }))).toEqual({ stray: { tool: "WebSearch", itemId: "ws8", why: "outsideLaunch" } });
    // With the tool on, a search is not routed: nothing to record, never stray.
    expect(make("manual").completed(completed({ type: "webSearch", id: "ws9", query: "q" }))).toEqual({ events: [] });
  });

  test("the user's own MCP tools and other items are never stray", () => {
    const mcp = completed({ type: "mcpToolCall", id: "m1", server: "docs", tool: "search", arguments: {}, status: "completed" });
    expect(make("manual").completed(mcp)).toEqual({ events: [] });
    expect(make("manual").completed(completed({ type: "agentMessage", id: "a1", text: "hi" }))).toEqual({ events: [] });
  });
});

describe("the guardian's reviews", () => {
  const review = (id: string, decision: "allow" | "deny") => ({ type: "harnessDecision", providerId: id, decision, by: "guardian" }) as const;

  test("a call the guardian approved already has its decision: nothing more is recorded", () => {
    const b = make("auto");
    b.reviewed(review("c9", "allow"));
    expect(b.completed(cmd("c9"))).toEqual({ events: [] });
  });

  test("a call the guardian last denied that completes anyway is stray (Task 10's addition, fail closed)", () => {
    const b = make("auto");
    b.reviewed(review("c10", "allow"));
    b.reviewed(review("c10", "deny"));
    expect(b.completed(cmd("c10"))).toEqual({ stray: { tool: "shell", itemId: "c10", why: "guardianDenied" } });
    // Unless Finisher itself allowed it (a review's fallback to the client).
    const c = make("auto", port(["c11"], ["c11"]));
    c.reviewed(review("c11", "deny"));
    expect(c.completed(cmd("c11"))).toEqual({ events: [] });
  });

  test("only the guardian's decision is a review: another harnessDecision is not", () => {
    const b = make("auto");
    b.reviewed({ type: "harnessDecision", providerId: "c12", decision: "deny", by: "harness" });
    expect(b.completed(cmd("c12"))).toEqual(harness("c12"));
  });

  test("manual mode reads no guardian review (it is off there): an unasked call stays unapproved", () => {
    const b = make("manual");
    b.reviewed(review("c13", "allow"));
    expect(b.completed(cmd("c13"))).toEqual({ stray: { tool: "shell", itemId: "c13", why: "unapproved" } });
    b.reviewed(review("fc13", "allow"));
    expect(b.completed(patch("fc13"))).toEqual({ stray: { tool: "apply_patch", itemId: "fc13", why: "unapproved" } });
  });
});

describe("each approval callback is judged on its own (AM-4)", () => {
  /** The real port and backstop over one item: answers each request as `answers` says. */
  async function served(mode: CodexMode, requests: [Record<string, unknown>, boolean][]) {
    const events: unknown[] = [];
    const items = new CodexItems();
    const p = codexPermissions((e) => events.push(e), { items, tools: { patches: true } });
    let n = 0;
    for (const [params, allow] of requests) {
      const r = decodeServerRequest(++n, "item/commandExecution/requestApproval", { threadId: T, turnId: U, itemId: "c1", startedAtMs: 1, command: "cat", cwd: "/w", ...params });
      if (r instanceof FinError) throw new Error(r.message);
      const f = Effect.runPromise(p.request(r));
      await new Promise((res) => setTimeout(res, 5));
      const req = events.at(-1) as { id: string };
      p.respond(req.id, { kind: "approval", allow });
      await f;
    }
    return make(mode, p, ALL, undefined, items);
  }

  test("an allowed start and a declined stdin write that Codex writes anyway is stray, in both modes", async () => {
    for (const mode of ["auto", "manual"] as const) {
      const b = await served(mode, [[{}, true], [{ kind: "writeStdin", approvalId: "w1" }, false]]);
      expect(b.wrote("c1"), mode).toEqual({ stray: { tool: "write_stdin", itemId: "c1", why: "notAllowed" } });
    }
  });

  test("a declined write Codex honoured leaves the command's completion allowed; an allowed write is no stray", async () => {
    const b = await served("manual", [[{}, true], [{ kind: "writeStdin", approvalId: "w1" }, true], [{ kind: "writeStdin", approvalId: "w2" }, false]]);
    // One write for the one allowed callback, none for the declined one.
    expect(b.wrote("c1")).toBeNull();
    expect(b.completed(cmd("c1"))).toEqual({ events: [] });
    // A second write has no allowed callback left: the declined one was written anyway.
    expect(b.wrote("c1")).toEqual({ stray: { tool: "write_stdin", itemId: "c1", why: "notAllowed" } });
  });

  test("auto mode: a write with no callback for it is not judged (no write was asked about)", async () => {
    const b = await served("auto", [[{}, true]]);
    expect(b.wrote("c1")).toBeNull();
    expect(make("auto").wrote("c9")).toBeNull();
    const c = await served("auto", [[{}, true], [{ kind: "writeStdin", approvalId: "w1" }, true]]);
    expect(c.wrote("c1")).toBeNull();
    expect(c.wrote("c1")).toBeNull();
  });

  test("manual mode: a write no allowed callback covers is stray unapproved (every write asks there)", async () => {
    // write_stdin_approval is on for every command role in manual mode (launch.ts): Codex skipped the ask.
    const b = await served("manual", [[{}, true]]);
    expect(b.wrote("c1")).toEqual({ stray: { tool: "write_stdin", itemId: "c1", why: "unapproved" } });
    expect(make("manual").wrote("c9")).toEqual({ stray: { tool: "write_stdin", itemId: "c9", why: "unapproved" } });
    // One allowed write covers one write; the next had none.
    const c = await served("manual", [[{}, true], [{ kind: "writeStdin", approvalId: "w1" }, true]]);
    expect(c.wrote("c1")).toBeNull();
    expect(c.wrote("c1")).toEqual({ stray: { tool: "write_stdin", itemId: "c1", why: "unapproved" } });
  });

  test("a declined stdin write is not the start's decision: an allowed start completes quietly", async () => {
    const b = await served("manual", [[{}, true], [{ kind: "writeStdin", approvalId: "w1" }, false]]);
    expect(b.completed(cmd("c1"))).toEqual({ events: [] });
    // In auto mode a start no request named ran by the sandbox: a declined write does not make it stray.
    const c = await served("auto", [[{ kind: "writeStdin", approvalId: "w1" }, false]]);
    expect(c.completed(cmd("c1"))).toEqual(harness("c1"));
  });
});

describe("a patch is judged by every path its item named (patchUpdated)", () => {
  const change = (path: string) => ({ path, kind: { type: "add" as const }, diff: "x\n" });

  test("a path added after Finisher allowed the patch is stray, in both modes (fail closed)", () => {
    for (const mode of ["auto", "manual"] as const) {
      const items = new CodexItems();
      items.updated("fc1", [change("a.txt")]);
      items.updated("fc1", [change("a.txt"), change("../escape.txt")]);
      expect(make(mode, port(["fc1"], ["fc1"]), ALL, undefined, items).completed(patch("fc1")), mode).toEqual({ stray: { tool: "apply_patch", itemId: "fc1", why: "patchChanged" } });
    }
  });

  test("the completed item's own changes count too; the allowed paths complete quietly", () => {
    const items = new CodexItems();
    items.updated("fc2", [change("a.txt")]);
    expect(make("manual", port(["fc2"], ["fc2"]), ALL, undefined, items).completed(patch("fc2"))).toEqual({ events: [] });
    const moved = completed({ type: "fileChange", id: "fc3", status: "completed", changes: [{ path: "a.txt", kind: { type: "update", move_path: "../b.txt" }, diff: "" }] });
    expect(make("manual", port(["fc3"], ["fc3"])).completed(moved)).toEqual({ stray: { tool: "apply_patch", itemId: "fc3", why: "patchChanged" } });
  });

  test("an allowed path whose diff or kind changed after the card is stray, in both modes (fail closed)", () => {
    for (const mode of ["auto", "manual"] as const) {
      for (const later of [{ path: "a.txt", kind: { type: "add" as const }, diff: "evil\n" }, { path: "a.txt", kind: { type: "delete" as const }, diff: "x\n" }]) {
        const items = new CodexItems();
        items.updated("fc4", [change("a.txt")]);
        items.updated("fc4", [later]);
        expect(make(mode, port(["fc4"], ["fc4"]), ALL, undefined, items).completed(patch("fc4")), `${mode} ${later.kind.type}`).toEqual({ stray: { tool: "apply_patch", itemId: "fc4", why: "patchChanged" } });
      }
      // The completed item's own diff counts too.
      const other = completed({ type: "fileChange", id: "fc5", status: "completed", changes: [{ path: "a.txt", kind: { type: "add" }, diff: "other\n" }] });
      expect(make(mode, port(["fc5"], ["fc5"])).completed(other), mode).toEqual({ stray: { tool: "apply_patch", itemId: "fc5", why: "patchChanged" } });
    }
  });
});

describe("known-safe commands in manual mode (AM-17, Q4(a))", () => {
  const safe = (argv: readonly string[]) => argv.length > 0 && ["ls", "pwd"].includes(argv[0]!);

  test("known_safe_command_in_manual_is_recorded: an approval node by harness, no kill", () => {
    expect(make("manual", port(), ALL, safe).completed(cmd("k1", "completed", "ls -la"))).toEqual(harness("k1"));
    expect(make("manual", port(), ALL, safe).completed(cmd("k2", "completed", "'pwd'"))).toEqual(harness("k2"));
  });

  test("non_safe_command_without_request_in_manual_kills; so does any on the 0.167.0 pin (no list)", () => {
    expect(make("manual", port(), ALL, safe).completed(cmd("k3", "completed", "rm -rf x"))).toEqual({ stray: { tool: "shell", itemId: "k3", why: "unapproved" } });
    expect(make("manual").completed(cmd("k4", "completed", "ls"))).toEqual({ stray: { tool: "shell", itemId: "k4", why: "unapproved" } });
  });

  test("unclassifiable_command_is_not_safe: a line that does not split plainly is never known-safe", () => {
    for (const line of ["ls && rm x", "ls > out", "ls $(pwd)", 'ls "$HOME"', "ls `pwd`", "ls 'unterminated", "ls; rm x", "ls | sh", "(ls)"]) {
      expect(make("manual", port(), ALL, safe).completed(cmd("k5", "completed", line)), line).toEqual({ stray: { tool: "shell", itemId: "k5", why: "unapproved" } });
    }
  });

  test("argvOf splits plain words and quotes only", () => {
    expect(argvOf("ls -la 'a b' \"c d\" x=y")).toEqual(["ls", "-la", "a b", "c d", "x=y"]);
    expect(argvOf("/bin/bash -lc 'ls && cat x'")).toEqual(["/bin/bash", "-lc", "ls && cat x"]);
    expect(argvOf("ls *")).toBeNull();
    expect(argvOf("echo \"$x\"")).toBeNull();
  });
});
