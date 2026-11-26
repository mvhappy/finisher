// `media.matteEncode`, its test-hooks producer and the `media.matte.encode` RPC (6D Task 17,
// Decision 22): the kinds' shape (cold, the chunk grants, identity by `txId`), then whole runs over
// a real project engine and real `fin-workers media` processes: the producer's chunks staged,
// copied into the matte job's `in/` beside the source's table, encoded, copied into the project's
// `assets/` and committed as an `asset.add` of kind `matte` (with `video`); the same `txId` again
// answers its record; a truncated staged chunk is refused before any worker runs. Review S1–S4:
// a server data below a link, the caller's write guard and actor at commit time, the
// write-once placement (an orphan of the same txId replaced) and the stagings released.
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, truncateSync, writeFileSync } from "node:fs";
import { open } from "node:fs/promises";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { type BranchView, type MatteEncodeParams, SCHEMA_VERSION } from "@finisher/core-types";
import { blake3Hex, Engine, endCredential, Journal, probe, validateJobParams } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { exitCodeOf } from "@finisher/contracts/errors";
import type { CallMeta } from "../src/diagnostics.ts";
import { Credentials } from "../src/auth/credentials.ts";
import { Audit } from "../src/control/audit.ts";
import { openControlStore } from "../src/control/db.ts";
import { finError, toFinError } from "../src/errors.ts";
import { CONSOLE } from "../src/principal.ts";
import { makeKindRegistry } from "../src/jobs/kinds.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import {
  MEDIA_MATTE_ENCODE,
  MEDIA_TEST_MATTE_PRODUCER,
  type MatteHost,
  type MatteKindDeps,
  chunkFiles,
  chunkFrames,
  matteArgsHash,
  matteStaging,
  mediaMatteEncodeKind,
} from "../src/jobs/kinds/media.matteEncode.ts";
import { matteEncode, matteSize } from "../src/media/matte.ts";
import { type MatteStagings, matteStagings } from "../src/media/matte-staging.ts";
import { makeProjectRegistry, type ProjectRegistryShape } from "../src/projects.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";
import { makeAv1Fixture } from "./support/media.ts";
import { DIR_LINK } from "./support/link-or-skip.ts";

let work: string;
let media: string;
/** Another matte's bytes (a different encode of the same shape). */
let media2: string;
const engines: Engine[] = [];
const journals: Journal[] = [];
const stagings: MatteStagings[] = [];
const OWNER = { kind: "person", id: "p1" } as const;
const FRAMES = 70;

beforeAll(() => {
  // Resolved, as finisherd resolves its server data (macOS: `/var` is a link).
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-matte-")));
  media = join(work, "clip.mp4");
  makeAv1Fixture(media, FRAMES);
  media2 = join(work, "clip2.mp4");
  makeAv1Fixture(media2, 30);
}, 600_000);

/** A matte's file in `assets/`: named by the BLAKE3 of its bytes (review B1). */
const contentPath = (file: string): string => `assets/matte-${blake3Hex(readFileSync(file))}.mp4`;
const MATTE_FILE = /^matte-[0-9a-f]{64}\.mp4$/;
/** The linked folder at `work` the source clips are named below (arch D40), and the roots that map it. */
const WORK_FOLDER = "01jf0000000000000000000wk1";
const inWork = (file: string) => ({ root: { kind: "folder", id: WORK_FOLDER }, path: basename(file) });
const rootsOf = (dir: string) => JSON.stringify({ project: dir, libraries: {}, folders: { [WORK_FOLDER]: work } });

afterEach(async () => {
  for (const s of stagings.splice(0)) s.close();
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
  for (const j of journals.splice(0)) await j.close();
});

/** A canonical ULID (the journal keeps it raw). */
const U = (n: number): string => `01JC${String(n).padStart(22, "0")}`;
/** An agent caller: its actor and the chain's guard naming its credential. */
const caller = (session = U(1), guard: Partial<CallMeta["guard"] & object> = {}): CallMeta => ({
  actor: { kind: "agent", session, call: U(99) },
  guard: { denyBranches: [], credential: `agent:${session}`, ...guard },
});
const host = (meta: CallMeta = caller()): MatteHost => ({ meta });
/** An auth store where every credential is live (the tests that end one use the real store). */
const LIVE = { isLive: () => true };
/** `f` until it is true (an `onDone` removal is asynchronous). */
async function until(f: () => boolean, what: string): Promise<void> {
  for (let i = 0; i < 200 && !f(); i++) await new Promise((r) => setTimeout(r, 25));
  expect(f(), what).toBe(true);
}

afterAll(() => rmSync(work, { recursive: true, force: true }));

const params = (over: Partial<MatteEncodeParams> = {}): MatteEncodeParams => ({ projectId: "p1", source: "a1", frames: 70, width: 160, height: 96, txId: "tx1", producer: "j0", ...over });

describe("the kinds", () => {
  test("media.matteEncode is cold, normal, grants its table and chunks, and is one job per txId", () => {
    const k = mediaMatteEncodeKind({ serverData: "/sd", projects: {} as MatteKindDeps["projects"] });
    expect(k).toMatchObject({ kind: MEDIA_MATTE_ENCODE, version: 1, family: "media", warm: false, defaultPriority: "normal", requiresProject: true, scopes: ["project.write"] });
    const files = k.files as (p: MatteEncodeParams) => ReadonlyArray<{ name: string; mode: string }>;
    expect(files(params()).map((f) => f.name)).toEqual(["in/table.bin", "in/alpha-000000.bin", "in/alpha-000001.bin", "out/"]);
    expect(k.dedupe!(params())).toBe(JSON.stringify([MEDIA_MATTE_ENCODE, "p1", "tx1", "main", "", "a1"]));
    // The key's whole scope (D3, #351): another branch or author is another job.
    expect(k.dedupe!(params({ branch: "main", author: "" }))).toBe(k.dedupe!(params()));
    expect(k.dedupe!(params({ branch: "b2" }))).not.toBe(k.dedupe!(params()));
    expect(k.dedupe!(params({ author: "bob" }))).not.toBe(k.dedupe!(params({ author: "ann" })));
    expect(k.dedupe!(params({ author: "ann" }))).toBe(k.dedupe!(params({ author: "ann" })));
    expect(k.dedupe!(params({ source: "a2" }))).not.toBe(k.dedupe!(params()));
    const { txId: _, ...noTx } = params();
    expect(k.dedupe!(noTx)).toBeUndefined();
  });

  test("the chunk layout is fin-media's (64 frames a chunk, at most 256 MiB)", () => {
    expect(chunkFrames(160, 96)).toBe(64);
    expect(chunkFrames(4096, 4096)).toBe(15);
    expect(chunkFiles(130, 160, 96)).toEqual(["alpha-000000.bin", "alpha-000001.bin", "alpha-000002.bin"]);
    expect(matteSize(1920, 1080)).toEqual({ width: 256, height: 144 });
    expect(matteSize(160, 90)).toEqual({ width: 160, height: 90 });
    expect(matteSize(90, 40)).toEqual({ width: 90, height: 64 });
  });

  test("params are fin-media's MatteEncodeParams; both kinds register in a test-hooks build", () => {
    expect(validateJobParams(MEDIA_MATTE_ENCODE, 1, params())).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_MATTE_ENCODE, 1, { ...params(), path: "/etc/passwd" })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_TEST_MATTE_PRODUCER, 1, { frames: 2, width: 64, height: 64 })).toMatchObject({ ok: true });
    const r = makeKindRegistry();
    const no = () => Effect.die(0);
    registerMediaKinds(r, { serverData: "/sd", projects: { prepareMediaJob: no, dirOf: () => undefined, onBranch: no, snapshot: no, commit: no, txGet: no, branches: no, ensure: no, resolveBranch: no, on: no } });
    expect(r.kind(MEDIA_MATTE_ENCODE)?.warm).toBe(false);
    expect(r.kind(MEDIA_TEST_MATTE_PRODUCER)?.warm).toBe(false);
  });
});

