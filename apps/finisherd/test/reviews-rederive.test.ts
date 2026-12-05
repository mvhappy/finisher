// Re-derived reviews (5E plan Task 8, Decision 22) through a real server: when a project is
// loaded, active agent branches with changes to merge and no review get a `branchReview`
// marked `rederived`; human, archived, merged and already reviewed branches do not; at most 64
// per load; after a restart, after `control.db` was reset, and idempotent.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { WireReviewItem } from "./support/review-wire.ts";
import type { BranchView } from "@finisher/core-types";
import { Effect, Fiber } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { AgentCore } from "../src/agent/core.ts";
import { sessionAuthor } from "../src/agent/reach.ts";
import type { AgentRuntimeParts } from "../src/agent/wiring.ts";
import { controlDbPath } from "../src/control/db.ts";
import { serve, StderrLogger } from "../src/server.ts";
import type { StartedReviews } from "../src/reviews/service.ts";
import { addAsset, commit, connectProved, credentialClient, type MintedFile, type NdjsonClient, ok, proveMinted, type ServerInfo, tx } from "./support/ndjson-client.ts";
import { open, useRegistry } from "./support/agent-open.ts";
import { fakeFp2 } from "./support/media.ts";
import { until } from "./support/jobs.ts";

let tmp: string;
let serverData: string;
let running: { fiber: Fiber.Fiber<unknown, unknown>; info: ServerInfo; core: AgentCore; reviews: StartedReviews } | undefined;
const clients: NdjsonClient[] = [];
let local: NdjsonClient;

async function start(): Promise<void> {
  let ready!: (i: ServerInfo) => void;
  const info = new Promise<ServerInfo>((r) => (ready = r));
  let core: AgentCore | undefined;
  let agents: AgentRuntimeParts | undefined;
  let reviews: StartedReviews | undefined;
  const fiber = Effect.runFork(
    serve({ serverData, onAgentCore: (c) => (core = c), onAgentRuntime: (a) => (agents = a), onReviews: (r) => (reviews = r), onReady: (i) => ready(i as ServerInfo) }).pipe(Effect.provide(StderrLogger)),
  );
  running = { fiber, info: await info, core: core!, reviews: reviews! };
  useRegistry(core!, agents!);
  local = await connectProved({ info: running.info, serverData }, "local");
  clients.push(local);
}

async function stop(): Promise<void> {
  await Promise.all(clients.splice(0).map((c) => c.close().catch(() => undefined)));
  for (const w of writers.values()) w.client = undefined;
  if (running !== undefined) await Effect.runPromise(Fiber.interrupt(running.fiber));
  running = undefined;
}

beforeEach(async () => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-rederive-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  writers.clear();
  sessions.clear();
  await start();
});

afterEach(async () => {
  await stop();
  rmSync(tmp, { recursive: true, force: true });
});

const call = async <A>(tag: string, payload: object): Promise<A> => ok<A>(await local.call(tag, payload));
const edit = (txId: string) => ({ ...addAsset(`$${txId}`, `media/${txId}.mov`), fingerprint: fakeFp2(txId) });
// The writers: an agent's or MCP's records are a credential's own (a person's principal may not
// write as one: `reservedAuthor`, arch D44), each name a credential minted on first use and its
// stamped author the one the server records.
const AGENT = "agent:main";
const MCP = "mcp:main";
const writers = new Map<string, { file: MintedFile; author: string; client: NdjsonClient | undefined }>();
const isCredentialName = (name: string) => /^(agent|mcp):/.test(name);
/** The connection and stamped author of `name`: `local` and the name for a person's. */
async function writer(name: string): Promise<{ client: NdjsonClient; author: string }> {
  if (!isCredentialName(name)) return { client: local, author: name };
  let w = writers.get(name);
  if (w === undefined) {
    const console = await connectProved({ info: running!.info, serverData }, "console");
    clients.push(console);
    const made = await credentialClient(running!, console, name.startsWith("mcp:") ? "mcp" : "agent");
    clients.push(made.client);
    writers.set(name, (w = { file: made.file, author: made.author, client: made.client }));
  }
  if (w.client === undefined) clients.push((w.client = await proveMinted(running!, w.file)));
  return { client: w.client, author: w.author };
}
/** The agent sessions the per-author tests opened, by project and name (`session`). */
const sessions = new Map<string, { author: string; root: string; file: MintedFile }>();

