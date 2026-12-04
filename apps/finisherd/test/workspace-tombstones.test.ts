// Workspace tombstones (#731 (a)): a session row removed (`agent.session.delete`, the 90-day
// retention sweep) leaves a tombstone `{projectId, sessionId, endedAt}` written in the same
// transaction, so gc can still collect that session's folder: its files are candidates as an
// ended session's, and its root folder may go once emptied; the tombstone goes with the folder.
// Agent migration 0019 backfills tombstones from `session_txs` rows that outlived their session.
// A folder with neither a session record nor a tombstone (another server's through a sync folder,
// a person's own, a mistyped `--session`) stays `unknown`: `workspace.list` marks it and gc never
// lists it. The delete flag on a server is `workspace-server.test.ts`'s.
import { DatabaseSync } from "node:sqlite";
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal, WorkspaceGcSuccess } from "@finisher/contracts";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { AgentStore, type NewSession } from "../src/agent/store.ts";
import { type GcDeps, GcLists, type GcRequest, sessionWorkspaceGc, workspaceGc } from "../src/agent/workspace/gc.ts";
import { workspaceList } from "../src/agent/workspace/list.ts";
import { CONTROL_CHAINS } from "../src/control/migrations.ts";
import { AGENT_MIGRATIONS } from "../src/control/migrations/agent/index.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { trustRoot } from "../src/project-root.ts";
import { LOCAL } from "../src/principal.ts";

const P = "01PROJECT00000000000000000P";
const Q = "01PROJECT00000000000000000Q";
const DAY = 86_400_000;

let work: string;
let dir: string;
let sd: string;
let control: ControlStore;
let store: AgentStore;
let clock: ReturnType<typeof manualClock>;
let deps: GcDeps;
let n = 0;

const write = (rel: string, bytes = rel) => {
  const p = join(dir, rel);
  mkdirSync(join(p, ".."), { recursive: true });
  writeFileSync(p, bytes);
};
const tombstones = (): Array<{ projectId: string; sessionId: string; endedAt: number }> =>
  control.db.prepare("SELECT projectId, sessionId, endedAt FROM workspace_tombstones ORDER BY projectId, sessionId").all() as never;

function newSession(projectId = P): NewSession {
  n++;
  return {
    id: systemIds(clock).ulid(),
    projectId,
    harness: "builtin",
    provider: "openrouter",
    model: "anthropic/claude-sonnet-5.5",
    weights: "closed",
    role: "editor",
    mode: "draft",
    rootBranch: `agent/editor-${n}`,
    base: { branch: "main", seq: 3 },
    budget: {},
    createdBy: { principal: { kind: "local", id: "local" } },
  };
}

/** A session that ran and ended (its row still there). */
async function ended(projectId = P): Promise<string> {
  const s = await store.createSession(newSession(projectId));
  store.apply(s.id, { kind: "ready" });
  store.apply(s.id, { kind: "ended", reason: "user" });
  return s.id;
}

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const gc = (req: Partial<GcRequest> = {}, p: Principal = LOCAL) => run(workspaceGc(deps, p, { projectId: P, ...req } as GcRequest));
const listThenDelete = async (req: Partial<GcRequest> = {}): Promise<{ listed: WorkspaceGcSuccess; done: WorkspaceGcSuccess }> => {
  const listed = await gc({ ...req, dryRun: true });
  return { listed, done: await gc({ ...req, list: listed.list }) };
};

beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-ws-tomb-")));
});
afterAll(() => {
  rmSync(work, { recursive: true, force: true });
});
beforeEach(() => {
  dir = mkdtempSync(join(work, "P-"));
  sd = mkdtempSync(join(work, "sd-"));
  clock = manualClock(Date.now());
  control = openControlStore(sd, { serverId: "sid", checkpoint: false });
  store = new AgentStore(control, sd, clock, systemIds(clock));
  deps = {
    rootOf: () => trustRoot(dir),
    session: (id) => store.get(id),
    tombstones: store.tombstones,
    defaultBranchOf: () => "main",
    placements: store.placements,
    lock: store.placements.lock,
    headPaths: () => Effect.succeed(new Set<string>()),
    committedPaths: () => Effect.succeed(new Set<string>()),
    now: () => clock.now(),
    lists: new GcLists(),
  };
});
afterEach(async () => {
  await control.close();
});

