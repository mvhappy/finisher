// Codex's server requests through the runtime (plan 7E Task 10 as re-planned, auto-modes plan
// §3.2 and §3.6, Gitea #294): `codex/permissions.ts`'s port over decoded requests. Manual mode's
// command and patch approvals become the runtime's `request` events and wait for its answer;
// answers are only `accept` or `decline` (never `acceptForSession`, never an exec-policy or
// network-policy amendment); everything else is refused at once. Task 11 adds the runtime's
// cases (cards, rules, Q3a) on top.
import { FinError, ProviderEvent } from "@finisher/contracts";
import { Effect, Exit, Fiber, Schema } from "effect";
import { describe, expect, test } from "vitest";
import { codexPermissions, CodexItems } from "../src/agent/codex/permissions.ts";
import { decodeNotification, decodeServerRequest, type ServerReply, type ServerRequest } from "../src/agent/codex/rpc.ts";

const decodeEvent = Schema.decodeUnknownSync(ProviderEvent);
const T = "01a1d879-9522-7233-8cfb-c561a1b84de0";
const U = "01a1d879-95aa-7233-8cfb-c561a1b84de1";

function req(id: number, method: string, params: Record<string, unknown>): ServerRequest {
  const r = decodeServerRequest(id, method, params);
  if (r instanceof FinError) throw new Error(`bad request ${method}: ${r.message}`);
  return r;
}
const cmdReq = (id: number, itemId: string, extra: Record<string, unknown> = {}) =>
  req(id, "item/commandExecution/requestApproval", { threadId: T, turnId: U, itemId, startedAtMs: 1, command: "rm -rf build", cwd: "/w", approvalId: null, ...extra });
const patchReq = (id: number, itemId: string, extra: Record<string, unknown> = {}) => req(id, "item/fileChange/requestApproval", { threadId: T, turnId: U, itemId, startedAtMs: 1, ...extra });

function started(items: CodexItems, item: Record<string, unknown>): void {
  const n = decodeNotification("item/started", { item, threadId: T, turnId: U, startedAtMs: 1 });
  if (n instanceof FinError || n.method !== "item/started") throw new Error("not an item");
  items.see(n.params.item);
}

function setup(o: { patches?: boolean; rerun?: (id: string) => boolean } = {}) {
  const events: ProviderEvent[] = [];
  const items = new CodexItems();
  const port = codexPermissions((e) => {
    expect(() => decodeEvent(e)).not.toThrow();
    events.push(e);
  }, { items, tools: { patches: o.patches ?? true }, ...(o.rerun === undefined ? {} : { rerun: o.rerun }) });
  /** Starts `r`'s handler; its reply once answered. */
  const ask = (r: ServerRequest) => Effect.runFork(port.request(r));
  const reply = async (f: Fiber.Fiber<ServerReply>) => {
    const exit = await Effect.runPromise(Fiber.await(f));
    if (!Exit.isSuccess(exit)) throw new Error("the handler did not succeed");
    return exit.value;
  };
  const requests = () => events.filter((e): e is Extract<ProviderEvent, { type: "request" }> => e.type === "request");
  return { events, items, port, ask, reply, requests };
}
const settle = () => new Promise((r) => setTimeout(r, 10));

