// `project.list` and `project.open {projectId}` (arch D50, #318) on a real server, in this process.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { JobView, ProjectListEntry } from "@finisher/contracts";
import { afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { b64u, canonicalEndpoint, helloProof, proveMac, sameMac } from "../src/auth/crypto.ts";
import { runConsole } from "../src/console/main.ts";
import { addAsset, commit, commitAtHead, confirmed, connectProved, hello, insert, NdjsonClient, ok, type RunningServer, startServer, tx } from "./support/ndjson-client.ts";
import { Effect, Exit } from "effect";
import type { FinError } from "@finisher/contracts";
import { finError, finErrorRaw } from "../src/errors.ts";
import { ProjectIndex } from "../src/project-index.ts";
import { byIdAnswer } from "../src/project-list.ts";
import { POSTER_QUIET_MS } from "../src/project-poster.ts";
import { AgentServer } from "./support/agent-server.ts";
import { until } from "./support/jobs.ts";
import { DIR_LINK } from "./support/link-or-skip.ts";

type Exit = Awaited<ReturnType<NdjsonClient["call"]>>;
const codeOf = (e: Exit) => (e.ok ? "ok" : e.error.code);
const detailsOf = (e: Exit) => (e.ok ? undefined : e.error.details);

let tmp: string;
let serverData: string;
let server: RunningServer | AgentServer | undefined;
const clients: NdjsonClient[] = [];

/** The server's own switches: a test server never takes them from the environment the tests run in. */
const SERVER_SWITCHES = ["DO_NOT_TRACK", "FIN_DIAGNOSTICS", "FIN_TRAINING", "FIN_SERVER_DATA"] as const;

beforeEach(() => {
  for (const k of SERVER_SWITCHES) vi.stubEnv(k, undefined);
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-project-list-")));
  serverData = join(tmp, "sd");
});
afterEach(async () => {
  await Promise.all(clients.splice(0).map((c) => c.close().catch(() => undefined)));
  await server?.stop();
  server = undefined;
  vi.unstubAllEnvs();
  // On Windows a late engine's files may still be closing (EPERM for a moment, #710).
  rmSync(tmp, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
});

/**
 * The user's move of a folder. Windows refuses it (`EPERM`) for a moment after an engine wrote in
 * it (a closing handle, a scanner, #861), as Explorer would; the move is tried again for 2 s there.
 */
function move(from: string, to: string): void {
  for (let i = 0; ; i++) {
    try {
      renameSync(from, to);
      return;
    } catch (e) {
      const code = (e as NodeJS.ErrnoException).code;
      if (process.platform !== "win32" || i >= 40 || !(code === "EPERM" || code === "EACCES" || code === "EBUSY")) throw e;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
    }
  }
}

/**
 * A fresh server on `serverData`, the one before it stopped first (a restart): what these tests
 * check is the project list against a server, not the server's process, and a spawned one costs
 * ~1 CPU-s to load the server graph per start. On Windows it is spawned: a server there takes
 * native state the process keeps after its stop (the ACL broker's handles, the token's and
 * threads' DACLs).
 */
async function start(): Promise<RunningServer | AgentServer> {
  await server?.stop();
  server = undefined;
  if (process.platform === "win32") {
    server = await startServer(serverData, 60_000);
    return server;
  }
  const s = new AgentServer(serverData);
  s.likeSpawned = true;
  server = s;
  await s.start();
  return s;
}
async function as(credential: "local" | "console" = "local"): Promise<NdjsonClient> {
  const c = await connectProved(server!, credential);
  clients.push(c);
  return c;
}
async function create(c: NdjsonClient, name: string): Promise<{ id: string; dir: string }> {
  const dir = join(tmp, name);
  return { id: ok<{ projectId: string }>(await c.call("project.create", { dir, name, rate: "30" })).projectId, dir };
}
const list = async (c: NdjsonClient) => ok<{ projects: ProjectListEntry[] }>(await c.call("project.list", {})).projects;

/** A credential minted by the console, proved as `fin` proves one. */
async function agentWith(req: Record<string, unknown>): Promise<NdjsonClient> {
  const minted = ok<{ file: { kind: "agent"; id: string; key: string; env: string } }>(
    await confirmed(await as("console"), "auth.credential.mint", { kind: "agent", label: "list", ...req }),
  );
  const file = minted.file;
  const info = server!.info;
  const client = await NdjsonClient.connect(info.socket);
  clients.push(client);
  const key = b64u.decode(file.key)!;
  const endpoint = canonicalEndpoint(info.socket);
  const { clientNonce, exit } = await hello(client, { env: file.env, endpoint, credential: { kind: file.kind, id: file.id } });
  const a = ok<{ envId: string; endpoint: string; serverNonce: string; proof?: string }>(exit);
  const sn = b64u.decode(a.serverNonce)!;
  expect(sameMac(b64u.decode(a.proof!)!, helloProof(key, a.envId, a.endpoint, clientNonce, sn))).toBe(true);
  ok(await client.call("auth.prove", { mac: b64u.encode(proveMac(key, a.envId, a.endpoint, sn, clientNonce)) }));
  return client;
}

describe("project.list", () => {
  test("project_list_known_projects_newest_first_with_open_and_available", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    const b = await create(c, "Beta");
    await start();
    const d = await as();
    // After a restart nothing is open; opening Alpha makes it the newest.
    ok(await d.call("project.open", { projectId: a.id }));
    const rows = await list(d);
    expect(rows.map((r) => r.projectId)).toEqual([a.id, b.id]);
    expect(rows[0]).toMatchObject({ name: "Alpha", open: true, available: true, dir: a.dir });
    expect(rows[1]).toMatchObject({ name: "Beta", open: false, available: true, dir: b.dir });
    expect(rows[0]!.lastOpenedAt).toBeGreaterThanOrEqual(rows[1]!.lastOpenedAt);
  });

  test("project_list_moved_folder_is_unavailable_and_a_rename_shows_at_once", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    const b = await create(c, "Beta");
    await start();
    move(a.dir, `${a.dir}-moved`);
    const file = join(b.dir, "finisher.project.json");
    writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), name: "Beta Two" }));
    const rows = await list(await as());
    expect(rows.find((r) => r.projectId === a.id)).toMatchObject({ available: false, name: "Alpha" });
    expect(rows.find((r) => r.projectId === b.id)).toMatchObject({ available: true, name: "Beta Two" });
  });

  test("project_list_closed_here_and_moved_is_neither_open_nor_available", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    ok(await c.call("project.close", { projectId: a.id }));
    move(a.dir, `${a.dir}-moved`);
    expect((await list(c)).find((r) => r.projectId === a.id)).toMatchObject({ open: false, available: false });
  });

  test("project_list_after_an_agent_call_under_a_branch_rule: the rules open no closed project (#342)", async () => {
    await start();
    const a = await create(await as(), "Alpha");
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { rules: [{ id: "u1", effect: "deny", command: "**", where: { branch: "review" } }] } }));
    await start();
    // An agent call naming the closed project and no branch: no rule can decide it, nothing is opened.
    const agent = await agentWith({ scopes: ["jobs.read"], projects: [a.id] });
    ok(await agent.call("jobs.list", { project: a.id }));
    expect((await list(await as())).find((r) => r.projectId === a.id)).toMatchObject({ open: false, available: true });
  });

  test("project_list_reach: a limited principal sees its own projects only; without project.read it is denied", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    await create(c, "Beta");
    const limited = await agentWith({ scopes: ["project.read"], projects: [a.id] });
    expect((await list(limited)).map((r) => r.projectId)).toEqual([a.id]);
    const blind = await agentWith({ scopes: ["jobs.read"], projects: [a.id] });
    expect(codeOf(await blind.call("project.list", {}))).toBe("SCOPE_DENIED");
  });
});