describe("written with the row's removal", () => {
  test("agent.session.delete writes a tombstone with the session's end time; the sweep writes one too", async () => {
    const a = await ended();
    const endedAt = store.get(a)!.endedAt!;
    clock.advance(1000);
    await store.delete(a);
    expect(store.get(a)).toBeUndefined();
    expect(tombstones()).toEqual([{ projectId: P, sessionId: a, endedAt }]);
    // A live session deleted: ended by the delete, at its time.
    const live = await store.createSession(newSession(Q));
    await store.delete(live.id);
    expect(tombstones().find((t) => t.sessionId === live.id)).toEqual({ projectId: Q, sessionId: live.id, endedAt: clock.now() });
    // The retention sweep.
    const old = await ended();
    const at = clock.now();
    clock.advance(91 * DAY);
    expect(await store.sweep(clock.now())).toBe(1);
    expect(store.get(old)).toBeUndefined();
    expect(tombstones().find((t) => t.sessionId === old)).toEqual({ projectId: P, sessionId: old, endedAt: at });
  });

  test("both or neither: a removal that fails leaves no tombstone, a tombstone that fails leaves the row", async () => {
    const a = await ended();
    // The row's removal fails after the tombstone is written: neither stays.
    control.db.exec("CREATE TRIGGER no_delete BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT, 'no delete'); END;");
    await expect(store.delete(a)).rejects.toThrow(/no delete/);
    expect(store.get(a)).toBeDefined();
    expect(tombstones()).toEqual([]);
    control.db.exec("DROP TRIGGER no_delete;");
    // The tombstone fails: the row stays.
    control.db.exec("CREATE TRIGGER no_tombstone BEFORE INSERT ON workspace_tombstones BEGIN SELECT RAISE(ABORT, 'no tombstone'); END;");
    await expect(store.delete(a)).rejects.toThrow(/no tombstone/);
    expect(store.get(a)).toBeDefined();
    clock.advance(91 * DAY);
    await expect(store.sweep(clock.now())).rejects.toThrow(/no tombstone/);
    expect(store.get(a)).toBeDefined();
    control.db.exec("DROP TRIGGER no_tombstone;");
    await store.delete(a);
    expect(store.get(a)).toBeUndefined();
    expect(tombstones().map((t) => t.sessionId)).toEqual([a]);
  });
});

describe("agent migration 0019", () => {
  test("backfills a tombstone for each session_txs session whose row is gone, at the backfill time; none for a live row or no project", () => {
    const db = new DatabaseSync(":memory:");
    for (const m of AGENT_MIGRATIONS.filter((m) => m.n < 19)) m.up(db);
    db.prepare(
      "INSERT INTO sessions (id, projectId, harness, provider, model, weights, role, mode, baseBranch, baseSeq, status, credentialId, budget, usage, createdBy, createdAt) VALUES ('KEPT', 'P', 'builtin', 'x', 'm', 'closed', 'editor', 'draft', 'main', 0, 'ended', 'KEPT', '{}', '{}', 'local', 1)",
    ).run();
    const tx = db.prepare("INSERT INTO session_txs (txId, sessionId, callId, attribution, at, projectId) VALUES (?, ?, NULL, 'none', 1, ?)");
    tx.run("T1", "GONE", "P");
    tx.run("T2", "GONE", "P");
    tx.run("T3", "KEPT", "P");
    tx.run("T4", "OLD", null);
    tx.run("T5", "OTHER", "Q");
    const before = Date.now();
    AGENT_MIGRATIONS.find((m) => m.n === 19)!.up(db);
    const rows = db.prepare("SELECT projectId, sessionId, endedAt FROM workspace_tombstones ORDER BY sessionId").all() as Array<{ projectId: string; sessionId: string; endedAt: number }>;
    expect(rows.map((r) => [r.projectId, r.sessionId])).toEqual([
      ["P", "GONE"],
      ["Q", "OTHER"],
    ]);
    for (const r of rows) expect(r.endedAt).toBeGreaterThanOrEqual(before);
    // Additive, so 0019 left readers from 15; agent 0022 (8J Task 5) raised them to 22, agent 0023 (8J Task 4) to 23, agent 0025 (8J Task 12) to 25.
    expect(CONTROL_CHAINS.get("agent")).toMatchObject({ minReaderVersion: 25 });
    expect(CONTROL_CHAINS.get("agent")!.formatVersion).toBeGreaterThanOrEqual(19);
    db.close();
  });
});

