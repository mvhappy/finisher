// The model manager in finisherd (plan 8C Task 13, Decisions 10, 11 and 21): the rows in
// control.db, `models.list` (licence and attribution), `models.fetch` (`jobs.submit`),
// `models.watch` (progress), `models.rm` (human-only; refused while a stage or a job uses the
// model), `analysis.models.autoFetch` off answering `MODEL_MISSING` with the fetch command,
// against a loopback HTTPS server with a per-run certificate that only a test-hooks build of
// fin-node may reach.
import { createHash } from "node:crypto";
import { chmodSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, truncateSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:https";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { defaultScopes, type FinError, type ModelWatchEvent, type Principal, type Scope } from "@finisher/contracts";
import type { ModelEvent, ModelInfo, ModelRef } from "@finisher/core-types";
import { generateIdentityKey, ModelStore, selfSignedCert } from "@finisher/fin-node";
import { Effect, Exit, Fiber, Stream } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { ModelManager } from "../src/analysis/models.ts";
import { modelHandlers } from "../src/analysis/models-rpc.ts";
import { lazyModels } from "../src/analysis/wiring.ts";
import { openControlStore, type ControlStore } from "../src/control/db.ts";
import "../src/plugins/tables.ts";
import { LOCAL } from "../src/principal.ts";
import { chainHarness, codeOf, errorOf } from "./support/chain-harness.ts";

const HOST = "models.test";
let server: Server;
let port = 0;
let ca = "";
const bodies = new Map<string, Buffer>();
const hits = new Map<string, number>();
const redirects = new Map<string, string>();

beforeAll(async () => {
  const id = generateIdentityKey();
  ca = selfSignedCert(id.pem, [HOST, "other.test"], 1);
  server = createServer({ key: id.pem, cert: ca }, (req, res) => {
    const body = bodies.get(req.url ?? "");
    hits.set(req.url ?? "", (hits.get(req.url ?? "") ?? 0) + 1);
    const to = redirects.get(req.url ?? "");
    if (to !== undefined) {
      res.writeHead(302, { location: to, "content-length": 0 }).end();
      return;
    }
    if (body === undefined) {
      res.writeHead(404, { "content-length": 0 }).end();
      return;
    }
    res.writeHead(200, { "content-length": body.length });
    // Slowly, so progress shows: 16 KiB every 10 ms.
    let at = 0;
    const next = () => {
      if (at >= body.length) return void res.end();
      res.write(body.subarray(at, at + 16384));
      at += 16384;
      setTimeout(next, 10);
    };
    next();
  });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", () => r()));
  port = (server.address() as AddressInfo).port;
});

afterAll(() => new Promise<void>((r) => server.close(() => r())));

let tmp: string;
let control: ControlStore;
let store: ModelStore;
let manager: ModelManager;
let autoFetch = true;

const sha = (b: Buffer) => createHash("sha256").update(b).digest("hex");

/** A single-file model served at `/<id>.onnx`. */
function model(id: string, size: number, extra: Partial<ModelRef> = {}): ModelRef {
  const body = Buffer.alloc(size, id.charCodeAt(0));
  bodies.set(`/${id}.onnx`, body);
  return {
    id,
    url: `https://${HOST}:${port}/${id}.onnx`,
    sha256: sha(body),
    bytes: size,
    license: "MIT",
    attribution: `${id} by its authors, MIT`,
    provenance: "upstream",
    purpose: "models.test",
    ...extra,
  } as ModelRef;
}

const hooks = () => ({ resolve: [[HOST, "127.0.0.1"], ["other.test", "127.0.0.1"]] as Array<[string, string]>, caPem: ca, backoffMs: [1, 1, 1] });

/** Placed models are read-only (0444 in 0555): writable again so the temp tree can go. */
function unprotect(dir: string): void {
  let st;
  try {
    st = lstatSync(dir);
  } catch {
    return;
  }
  if (!st.isDirectory()) return;
  chmodSync(dir, 0o755);
  for (const n of readdirSync(dir)) unprotect(join(dir, n));
}

beforeEach(() => {
  hits.clear();
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-models-")));
  mkdirSync(join(tmp, "sd"), { recursive: true, mode: 0o700 });
  control = openControlStore(join(tmp, "sd"), { serverId: "sid-test", checkpoint: false });
  store = ModelStore.open(join(tmp, "sd", "plugins", "models"), { testHooks: hooks() });
  autoFetch = true;
  manager = new ModelManager({ db: control.db, store, autoFetch: () => autoFetch });
});

afterEach(async () => {
  manager.close();
  await control.close();
  unprotect(tmp);
  rmSync(tmp, { recursive: true, force: true });
});

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const failure = async (e: Effect.Effect<unknown, FinError>): Promise<FinError> => {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) throw new Error(`expected a failure, got ${JSON.stringify(exit.value)}`);
  return (Exit.findErrorOption(exit) as { value: FinError }).value;
};