/** A project in `dir` whose a1 is the clip, added with its real fingerprint. */
async function project(serverData: string, journal = false) {
  if (journal) journals.push(Journal.open(serverData, null, "test-host"));
  const dir = `${mkdtempSync(join(work, "proj-"))}/p`;
  const engine = await Engine.create(serverData, dir, "Matte", "30");
  engines.push(engine);
  const p = JSON.parse(await probe(media)) as { fingerprint: string; duration: string; video: unknown };
  const op = { op: "asset.add", id: "$a1", location: inWork(media), kind: "media", fingerprint: p.fingerprint, duration: p.duration, video: p.video };
  const added = JSON.parse(await engine.commit(JSON.stringify({ txId: "t0", author: "test", branch: "main", baseRev: 0, schemaVersion: SCHEMA_VERSION, ops: [op] }))) as { bindings: Record<string, string> };
  const source = added.bindings.$a1!;
  const on = <A>(f: () => Promise<string | null>) => Effect.tryPromise({ try: async () => JSON.parse((await f()) ?? "null") as A, catch: toFinError });
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    onBranch: <A>(_: string, branch: string, f: (e: Engine, b: string, roots: string) => Promise<string>) => on<A>(() => f(engine, branch, rootsOf(dir))),
    dirOf: () => dir,
    snapshot: (_: string, branch: string) => on<{ rev: number; project: unknown; generation: { incarnation: string; n: number } }>(() => engine.snapshot(branch)),
    commit: (_: string, tx: unknown, _g?: unknown, meta?: CallMeta) => on<never>(() => engine.commit(JSON.stringify(tx), undefined, meta === undefined ? undefined : JSON.stringify(meta))),
    txGet: (_: string, txId: string) => on<never>(() => engine.txGet(txId)),
    branches: (_: string, all: boolean) => on<BranchView[]>(() => engine.branches(all)).pipe(Effect.map((branches) => ({ branches }))),
    on: <A>(_: string, f: (e: Engine, roots: string) => Promise<string>) => on<A>(() => f(engine, rootsOf(dir))),
  };
  return { engine, dir, registry, projectId: engine.projectId, source, serverData };
}

/** Adds `file` to `p` as another video source on main; its asset id. */
async function addSource(p: { engine: Engine }, file: string, txId: string): Promise<string> {
  const pr = JSON.parse(await probe(file)) as { fingerprint: string; duration: string; video: unknown };
  const head = JSON.parse(await p.engine.snapshot("main")) as { rev: number };
  const op = { op: "asset.add", id: "$a", location: inWork(file), kind: "media", fingerprint: pr.fingerprint, duration: pr.duration, video: pr.video };
  const c = JSON.parse(await p.engine.commit(JSON.stringify({ txId, author: "test", branch: "main", baseRev: head.rev, schemaVersion: SCHEMA_VERSION, ops: [op] }))) as { bindings: Record<string, string> };
  return c.bindings.$a!;
}

async function setup(opts: { serverData?: string; journal?: boolean; commit?: (p: Project) => Project["registry"]["commit"]; engine?: (e: TestEngine["engine"]) => Pick<TestEngine["engine"], "submit" | "wait"> } = {}) {
  const serverData = opts.serverData ?? mkdtempSync(join(work, "sd-"));
  const p = await project(serverData, opts.journal);
  const commit = opts.commit?.(p) ?? p.registry.commit;
  const t = await testEngine({ serverData, register: (r) => registerMediaKinds(r, { serverData, credentials: LIVE, projects: { ...p.registry, commit, prepareMediaJob: () => Effect.die(0) } }) });
  const st = matteStagings(t.engine, serverData);
  stagings.push(st);
  const deps = { registry: p.registry, engine: opts.engine?.(t.engine) ?? t.engine, stagings: st };
  const encode = (txId: string, hasProducer = true, meta: CallMeta = caller(), author = "test", branch = "main", source = p.source) =>
    Effect.runPromise(matteEncode(deps as never, OWNER, meta, { projectId: p.projectId, source, branch, txId, author }, hasProducer));
  return { p, t, serverData, encode };
}

interface SnapshotAsset {
  readonly kind: string;
  readonly location: { readonly root: { readonly kind: string }; readonly path: string };
  readonly fingerprint?: string;
  readonly video?: { width: number; height: number };
  readonly duration?: string;
}

interface Snapshot {
  readonly rev: number;
  readonly project: { readonly assets: Record<string, SnapshotAsset> };
}

/** The matte assets of `assets`, each with its location's path (below the project folder) as `path`. */
const matteAssets = (assets: Record<string, SnapshotAsset>) => Object.values(assets).filter((a) => a.kind === "matte").map((a) => ({ ...a, path: a.location.path }));
const mattes = async (p: { engine: Engine }) => matteAssets((JSON.parse(await p.engine.snapshot("main")) as Snapshot).project.assets);