/** A new project, once its creation's load pass finished: a later one would re-derive the branches a test makes (#1023). */
async function project(): Promise<string> {
  const { projectId } = await call<{ projectId: string }>("project.create", { dir: join(tmp, "p"), name: "Demo", rate: "30" });
  ok(await commit(local, projectId, tx("m-asset", 0, [addAsset()])));
  await settled(projectId, 0);
  return projectId;
}
const branches = async (projectId: string) => (await call<{ branches: BranchView[] }>("branch.list", { projectId, all: true })).branches;

/** A branch of `main` by `author` with one commit per id in `txIds`. */
async function branch(projectId: string, name: string, by: string, txIds: ReadonlyArray<string>): Promise<string> {
  const { client, author } = await writer(by);
  const made = ok<{ branchInfo: BranchView }>(await client.call("branch.create", { projectId, txId: `b-${name}`, author, name, from: "main" }));
  let base = made.branchInfo.head;
  for (const t of txIds) {
    ok(await commit(client, projectId, { ...tx(t, base, [edit(t)]), branch: made.branchInfo.id, author }));
    base++;
  }
  return made.branchInfo.id;
}

const items = async (projectId: string, state?: string) => (await call<{ reviews: WireReviewItem[] }>("review.list", { projectId, kind: "branchReview", ...(state === undefined ? {} : { state }) })).reviews;

/** Loads the project again (a restart or a close) and answers the items once that load's re-derivation finished. */
async function reload(projectId: string, how: "restart" | "close"): Promise<WireReviewItem[]> {
  let before = 0; // a restarted server has begun no pass yet
  if (how === "restart") {
    await stop();
    await start();
  } else {
    // Begun, not finished: a pass still running now must not count as this load's.
    before = running!.reviews.passes(projectId).started;
    ok(await local.call("project.close", { projectId }));
  }
  await branches(projectId);
  return settled(projectId, before);
}

/**
 * The items once more than `before` load passes (re-derivation, then the archive sweep) have begun
 * and every one has finished: the re-derivation runs in the background (#1023).
 */
async function settled(projectId: string, before: number): Promise<WireReviewItem[]> {
  const finished = () => {
    const p = running!.reviews.passes(projectId);
    return p.started > before && p.started === p.done;
  };
  await until(finished, 60_000).catch((e: unknown) => {
    throw new Error(`no load pass of ${projectId} finished (${JSON.stringify(running!.reviews.passes(projectId))}, ${before} begun before)`, { cause: e });
  });
  return items(projectId);
}

