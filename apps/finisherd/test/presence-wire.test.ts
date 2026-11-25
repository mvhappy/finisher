// `presence.subscribe` and `presence.update` over the real RPC (arch D50, #321; plan Task 7 review
// fix (5), #691): a server on its socket and WebSocket, people and minted credentials proving in,
// revocation through `auth.credential.revoke`. `presence-rpc.test.ts` drives the chain in-process;
// `presence.test.ts` drives the hub on a fake clock.
//
// Not here: `subscriber_without_branch_read_sees_nothing_of_it`. Reads are not limited by branch
// (`presence-rpc.ts` `sees`): no principal exists that reads a project but not one of its branches,
// so the hub's per-branch filter is reachable only in-process (`presence.test.ts`).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { PresenceItem } from "@finisher/contracts";
import { Effect, Fiber } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { serve, StderrLogger } from "../src/main.ts";
import { confirmed, connectProved, credentialClient, type Exit, type NdjsonClient, ok, type ServerInfo } from "./support/ndjson-client.ts";
import { connectWs, connectWsAs, type WsClient } from "./support/ws-client.ts";

let tmp: string;
let fiber: Fiber.Fiber<unknown, unknown> | undefined;
let server: { info: ServerInfo; serverData: string };
let consoleClient: NdjsonClient;
let P: string;
const sockets: NdjsonClient[] = [];
const wsClients: WsClient[] = [];

beforeEach(async () => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-presence-wire-"));
  const serverData = join(tmp, "sd");
  mkdirSync(serverData, { mode: 0o700 });
  let ready!: (i: ServerInfo) => void;
  const info = new Promise<ServerInfo>((r) => (ready = r));
  fiber = Effect.runFork(serve({ serverData, onReady: (i) => ready(i as ServerInfo) }).pipe(Effect.provide(StderrLogger)));
  server = { info: await info, serverData };
  consoleClient = await socket("console");
  P = await project("P");
});

afterEach(async () => {
  for (const w of wsClients.splice(0)) w.close();
  for (const c of sockets.splice(0)) await c.close();
  if (fiber !== undefined) await Effect.runPromise(Fiber.interrupt(fiber));
  fiber = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

async function socket(credential: "local" | "console" = "local"): Promise<NdjsonClient> {
  const c = await connectProved(server, credential);
  sockets.push(c);
  return c;
}

async function ws(c?: NdjsonClient): Promise<WsClient> {
  const w = c === undefined ? await connectWs(server) : await connectWsAs(server.info.wsPort, c);
  wsClients.push(w);
  return w;
}

/** A project with the branches `feat` and `other` beside `main` (protected by default). */
async function project(name: string): Promise<string> {
  const { projectId } = ok<{ projectId: string }>(await consoleClient.call("project.create", { dir: join(tmp, name), name, rate: "30" }));
  for (const b of ["feat", "other"]) ok(await consoleClient.call("branch.create", { projectId, txId: `b-${b}`, author: "test", name: b, from: "main" }));
  return projectId;
}

/** A socket proved as a fresh MCP credential. */
async function mcp(extra: Record<string, unknown>): Promise<NdjsonClient> {
  const { client } = await credentialClient(server, consoleClient, "mcp", extra);
  sockets.push(client);
  return client;
}

/** Either transport's answer as the socket client's `Exit`. */
type Caller = NdjsonClient | WsClient;
async function call(c: Caller, tag: string, payload: unknown): Promise<Exit> {
  const r = await c.call(tag, payload);
  if ("ok" in r) return r as Exit;
  const exit = r.exit as { _tag: string; value?: unknown; cause?: Array<{ _tag: string; error?: { code: string } }> };
  return exit._tag === "Success" ? { ok: true, value: exit.value } : ({ ok: false, error: exit.cause?.find((x) => x._tag === "Fail")?.error } as Exit);
}

const code = (e: Exit) => (e.ok ? undefined : e.error.code);
const update = (c: Caller, state: Record<string, unknown>, branch = "main", projectId = P) => call(c, "presence.update", { projectId, branch, state });
const accepted = async (c: Caller, state: Record<string, unknown>, branch = "main", projectId = P) => ok<{ accepted: boolean }>(await update(c, state, branch, projectId));

/** A live `presence.subscribe` of `c` collecting its items, and its end. */
function watch(c: Caller, projectId = P) {
  const got: PresenceItem[] = [];
  const { done } = c.stream("presence.subscribe", { projectId }, (v) => void got.push(v as PresenceItem));
  return { got, done: done as Promise<unknown> };
}

/** Waits until `pred` holds (the hub sends at most every 50 ms per sender). */
async function until(pred: () => boolean, what: string, ms = 5_000): Promise<void> {
  const deadline = Date.now() + ms;
  while (!pred()) {
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 10));
  }
}
/** Lets anything that would arrive arrive (past a send interval). */
const settle = () => new Promise((r) => setTimeout(r, 150));