describe("the job", () => {
  test("matte_encode_commits_asset", async () => {
    const { p, serverData, encode } = await setup({ journal: true });
    const r = (await encode("txm1")) as Record<string, unknown>;
    expect(r).toMatchObject({ txId: "txm1", frames: FRAMES, width: 160, height: 90, codec: "av1", backend: "svt-av1" });
    const file = join(p.dir, r.path as string);
    expect(r.path).toBe(contentPath(file));
    expect(statSync(file).size).toBeGreaterThan(0);
    const snap = JSON.parse(await p.engine.snapshot("main")) as Snapshot;
    expect(snap.rev).toBe(r.rev);
    const a = snap.project.assets[r.asset as string]!;
    expect(a).toMatchObject({ kind: "matte", location: { root: { kind: "project" }, path: r.path }, video: { width: 160, height: 90 } });
    expect(a.duration).toBeDefined();
    // The staging is gone once copied; only the asset's own file is in assets/.
    expect(readdirSync(join(serverData, "media", "mattes"))).toEqual([]);
    expect(readdirSync(join(p.dir, "assets"))).toEqual([(r.path as string).slice("assets/".length)]);
    // The commit is the caller's: its actor, not `unknown` (review S2).
    await journals[0]!.status();
    const page = JSON.parse(await journals[0]!.export("{}", undefined, 1000)) as { lines: Array<{ kind: string; ctx?: { txId?: string; actor?: unknown } }> };
    // Two commits: the fixture's `t0` (no caller: `unknown`), then the matte's (txIds are keyed).
    const commits = page.lines.filter((e) => e.kind === "log.commit");
    expect(commits.map((e) => e.ctx?.actor)).toEqual([{ kind: "unknown" }, caller().actor]);
  }, 300_000);

  test("a server data below a link: the staging and the job's in/ resolve (review S1)", async () => {
    const real = mkdtempSync(join(work, "real-"));
    const linked = join(work, `linked-${Date.now()}`);
    symlinkSync(real, linked, DIR_LINK);
    const { p, encode } = await setup({ serverData: join(linked, "sd") });
    const r = (await encode("txl1")) as Record<string, unknown>;
    expect(r).toMatchObject({ txId: "txl1", frames: FRAMES });
    expect(await mattes(p)).toHaveLength(1);
    expect(readdirSync(join(real, "sd", "media", "mattes"))).toEqual([]);
  }, 300_000);

  test("a credential revoked during the encode refuses its commit: CREDENTIAL_REVOKED, nothing committed, its file left for the sweep (review S2, #388)", async () => {
    const { p, serverData, encode } = await setup();
    const meta = caller(U(2));
    endCredential(meta.guard!.credential!);
    const e = (await encode("txr1", true, meta).catch((x: unknown) => x)) as FinError;
    expect(e.code).toBe("CREDENTIAL_REVOKED");
    expect(await mattes(p)).toHaveLength(0);
    // The engine's guard refuses after placement: the file stays for the orphan sweep (#388, #363).
    expect(readdirSync(join(p.dir, "assets")).filter((n) => MATTE_FILE.test(n)), "the placed file stays for the sweep").toHaveLength(1);
    await until(() => readdirSync(join(serverData, "media", "mattes")).length === 0, "the staging is gone");
  }, 300_000);

  test("matte_encode_idempotent_tx", async () => {
    const { p, t, encode } = await setup();
    const first = (await encode("txm2")) as Record<string, unknown>;
    const jobs = t.engine.list({}).jobs.length;
    const again = (await encode("txm2")) as Record<string, unknown>;
    expect(again).toEqual({ asset: first.asset, path: first.path, rev: first.rev, txId: "txm2" });
    expect(t.engine.list({}).jobs.length).toBe(jobs);
    // Another author's retry of the key is refused naming both, never answered (D3, #305).
    const theirs = (await Effect.runPromise(Effect.flip(Effect.tryPromise({ try: () => encode("txm2", true, caller(), "bob"), catch: (x) => x as FinError })))) as FinError;
    expect(theirs.code).toBe("IDEM_KEY_REUSED");
    expect(theirs.details).toMatchObject({ txId: "txm2", author: "test", requestedAuthor: "bob" });
    expect(t.engine.list({}).jobs.length).toBe(jobs);
    // A txId another command committed is refused, never answered as a matte.
    const e = (await Effect.runPromise(Effect.flip(Effect.tryPromise({ try: () => encode("t0"), catch: (x) => x as FinError })))) as FinError;
    expect(e.code).toBe("IDEM_KEY_REUSED");
    const snap = JSON.parse(await p.engine.snapshot("main")) as Snapshot;
    expect(Object.values(snap.project.assets).filter((a) => a.kind === "matte")).toHaveLength(1);
  }, 300_000);

  test("one txId sent together: the same scope shares one job; another branch, author or source runs its own and the first commit binds the key (D3, #351)", async () => {
    // Every commit waits until both requests' matte submits have returned: the second request
    // has its own job, or was answered by the first's, before either commits. A missed
    // handshake fails the commit, so the test cannot pass without the overlap.
    let submitted = 0;
    const { p, t, serverData, encode } = await setup({
      engine: (e) => ({
        wait: (...a: Parameters<typeof e.wait>) => e.wait(...a),
        submit: (o: Parameters<typeof e.submit>[0], spec: Parameters<typeof e.submit>[1]) =>
          e.submit(o, spec).pipe(Effect.tap(() => Effect.sync(() => void (spec.kind === MEDIA_MATTE_ENCODE && submitted++)))),
      }),
      commit: (p) => (id, tx, g, meta) =>
        Effect.promise(async () => {
          for (let i = 0; i < 1200 && submitted < 2; i++) await new Promise((r) => setTimeout(r, 50));
          if (submitted < 2) throw new Error("the commit gate timed out: the second matte submit never returned");
        }).pipe(Effect.flatMap(() => p.registry.commit(id, tx, g, meta))),
    });
    const feature = (JSON.parse(await p.engine.branchCreate(JSON.stringify({ txId: "b1", author: "test", name: "feature", from: "main" }))) as { branchInfo: { id: string } }).branchInfo.id;
    const a2 = await addSource(p, media2, "ta2");
    const mattesOf = (txId: string) => t.engine.list({}).jobs.filter((j) => j.kind === MEDIA_MATTE_ENCODE && (j.params as { txId?: string }).txId === txId);
    type Req = { branch?: string; author?: string; source?: string };
    const pair = async (txId: string, reqs: [Req, Req]) => {
      submitted = 0;
      return Promise.allSettled(reqs.map((r) => encode(txId, true, caller(), r.author ?? "test", r.branch ?? "main", r.source ?? p.source)));
    };
    /** One fulfilled, one refused; the refusal's details and the winner's answer. */
    const split = async (txId: string, reqs: [Req, Req]) => {
      const out = await pair(txId, reqs);
      expect(mattesOf(txId).map((j) => j.id), `${txId}: another scope is another job`).toHaveLength(2);
      const won = out.findIndex((r) => r.status === "fulfilled");
      const lost = out.findIndex((r) => r.status === "rejected");
      expect([won, lost].sort(), JSON.stringify(out)).toEqual([0, 1]);
      const refused = (out[lost] as PromiseRejectedResult).reason as FinError;
      expect(refused.code, JSON.stringify(refused)).toBe("IDEM_KEY_REUSED");
      return { won, lost, answer: (out[won] as PromiseFulfilledResult<Record<string, unknown>>).value, details: refused.details as Record<string, unknown> };
    };

    const same = await pair("txw1", [{}, {}]);
    expect(same.map((r) => r.status), JSON.stringify(same)).toEqual(["fulfilled", "fulfilled"]);
    const [a, b] = same.map((r) => (r as PromiseFulfilledResult<Record<string, unknown>>).value);
    expect(b).toEqual(a);
    expect(mattesOf("txw1"), "the same scope shares the running job").toHaveLength(1);
    const logged = JSON.parse((await p.engine.txGet("txw1")) ?? "null") as { tx: { argsHash?: string } };
    expect(logged.tx.argsHash, "the commit carries the command's args hash").toBe(matteArgsHash(p.source));

    const names = ["main", feature];
    const br = await split("txw2", [{}, { branch: feature }]);
    expect(br.details).toEqual({ txId: "txw2", rev: br.answer.rev, branch: names[br.won], requestedBranch: names[br.lost] });
    const authors = ["test", "bob"];
    const au = await split("txw3", [{}, { author: "bob" }]);
    expect(au.details).toEqual({ txId: "txw3", rev: au.answer.rev, author: authors[au.won], requestedAuthor: authors[au.lost] });
    const so = await split("txw4", [{}, { source: a2 }]);
    expect(so.details).toMatchObject({ txId: "txw4", rev: so.answer.rev });
    expect(so.details.committedOps).toBeDefined();

    // Committed: another source under the key is refused before any job runs.
    const jobs = t.engine.list({}).jobs.length;
    const late = (await Effect.runPromise(Effect.flip(Effect.tryPromise({ try: () => encode("txw1", true, caller(), "test", "main", a2), catch: (x) => x as FinError })))) as FinError;
    expect(late).toMatchObject({ code: "IDEM_KEY_REUSED", details: { txId: "txw1", rev: a!.rev } });
    expect(t.engine.list({}).jobs.length, "no producer, no matte job").toBe(jobs);

    const on = async (b: string) => matteAssets((JSON.parse(await p.engine.snapshot(b)) as Snapshot).project.assets);
    const all = [...(await on("main")), ...(await on(feature))];
    expect(all, "one matte per txId").toHaveLength(4);
    expect(matteFiles(p).sort(), "no orphan").toEqual([...new Set(all.map((x) => x.path.slice("assets/".length)))].sort());
    // A joined request's unused staging is released asynchronously.
    await until(() => readdirSync(join(serverData, "media", "mattes")).length === 0, "every staging is gone");
  }, 900_000);

  test("without a producer the RPC is MATTE_PRODUCER_UNAVAILABLE, before any job", async () => {
    const { t, encode } = await setup();
    const e = (await encode("txm3", false).catch((x: unknown) => x)) as FinError;
    expect(e.code).toBe("MATTE_PRODUCER_UNAVAILABLE");
    expect(exitCodeOf(e.code), "unavailable, its catalogue class").toBe(5);
    expect(t.engine.list({}).jobs).toHaveLength(0);
  }, 120_000);

  test("a truncated staged chunk is refused by prepare: no worker, nothing committed", async () => {
    const { p, t, serverData } = await setup();
    const produced = await t.runJob(MEDIA_TEST_MATTE_PRODUCER, { frames: FRAMES, width: 160, height: 90 }, { project: p.projectId });
    expect(produced.state, JSON.stringify(produced.error)).toBe("succeeded");
    const staged = matteStaging(serverData, produced.id);
    expect(readdirSync(staged)).toEqual(["alpha-000000.bin", "alpha-000001.bin"]);
    const last = join(staged, "alpha-000001.bin");
    truncateSync(last, statSync(last).size - 5);
    const v = await t.runJob(MEDIA_MATTE_ENCODE, params({ projectId: p.projectId, source: p.source, width: 160, height: 90, producer: produced.id, txId: "txm4", branch: "main" }), { project: p.projectId, host: host() });
    expect(v.state).toBe("failed");
    // Named as staged (it never reached `in/`), with its producer (review O2).
    expect(v.error).toMatchObject({ code: "SHM_REFUSED", details: { reason: "truncated", file: "staged/alpha-000001.bin", producer: produced.id } });
    expect(existsSync(join(p.dir, "assets"))).toBe(false);
    // The staging goes with the failed job (review S4).
    await until(() => !existsSync(staged), "the staging is removed once the job ended");
  }, 300_000);

  test("a producer that is not a plain job id is refused by prepare: no path outside the staging is read or removed", async () => {
    const { p, t, serverData } = await setup();
    const produced = await t.runJob(MEDIA_TEST_MATTE_PRODUCER, { frames: FRAMES, width: 160, height: 90 }, { project: p.projectId });
    expect(produced.state, JSON.stringify(produced.error)).toBe("succeeded");
    // A valid staging beside the mattes' folder, named through `..`.
    const outside = join(serverData, "media", "outside");
    renameSync(matteStaging(serverData, produced.id), outside);
    const v = await t.runJob(MEDIA_MATTE_ENCODE, params({ projectId: p.projectId, source: p.source, width: 160, height: 90, producer: "../outside", txId: "txm5", branch: "main" }), { project: p.projectId });
    expect(v.state).toBe("failed");
    expect(v.error).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "producer" } });
    expect(readdirSync(outside)).toEqual(["alpha-000000.bin", "alpha-000001.bin"]);
  }, 300_000);

  // #641: the project folder is the store's; a request whose roots name another one (a decoy
  // holding another clip at the same path) reads the store's file all the same.
  test("matteSource and prepareMatteJob read a project source from the store's folder, whatever the request's roots name", async () => {
    const { p, t, serverData } = await setup();
    const rel = "media/clip.mp4";
    mkdirSync(join(p.dir, "media"), { recursive: true });
    copyFileSync(media, join(p.dir, rel));
    const decoy = mkdtempSync(join(work, "decoy-"));
    mkdirSync(join(decoy, "media"));
    copyFileSync(media2, join(decoy, rel));
    const pr = JSON.parse(await probe(media)) as { fingerprint: string; duration: string; video: unknown };
    const head = JSON.parse(await p.engine.snapshot("main")) as { rev: number };
    const op = { op: "asset.add", id: "$p", location: { root: { kind: "project" }, path: rel }, kind: "media", fingerprint: pr.fingerprint, duration: pr.duration, video: pr.video };
    const c = JSON.parse(await p.engine.commit(JSON.stringify({ txId: "tp1", author: "test", branch: "main", baseRev: head.rev, schemaVersion: SCHEMA_VERSION, ops: [op] }))) as { bindings: Record<string, string> };
    const source = c.bindings.$p!;
    const roots = JSON.stringify({ project: decoy, libraries: {}, folders: { [WORK_FOLDER]: work } });
    expect(JSON.parse(await p.engine.matteSource(roots, "main", source))).toMatchObject({ fingerprint: pr.fingerprint, frames: FRAMES, width: 160, height: 90 });
    const produced = await t.runJob(MEDIA_TEST_MATTE_PRODUCER, { frames: FRAMES, width: 160, height: 90 }, { project: p.projectId });
    expect(produced.state, JSON.stringify(produced.error)).toBe("succeeded");
    const inDir = mkdtempSync(join(work, "in-"));
    const job = params({ projectId: p.projectId, source, width: 160, height: 90, producer: produced.id, txId: "txd1", branch: "main" });
    const prepared = JSON.parse(await p.engine.prepareMatteJob(roots, "main", JSON.stringify(job), matteStaging(serverData, produced.id), inDir)) as { fingerprint: string; frames: number };
    expect(prepared).toMatchObject({ fingerprint: pr.fingerprint, frames: FRAMES });
  }, 300_000);
});