// #1148: the home screen's cards. While a project is open the server records its duration and,
// once `main` has been quiet for `POSTER_QUIET_MS`, its poster (the first frame of its first
// timeline, a `preview` cache entry; none for an empty timeline); the list reads what was
// recorded and hands out the poster's capability URL. The server's clock is the test's, so the
// quiet period ends when the test says (a spawned server, on Windows, ends it by itself).
// The rows that need a drawn frame run on the software adapter on Linux (`FIN_GPU=software`:
// lavapipe) and on the platform's own elsewhere (a Mac has no software one), as
// `preview-frames.test.ts`; they stop on a host without an adapter (`FIN_REQUIRE_GPU=1` fails
// instead). The duration rows need none.
const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";

describe("posters and durations in project.list", () => {
  beforeAll(() => {
    if (process.platform === "linux") process.env.FIN_GPU ??= "software";
  });

  const entryOf = async (c: NdjsonClient, projectId: string) => (await list(c)).find((p) => p.projectId === projectId)!;
  /** Ends the quiet period after a change of `main` (a spawned server's own clock ends it). */
  const quiet = (): void => void (server instanceof AgentServer && server.time.advance(POSTER_QUIET_MS));
  /** A server in this process on every platform, for the rows that move its clock step by step. */
  async function startClocked(): Promise<AgentServer> {
    const s = new AgentServer(serverData);
    s.likeSpawned = true;
    server = s;
    await s.start();
    return s;
  }
  /** The jobs that drew (or failed to draw) frames of the project, newest first. */
  const frameJobs = async (c: NdjsonClient, projectId: string) => ok<{ jobs: JobView[] }>(await c.call("jobs.list", { project: projectId, kind: "media.previewFrames" })).jobs;
  /**
   * The project's entry once the server has recorded a poster for it (`than`: another than this
   * one); `undefined` (the test stops) on a host without a GPU adapter.
   */
  async function withPoster(c: NdjsonClient, projectId: string, than?: string): Promise<ProjectListEntry | undefined> {
    const got = await until(async () => {
      const e = await entryOf(c, projectId);
      if (e.poster !== undefined && e.poster !== than) return e;
      return (await frameJobs(c, projectId)).some((j) => j.error?.code === "GPU_UNAVAILABLE") && "noGpu";
    });
    if (got !== "noGpu") return got;
    if (GPU_REQUIRED) throw new Error("FIN_REQUIRE_GPU=1 but the worker has no GPU adapter");
    console.warn("project.list posters: no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
    return undefined;
  }
  /** The project's entry once its recorded duration is `duration`. */
  const withDuration = (c: NdjsonClient, projectId: string, duration: string) =>
    until(async () => {
      const e = await entryOf(c, projectId);
      return e.duration === duration && e;
    });
  /** A made-up asset and a one-second clip of it from 1 s, on `main`: the first frame stays empty. */
  async function cut(c: NdjsonClient, projectId: string): Promise<string> {
    return ok<{ bindings: Record<string, string> }>(await commit(c, projectId, tx("01T00000000000000000000001", 0, [addAsset(), insert(1, 1, "$a")]))).bindings["$a"]!;
  }
  const txId = (n: number) => `01T${String(n).padStart(23, "0")}`;

  test("entry_has_no_poster_until_the_project_was_opened", async () => {
    await start();
    const first = await as();
    const a = await create(first, "Alpha");
    await cut(first, a.id);
    await server?.stop();
    server = undefined;
    // A server that knows the project from its index alone (a row an older server wrote).
    serverData = join(tmp, "sd2");
    const index = new ProjectIndex(serverData);
    index.touch(a.id, a.dir, "Alpha");
    index.close();
    await start();
    const c = await as();
    const before = await entryOf(c, a.id);
    expect(before).toMatchObject({ projectId: a.id, open: false, available: true });
    expect("poster" in before || "duration" in before).toBe(false);

    ok(await c.call("project.open", { projectId: a.id }));
    quiet();
    const after = await withPoster(c, a.id);
    if (after === undefined) return;
    expect(after.poster).toMatch(/^\/media\/cap\/[A-Za-z0-9_-]{43}\/[^/]+\.webp$/);
    expect(after.duration).toBe("2");
  });

  test("poster_and_duration_update_on_commit_to_main", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    const asset = await cut(c, a.id);
    quiet();
    const before = await withPoster(c, a.id);
    if (before === undefined) return;
    expect(before.duration).toBe("2");

    // A clip inserted at the start (the first one moves a second on): another first frame, a longer timeline.
    ok(await commit(c, a.id, tx(txId(2), 1, [insert(0, 1, asset)])));
    quiet();
    const after = await withPoster(c, a.id, before.poster);
    expect(after?.duration).toBe("3");
    const res = await fetch(`http://127.0.0.1:${server!.info.wsPort}${after?.poster}`);
    expect([res.status, res.headers.get("content-type")]).toEqual([200, "image/webp"]);
    expect((await res.arrayBuffer()).byteLength).toBeGreaterThan(0);
  });

  test("list_still_opens_nothing", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    const b = await create(c, "Beta");
    await cut(c, a.id);
    await cut(c, b.id);
    quiet();
    if ((await withPoster(c, a.id)) === undefined) return;
    await withPoster(c, b.id);
    await start();
    const d = await as();
    // The posters and durations are the recorded ones: no engine runs after either list.
    const first = await list(d);
    expect(first.map((p) => [p.projectId, p.open, p.poster !== undefined, p.duration])).toEqual([
      [b.id, false, true, "2"],
      [a.id, false, true, "2"],
    ]);
    expect((await list(d)).map((p) => p.open)).toEqual([false, false]);
  });

  test("poster_is_drawn_once_after_main_goes_quiet", async () => {
    const s = await startClocked();
    const c = await as();
    const a = await create(c, "Alpha");
    const b = await create(c, "Beta");
    const asset = await cut(c, a.id);
    await cut(c, b.id);
    // A second into the quiet period both began, a stream of commits to Alpha: each another first frame.
    s.time.advance(1000);
    for (let n = 2; n <= 4; n++) ok(await commit(c, a.id, tx(txId(n), n - 1, [insert(0, 1, asset)])));
    // Beta's period ends and its poster is drawn. Runs go in the order their periods end, so one
    // of Alpha's would have gone first: its period began again with each commit, nothing was drawn.
    s.time.advance(POSTER_QUIET_MS - 1000);
    if ((await withPoster(c, b.id)) === undefined) return;
    expect(await frameJobs(c, a.id)).toEqual([]);
    // Alpha's `main` has been quiet now: one poster, of its last commit.
    s.time.advance(1000);
    expect((await withPoster(c, a.id))?.duration).toBe("5");
    expect((await frameJobs(c, a.id)).map((j) => j.state)).toEqual(["succeeded"]);
  });

  test("a_poster_frame_job_does_not_reopen_a_closed_project", async () => {
    const s = await startClocked();
    const c = await as();
    const a = await create(c, "Alpha");
    const asset = await cut(c, a.id);
    s.time.advance(POSTER_QUIET_MS);
    // A first poster, so the capability answer the next one waits for is there already.
    if ((await withPoster(c, a.id)) === undefined) return;
    // Dispatch is held: the next poster's frame job is submitted and stays queued, not yet prepared.
    await Effect.runPromise(s.jobEngine!.pause({ all: true }));
    ok(await commit(c, a.id, tx(txId(2), 1, [insert(0, 1, asset)])));
    s.time.advance(POSTER_QUIET_MS);
    await until(async () => (await frameJobs(c, a.id)).some((j) => j.state === "queued"));
    ok(await c.call("project.close", { projectId: a.id }));
    await Effect.runPromise(s.jobEngine!.resume({ all: true }));
    // The job's prepare finds the project closed and gives up: it is not opened again.
    const ended = await until(async () => {
      const [job] = await frameJobs(c, a.id);
      return job !== undefined && job.state !== "queued" && job.state !== "running" && job;
    });
    expect([ended.state, ended.error?.code, (await entryOf(c, a.id)).open]).toEqual(["failed", "ENGINE_CLOSED", false]);
  });

  test("a_commit_on_another_branch_changes_neither", async () => {
    const s = await startClocked();
    const c = await as();
    const a = await create(c, "Alpha");
    const asset = await cut(c, a.id);
    s.time.advance(POSTER_QUIET_MS);
    await withDuration(c, a.id, "2");
    const side = ok<{ branchInfo: { id: string } }>(await c.call("branch.create", { projectId: a.id, txId: txId(9), author: "test", name: "side", from: "main" })).branchInfo.id;
    // `main` grows to 3 s; 1.5 s into its quiet period the other branch grows to 5 s.
    ok(await commit(c, a.id, tx(txId(2), 1, [insert(0, 1, asset)])));
    s.time.advance(1500);
    ok(await commitAtHead(c, a.id, { ...tx(txId(3), 0, [insert(0, 3, asset)]), branch: side }));
    // The rest of `main`'s quiet period: the other branch's commit did not begin it again, and
    // the card shows `main`. (The clock stays here, so a period begun again would never end.)
    s.time.advance(POSTER_QUIET_MS - 1500);
    expect((await withDuration(c, a.id, "3")).duration).toBe("3");
  });
});