describe("gc of a tombstoned folder", () => {
  test("its files are listed and deleted, its root removed once emptied, and the tombstone dropped", async () => {
    const s = await ended();
    write(`workspace/${s}/a.png`, "a");
    write(`workspace/${s}/sub/b.txt`, "b");
    await store.delete(s);
    const { listed, done } = await listThenDelete();
    expect(listed.deletedFiles).toEqual([`workspace/${s}/a.png`, `workspace/${s}/sub/b.txt`]);
    expect(done.deletedFiles).toEqual(listed.deletedFiles);
    // `sub` and the session's own folder.
    expect(done.foldersTotal).toBe(2);
    expect(existsSync(join(dir, "workspace", s))).toBe(false);
    expect(existsSync(join(dir, "workspace"))).toBe(true);
    expect(tombstones()).toEqual([]);
  });

  test("`--session` names a tombstoned folder; a folder that keeps a file keeps its root and its tombstone", async () => {
    const s = await ended();
    write(`workspace/${s}/a.png`, "a");
    await store.delete(s);
    const { listed } = await listThenDelete({ session: s });
    expect(listed.deletedFiles).toEqual([`workspace/${s}/a.png`]);
    expect(existsSync(join(dir, "workspace", s))).toBe(false);
    // Another: a file written between the listing and the deletion stays, and so do its root and tombstone.
    const t = await ended();
    write(`workspace/${t}/a.png`, "a");
    await store.delete(t);
    const l = await gc({ dryRun: true });
    write(`workspace/${t}/late.png`, "late");
    const done = await gc({ list: l.list });
    expect(done.deletedFiles).toEqual([`workspace/${t}/a.png`]);
    expect(existsSync(join(dir, "workspace", t, "late.png"))).toBe(true);
    expect(tombstones().map((x) => x.sessionId)).toEqual([t]);
  });

  test("an ended session's root still stays (it may be resumed); only a tombstoned one goes", async () => {
    const s = await ended();
    write(`workspace/${s}/a.png`, "a");
    const { done } = await listThenDelete();
    expect(done.deletedFiles).toEqual([`workspace/${s}/a.png`]);
    expect(done.foldersTotal).toBe(0);
    expect(existsSync(join(dir, "workspace", s))).toBe(true);
  });

  test("an emptied tombstoned folder (no file left: #668's gc kept its root) is removed with its empty subfolders, and its tombstone dropped; one with a file left keeps its root (#731 review)", async () => {
    const empty = await ended();
    const kept = await ended();
    mkdirSync(join(dir, "workspace", empty, "sub", "deeper"), { recursive: true });
    mkdirSync(join(dir, "workspace", kept, "sub"), { recursive: true });
    // Not a candidate: younger than the request's age.
    write(`workspace/${kept}/fresh.png`, "f");
    await store.delete(empty);
    await store.delete(kept);
    const listed = await gc({ dryRun: true, olderMs: DAY });
    // Nothing to list, but a deletion has folders to remove: the dry run says so.
    expect(listed).toMatchObject({ deletedFiles: [], foldersTotal: 1 });
    const done = await gc({ olderMs: DAY, list: listed.list });
    expect(done.deletedFiles).toEqual([]);
    // `deeper`, `sub` and the root.
    expect(done.foldersTotal).toBe(3);
    expect(existsSync(join(dir, "workspace", empty))).toBe(false);
    expect(existsSync(join(dir, "workspace", kept, "fresh.png"))).toBe(true);
    expect(existsSync(join(dir, "workspace", kept, "sub"))).toBe(true);
    expect(tombstones().map((x) => x.sessionId)).toEqual([kept]);
    // `--session` of the other: nothing.
    expect((await gc({ dryRun: true, session: kept, olderMs: DAY })).foldersTotal).toBe(0);
  });

  test("a tombstone whose folder is gone is dropped by a deletion; one of another project stays", async () => {
    const s = await ended();
    const other = await ended(Q);
    await store.delete(s);
    await store.delete(other);
    write("workspace/shared/look/x.png", "x");
    expect(tombstones().map((x) => x.sessionId).sort()).toEqual([s, other].sort());
    await listThenDelete();
    expect(tombstones().map((x) => x.sessionId)).toEqual([other]);
  });

  test("the delete flag's path: one call lists the session's folder and deletes that list, as a deletion does", async () => {
    const s = await ended();
    write(`workspace/${s}/a.png`, "a");
    write(`workspace/${s}/b.png`, "b");
    const audits: unknown[] = [];
    deps = { ...deps, audited: (_p, e) => void audits.push(e) };
    write("workspace/shared/look/x.png", "x");
    await store.delete(s);
    const done = await run(sessionWorkspaceGc(deps, LOCAL, P, s));
    expect(done.deletedFiles).toEqual([`workspace/${s}/a.png`, `workspace/${s}/b.png`]);
    expect(done.foldersTotal).toBe(1);
    expect(existsSync(join(dir, "workspace/shared/look/x.png"))).toBe(true);
    expect(audits).toEqual([{ projectId: P, count: 2, bytes: 2, skipped: 0, folders: 1 }]);
    expect(tombstones()).toEqual([]);
  });
});