type Project = Awaited<ReturnType<typeof project>>;

/** The kind's `onSucceeded` over a real project, its `out/matte.mp4` the clip (no worker). */
async function hook(opts: { txId: string; host?: unknown; out?: string; p?: Project; rerun?: boolean; projects?: Partial<Project["registry"]>; credentials?: Pick<Credentials, "isLive">; job?: string; branch?: string; author?: string; source?: string; open?: () => Promise<unknown> }) {
  const serverData = mkdtempSync(join(work, "sd-"));
  const p = opts.p ?? (await project(serverData));
  const out = opts.out ?? media;
  const kind = mediaMatteEncodeKind({ serverData, projects: { ...p.registry, ...opts.projects }, credentials: opts.credentials ?? LIVE } as MatteKindDeps);
  const ctx = {
    job: { id: opts.job ?? "jm1", params: params({ projectId: p.projectId, source: opts.source ?? p.source, width: 160, height: 90, txId: opts.txId, branch: opts.branch ?? "main", ...(opts.author === undefined ? {} : { author: opts.author }) }) },
    attempt: 1,
    host: opts.host === undefined ? host() : opts.host,
    open: opts.open ?? (() => open(out, "r")),
    result: { frames: FRAMES, width: 160, height: 90, codec: "av1", backend: "svt-av1" },
    items: new Map(),
    rerun: opts.rerun ?? false,
    extra: undefined,
  };
  const run = (): Promise<{ value?: Record<string, unknown>; error?: FinError }> =>
    Effect.runPromise(
      kind.onSucceeded!(ctx as never).pipe(
        Effect.map((v) => ({ value: v as Record<string, unknown> })),
        Effect.catch((e: FinError) => Effect.succeed({ error: e })),
      ),
    );
  const path = existsSync(out) ? contentPath(out) : "";
  return { p, run, path, file: join(p.dir, path), txFile: join(p.dir, "assets", `matte-${opts.txId}.mp4`) };
}