describe("project.open by id", () => {
  test("reopen_by_id_never_opens_the_project_that_replaced_it", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    const b = await create(c, "Beta");
    await start();
    rmSync(a.dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
    move(b.dir, a.dir);
    const d = await as();
    expect(codeOf(await d.call("project.status", { projectId: a.id }))).toBe("PROJECT_NOT_FOUND");
    // Beta was not opened (nor registered) on the way.
    expect((await list(d)).find((r) => r.projectId === b.id)).toMatchObject({ open: false });
  });

  test("open_by_id_after_a_restart_and_attach_by_id", async () => {
    await start();
    const a = await create(await as(), "Alpha");
    await start();
    const c = await as();
    expect(ok<{ projectId: string }>(await c.call("project.open", { projectId: a.id })).projectId).toBe(a.id);
    // Open now: a reader attaches by id on project.read alone.
    const reader = await agentWith({ scopes: ["project.read"], projects: [a.id] });
    expect(ok<{ projectId: string }>(await reader.call("project.open", { projectId: a.id })).projectId).toBe(a.id);
  });

  test("open_by_id_refusals: unknown, moved away and both or neither are refused", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    const b = await create(c, "Beta");
    await start();
    const d = await as();
    expect(codeOf(await d.call("project.open", { projectId: "01unknownproject0000000000" }))).toBe("PROJECT_NOT_FOUND");
    // Alpha's folder now holds Beta: by id it is not Alpha any more.
    rmSync(a.dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
    cpSync(b.dir, a.dir, { recursive: true });
    move(b.dir, join(tmp, "Beta-gone"));
    const changed = await d.call("project.open", { projectId: a.id });
    expect(codeOf(changed)).toBe("PROJECT_NOT_FOUND");
    expect(detailsOf(changed)).toEqual({ projectId: a.id, reason: "changed" });
    // A link in its place to another project's folder: still no path in the answer.
    rmSync(a.dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
    const elsewhere = join(tmp, "Elsewhere");
    move(join(tmp, "Beta-gone"), elsewhere);
    symlinkSync(elsewhere, a.dir, DIR_LINK);
    const linked = await d.call("project.open", { projectId: a.id });
    expect(detailsOf(linked)).toEqual({ projectId: a.id, reason: "changed" });
    expect(JSON.stringify(linked)).not.toContain(elsewhere);
    for (const payload of [{}, { dir: a.dir, projectId: a.id }, { projectId: a.id, relocate: true }, { projectId: a.id, relocate: false }]) {
      expect(codeOf(await d.call("project.open", payload)), JSON.stringify(payload)).toBe("INVALID_REQUEST");
    }
  });

  test("open_by_id_out_of_reach_answers_as_unknown", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    const b = await create(c, "Beta");
    await start();
    const limited = await agentWith({ scopes: ["project.read", "project.write"], projects: [a.id] });
    const outside = await limited.call("project.open", { projectId: b.id });
    const unknown = await limited.call("project.open", { projectId: "01unknownproject0000000000" });
    rmSync(a.dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
    move(b.dir, a.dir);
    const moved = await limited.call("project.open", { projectId: a.id });
    const errorOf = (e: Exit) => (e.ok ? undefined : e.error);
    expect(errorOf(outside)).toMatchObject({ code: "PROJECT_NOT_FOUND" });
    expect(errorOf(unknown)).toEqual(errorOf(outside));
    // A's folder now holds B: answered as one out of reach, so nothing of B (nor its folder) is told.
    expect(errorOf(moved)).toEqual(errorOf(outside));
    expect(JSON.stringify(detailsOf(outside))).not.toContain(b.id);
    // Without project.read the scope check answers first, for a known and an unknown id alike,
    // and for its own project whose folder went stale.
    const blind = await agentWith({ scopes: ["jobs.read"], projects: [a.id] });
    expect(codeOf(await blind.call("project.open", { projectId: a.id }))).toBe("SCOPE_DENIED");
    expect(codeOf(await blind.call("project.open", { projectId: b.id }))).toBe("SCOPE_DENIED");
    expect(codeOf(await blind.call("project.open", { projectId: "01unknownproject0000000000" }))).toBe("SCOPE_DENIED");
  });
});

describe("the console's project list", () => {
  test("console_project_list_shows_each_project_and_json", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    let out = "";
    const output = { out: (t: string) => void (out += `${t}\n`), err: () => undefined };
    expect(await runConsole(["project", "list", "--server-data", serverData], { output })).toBe(0);
    expect(out).toBe(`${a.id}  open  Alpha  ${a.dir}\n`);
    out = "";
    expect(await runConsole(["project", "list", "--json", "--server-data", serverData], { output })).toBe(0);
    expect(JSON.parse(out).projects).toMatchObject([{ projectId: a.id, name: "Alpha", open: true }]);
    expect(await runConsole(["project", "list", "extra", "--server-data", serverData], { output })).toBe(2);
  });
});