describe("manual mode's approvals reach the runtime", () => {
  test("command_approval_reaches_runtime: a request event, and accept only after the decision", async () => {
    const s = setup();
    const f = s.ask(cmdReq(3, "c1"));
    await settle();
    expect(s.requests()).toEqual([{ type: "request", id: expect.stringMatching(/^3#/), kind: "approval", tool: "shell", input: { command: "rm -rf build", cwd: "/w" }, providerId: "c1" }]);
    expect(s.port.callbacks("c1")).toEqual([{ approvalId: null, kind: "command", allowed: false }]);
    expect(f.pollUnsafe()).toBeUndefined();
    expect(s.port.respond(s.requests()[0]!.id, { kind: "approval", allow: true })).toBeNull();
    expect(await s.reply(f)).toEqual({ method: "item/commandExecution/requestApproval", result: { decision: "accept" } });
    expect(s.port.callbacks("c1")).toEqual([{ approvalId: null, kind: "command", allowed: true }]);
    // Answered once: a second answer finds nothing.
    expect(s.port.respond(s.requests()[0]!.id, { kind: "approval", allow: true })).toMatchObject({ code: "INVALID_REQUEST" });
  });

  test("a deny is decline; its message is the runtime's, never sent to Codex", async () => {
    const s = setup();
    const f = s.ask(cmdReq(4, "c2"));
    await settle();
    expect(s.port.respond(s.requests()[0]!.id, { kind: "approval", allow: false, message: "no" })).toBeNull();
    expect(await s.reply(f)).toEqual({ method: "item/commandExecution/requestApproval", result: { decision: "decline" } });
    expect(s.port.callbacks("c2")).toEqual([{ approvalId: null, kind: "command", allowed: false }]);
  });

  test("never an exec-policy or network amendment, never acceptForSession: answers are accept or decline only", async () => {
    // Codex proposes amendments on the request; Finisher's answer never carries one (#294: it
    // would write ~/.codex/rules).
    const s = setup();
    for (let i = 0; i < 40; i++) {
      const allow = i % 3 !== 0;
      const f = s.ask(cmdReq(100 + i, `p${i}`, { proposedExecpolicyAmendment: ["rm", "-rf"], proposedNetworkPolicyAmendments: [{ host: "example.com", action: "allow" }] }));
      await settle();
      const r = s.requests().at(-1)!;
      expect(s.port.respond(r.id, { kind: "approval", allow, ...(i % 2 === 0 ? { callId: "x" } : {}) })).toBeNull();
      const out = await s.reply(f);
      expect(out).toEqual({ method: "item/commandExecution/requestApproval", result: { decision: allow ? "accept" : "decline" } });
    }
  });

  test("write_stdin is its own tool; the network context is on the input; the item's command fills a request without one", async () => {
    const s = setup();
    started(s.items, { type: "commandExecution", id: "c3", command: "cat", commandActions: [], cwd: "/w", status: "inProgress", source: "agent" });
    s.ask(cmdReq(5, "c3", { kind: "writeStdin", command: null, cwd: null }));
    s.ask(cmdReq(6, "c4", { networkApprovalContext: { host: "example.com", protocol: "https" } }));
    await settle();
    expect(s.requests().map((r) => [r.tool, r.input])).toEqual([
      ["write_stdin", { command: "cat", cwd: "/w" }],
      ["shell", { command: "rm -rf build", cwd: "/w", network: { host: "example.com", protocol: "https" } }],
    ]);
  });

  test("approval_id_routes_each_callback: two requests for one item are answered each on its own", async () => {
    const s = setup();
    const a = s.ask(cmdReq(7, "c5", { approvalId: "ap1" }));
    const b = s.ask(cmdReq(8, "c5", { approvalId: "ap2" }));
    await settle();
    const [ra, rb] = s.requests();
    expect(ra!.id).not.toEqual(rb!.id);
    s.port.respond(rb!.id, { kind: "approval", allow: false });
    s.port.respond(ra!.id, { kind: "approval", allow: true });
    expect((await s.reply(a)) as unknown).toMatchObject({ result: { decision: "accept" } });
    expect((await s.reply(b)) as unknown).toMatchObject({ result: { decision: "decline" } });
    // Each callback keeps its own decision (the backstop judges each, AM-4).
    expect(s.port.callbacks("c5")).toEqual([
      { approvalId: "ap1", kind: "command", allowed: true },
      { approvalId: "ap2", kind: "command", allowed: false },
    ]);
  });

  test("a start allowed and a stdin write declined stay two callbacks of one item", async () => {
    const s = setup();
    const a = s.ask(cmdReq(30, "c20"));
    await settle();
    s.port.respond(s.requests()[0]!.id, { kind: "approval", allow: true });
    await s.reply(a);
    const b = s.ask(cmdReq(31, "c20", { kind: "writeStdin", approvalId: "w1" }));
    await settle();
    s.port.respond(s.requests()[1]!.id, { kind: "approval", allow: false });
    await s.reply(b);
    expect(s.port.callbacks("c20")).toEqual([
      { approvalId: null, kind: "command", allowed: true },
      { approvalId: "w1", kind: "writeStdin", allowed: false },
    ]);
  });

  test("Codex's reason is the request's escalation, for the card (a command and a patch)", async () => {
    const s = setup();
    s.ask(cmdReq(32, "c21", { reason: "the sandbox blocked it; run unsandboxed?" }));
    started(s.items, { type: "fileChange", id: "fc21", status: "inProgress", changes: [{ path: "a.txt", kind: { type: "add" }, diff: "" }] });
    s.ask(patchReq(33, "fc21", { reason: "x".repeat(5000) }));
    s.ask(cmdReq(34, "c22", { reason: "" }));
    await settle();
    const [c, p, none] = s.requests();
    expect(c!.escalation).toEqual({ type: "codexReason", reason: "the sandbox blocked it; run unsandboxed?" });
    expect(p!.escalation).toEqual({ type: "codexReason", reason: "x".repeat(1024) });
    expect(none).not.toHaveProperty("escalation");
  });

  test("human_command_declined, a kind this pin does not know too, and no command at all", async () => {
    const s = setup();
    const human = await s.reply(s.ask(cmdReq(9, "c6", { kind: "humanCommand" })));
    const unknown = await s.reply(s.ask(cmdReq(10, "c7", { kind: "someNewKind" })));
    const none = await s.reply(s.ask(cmdReq(11, "c8", { command: null })));
    for (const r of [human, unknown, none]) expect(r).toEqual({ method: "item/commandExecution/requestApproval", result: { decision: "decline" } });
    expect(s.requests()).toEqual([]);
    expect(s.events.map((e) => (e.type === "notice" ? [e.name, (e.details as { reason?: unknown }).reason] : e.type))).toEqual([
      ["providerRequestRefused", "humanCommand"],
      ["providerRequestRefused", "unknownKind"],
      ["providerRequestRefused", "noCommand"],
    ]);
  });

  test("a patch is apply_patch {changes} from its item (#175), every path and move_path kept", async () => {
    const s = setup();
    const changes = [
      { path: "a.txt", kind: { type: "add" }, diff: "x\n" },
      { path: "b.txt", kind: { type: "update", move_path: "../out.txt" }, diff: "" },
    ];
    started(s.items, { type: "fileChange", id: "fc1", status: "inProgress", changes });
    const f = s.ask(patchReq(12, "fc1"));
    await settle();
    expect(s.requests()).toEqual([{ type: "request", id: expect.stringMatching(/^12#/), kind: "approval", tool: "apply_patch", input: { changes }, providerId: "fc1" }]);
    s.port.respond(s.requests()[0]!.id, { kind: "approval", allow: true });
    expect(await s.reply(f)).toEqual({ method: "item/fileChange/requestApproval", result: { decision: "accept" } });
  });

  test("a patch's changes grown by patchUpdated are all on the card: every path the item named", async () => {
    const s = setup();
    started(s.items, { type: "fileChange", id: "fc30", status: "inProgress", changes: [{ path: "a.txt", kind: { type: "add" }, diff: "a" }] });
    s.items.updated("fc30", [
      { path: "a.txt", kind: { type: "add" }, diff: "a2" },
      { path: "b.txt", kind: { type: "update", move_path: "../c.txt" }, diff: "" },
    ]);
    s.ask(patchReq(35, "fc30"));
    await settle();
    expect(s.requests()[0]!.input).toEqual({
      changes: [
        { path: "a.txt", kind: { type: "add" }, diff: "a2" },
        { path: "b.txt", kind: { type: "update", move_path: "../c.txt" }, diff: "" },
      ],
    });
    // A later update that drops a path keeps it: the card and the backstop judge the union.
    s.items.updated("fc30", [{ path: "d.txt", kind: { type: "delete" }, diff: "" }]);
    expect(s.items.paths("fc30")).toEqual(["a.txt", "b.txt", "../c.txt", "d.txt"]);
    expect(s.port.callbacks("fc30")).toEqual([
      {
        approvalId: null,
        kind: "patch",
        allowed: false,
        paths: ["a.txt", "b.txt", "../c.txt"],
        shown: [JSON.stringify(["a.txt", null, "add", "a2"]), JSON.stringify(["b.txt", "../c.txt", "update", ""])],
      },
    ]);
  });

  test("a patch whose item changes while its card is open is declined, though the runtime allowed it (fail closed)", async () => {
    const s = setup();
    const a = { path: "a.txt", kind: { type: "update" as const }, diff: "-x\n+y\n" };
    for (const [n, later] of [
      ["path", [a, { path: "../escape.txt", kind: { type: "add" }, diff: "z" }]],
      ["diff", [{ ...a, diff: "-x\n+evil\n" }]],
      ["kind", [{ ...a, kind: { type: "delete" } }]],
    ] as const) {
      const id = `fc-${n}`;
      started(s.items, { type: "fileChange", id, status: "inProgress", changes: [a] });
      const f = s.ask(patchReq(40, id));
      await settle();
      s.items.updated(id, later as never);
      expect(s.port.respond(s.requests().at(-1)!.id, { kind: "approval", allow: true }), n).toBeNull();
      expect(await s.reply(f), n).toEqual({ method: "item/fileChange/requestApproval", result: { decision: "decline" } });
      expect(s.port.callbacks(id).map((c) => c.allowed), n).toEqual([false]);
      expect(s.events.at(-1), n).toEqual({ type: "notice", name: "providerRequestRefused", details: { harness: "codex", method: "item/fileChange/requestApproval", reason: "patchChangedWhileAsked", itemId: id } });
    }
    // The same change sent again is no change: the allow stands.
    started(s.items, { type: "fileChange", id: "fc-same", status: "inProgress", changes: [a] });
    const f = s.ask(patchReq(41, "fc-same"));
    await settle();
    s.items.updated("fc-same", [a]);
    s.port.respond(s.requests().at(-1)!.id, { kind: "approval", allow: true });
    expect(await s.reply(f)).toEqual({ method: "item/fileChange/requestApproval", result: { decision: "accept" } });
    expect(s.port.callbacks("fc-same").map((c) => c.allowed)).toEqual([true]);
  });

  test("a patch with a change kind this pin does not know is declined (fail closed)", async () => {
    const s = setup();
    started(s.items, { type: "fileChange", id: "fc31", status: "inProgress", changes: [{ path: "a.txt", kind: { type: "symlink" }, diff: "" }] });
    expect(await s.reply(s.ask(patchReq(36, "fc31")))).toEqual({ method: "item/fileChange/requestApproval", result: { decision: "decline" } });
    expect(s.requests()).toEqual([]);
    expect(s.events).toEqual([{ type: "notice", name: "providerRequestRefused", details: { harness: "codex", method: "item/fileChange/requestApproval", reason: "unknownChangeKind", kind: "symlink" } }]);
  });

  test("a patch Finisher never saw start, or one asking for a write root, is declined", async () => {
    const s = setup();
    started(s.items, { type: "fileChange", id: "fc3", status: "inProgress", changes: [{ path: "a.txt", kind: { type: "add" }, diff: "" }] });
    expect(await s.reply(s.ask(patchReq(13, "fc2")))).toEqual({ method: "item/fileChange/requestApproval", result: { decision: "decline" } });
    expect(await s.reply(s.ask(patchReq(14, "fc3", { grantRoot: "/" })))).toEqual({ method: "item/fileChange/requestApproval", result: { decision: "decline" } });
    expect(s.requests()).toEqual([]);
    expect(s.events.map((e) => (e.type === "notice" ? (e.details as { reason?: unknown }).reason : e.type))).toEqual(["unannouncedItem", "grantRoot"]);
  });

  test("a patch whose item started with no changes is declined: there is nothing to judge", async () => {
    const s = setup();
    started(s.items, { type: "fileChange", id: "fc5", status: "inProgress", changes: [] });
    expect(await s.reply(s.ask(patchReq(18, "fc5")))).toEqual({ method: "item/fileChange/requestApproval", result: { decision: "decline" } });
    expect(s.requests()).toEqual([]);
    expect(s.events.map((e) => (e.type === "notice" ? (e.details as { reason?: unknown }).reason : e.type))).toEqual(["unannouncedItem"]);
  });

  test("read_only_role_patch_declined: a role that writes no file gets no card", async () => {
    const s = setup({ patches: false });
    started(s.items, { type: "fileChange", id: "fc4", status: "inProgress", changes: [{ path: "a.txt", kind: { type: "add" }, diff: "" }] });
    expect(await s.reply(s.ask(patchReq(15, "fc4")))).toEqual({ method: "item/fileChange/requestApproval", result: { decision: "decline" } });
    expect(s.requests()).toEqual([]);
    expect(s.events).toEqual([{ type: "notice", name: "toolNotAllowed", details: { harness: "codex", tool: "apply_patch" } }]);
    expect(s.port.callbacks("fc4")).toEqual([{ approvalId: null, kind: "patch", allowed: false }]);
  });

  test("a request for a call an earlier process announced is declined (no re-run)", async () => {
    const s = setup({ rerun: (id) => id === "old1" });
    expect(await s.reply(s.ask(cmdReq(16, "old1")))).toEqual({ method: "item/commandExecution/requestApproval", result: { decision: "decline" } });
    expect(s.events).toEqual([{ type: "notice", name: "rerunRefused", details: { harness: "codex", itemId: "old1" } }]);
    // A patch too, though its item started in this process.
    started(s.items, { type: "fileChange", id: "old1", status: "inProgress", changes: [{ path: "a.txt", kind: { type: "add" }, diff: "" }] });
    expect(await s.reply(s.ask(patchReq(19, "old1")))).toEqual({ method: "item/fileChange/requestApproval", result: { decision: "decline" } });
    expect(s.requests()).toEqual([]);
    expect(s.events.at(-1)).toEqual({ type: "notice", name: "rerunRefused", details: { harness: "codex", itemId: "old1" } });
    expect(s.port.callbacks("old1").map((c) => [c.kind, c.allowed])).toEqual([["command", false], ["patch", false]]);
  });

  test("resolved_withdraws_card: Codex settling a request itself withdraws it, with no answer", async () => {
    const s = setup();
    const f = s.ask(cmdReq(17, "c9"));
    await settle();
    const id = s.requests()[0]!.id;
    await Effect.runPromise(Fiber.interrupt(f));
    expect(s.events.at(-1)).toEqual({ type: "requestCancelled", id });
    expect(s.port.respond(id, { kind: "approval", allow: true })).toMatchObject({ code: "INVALID_REQUEST" });
    expect(s.port.callbacks("c9")).toEqual([{ approvalId: null, kind: "command", allowed: false }]);
  });

  test("interrupting declines every open request; closed answers nothing more", async () => {
    const s = setup();
    const f = s.ask(cmdReq(18, "c10"));
    await settle();
    await s.port.interrupting();
    expect(await s.reply(f)).toEqual({ method: "item/commandExecution/requestApproval", result: { decision: "decline" } });
    s.port.closed();
    s.ask(cmdReq(19, "c11"));
    await settle();
    expect(s.requests()).toHaveLength(1);
  });
});

describe("everything else is refused at once", () => {
  test("legacy v1 approvals, the dynamic tool call, permissions, elicitation, user input, tokens", async () => {
    const s = setup();
    const replies = await Promise.all(
      [
        req(20, "execCommandApproval", { conversationId: T, callId: "x", command: ["ls"], cwd: "/w", parsedCmd: [] }),
        req(21, "applyPatchApproval", { conversationId: T, callId: "y", fileChanges: {} }),
        req(22, "item/tool/call", { threadId: T, turnId: U, callId: "z", tool: "shell", arguments: {} }),
        req(23, "item/permissions/requestApproval", { threadId: T, turnId: U, itemId: "p", cwd: "/w", permissions: {}, startedAtMs: 1 }),
        req(24, "mcpServer/elicitation/request", { threadId: T, turnId: U, serverName: "docs", mode: "form", message: "?", requestedSchema: { type: "object", properties: {} } }),
        req(25, "item/tool/requestUserInput", { threadId: T, turnId: U, itemId: "q", questions: [], isBlocking: true }),
        req(26, "account/chatgptAuthTokens/refresh", { reason: "unauthorized" }),
      ].map((r) => s.reply(s.ask(r))),
    );
    expect(replies.map((r) => ("error" in r ? r.error.code : r.method))).toEqual([
      "execCommandApproval",
      "applyPatchApproval",
      "item/tool/call",
      "item/permissions/requestApproval",
      "mcpServer/elicitation/request",
      "item/tool/requestUserInput",
      -32601,
    ]);
    expect(replies[2]).toMatchObject({ result: { success: false } });
    expect(replies[3]).toMatchObject({ result: { permissions: {} } });
    expect(replies[4]).toMatchObject({ result: { action: "decline" } });
    expect(replies[5]).toMatchObject({ result: { answers: {} } });
    expect(s.requests()).toEqual([]);
    expect(s.events.filter((e) => e.type === "notice").length).toBe(7);
  });
});