const place = (file: string, bytes: Buffer | string) => {
  mkdirSync(join(file, ".."), { recursive: true });
  writeFileSync(file, bytes);
};
const matteFiles = (p: Project) => (existsSync(join(p.dir, "assets")) ? readdirSync(join(p.dir, "assets")).filter((n) => MATTE_FILE.test(n)) : []);

describe("onSucceeded", () => {
  test("a protected branch refuses the commit as the caller's: BRANCH_PROTECTED, the file it placed left for the sweep (review S2, #388)", async () => {
    const { p, file, run } = await hook({ txId: "txp1", host: host(caller(U(3), { denyBranches: ["main"] })) });
    expect((await run()).error?.code).toBe("BRANCH_PROTECTED");
    expect(await mattes(p)).toHaveLength(0);
    expect(existsSync(file), "a failed commit removes nothing (#388)").toBe(true);
  }, 120_000);

  test("a record on main refuses a job of another branch before it places a file; a refused first job leaves the key unbound (D3, #351)", async () => {
    const { p, run } = await hook({ txId: "txb1" });
    const first = (await run()).value!;
    const feature = (JSON.parse(await p.engine.branchCreate(JSON.stringify({ txId: "b1", author: "test", name: "feature", from: "main" }))) as { branchInfo: { id: string } }).branchInfo.id;
    const before = matteFiles(p);
    const other = await hook({ txId: "txb1", p, branch: feature, out: media2, job: "jm2" });
    expect((await other.run()).error).toMatchObject({ code: "IDEM_KEY_REUSED", details: { txId: "txb1", rev: first.rev, branch: "main", requestedBranch: feature } });
    expect(matteFiles(p), "nothing placed").toEqual(before);
    // The first job of txb2 is refused at its commit: the other branch's job binds the key.
    const refused = await hook({ txId: "txb2", p, host: host(caller(U(3), { denyBranches: ["main"] })), out: media2, job: "jm3" });
    expect((await refused.run()).error?.code).toBe("BRANCH_PROTECTED");
    const second = await hook({ txId: "txb2", p, branch: feature, out: media2, job: "jm4" });
    expect((await second.run()).value).toMatchObject({ txId: "txb2", path: second.path });
  }, 120_000);

  test("a record without an args hash (made before #351) answers a job of its key; one with another hash is refused (D3, #351)", async () => {
    const strip: Project["registry"]["commit"] = (id, tx, g, meta) => {
      const { argsHash: _, ...rest } = tx as { argsHash?: string };
      return old.p.registry.commit(id, rest, g, meta);
    };
    const old = await hook({ txId: "txh1", projects: { commit: (...a) => strip(...a) } });
    const first = (await old.run()).value!;
    const again = await hook({ txId: "txh1", p: old.p, out: media2, job: "jm2" });
    expect((await again.run()).value).toMatchObject({ asset: first.asset, path: first.path, rev: first.rev });
    // A record with a hash, and a job of another source under its key.
    const made = await hook({ txId: "txh2", p: old.p, job: "jm3" });
    const second = (await made.run()).value!;
    const other = await hook({ txId: "txh2", p: old.p, out: media2, job: "jm4", source: "a2" });
    expect((await other.run()).error).toMatchObject({ code: "IDEM_KEY_REUSED", details: { txId: "txh2", rev: second.rev } });
  }, 120_000);

  test("an empty author's job of a named author's key is answered from its record, as the store answers it (D3, #351)", async () => {
    const { p, run } = await hook({ txId: "txa1", author: "ann" });
    const first = (await run()).value!;
    const empty = await hook({ txId: "txa1", p, author: "", out: media2, job: "jm2" });
    expect((await empty.run()).value).toMatchObject({ asset: first.asset, path: first.path, rev: first.rev });
    expect(await mattes(p)).toHaveLength(1);
    const bob = await hook({ txId: "txa1", p, author: "bob", out: media2, job: "jm3" });
    expect((await bob.run()).error).toMatchObject({ code: "IDEM_KEY_REUSED", details: { author: "ann", requestedAuthor: "bob" } });
  }, 120_000);

  describe("a matte file in assets/ is never removed on a replay's word alone (#363)", () => {
    test("a copy that fails part-way removes its temp file", async () => {
      // A handle whose second read fails: the temp file exists by then.
      let reads = 0;
      const failing = async () => ({
        stat: async () => ({ size: 3 << 20 }),
        read: async (buf: Buffer, off: number, len: number) => {
          if (++reads > 1) throw Object.assign(new Error("read failed"), { code: "EIO" });
          buf.fill(1, off, off + len);
          return { bytesRead: len, buffer: buf };
        },
        close: async () => undefined,
      });
      const { p, run } = await hook({ txId: "txf1", open: failing });
      expect((await run()).error).toBeDefined();
      expect(reads, "the copy had started").toBe(2);
      const assets = join(p.dir, "assets");
      expect(existsSync(assets) ? readdirSync(assets) : [], "no temp file left").toEqual([]);
    }, 120_000);

    /** The replay never reads `out/` (no re-placement): its file is not looked at. */
    let opened = 0;
    const untouched = async () => {
      opened++;
      throw new Error("the replay opened out/matte.mp4");
    };

    test("a replay answered by its own record keeps its file, though the record's add was undone", async () => {
      const { p, run, file } = await hook({ txId: "txu1", author: "test" });
      const first = (await run()).value!;
      await p.engine.undo(JSON.stringify({ txId: "u1", author: "test", branch: "main" }));
      expect(await mattes(p), "the matte is undone on main").toHaveLength(0);
      opened = 0;
      const again = await hook({ txId: "txu1", p, rerun: true, job: "jb", author: "test", open: untouched });
      expect((await again.run()).value).toMatchObject({ path: first.path, rev: first.rev });
      expect(opened).toBe(0);
      expect(existsSync(file), "the record's file stays for a redo").toBe(true);
    }, 120_000);

    test("a replay refused for another branch keeps the same bytes' file, whose record was undone", async () => {
      const { p, run, file } = await hook({ txId: "txu2", author: "test" });
      const first = (await run()).value!;
      await p.engine.undo(JSON.stringify({ txId: "u2", author: "test", branch: "main" }));
      expect(await mattes(p), "the matte is undone on main").toHaveLength(0);
      const feature = (JSON.parse(await p.engine.branchCreate(JSON.stringify({ txId: "b1", author: "test", name: "feature", from: "main" }))) as { branchInfo: { id: string } }).branchInfo.id;
      opened = 0;
      const replay = await hook({ txId: "txu2", p, rerun: true, job: "jb", author: "test", branch: feature, open: untouched });
      expect((await replay.run()).error).toMatchObject({ code: "IDEM_KEY_REUSED", details: { txId: "txu2", rev: first.rev } });
      expect(opened).toBe(0);
      expect(existsSync(file)).toBe(true);
    }, 120_000);
  });

  describe("a failed commit removes no file, which a record may name (#388)", () => {
    const protectedMain = () => host(caller(U(3), { denyBranches: ["main"] }));
    /**
     * Adds the placed file to `p` as a media asset. Schema 9 (arch D40) names it one way only, by
     * its project location (schema 8's absolute and `./` spellings are a client's no more).
     */
    const nameIt = async (p: Project): Promise<void> => {
      const file = join(p.dir, "assets", matteFiles(p)[0]!);
      const pr = JSON.parse(await probe(file)) as { fingerprint: string; duration: string; video: unknown };
      const head = JSON.parse(await p.engine.snapshot("main")) as { rev: number; project: { schemaVersion: number } };
      const location = { root: { kind: "project" }, path: `assets/${basename(file)}` };
      const op = { op: "asset.add", id: "$b", location, kind: "media", fingerprint: pr.fingerprint, duration: pr.duration, video: pr.video };
      await p.engine.commit(JSON.stringify({ txId: "named", author: "test", branch: "main", baseRev: head.rev, schemaVersion: head.project.schemaVersion, ops: [op] }));
    };

    test("a file an asset names is kept", async () => {
      const p = await project(mkdtempSync(join(work, "sd-")));
      // Another write names the placed file, then this job's commit fails.
      const commit: Project["registry"]["commit"] = () => Effect.promise(() => nameIt(p)).pipe(Effect.andThen(Effect.fail(finError("CONFLICT", "the head moved"))));
      const { file, run } = await hook({ txId: "txn1", p, projects: { commit } });
      expect((await run()).error?.code).toBe("CONFLICT");
      expect(existsSync(file), "an asset names the file").toBe(true);
    }, 120_000);

    test("a file another writer named and undid before the cleanup is kept for a redo", async () => {
      const p = await project(mkdtempSync(join(work, "sd-")));
      // Named, then undone, then this job's commit fails: no head names it, the log does.
      const commit: Project["registry"]["commit"] = () =>
        Effect.promise(async () => {
          await nameIt(p);
          await p.engine.undo(JSON.stringify({ txId: "un", author: "test", branch: "main" }));
        }).pipe(Effect.andThen(Effect.fail(finError("CONFLICT", "the head moved"))));
      const { file, run } = await hook({ txId: "txh9", p, projects: { commit } });
      expect((await run()).error?.code).toBe("CONFLICT");
      expect(existsSync(file), "the undone record's file stays for a redo").toBe(true);
    }, 120_000);

    test("a replay's failed commit keeps the same bytes' file, whose record was undone", async () => {
      const { p, run, file } = await hook({ txId: "txr1", author: "test" });
      await run();
      await p.engine.undo(JSON.stringify({ txId: "u3", author: "test", branch: "main" }));
      expect(await mattes(p), "the matte is undone on main").toHaveLength(0);
      const replay = await hook({ txId: "txr2", p, rerun: true, job: "jr", author: "test", host: protectedMain() });
      expect((await replay.run()).error?.code).toBe("BRANCH_PROTECTED");
      expect(existsSync(file), "the undone record's file stays for a redo").toBe(true);
    }, 120_000);

  });

  describe("the record of the mattes this server placed (#363, owner decision 2026-11-26)", () => {
    /** The digests `meta` `placedMattes` holds in the project's database here. */
    const placed = (p: Project): string[] => {
      const db = new DatabaseSync(join(p.serverData, "projects", p.projectId, "project.fdb"), { readOnly: true });
      try {
        const row = db.prepare("SELECT value FROM meta WHERE key = 'placedMattes'").get() as { value: string } | undefined;
        return row === undefined ? [] : (JSON.parse(row.value) as { digests: string[] }).digests;
      } finally {
        db.close();
      }
    };
    const digestOf = (path: string): string => path.slice("assets/matte-".length, -".mp4".length);

    test("the hook places its matte through the engine's record: recorded before it appears, the entry kept by a failed commit", async () => {
      const p = await project(mkdtempSync(join(work, "sd-")));
      const seen: string[][] = [];
      const on: Project["registry"]["on"] = (id, f) => (seen.push(matteFiles(p)), p.registry.on(id, f));
      const { file, path, run } = await hook({ txId: "txr9", p, host: host(caller(U(3), { denyBranches: ["main"] })), projects: { on } });
      expect((await run()).error?.code).toBe("BRANCH_PROTECTED");
      expect(seen, "one engine call, with nothing placed yet").toEqual([[]]);
      expect(existsSync(file)).toBe(true);
      expect(placed(p)).toEqual([digestOf(path)]);
    }, 120_000);

    test("a committed matte leaves no entry", async () => {
      const { p, path, run } = await hook({ txId: "txr8" });
      expect((await run()).value).toMatchObject({ path });
      expect(placed(p)).toEqual([]);
    }, 120_000);

    test("a record that cannot be written places nothing", async () => {
      const on: Project["registry"]["on"] = () => Effect.fail(finError("DB_ERROR", "the database is full"));
      const { p, run } = await hook({ txId: "txr7", projects: { on } });
      expect((await run()).error?.code).toBe("DB_ERROR");
      expect(matteFiles(p)).toEqual([]);
      expect(readdirSync(join(p.dir, "assets")), "no temp file left").toEqual([]);
    }, 120_000);
  });

  test("a job without a caller is refused, never committed under an open guard", async () => {
    const { p, run } = await hook({ txId: "txc0", host: null });
    expect((await run()).error).toMatchObject({ code: "INTERNAL", details: { field: "host" } });
    expect(await mattes(p)).toHaveLength(0);
  }, 120_000);

  test("the file is named by its content: the same bytes already there are reused; a rerun is answered from the log (review B1, O8)", async () => {
    const { p, file, path, run } = await hook({ txId: "txs1" });
    place(file, readFileSync(media));
    const first = (await run()).value!;
    expect(first).toMatchObject({ path, txId: "txs1" });
    expect(readFileSync(file).equals(readFileSync(media))).toBe(true);
    const again = (await run()).value!;
    expect(again).toMatchObject({ asset: first.asset, rev: first.rev, path, txId: "txs1" });
    expect(await mattes(p)).toHaveLength(1);
  }, 120_000);

  test("other bytes under the txId's old name are never touched: no orphan is replaced (review B1)", async () => {
    const { p, path, txFile, run } = await hook({ txId: "txo1" });
    place(txFile, "an earlier run's encode");
    expect((await run()).value).toMatchObject({ path, txId: "txo1" });
    expect(readFileSync(txFile, "utf8")).toBe("an earlier run's encode");
    expect(matteFiles(p)).toEqual([path.slice("assets/".length)]);
  }, 120_000);

  test("a refusal never deletes a file this attempt did not create (review B1)", async () => {
    const { p, file, txFile, run } = await hook({ txId: "txk1", host: host(caller(U(4), { denyBranches: ["main"] })) });
    place(file, readFileSync(media));
    place(txFile, readFileSync(media));
    expect((await run()).error?.code).toBe("BRANCH_PROTECTED");
    expect([existsSync(file), existsSync(txFile)]).toEqual([true, true]);
    expect(await mattes(p)).toHaveLength(0);
  }, 120_000);

  test("two attempts of one txId (two owners) with other bytes: one asset, whose file is its own bytes (review B1)", async () => {
    const serverData = mkdtempSync(join(work, "sd-"));
    const p = await project(serverData);
    // The worst order without a lock: B starts once A has placed and probed its file and reached
    // its commit; A's commit waits (at most 3 s) until B has placed its own file and reached its
    // commit; B's commit waits until A's is done.
    let aAtCommit: (() => void) | undefined;
    const atCommit = new Promise<void>((r) => (aAtCommit = r));
    let bArrived: (() => void) | undefined;
    const arrived = new Promise<void>((r) => (bArrived = r));
    let aDone: (() => void) | undefined;
    const done = new Promise<void>((r) => (aDone = r));
    const timeout = () => new Promise<void>((r) => setTimeout(r, 3000));
    const commitA: Project["registry"]["commit"] = (id, tx, g, meta) =>
      Effect.sync(() => aAtCommit?.()).pipe(Effect.flatMap(() => Effect.promise(() => Promise.race([arrived, timeout()])))).pipe(Effect.flatMap(() => p.registry.commit(id, tx, g, meta)), Effect.ensuring(Effect.sync(() => aDone?.())));
    const commitB: Project["registry"]["commit"] = (id, tx, g, meta) =>
      Effect.sync(() => bArrived?.()).pipe(Effect.flatMap(() => Effect.promise(() => done)), Effect.flatMap(() => p.registry.commit(id, tx, g, meta)));
    const a = await hook({ txId: "txd1", p, projects: { commit: commitA }, job: "ja" });
    const b = await hook({ txId: "txd1", p, projects: { commit: commitB }, out: media2, job: "jb" });
    const pa = a.run();
    await Promise.race([atCommit, timeout()]);
    const [ra, rb] = await Promise.all([pa, b.run()]);
    expect(ra.value?.asset, JSON.stringify([ra, rb])).toBeDefined();
    expect(rb.value?.asset).toBe(ra.value?.asset);
    const all = await mattes(p);
    expect(all).toHaveLength(1);
    const asset = all[0]! as { path: string; fingerprint?: string };
    const onDisk = JSON.parse(await probe(join(p.dir, asset.path))) as { fingerprint: string };
    expect(onDisk.fingerprint, "the asset's fingerprint is its file's").toBe(asset.fingerprint);
    expect(asset.path).toBe(contentPath(join(p.dir, asset.path)));
    expect(matteFiles(p)).toEqual([asset.path.slice("assets/".length)]);
  }, 120_000);

  test("an attempt whose commit answers another attempt's record keeps its own file for the sweep (review B1, #388)", async () => {
    const other = { tx: { txId: "txe1", ops: [{ op: "asset.add", kind: "matte", location: { root: { kind: "project" }, path: "assets/matte-" + "0".repeat(64) + ".mp4" } }] }, rev: 9, diff: { changes: [{ kind: "asset", change: "added", id: "aOther" }] } };
    const { p, file, run } = await hook({ txId: "txe1", projects: { commit: () => Effect.succeed(other as never) } });
    expect((await run()).value).toMatchObject({ asset: "aOther", rev: 9, path: other.tx.ops[0]!.location.path, txId: "txe1" });
    expect(existsSync(file), "this attempt's file stays for the sweep (#388)").toBe(true);
  }, 120_000);

  test("a txId another command committed is IDEM_KEY_REUSED", async () => {
    const { run } = await hook({ txId: "t0" });
    expect((await run()).error?.code).toBe("IDEM_KEY_REUSED");
  }, 120_000);

  test("a credential ended in the durable store refuses a recovered run, though this process never saw it end (review B3)", async () => {
    const sd = mkdtempSync(join(work, "auth-"));
    const store = openControlStore(sd, { serverId: "sid-1", checkpoint: false });
    try {
      const audit = new Audit(store);
      const before = new Credentials(store, Buffer.alloc(32, 7), audit);
      const { credential } = before.mint(CONSOLE, { kind: "agent", label: "a" });
      before.markEnded({ kind: "agent", id: credential.id }, "owner");
      before.persist();
      before.dispose();
      // A fresh process: the durable store knows; fin-store's in-process set does not.
      const fresh = new Credentials(store, Buffer.alloc(32, 7), audit);
      const { p, file, run } = await hook({ txId: "txv1", host: host(caller(credential.id)), rerun: true, credentials: fresh });
      expect((await run()).error?.code).toBe("CREDENTIAL_REVOKED");
      expect(await mattes(p)).toHaveLength(0);
      expect(existsSync(file)).toBe(false);
      fresh.dispose();
    } finally {
      await store.close();
    }
  }, 120_000);
});