describe("a by-id open's late refusals", () => {
  test("by_id_answer_names_no_folder", () => {
    const late = finError("PROJECT_NOT_FOUND", "the folder /x/B no longer holds project A", { dir: "/x/B", projectId: "A", reason: "changed" });
    const run = (e: FinError, id: string | undefined) => Exit.findErrorOption(Effect.runSyncExit(byIdAnswer(id, Effect.fail(e))));
    const moved = run(late, "A");
    expect(moved._tag === "Some" && moved.value).toMatchObject({ code: "PROJECT_NOT_FOUND", details: { projectId: "A", reason: "changed" } });
    expect(JSON.stringify(moved)).not.toContain("/x/B");
    // A folder gone between the checks and the store's read (its answer names the path, no reason).
    const gone = run(finError("PROJECT_NOT_FOUND", "no project file at /x/A", { path: "/x/A/finisher.project.json" }), "A");
    expect(gone._tag === "Some" && gone.value).toMatchObject({ code: "PROJECT_NOT_FOUND", details: { projectId: "A", reason: "changed" } });
    expect(JSON.stringify(gone)).not.toContain("/x/A");
    const busy = run(finErrorRaw("LEASE_HELD", "held", {}), "A");
    expect(busy._tag === "Some" && busy.value.code).toBe("LEASE_HELD");
    // By folder the caller named the path itself: the answer is unchanged.
    expect(run(late, undefined)).toMatchObject({ value: { details: { dir: "/x/B" } } });
  });
});