describe("re-derivation", () => {
  test("rederive_on_load_for_active_agent_branches", async () => {
    const projectId = await project();
    const a = await branch(projectId, "agent-work", AGENT, ["a1", "a2"]);
    const m = await branch(projectId, "mcp-work", MCP, ["x1"]);
    const human = await branch(projectId, "human-work", "ann", ["h1"]);
    const archived = await branch(projectId, "old-work", AGENT, ["o1"]);
    ok(await local.call("branch.set", { projectId, txId: "arch", author: "ann", branch: archived, archived: true }));
    // Merged: a plain merge brought everything in, so nothing is left to review.
    const merged = await branch(projectId, "done-work", AGENT, ["d1"]);
    ok(await local.call("history.merge", { projectId, txId: "merge-d", author: "ann", from: merged, into: "main" }));
    // Already reviewed (the person dismissed it): not made again.
    const reviewed = await branch(projectId, "seen-work", AGENT, ["s1"]);
    const seen = (await call<{ review: WireReviewItem }>("review.request", { projectId, source: reviewed, title: "Look" })).review;
    ok(await local.call("review.close", { itemId: seen.id, state: "dismissed" }));
    expect(await items(projectId)).toHaveLength(1);

    const made = (await reload(projectId, "restart")).filter((i) => i.id !== seen.id);
    expect(made.map((i) => i.source).sort()).toEqual([a, m].sort());
    for (const item of made) {
      expect(item).toMatchObject({ kind: "branchReview", state: "open", target: "main", rederived: true });
      expect(item.snapshot).toBeDefined();
      expect(item.title).toMatch(/\S/);
    }
    expect(made.some((i) => i.source === human || i.source === archived || i.source === merged || i.source === reviewed)).toBe(false);
    // A re-derived item is a branch review like any other.
    const view = await call<{ plan: { entries: Array<{ origin: string }> } }>("review.get", { itemId: made.find((i) => i.source === a)!.id });
    expect(view.plan.entries.map((e) => e.origin)).toEqual(expect.arrayContaining(["a1", "a2"]));
  });

  test("rederive_makes_at_most_64_per_load", async () => {
    const projectId = await project();
    for (let i = 0; i < 66; i++) await branch(projectId, `w${i}`, AGENT, [`t${i}`]);
    expect(await items(projectId)).toHaveLength(0);
    expect(await reload(projectId, "restart")).toHaveLength(64);
    // The rest on the next load.
    expect(await reload(projectId, "close")).toHaveLength(66);
  }, 120_000);

  test("rederive_after_control_reset", async () => {
    const projectId = await project();
    const a = await branch(projectId, "agent-work", AGENT, ["a1"]);
    expect(await reload(projectId, "restart")).toHaveLength(1);
    // Stop the server and wreck `control.db`: it is moved aside and starts empty (5A Decision 3).
    await stop();
    for (const suffix of ["", "-wal", "-shm"]) rmSync(join(serverData, `control.db${suffix}`), { force: true });
    writeFileSync(join(serverData, "control.db"), "this is not a database, it is a text file that is long enough to be one".repeat(40));
    await start();
    await branches(projectId);
    const again = await settled(projectId, 0);
    expect(again.map((i) => i.source)).toEqual([a]);
    expect(again[0]).toMatchObject({ rederived: true, state: "open" });
  });

  test("rederive_after_a_partial_merge_reviews_what_is_left", async () => {
    const projectId = await project();
    const a = await branch(projectId, "agent-work", AGENT, ["a1", "a2"]);
    const item = (await call<{ review: WireReviewItem }>("review.request", { projectId, source: a, title: "Look" })).review;
    const decided = ok<{ review: WireReviewItem }>(await local.call("review.decide", { itemId: item.id, expect: item.snapshot, decisions: [{ txId: "a1", decision: "accept" }] }));
    ok(await local.call("review.merge", { itemId: item.id, expect: decided.review.snapshot, idemKey: "pm-1" }));
    expect((await items(projectId, "merged")).map((i) => i.id)).toEqual([item.id]);
    // a2 is still unmerged on an active branch: the next load reviews it, a1 is not listed.
    const after = await reload(projectId, "restart");
    const fresh = after.filter((i) => i.id !== item.id);
    expect(fresh).toMatchObject([{ source: a, state: "open", rederived: true }]);
    const view = await call<{ plan: { entries: Array<{ origin: string; status: string }> } }>("review.get", { itemId: fresh[0]!.id });
    expect(view.plan.entries.filter((e) => e.status === "willMerge").map((e) => e.origin)).toEqual(["a2"]);
    // An open one is not doubled by another load; a rejected one is not made again.
    expect(await reload(projectId, "close")).toHaveLength(2);
    ok(await local.call("review.close", { itemId: fresh[0]!.id, state: "rejected" }));
    expect(await reload(projectId, "close")).toHaveLength(2);
  });

  test("rederive_is_idempotent", async () => {
    const projectId = await project();
    const a = await branch(projectId, "agent-work", AGENT, ["a1"]);
    const first = await reload(projectId, "restart");
    expect(first.map((i) => i.source)).toEqual([a]);
    // Loading again makes nothing new, whether the item is open or was closed.
    expect((await reload(projectId, "close")).map((i) => i.id)).toEqual([first[0]!.id]);
    ok(await local.call("review.close", { itemId: first[0]!.id, state: "dismissed" }));
    expect((await reload(projectId, "close")).map((i) => i.id)).toEqual([first[0]!.id]);
    expect((await items(projectId, "open"))).toEqual([]);
  });
});