describe("the stagings (review S4)", () => {
  type View = { id: string; kind: string; state: string; params?: unknown; finishedAt?: number };
  /** An engine whose unfinished jobs are `jobs`; `done` ends one. */
  function fakeEngine(jobs: View[]) {
    let listener: ((j: View) => void) | undefined;
    const engine = {
      onDone: (l: (j: View) => void) => ((listener = l), () => (listener = undefined)),
      get: (id: string) => Effect.succeed(jobs.find((j) => j.id === id) ?? { id, kind: MEDIA_TEST_MATTE_PRODUCER, state: "succeeded", finishedAt: 1 }),
      list: (q: { kind?: string }) => ({ jobs: jobs.filter((j) => j.kind === q.kind && j.finishedAt === undefined) }),
    };
    return { engine, done: (j: View) => listener?.({ ...j, finishedAt: 2 }) };
  }
  const staging = (sd: string, id: string) => {
    mkdirSync(matteStaging(sd, id), { recursive: true });
    writeFileSync(join(matteStaging(sd, id), "alpha-000000.bin"), "x");
  };

  test("at start with no staging folder yet, an unfinished producer is still released: its later staging goes once it ends (review S5)", async () => {
    const sd = mkdtempSync(join(work, "sd-"));
    const producer: View = { id: "jq", kind: MEDIA_TEST_MATTE_PRODUCER, state: "running" };
    const f = fakeEngine([producer]);
    const st = matteStagings(f.engine as never, sd);
    stagings.push(st);
    await st.sweep();
    staging(sd, "jq");
    f.done(producer);
    await until(() => !existsSync(matteStaging(sd, "jq")), "the producer's staging is removed once it ends");
  });

  test("at start, a staging no unfinished job names goes; an unfinished producer's goes once it ends", async () => {
    const sd = mkdtempSync(join(work, "sd-"));
    for (const id of ["ja", "jb", "jc"]) staging(sd, id);
    const matte: View = { id: "jm", kind: MEDIA_MATTE_ENCODE, state: "queued", params: { producer: "ja" } };
    const producer: View = { id: "jb", kind: MEDIA_TEST_MATTE_PRODUCER, state: "running" };
    const f = fakeEngine([matte, producer]);
    const st = matteStagings(f.engine as never, sd);
    stagings.push(st);
    await st.sweep();
    expect(readdirSync(join(sd, "media", "mattes")).sort()).toEqual(["ja", "jb"]);
    f.done(producer);
    await until(() => !existsSync(matteStaging(sd, "jb")), "no RPC survives a restart: the producer's staging is released");
    f.done(matte);
    await until(() => !existsSync(matteStaging(sd, "ja")), "the matte job's staging goes when it ends");
  });

  test("the RPC releases a staging no matte job of its own takes: a failed submit, another job of the txId, a failed producer", async () => {
    const cases: Array<{ name: string; matte: (spec: { params: MatteEncodeParams; host?: unknown }) => Effect.Effect<unknown, FinError>; producerState?: string; released: boolean }> = [
      { name: "submit fails", matte: () => Effect.fail(toFinError(Object.assign(new Error("full"), { code: "JOB_QUEUE_FULL" }))), released: true },
      { name: "deduped", matte: () => Effect.succeed({ id: "jx", state: "succeeded", result: {}, params: { producer: "jother" } }), released: true },
      { name: "producer failed", matte: () => Effect.die("never submitted"), producerState: "failed", released: true },
      { name: "taken", matte: (spec) => Effect.succeed({ id: "jm", state: "succeeded", result: { ok: true }, params: spec.params }), released: false },
    ];
    for (const c of cases) {
      const released: string[] = [];
      const hosts: unknown[] = [];
      const engine = {
        submit: (_o: unknown, spec: { kind: string; params: MatteEncodeParams; host?: unknown }) => {
          if (spec.kind === MEDIA_TEST_MATTE_PRODUCER) return Effect.succeed({ id: "jp", state: "queued" });
          hosts.push(spec.host);
          return c.matte(spec);
        },
        wait: ([id]: string[]) => Effect.succeed([id === "jp" ? { id, state: c.producerState ?? "succeeded" } : { id, state: "succeeded", result: {} }]),
      };
      const registry = {
        ensure: () => Effect.void,
        txGet: () => Effect.succeed(null),
        resolveBranch: (_: string, b: string) => Effect.succeed(b),
        onBranch: () => Effect.succeed({ frames: 10, width: 160, height: 90 }),
      };
      const meta = caller();
      await Effect.runPromise(Effect.exit(matteEncode({ registry, engine, stagings: { release: (id: string) => released.push(id) } } as never, OWNER, meta, { projectId: "p1", source: "a1", branch: "main", txId: "tx1", author: "test" }, true)));
      expect(released, c.name).toEqual(c.released ? ["jp"] : []);
      if (c.producerState === undefined) expect(hosts, c.name).toEqual([{ meta }]);
    }
  });
});