const at = { generation: { incarnation: "i1", n: 0 }, rev: 0 };
const view = (time = "1") => ({ timeline: "tl1", playhead: { time }, selection: [{ kind: "item", id: "c1" }] });
const drag = (branch: string) => ({ at, drag: { branch, ops: [{ op: "item.move", id: "c1", by: "1" }] } });
// The wire names a state item's view `presence` (#571; the Type side keeps `state`): these tests read raw frames.
type StateItem = Extract<PresenceItem, { type: "state" }>;
type WireState = Omit<StateItem, "state"> & { presence: StateItem["state"] };
const states = (got: PresenceItem[]) => (got as unknown as Array<{ type: string }>).filter((i): i is WireState => i.type === "state");
const lefts = (got: PresenceItem[]) => got.filter((i): i is Extract<PresenceItem, { type: "left" }> => i.type === "left");
const READ = ["server.read", "project.read"];
const WRITE = [...READ, "project.write"];

describe("reach", () => {
  test("two_projects_do_not_see_each_other", async () => {
    const Q = await project("Q");
    const [inP, inQ] = [await socket(), await ws()];
    expect(await accepted(inP, view("7"), "main", P)).toEqual({ accepted: true });
    expect(await accepted(inQ, view("8"), "main", Q)).toEqual({ accepted: true });
    const onQ = watch(await ws(), Q);
    await until(() => onQ.got.length > 0, "Q's state");
    await settle();
    expect(states(onQ.got).map((s) => s.presence.playhead?.time)).toEqual(["8"]);
    // A credential reaching only Q neither publishes to P nor subscribes there.
    const qOnly = await mcp({ scopes: WRITE, projects: [Q] });
    expect(code(await update(qOnly, view("9"), "main", P))).toBe("PROJECT_NOT_FOUND");
    const refused = watch(qOnly, P);
    expect(code((await refused.done) as Exit)).toBe("PROJECT_NOT_FOUND");
    expect(refused.got).toEqual([]);
    const onP = watch(await socket(), P);
    await until(() => onP.got.length > 0, "P's state");
    await settle();
    expect(states(onP.got).map((s) => s.presence.playhead?.time)).toEqual(["7"]);
  });

  test("update_on_unwritable_branch_refused", async () => {
    const seen = watch(await socket());
    const editor = await ws(await mcp({ scopes: WRITE }));
    const featOnly = await mcp({ scopes: WRITE, branches: ["feat"] });
    const reader = await mcp({ scopes: READ });
    // Protected `main`: a drag needs `branch.protected`, which no minted credential holds by default.
    expect(code(await update(editor, drag("main")))).toBe("BRANCH_PROTECTED");
    // Outside a branch-limited credential's branches.
    expect(code(await update(featOnly, drag("other"), "other"))).toBe("BRANCH_NOT_ALLOWED");
    // A drag is a write.
    expect(code(await update(reader, drag("feat"), "feat"))).toBe("SCOPE_DENIED");
    // A view is no write: on `main` too. A drag on a writable branch, and the person's on `main`.
    expect(await accepted(reader, view(), "main")).toEqual({ accepted: true });
    expect(await accepted(featOnly, drag("feat"), "feat")).toEqual({ accepted: true });
    expect(await accepted(await socket(), drag("main"))).toEqual({ accepted: true });
    await until(() => states(seen.got).length >= 3, "three senders");
    await settle();
    // No refused drag reached a subscriber: the only drags are the accepted ones.
    const drags = states(seen.got).flatMap((s) => (s.presence.drag === undefined ? [] : [s.presence.drag.branch]));
    expect(drags.sort()).toEqual(["feat", "main"]);
    const onMain = states(seen.got).filter((s) => s.presence.drag !== undefined && s.presence.drag.branch === "main");
    expect(onMain.map((s) => s.sender.kind)).toEqual(["local"]);
  });
});