async function until(f: () => boolean, ms = 20_000): Promise<void> {
  const end = Date.now() + ms;
  while (!f()) {
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 20));
  }
}

const stateOf = (id: string) => manager.list().find((m) => m.id === id)?.state;

const agent = (scopes: Scope[]): Principal => ({ kind: "agent", id: "01agent000000000000000000a", scopes, projects: "*", branches: "*", human: false });
const CONSOLE: Principal = { kind: "console", id: "console", scopes: defaultScopes("console"), projects: "*", branches: "*", human: true };
const projects = { isOpen: () => false, dirOf: () => undefined, resolveBranch: () => Effect.succeed("main"), branches: () => Effect.succeed([]) };
const rpc = (principals: Record<number, Principal>) =>
  chainHarness(principals, { projects } as never, () => modelHandlers({ manager, guard: (_tag, self) => self }) as unknown as Record<string, unknown>);

describe("models", () => {
  test("list_shows_licence_and_attribution", async () => {
    const vad = model("vad", 20_000);
    const asr = model("asr", 30_000, { license: "CC-BY-4.0", attribution: "ASR by NVIDIA, CC BY 4.0" });
    manager.register("@finisher/speech", "bundled", [vad, asr]);
    manager.register("@acme/other", "registry", [vad]);
    const h = rpc({ 1: LOCAL });
    const exit = await h.call(1, "models.list", {});
    expect(Exit.isSuccess(exit)).toBe(true);
    const rows = (exit as Exit.Success<{ models: ModelInfo[] }>).value.models;
    expect(rows.map((r) => r.id)).toEqual(["asr", "vad"]);
    expect(rows[0]).toEqual({ id: "asr", sha256: asr.sha256, bytes: 30_000, licence: "CC-BY-4.0", attribution: "ASR by NVIDIA, CC BY 4.0", provenance: "upstream", plugins: ["@finisher/speech"], received: 0 });
    expect(rows[1]!.plugins).toEqual(["@acme/other", "@finisher/speech"]);
    expect(rows[1]!.licence).toBe("MIT");
    expect(rows[1]!.attribution).toBe("vad by its authors, MIT");
    // Unregistered plugins drop out of the list.
    manager.unregister("@acme/other");
    manager.unregister("@finisher/speech");
    expect(manager.list()).toEqual([]);
  });

  test("a closed manager starts no fetch; the server's lazy one is gone after its release (8C Task 18 review)", async () => {
    const vad = model("vad", 10_000);
    manager.register("@finisher/speech", "bundled", [vad]);
    manager.close();
    expect((await failure(manager.fetch(["vad"]))).code).toBe("SERVER_UNAVAILABLE");
    expect((await failure(manager.need("@finisher/speech", ["vad"]))).code).toBe("SERVER_UNAVAILABLE");
    await new Promise((r) => setTimeout(r, 200));
    expect([...hits.values()].reduce((a, b) => a + b, 0)).toBe(0);
    expect(stateOf("vad")).toBeUndefined();
    // `main.ts`'s one manager: made on first use, closed with the server's scope.
    const lazy = lazyModels({ serverData: join(tmp, "sd"), db: control.db });
    const made = lazy()!;
    expect(lazy()).toBe(made);
    lazy.close();
    expect(lazy()).toBeUndefined();
    made.register("@finisher/speech", "bundled", [vad]);
    expect((await failure(made.need("@finisher/speech", ["vad"]))).code).toBe("SERVER_UNAVAILABLE");
  });

  test("fetch_needs_jobs_submit", async () => {
    manager.register("@finisher/speech", "bundled", [model("vad", 10_000)]);
    const h = rpc({ 1: agent(["server.read"]), 2: agent(["jobs.submit"]) });
    expect(codeOf(await h.call(1, "models.fetch", { models: ["vad"] }))).toBe("SCOPE_DENIED");
    expect(codeOf(await h.call(1, "models.list", {}))).toBeUndefined();
    const ok = await h.call(2, "models.fetch", { models: ["vad"] });
    expect(errorOf(ok)).toBeUndefined();
    await until(() => stateOf("vad") === "ready");
    expect(codeOf(await h.call(2, "models.fetch", { models: ["nope"] }))).toBe("MODEL_UNKNOWN");
  });

  test("rm_is_human_only", async () => {
    manager.register("@finisher/speech", "bundled", [model("vad", 10_000)]);
    await run(manager.fetch(["vad"]));
    await until(() => stateOf("vad") === "ready");
    // An agent credential holding the scope still cannot: plugin.admin is a person's.
    const h = rpc({ 1: LOCAL, 2: agent(["plugin.admin", "jobs.submit"]), 3: CONSOLE });
    expect(codeOf(await h.call(1, "models.rm", { models: ["vad"] }))).toBe("HUMAN_ONLY");
    expect(codeOf(await h.call(2, "models.rm", { models: ["vad"] }))).toBe("HUMAN_ONLY");
    expect(stateOf("vad")).toBe("ready");
    const done = await h.call(3, "models.rm", { models: ["vad"], challenge: h.challenge(3) });
    expect(errorOf(done)).toBeUndefined();
    expect(stateOf("vad")).toBeUndefined();
  });

  test("rm_refuses_a_model_in_use_by_a_running_job", async () => {
    const vad = model("vad", 10_000);
    manager.register("@finisher/speech", "bundled", [vad]);
    await run(manager.fetch(["vad"]));
    await until(() => stateOf("vad") === "ready");
    const release = manager.hold(vad.sha256, { stage: "analyze:@finisher/speech:speech", job: "01job00000000000000000000a" });
    const e = await failure(manager.remove(["vad"]));
    expect(e.code).toBe("MODEL_IN_USE");
    expect(e.details).toMatchObject({ stage: "analyze:@finisher/speech:speech", model: "vad" });
    expect(store.modelJson(vad.sha256)).not.toBeNull();
    release();
    expect(await run(manager.remove(["vad"]))).toEqual({ removedModels: ["vad"] });
    expect(store.modelJson(vad.sha256)).toBeNull();
    expect(control.db.prepare("SELECT COUNT(*) AS n FROM models").get()).toEqual({ n: 0 });
  });

  test("autofetch_off_answers_model_missing_with_fix", async () => {
    manager.register("@finisher/speech", "bundled", [model("vad", 10_000), model("asr", 20_000)]);
    autoFetch = false;
    const e = await failure(manager.need("@finisher/speech", ["vad", "asr"]));
    expect(e.code).toBe("MODEL_MISSING");
    expect(e.details).toEqual({ models: ["vad", "asr"] });
    expect(e.fix).toContain("finisherd models fetch vad asr");
    expect(e.fix).toContain("analysis.models.autoFetch");
    expect(hits.get("/vad.onnx") ?? 0).toBe(0);
    // On: the answer names what downloads, and the fetch starts.
    autoFetch = true;
    const making = await run(manager.need("@finisher/speech", ["vad", "asr"]));
    expect(making).toEqual({
      state: "making",
      models: [
        { id: "vad", bytes: 10_000, licence: "MIT", attribution: "vad by its authors, MIT" },
        { id: "asr", bytes: 20_000, licence: "MIT", attribution: "asr by its authors, MIT" },
      ],
    });
    await until(() => stateOf("vad") === "ready" && stateOf("asr") === "ready");
    expect(await run(manager.need("@finisher/speech", ["vad", "asr"]))).toEqual({ state: "ready" });
  });

  // A plan session's run (owner, 2026-11-27): `fetch: false` starts nothing, whatever autoFetch says.
  test("need_without_fetching_starts_none_and_names_the_models", async () => {
    manager.register("@finisher/speech", "bundled", [model("vad", 10_000), model("asr", 20_000)]);
    const e = await failure(manager.need("@finisher/speech", ["vad", "asr"], { fetch: false }));
    expect(e.code).toBe("MODEL_MISSING");
    expect(e.details).toEqual({ models: ["vad", "asr"] });
    expect(hits.get("/vad.onnx") ?? 0).toBe(0);
    expect([stateOf("vad"), stateOf("asr")]).toEqual([undefined, undefined]);
    // Ready models: the same ask answers ready, with nothing fetched for it.
    await run(manager.fetch(["vad", "asr"]));
    await until(() => stateOf("vad") === "ready" && stateOf("asr") === "ready");
    expect(await run(manager.need("@finisher/speech", ["vad", "asr"], { fetch: false }))).toEqual({ state: "ready" });
  });

  test("a fetch interrupted by a restart starts again, and rm waits for it", async () => {
    const vad = model("vad", 200_000);
    manager.register("@finisher/speech", "bundled", [vad]);
    // A row a previous run left `fetching`, with nothing in flight now.
    control.db.prepare("INSERT INTO models (sha256, id, bytes, state, received, updated_at) VALUES (?, 'vad', 200000, 'fetching', 1000, 1)").run(vad.sha256);
    await run(manager.fetch(["vad"]));
    expect(store.status().map((s) => s.sha256)).toEqual([vad.sha256]);
    const e = await failure(manager.remove(["vad"]));
    expect(e.code).toBe("MODEL_IN_USE");
    expect(e.details).toEqual({ model: "vad", reason: "fetching" });
    await until(() => stateOf("vad") === "ready");
  });

  test("watch_streams_progress", async () => {
    const big = model("big", 400_000);
    manager.register("@finisher/speech", "bundled", [big]);
    const h = rpc({ 1: LOCAL, 2: agent(["jobs.submit"]) });
    const handlers = modelHandlers({ manager, guard: (_t, s) => s });
    const seen: ModelWatchEvent[] = [];
    const fiber = Effect.runFork(Stream.runForEach(handlers["models.watch"]({}, { client: { id: 1 } }), (e) => Effect.sync(() => seen.push(e))));
    await new Promise((r) => setTimeout(r, 20));
    expect(errorOf(await h.call(2, "models.fetch", { models: ["big"] }))).toBeUndefined();
    await until(() => seen.some((e) => e.state === "ready"));
    await Effect.runPromise(Fiber.interrupt(fiber));
    const states = seen.map((e) => e.state).filter((s, i, a) => s !== a[i - 1]);
    expect(states).toEqual(["fetching", "verifying", "ready"]);
    const received = seen.filter((e) => e.state === "fetching").map((e) => e.received);
    expect(received.length).toBeGreaterThan(2);
    expect(received.every((r, i) => i === 0 || r >= received[i - 1]!)).toBe(true);
    expect(seen.every((e) => !("verified" in e)), "identities never reach a client").toBe(true);
    // The row records the identities fin-node took, as text.
    const row = control.db.prepare("SELECT state, received, verified FROM models WHERE sha256 = ?").get(big.sha256) as { state: string; received: number; verified: string };
    expect(row.state).toBe("ready");
    expect(row.received).toBe(400_000);
    expect(JSON.parse(row.verified)[0]).toMatchObject({ name: "big.onnx", size: 400_000 });
  });

  test("local_https_server_only_in_tests", async () => {
    // The test-hooks store reaches the loopback server by name, through its CA.
    const vad = model("vad", 5000);
    manager.register("@finisher/speech", "bundled", [vad]);
    await run(manager.fetch(["vad"]));
    await until(() => stateOf("vad") === "ready");
    // Without hooks the policy refuses the loopback address, at once (no retry).
    const plain = ModelStore.open(join(tmp, "plain"));
    const spec = ModelStore.specOf({ ...vad, url: `https://127.0.0.1:${port}/vad.onnx` }, "@finisher/speech", "registry");
    const before = hits.get("/vad.onnx");
    const t0 = Date.now();
    const s = await plain.fetch(spec);
    expect(s.state).toBe("failed");
    expect(s.error).toMatchObject({ code: "MODEL_DOWNLOAD_FAILED", details: { model: "vad", reason: "privateAddress" } });
    expect(Date.now() - t0).toBeLessThan(900);
    expect(hits.get("/vad.onnx")).toBe(before);
    // A bundled manifest's model is held to its lock's hosts (and their CDNs): a redirect
    // elsewhere is refused; a registry manifest's may follow it.
    const other = model("other", 5000);
    redirects.set("/moved.onnx", `https://other.test:${port}/other.onnx`);
    const off = ModelStore.specOf({ ...other, url: `https://${HOST}:${port}/moved.onnx` }, "@finisher/speech", "bundled");
    const o = await store.fetch(off);
    expect(o.error).toMatchObject({ code: "MODEL_DOWNLOAD_FAILED", details: { model: "other", reason: "origin" } });
    expect(hits.get("/other.onnx") ?? 0).toBe(0);
    const followed = await store.fetch(ModelStore.specOf({ ...other, url: `https://${HOST}:${port}/moved.onnx` }, "@acme/other", "registry"));
    expect(followed.state).toBe("ready");
    expect(hits.get("/other.onnx")).toBe(1);
  });
});