describe("unknown folders", () => {
  test("a folder with neither a session record nor a tombstone is never listed, by default or by --session", async () => {
    write("workspace/01STRANGER000000000000000/a.png", "a");
    // A tombstone of the same name in another project proves nothing here.
    const elsewhere = await ended(Q);
    write(`workspace/${elsewhere}/b.png`, "b");
    await store.delete(elsewhere);
    expect((await gc({ dryRun: true })).deletedFiles).toEqual([]);
    expect((await gc({ dryRun: true, session: "01STRANGER000000000000000" })).deletedFiles).toEqual([]);
    expect((await gc({ dryRun: true, session: elsewhere })).deletedFiles).toEqual([]);
    expect(existsSync(join(dir, "workspace/01STRANGER000000000000000/a.png"))).toBe(true);
  });

  test("a sync peer's session folder (no record or tombstone on this server) stays unknown while this server's own is collected", async () => {
    const own = await ended();
    write(`workspace/${own}/a.png`, "a");
    write("workspace/01PEER0000000000000000000/b.png", "b");
    await store.delete(own);
    const listed = await gc({ dryRun: true });
    expect(listed.deletedFiles).toEqual([`workspace/${own}/a.png`]);
  });

  test("workspace.list marks an unknown folder's files `unknown`; a live, ended or tombstoned one's are not", async () => {
    const live = (await store.createSession(newSession())).id;
    const end = await ended();
    const gone = await ended();
    for (const s of [live, end, gone, "01STRANGER000000000000000"]) write(`workspace/${s}/f.png`, s);
    write("workspace/shared/look/x.png", "x");
    await store.delete(gone);
    const files = (await run(workspaceList(deps, LOCAL, { projectId: P }))).files;
    const unknown = Object.fromEntries(files.map((f) => [f.path, f.unknown === true]));
    expect(unknown).toEqual({
      [`workspace/${live}/f.png`]: false,
      [`workspace/${end}/f.png`]: false,
      [`workspace/${gone}/f.png`]: false,
      "workspace/01STRANGER000000000000000/f.png": true,
      "workspace/shared/look/x.png": false,
    });
    expect(files.find((f) => f.path === `workspace/${live}/f.png`)).not.toHaveProperty("unknown");
  });
});