describe("media.matte.encode's request fields (#595)", () => {
  test("a txId that is not plain is INVALID_REQUEST {field: txId}, before anything is read", async () => {
    const touched: string[] = [];
    const reach = (name: string) => () => {
      touched.push(name);
      return Effect.die(`${name} reached`);
    };
    const deps = { registry: { ensure: reach("ensure"), txGet: reach("txGet") }, engine: { submit: reach("submit") } };
    const e = await Effect.runPromise(Effect.flip(matteEncode(deps as never, OWNER, caller(), { projectId: "p1", source: "a1", branch: "main", txId: "../tx", author: "test" }, true)));
    expect(e).toMatchObject({ code: "INVALID_REQUEST", details: { field: "txId" }, fix: expect.stringContaining("letters, digits") });
    expect(touched).toEqual([]);
  });
});

describe("a restart replays the matte hooks on a fresh server (review re-check 2)", () => {
  type Registry = ProjectRegistryShape;
  /** A real project registry over `sd` (fresh in-process state), closed with its scope. */
  async function registryOf(sd: string): Promise<{ r: Registry; close: () => Promise<void> }> {
    const scope = Effect.runSync(Scope.make());
    const r = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(sd)));
    return { r, close: () => Effect.runPromise(Scope.close(scope, Exit.void)) };
  }
  const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
  const kinds = (sd: string, projects: Registry, live = true) => (r: Parameters<typeof registerMediaKinds>[0]) =>
    registerMediaKinds(r, { serverData: sd, credentials: { isLive: () => live }, projects });

  /**
   * A matte job whose first server dies in its `onSucceeded`, at its commit (`committed`: just
   * after it), then a fresh registry and engine over the same server data.
   */
  async function crashedInHooks(txId: string, committed: boolean, live = true) {
    const sd = mkdtempSync(join(work, "sd-"));
    const first = await registryOf(sd);
    const { projectId } = await run(first.r.create(join(sd, "p"), "Matte", "30"));
    // The source inside the project folder: a registry without the server's roots maps that alone.
    copyFileSync(media, join(sd, "p", "clip.mp4"));
    const pr = JSON.parse(await probe(media)) as { fingerprint: string; duration: string; video: unknown };
    const head = (await run(first.r.snapshot(projectId, "main"))) as { rev: number; project: { schemaVersion: number } };
    const added = await run(first.r.commit(projectId, { txId: "t0", author: "test", branch: "main", baseRev: head.rev, schemaVersion: head.project.schemaVersion, ops: [{ op: "asset.add", id: "$a1", location: { root: { kind: "project" }, path: "clip.mp4" }, kind: "media", fingerprint: pr.fingerprint, duration: pr.duration, video: pr.video }] }));
    const source = added.diff.changes.find((c) => c.kind === "asset")!.id;
    let engine: TestEngine | undefined;
    let crashed: Promise<void> | undefined;
    const die = () => Effect.promise(() => ((crashed = engine?.crash()), new Promise<never>(() => undefined)));
    const commit: Registry["commit"] = (id, tx, g, meta) => (committed ? Effect.flatMap(first.r.commit(id, tx, g, meta), die) : die());
    engine = await testEngine({ serverData: sd, keepData: true, register: kinds(sd, { ...first.r, commit }) });
    const produced = await engine.runJob(MEDIA_TEST_MATTE_PRODUCER, { frames: FRAMES, width: 160, height: 90 }, { project: projectId });
    expect(produced.state, JSON.stringify(produced.error)).toBe("succeeded");
    const job = await engine.submit(MEDIA_MATTE_ENCODE, params({ projectId, source, width: 160, height: 90, producer: produced.id, txId, branch: "main" }), { project: projectId, host: host() });
    await until(() => crashed !== undefined, "the first server died in the job's onSucceeded");
    await crashed;
    await first.close();
    const second = await registryOf(sd);
    const t = await testEngine({ serverData: sd, keepData: true, register: kinds(sd, second.r, live) });
    const done = await t.wait(job.id);
    const snap = (await run(second.r.snapshot(projectId, "main"))) as Snapshot;
    const dir = second.r.dirOf(projectId)!;
    const files = existsSync(join(dir, "assets")) ? readdirSync(join(dir, "assets")).filter((n) => MATTE_FILE.test(n)) : [];
    const result = { done, mattes: matteAssets(snap.project.assets), files, rev: snap.rev };
    await second.close();
    return result;
  }

  test("an uncommitted job reopens its project, then commits once", async () => {
    const { done, mattes: m, files } = await crashedInHooks("txw1", false);
    expect(done.state, JSON.stringify(done.error)).toBe("succeeded");
    expect(m).toHaveLength(1);
    expect(files).toEqual([m[0]!.path.slice("assets/".length)]);
    expect(done.result).toMatchObject({ path: m[0]!.path, txId: "txw1" });
  }, 300_000);

  test("an already committed job finds its record and succeeds without placing again", async () => {
    const { done, mattes: m, files, rev } = await crashedInHooks("txw2", true);
    expect(done.state, JSON.stringify(done.error)).toBe("succeeded");
    expect(m).toHaveLength(1);
    expect(files).toEqual([m[0]!.path.slice("assets/".length)]);
    expect(done.result).toMatchObject({ path: m[0]!.path, txId: "txw2", rev });
  }, 300_000);

  test("a credential ended meanwhile: CREDENTIAL_REVOKED, nothing committed", async () => {
    const { done, mattes: m, files } = await crashedInHooks("txw3", false, false);
    expect(done.state).toBe("failed");
    expect(done.error?.code).toBe("CREDENTIAL_REVOKED");
    expect(m).toHaveLength(0);
    // The first server's placed file stays for the orphan sweep (#388, #363); nothing names it.
    expect(files).toHaveLength(1);
  }, 300_000);
});