test("rows survive a restart and a changed file is checked again", async () => {
  const vad = model("vad", 8000);
  manager.register("@finisher/speech", "bundled", [vad]);
  await run(manager.fetch(["vad"]));
  await until(() => stateOf("vad") === "ready");
  manager.close();
  // A disk fault: the file changes under the store. The next start finds it, marks it failed
  // and deletes it, and the failure reaches the listeners (stages unregister).
  const file = join(tmp, "sd", "plugins", "models", vad.sha256, "vad.onnx");
  chmodSync(join(file, ".."), 0o755);
  chmodSync(file, 0o644);
  writeFileSync(file, Buffer.alloc(8000, 1));
  chmodSync(file, 0o444);
  chmodSync(join(file, ".."), 0o555);
  manager = new ModelManager({ db: control.db, store, autoFetch: () => false });
  const failed: string[] = [];
  manager.onFailed((sha256) => failed.push(sha256));
  manager.register("@finisher/speech", "bundled", [vad]);
  await manager.start();
  expect(stateOf("vad")).toBe("failed");
  expect(failed).toEqual([vad.sha256]);
  expect(store.modelJson(vad.sha256)).toBeNull();
  expect(readFileSync(join(tmp, "sd", "control.db")).length).toBeGreaterThan(0);
});