describe("re-derivation and per-author items (arch D42, #307)", () => {
  // Two sessions' records (arch D42: an author item is strict once another session wrote the
  // branch): `A` opens the shared branch as its root, `B` joins it as A's co-writer. Each writes
  // through its own credential, which the server stamps with the session's author.
  const A = "agent:a";
  const B = "agent:b";
  /** Session `name` of `projectId` (`B` joins `A`'s root), opened on first use. */
  async function session(projectId: string, name: string): Promise<{ client: NdjsonClient; author: string; root: string }> {
    const key = `${projectId} ${name}`;
    let s = sessions.get(key);
    if (s === undefined) {
      const parent = name === B ? sessions.get(`${projectId} ${A}`) : undefined;
      const parentId = parent === undefined ? undefined : parent.author.slice(parent.author.lastIndexOf(":") + 1);
      const opened = await open(running!.core, local, projectId, name === B ? { role: "fixer", parent: parentId!, root: parent!.root } : { role: "editor" });
      const file = JSON.parse(readFileSync(opened.credentialPath, "utf8")) as MintedFile;
      sessions.set(key, (s = { author: sessionAuthor(opened.session), root: opened.session.rootBranch!, file }));
    }
    const client = await proveMinted(running!, s.file);
    clients.push(client);
    return { client, author: s.author, root: s.root };
  }
  let rows = 0;
  /** A review item written behind the server's back (as a session's request would have left it). */
  async function item(projectId: string, source: string, state: string, by: string | null): Promise<string> {
    const author = by === null ? null : (await session(projectId, by)).author;
    const id = `01item${String(++rows).padStart(20, "0")}`;
    const db = new DatabaseSync(controlDbPath(serverData));
    try {
      db.prepare(
        "INSERT INTO reviews (id, projectId, kind, state, source, target, snapshot, title, requestedBy, createdAt, updatedAt, author) VALUES (?, ?, 'branchReview', ?, ?, 'main', ?, 'Mine', ?, 1, 1, ?)",
      ).run(id, projectId, state, source, JSON.stringify({ sourceSeq: 1, targetSeq: 1, plannedAt: 1 }), JSON.stringify({ principal: "agent:x" }), author);
    } finally {
      db.close();
    }
    return id;
  }
  /** `AGENT`'s branch with one commit per `[txId, author]`. */
  async function shared(projectId: string, records: ReadonlyArray<[string, string]>): Promise<string> {
    const shared = (await session(projectId, A)).root;
    let base = (await branches(projectId)).find((b) => b.id === shared)!.head;
    for (const [t, by] of records) {
      const { client, author } = by === A || by === B ? await session(projectId, by) : { client: local, author: by };
      ok(await commit(client, projectId, { ...tx(t, base, [edit(t)]), branch: shared, author }));
      base++;
    }
    return shared;
  }
  const rederived = async (projectId: string) => (await items(projectId)).filter((i) => i.rederived);

  test("an open author item that covers every open record: nothing, load after load", async () => {
    const projectId = await project();
    // A sole writer's item covers a person's record too.
    const b = await shared(projectId, [["a1", A], ["p1", "ann"]]);
    await item(projectId, b, "open", A);
    await reload(projectId, "restart");
    expect(await rederived(projectId)).toEqual([]);
    await reload(projectId, "close");
    expect(await rederived(projectId)).toEqual([]);
  });

  test("another session's records no author item covers get one author-less item", async () => {
    const projectId = await project();
    const b = await shared(projectId, [["a1", A], ["b1", B]]);
    await item(projectId, b, "open", A);
    const made = (await reload(projectId, "restart")).filter((i) => i.rederived);
    expect(made).toMatchObject([{ source: b, target: "main", state: "open" }]);
    expect(made[0]!.author).toBeUndefined();
    // Not doubled by the next load.
    await reload(projectId, "close");
    expect((await rederived(projectId)).map((i) => i.id)).toEqual([made[0]!.id]);
  });

  test("one author item per writer covers the branch", async () => {
    const projectId = await project();
    const b = await shared(projectId, [["a1", A], ["b1", B]]);
    await item(projectId, b, "open", A);
    await item(projectId, b, "changesRequested", B);
    await reload(projectId, "restart");
    expect(await rederived(projectId)).toEqual([]);
  });

  test("a dismissed author-less item blocks, whatever the author items cover", async () => {
    const blocked = await project();
    const b = await shared(blocked, [["a1", A], ["b1", B]]);
    await item(blocked, b, "open", A);
    await item(blocked, b, "dismissed", null);
    await reload(blocked, "restart");
    expect(await rederived(blocked)).toEqual([]);
  });

  test("a dismissed author item covers; a merged one does not", async () => {
    const projectId = await project();
    const b = await shared(projectId, [["a1", A]]);
    await item(projectId, b, "dismissed", A);
    await reload(projectId, "restart");
    expect(await rederived(projectId)).toEqual([]);
    const other = await project2();
    await item(other.projectId, other.branch, "merged", A);
    await reload(other.projectId, "close");
    expect((await rederived(other.projectId)).map((i) => i.source)).toEqual([other.branch]);
  });

  /** A second project with `AGENT`'s branch holding A's record. */
  async function project2(): Promise<{ projectId: string; branch: string }> {
    const { projectId } = await call<{ projectId: string }>("project.create", { dir: join(tmp, "p2"), name: "Second", rate: "30" });
    ok(await commit(local, projectId, tx("m2-asset", 0, [addAsset()])));
    return { projectId, branch: await shared(projectId, [["x1", A]]) };
  }
});