describe("senders", () => {
  test("two_windows_one_person_are_two_senders", async () => {
    // One person, two windows on two transports; a third connection of the same person watches.
    const [win1, win2] = [await socket(), await ws()];
    const watcher = watch(await ws());
    const own1 = watch(win1);
    expect(await accepted(win1, view("1"))).toEqual({ accepted: true });
    expect(await accepted(win2, view("2"))).toEqual({ accepted: true });
    await until(() => states(watcher.got).length >= 2, "both windows");
    await settle();
    const got = states(watcher.got);
    expect(got.map((s) => s.sender.id)).toEqual(["local", "local"]);
    expect(new Set(got.map((s) => s.connection)).size).toBe(2);
    expect(got.map((s) => s.presence.playhead?.time).sort()).toEqual(["1", "2"]);
    // Each window sees the other, never itself.
    expect(states(own1.got).map((s) => s.presence.playhead?.time)).toEqual(["2"]);
  });

  test("socket_close_emits_left", async () => {
    const [bySocket, byWs] = [await socket(), await ws()];
    const watcher = watch(await socket());
    await accepted(bySocket, view("1"));
    await accepted(byWs, view("2"));
    await until(() => states(watcher.got).length >= 2, "both states");
    const conn = (time: string) => states(watcher.got).find((s) => s.presence.playhead?.time === time)!.connection;
    await bySocket.close();
    await until(() => lefts(watcher.got).length >= 1, "the socket's left");
    expect(lefts(watcher.got).map((l) => l.connection)).toEqual([conn("1")]);
    byWs.close();
    await until(() => lefts(watcher.got).length >= 2, "the WebSocket's left");
    expect(lefts(watcher.got).map((l) => l.connection)).toEqual([conn("1"), conn("2")]);
  });

  test("revoked_credential_emits_left", async () => {
    const { client: bySocket, file } = await credentialClient(server, consoleClient, "mcp", { scopes: WRITE });
    sockets.push(bySocket);
    const byWs = await ws(bySocket);
    const bystander = await socket();
    const watcher = watch(await ws());
    await accepted(bySocket, view("1"), "feat");
    await accepted(byWs, view("2"), "feat");
    await accepted(bystander, view("3"));
    await until(() => states(watcher.got).length >= 3, "three states");
    const mine = new Set(states(watcher.got).filter((s) => s.sender.kind === "mcp").map((s) => s.connection));
    expect(mine.size).toBe(2);
    ok(await confirmed(consoleClient, "auth.credential.revoke", { id: file.id }));
    // The revoke path closes both of the credential's connections; each one's state leaves.
    const closedBoth = Promise.all([bySocket.closed(), byWs.closed()]).then(() => true);
    const within = await Promise.race([closedBoth, new Promise<false>((r) => setTimeout(() => r(false), 10_000))]);
    expect(within, "the revoke closes both of the credential's connections within 10 s").toBe(true);
    await until(() => lefts(watcher.got).length >= 2, "both lefts");
    await settle();
    expect(new Set(lefts(watcher.got).map((l) => l.connection))).toEqual(mine);
    expect(lefts(watcher.got).every((l) => l.sender.kind === "mcp")).toBe(true);
    // The person's state stays.
    const again = watch(await socket());
    await until(() => again.got.length > 0, "the remaining state");
    await settle();
    expect(states(again.got).map((s) => s.presence.playhead?.time)).toEqual(["3"]);
  });
});

describe("delivery", () => {
  test("no_gap_between_initial_states_and_changes", async () => {
    // A sender keeps moving while a subscriber joins: whatever falls between the subscriber's
    // initial states and its changes, it ends on the last state, never an earlier one.
    const sender = await socket();
    const N = 20;
    let watcher: ReturnType<typeof watch> | undefined;
    const viewer = await ws();
    for (let i = 1; i <= N; i++) {
      // Not awaited at the midpoint: the subscribe races the next updates on another connection.
      if (i === N / 2) watcher = watch(viewer);
      expect(await accepted(sender, view(String(i)))).toEqual({ accepted: true });
    }
    await until(() => states(watcher!.got).at(-1)?.presence.playhead?.time === String(N), "the last state");
    await settle();
    const times = states(watcher!.got).map((s) => Number(s.presence.playhead?.time));
    expect(times.at(-1)).toBe(N);
    // Never back in time.
    expect([...times].sort((a, b) => a - b)).toEqual(times);
  });
});