/** A ready `vad` whose file is then swapped for a 64 MiB one (zeros), so its check takes a while and fails its digest. */
async function slowCheck(): Promise<{ vad: ModelRef; file: string }> {
  const vad = model("vad", 8000);
  manager.register("@finisher/speech", "bundled", [vad]);
  await run(manager.fetch(["vad"]));
  await until(() => stateOf("vad") === "ready");
  manager.close();
  const file = join(tmp, "sd", "plugins", "models", vad.sha256, "vad.onnx");
  chmodSync(join(file, ".."), 0o755);
  chmodSync(file, 0o644);
  truncateSync(file, 64 * 1024 * 1024);
  chmodSync(file, 0o444);
  chmodSync(join(file, ".."), 0o555);
  return { vad, file };
}

describe("start-up checks", () => {
  test("a model registered after start is checked, and its check is joined, not raced", async () => {
    const { vad } = await slowCheck();
    autoFetch = false;
    manager = new ModelManager({ db: control.db, store, autoFetch: () => autoFetch });
    const failed: string[] = [];
    manager.onFailed((sha256) => failed.push(sha256));
    await manager.start();
    const before = hits.get("/vad.onnx");
    manager.register("@finisher/speech", "bundled", [vad]);
    // The check is registered at once: it is in flight, so ...
    expect(store.status().map((s) => [s.sha256, s.state])).toEqual([[vad.sha256, "verifying"]]);
    // ... an analysis waits for it instead of answering MODEL_MISSING (auto-fetch is off) ...
    expect(await run(manager.need("@finisher/speech", ["vad"]))).toMatchObject({ state: "making" });
    // ... `models.fetch` joins it instead of starting another ...
    await run(manager.fetch(["vad"]));
    // ... and `models.rm` is refused while it runs.
    const e = await failure(manager.remove(["vad"]));
    expect(e.code).toBe("MODEL_IN_USE");
    expect(e.details).toEqual({ model: "vad", reason: "verifying" });
    await manager.checks();
    await until(() => stateOf("vad") === "failed");
    expect(failed).toEqual([vad.sha256]);
    expect(store.modelJson(vad.sha256)).toBeNull();
    expect(hits.get("/vad.onnx")).toBe(before);
  });

  test("late events for a removed model do not bring its row back", async () => {
    const vad = model("vad", 8000);
    manager.close();
    let emit: (e: ModelEvent) => void = () => {};
    const fake = {
      onEvent: (f: (e: ModelEvent) => void) => {
        emit = f;
        store.onEvent(f);
      },
      fetch: (s: never) => store.fetch(s),
      reverify: (s: never, v?: string | null) => store.reverify(s, v),
      remove: (sha: string) => store.remove(sha),
      status: () => store.status(),
      modelJson: (sha: string) => store.modelJson(sha),
    } as unknown as ModelStore;
    manager = new ModelManager({ db: control.db, store: fake, autoFetch: () => true });
    manager.register("@finisher/speech", "bundled", [vad]);
    await run(manager.fetch(["vad"]));
    await until(() => stateOf("vad") === "ready");
    expect(await run(manager.remove(["vad"]))).toEqual({ removedModels: ["vad"] });
    // A late end of a check or fetch of the model, after the row went.
    emit({ sha256: vad.sha256, id: "vad", bytes: 8000, state: "failed", received: 0, error: { code: "IO_ERROR", message: "late", details: {} } });
    expect(control.db.prepare("SELECT COUNT(*) AS n FROM models").get()).toEqual({ n: 0 });
    // A check's events still queued when models.rm ran: its `verifying`, then its `ready`.
    emit({ sha256: vad.sha256, id: "vad", bytes: 8000, state: "verifying", received: 8000 });
    emit({ sha256: vad.sha256, id: "vad", bytes: 8000, state: "ready", received: 8000, verified: "[]" });
    expect(control.db.prepare("SELECT COUNT(*) AS n FROM models").get()).toEqual({ n: 0 });
    expect(stateOf("vad")).toBeUndefined();
  });
});