describe("project.create without a folder (owner decision 2026-11-20)", () => {
  test("create_without_dir_lands_in_the_first_project_root", async () => {
    const roots = join(tmp, "Roots");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ server: { projectRoots: [roots, join(tmp, "Second")] } }));
    await start();
    const c = await as();
    const a = ok<{ projectId: string }>(await c.call("project.create", { name: "Summer: Reel", rate: "30" })).projectId;
    const b = ok<{ projectId: string }>(await c.call("project.create", { name: "Summer: Reel", rate: "30" })).projectId;
    const rows = await list(c);
    expect(rows.find((r) => r.projectId === a)?.dir).toBe(join(roots, "Summer- Reel"));
    expect(rows.find((r) => r.projectId === b)?.dir).toBe(join(roots, "Summer- Reel 2"));
    // A retry of a create (its answer lost) finds the project it made.
    const k1 = ok<{ projectId: string }>(await c.call("project.create", { name: "Keyed", rate: "30", idemKey: "k-1" })).projectId;
    expect(ok<{ projectId: string }>(await c.call("project.create", { name: "Keyed", rate: "30", idemKey: "k-1" })).projectId).toBe(k1);
  });

  test("create_without_dir_needs_every_project_in_reach", async () => {
    await start();
    const c = await as();
    const a = await create(c, "Alpha");
    const limited = await agentWith({ scopes: ["project.create", "project.read"], projects: [a.id] });
    const refused = await limited.call("project.create", { name: "Elsewhere", rate: "30" });
    expect(codeOf(refused)).toBe("SCOPE_DENIED");
    expect(detailsOf(refused)).toMatchObject({ reason: "reach" });
  });
});
