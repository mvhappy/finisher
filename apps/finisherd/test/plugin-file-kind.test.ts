// The `plugin.file` v1 kind (8L Task 4, Decisions 3-4): one cold job per file command run,
// never RPC-submittable, never retried. Its input is resolved at submit (a person's anywhere the
// server reads, an agent's only beneath its workspace, confined, with no link on the way),
// measured (its type one of the command's `accepts`, at most 2 GiB, hashed), then copied into
// `in/<name>` before the process starts and checked against the run; its branch snapshot is the
// one held at submit; an import's or export's job holds no egress. Its answer is checked by
// fin-node and dispatched by direction (Tasks 5-6; refused until they exist). The fixture
// plugin (the 8B probe) is installed straight into the control tables through the cold rig, as
// `fileCommands` is not consumable until Task 7.
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, truncateSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type JobOwner, type JobView, type Principal, SCOPES } from "@finisher/contracts";
import type { FileInput, FileRun, Permission } from "@finisher/core-types";
import { blake3Hex, Engine } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { makeKindRegistry, type KindSpec } from "../src/jobs/kinds.ts";
import { JOB_TIMEOUT_EXTRA, jobTimeoutS } from "../src/jobs/materialiser.ts";
import { FILE_KIND, FILE_TIMEOUT_S, type FileKindDeps, fileKind, fileSubmit } from "../src/jobs/kinds/plugin.file.ts";
import { type FileSource, measureFileInput, resolveFileSource } from "../src/plugins/files/input.ts";
import { PAGE_BYTES, pinOf } from "../src/plugins/host/calls.ts";
import { coldPluginKind } from "../src/plugins/host/cold.ts";
import { registerPluginFamily } from "../src/plugins/host/family.ts";
import { LOCAL } from "../src/principal.ts";
import { checkedOnly } from "../src/jobs/rpc.ts";
import { type TestEngine, until } from "./support/jobs.ts";
import { rpc } from "./support/jobs-rpc.ts";
import { type ColdRig, closeColdRigs, coldRig, GRANTS, ID, PERSON, probeDir, SYSTEM, VERSION } from "./support/plugin-cold-rig.ts";

const scratch: string[] = [];
afterEach(async () => {
  await closeColdRigs();
  for (const d of scratch.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

const LONG = 60_000;
const PROJECT = "01project0000000000000000a";
const SRT = "1\n00:00:00,000 --> 00:00:01,000\nhello\n";
const ARGS = { type: "object", additionalProperties: true, properties: {} };
const IMPORT = { name: "srt", title: "Import SRT", direction: "import", accepts: ["application/x-subrip"], args: ARGS };
const EXPORT = { name: "vtt", title: "Export VTT", direction: "export", produces: ["text/vtt"], args: ARGS };
const PUBLISH = { name: "send", title: "Send", direction: "publish", accepts: ["application/x-subrip"], args: ARGS };
/** An export whose own time limit is 1 s. */
const QUICK = { name: "quick", title: "Quick", direction: "export", produces: ["text/vtt"], args: ARGS, timeoutS: 1 };
const AGENT = { kind: "agent", id: "s1", scopes: [...SCOPES], projects: ["01project0000000000000000a"], branches: "*", human: false } as unknown as Principal;
const DEVICE = { kind: "device", id: "d1", scopes: [...SCOPES], projects: "*", branches: "*", human: false } as unknown as Principal;
const NET: Permission = { perm: "net", origins: ["https://example.org"] };
const SECRETS: Permission = { perm: "secrets", names: ["token"], mode: "brokered" };
const sha256 = (b: string | Buffer) => createHash("sha256").update(b).digest("hex");
const errorOf = (j: JobView) => j.error as { code: string; details?: Record<string, unknown> } | undefined;
const run = <A>(e: Effect.Effect<A, unknown>) => Effect.runPromise(e as Effect.Effect<A, never>);
const flip = (e: Effect.Effect<unknown, unknown>) => Effect.runPromise(Effect.flip(e)) as Promise<{ code: string; details?: Record<string, unknown> }>;

let realProject: unknown;
/** A real project's JSON (what `project.snapshot` pages). */
async function projectJson(): Promise<unknown> {
  if (realProject !== undefined) return realProject;
  const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-proj-")));
  const e = await Engine.create(sd, join(sd, "p"), "Files", "30");
  realProject = JSON.parse(await e.snapshot("main")).project;
  await e.close();
  rmSync(sd, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  return realProject;
}

interface FileRig {
  readonly rig: ColdRig;
  /** A project folder (canonical) with `workspace/s1/`, `workspace/s2/` and `workspace/shared/`. */
  readonly dir: string;
  /** Live reads of the branch (`deps.snapshot`), and its rev now. */
  readonly world: { reads: number; rev: number };
  /** Holds `main` of the project at `rev` (as a submit does), answering the run's snapshot. */
  hold(rev: number, branch?: string, edit?: (project: Record<string, unknown>) => unknown): Promise<NonNullable<FileRun["snapshot"]> & { release: () => void }>;
  /** A file of the project folder. */
  file(rel: string, text?: string): string;
  /** `principal`'s source `path`; a device's allowed roots are `allowed` (the project folder by default; `null`: no provider). */
  source(principal: Principal, path: string, allowed?: ReadonlyArray<string> | null): Effect.Effect<FileSource, unknown>;
  submit(r: FileRun, o?: { source?: FileSource; grants?: ReadonlyArray<Permission>; owner?: JobOwner; rights?: unknown }): Promise<JobView>;
  wait(j: JobView): Promise<JobView>;
}

async function fileRig(o: { directions?: FileKindDeps["directions"] } = {}): Promise<FileRig> {
  let tables: ColdRig["tables"] | undefined;
  const rig = await coldRig({
    manifest: { contributes: { fileCommands: [IMPORT, EXPORT, PUBLISH, QUICK] } },
    register: (r, host, serverData) =>
      r.registerKind(fileKind({ serverData, host, tables: { installedFull: (id) => tables?.installedFull(id) }, ...(o.directions === undefined ? {} : { directions: o.directions }) }) as unknown as KindSpec),
  });
  tables = rig.tables;
  writeFileSync(join(probeDir(rig.serverData), "kinds.json"), JSON.stringify([{ kind: "test.echo", version: 1 }, { kind: FILE_KIND, version: 1 }]));
  const project = await projectJson();
  const world = { reads: 0, rev: 9 };
  rig.host.serve({
    live: (owner) => (owner.kind === "local" ? LOCAL : undefined),
    reach: { subtree: (_p, _root, _project, branch) => Effect.succeed(branch) },
    snapshot: () => Effect.sync(() => (world.reads++, { rev: world.rev, project })),
  });
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-src-")));
  scratch.push(dir);
  for (const d of ["workspace/s1", "workspace/s2", "workspace/shared"]) mkdirSync(join(dir, d), { recursive: true });
  return {
    rig,
    dir,
    world,
    async hold(rev, branch = "main", edit = (p) => p) {
      const h = rig.host.calls.hold(PROJECT, branch, pinOf({ rev, project: edit(project as Record<string, unknown>) }));
      return { project: PROJECT, branch, rev, held: h.id, release: h.release };
    },
    file(rel, text = SRT) {
      const p = join(dir, rel);
      writeFileSync(p, text);
      return p;
    },
    source(principal, path, allowed = [dir]) {
      const projects = { dirOf: () => dir, ...(allowed === null ? {} : { allowedRoots: () => Effect.succeed(allowed) }) } as unknown as ChainProjects;
      return resolveFileSource({ principal, projects, projectId: PROJECT, projectDir: dir, path });
    },
    submit(r, s = {}) {
      const owner = s.owner ?? PERSON;
      const spec = fileSubmit(rig.host, {
        owner,
        invoker: { ...owner, scopes: [...SCOPES], projects: "*" },
        plugin: { id: ID, version: VERSION, grants: [...(s.grants ?? GRANTS)] },
        run: r,
        project: PROJECT,
        ...(s.source === undefined ? {} : { location: s.source }),
      });
      return run(rig.engine.submit(owner, s.rights === undefined ? spec : { ...spec, rights: s.rights }));
    },
    wait: (j) => rig.wait(j.id, LONG),
  };
}

/** A person's source `rel` of the rig's project folder, and its input as measured. */
async function personSource(f: FileRig, rel: string, accepts: ReadonlyArray<string> = IMPORT.accepts): Promise<{ source: FileSource; input: FileInput }> {
  const source = await run(f.source(LOCAL, rel));
  return { source, input: await run(measureFileInput(source, accepts)) };
}

/** `job` once its worker has recorded what it saw (it is then held on its gate), and what it saw. */
async function runningHeld(f: FileRig, job: JobView): Promise<NonNullable<ReturnType<typeof seen>>> {
  // Well inside the test's own deadline, so a job that never runs fails here, naming itself.
  return until(() => seen(f, job), LONG / 2).catch(() => {
    throw new Error(`job ${job.id} never ran`);
  });
}

/** What the probe saw of `job` (its `observed-<job>.json`), or `undefined` when it never ran. */
function seen(f: FileRig, job: JobView): { pid: number; entries: string[]; input: { bytes: number; sha256: string } | null; limits: { timeoutS?: number } | null; calls: Array<{ rev?: number; error?: { code: string; details?: Record<string, unknown> } }> } | undefined {
  try {
    return f.rig.observed(job) as never;
  } catch {
    return undefined;
  }
}

describe("plugin.file v1", () => {
  test("kind_not_rpc_submittable", async () => {
    const f = await fileRig();
    const kind = fileKind({ serverData: f.rig.serverData, host: f.rig.host, tables: f.rig.tables });
    expect(kind.kind).toBe(FILE_KIND);
    expect(kind.rpc).toBeUndefined();
    // Decision 3: one run, never retried, pool `cpu`, the commands' longest timeout (each
    // run waits its own command's, as `plugin.command.run` does), the family's memory.
    expect(kind.maxAttempts).toBe(1);
    expect(kind.resources).toEqual(["cpu"]);
    expect(kind.timeoutS).toBe(FILE_TIMEOUT_S);
    expect(FILE_TIMEOUT_S).toBe(3600);
    expect(kind.memory).toBeUndefined();
    // Not resumable (review of #937): no batch item can stay outstanding across a stop or a pause.
    expect(kind.batch).toBeUndefined();
    expect(kind.resumable).toBeUndefined();
    const r = makeKindRegistry();
    registerPluginFamily(r, { serverData: f.rig.serverData, installed: () => undefined });
    expect(() => r.registerKind({ ...kind, rpc: true, paramsReach: () => [], branchFields: [] } as unknown as KindSpec)).toThrow(/cannot be submitted by RPC/);
  });

  test("prepare_rechecks_command_in_installed_manifest", async () => {
    const f = await fileRig();
    f.file("subs.srt");
    const { source, input } = await personSource(f, "subs.srt");
    const snapshot = await f.hold(3);
    const base: FileRun = { command: "srt", direction: "import", args: {}, input, snapshot };
    // A command the installed manifest does not name: refused before the process starts.
    const none = await f.wait(await f.submit({ ...base, command: "nope" }, { source }));
    expect(errorOf(none)).toMatchObject({ code: "PLUGIN_NOT_FOUND", details: { plugin: `${ID}@${VERSION}`, name: "nope" } });
    expect(seen(f, none)).toBeUndefined();
    // Another direction than the manifest's (an export command run as an import).
    const other = await f.wait(await f.submit({ ...base, command: "vtt" }, { source }));
    expect(errorOf(other)).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "direction" } });
    // An input type the command does not accept.
    f.file("subs.vtt");
    const vtt = await personSource(f, "subs.vtt", ["text/vtt"]);
    const refused = await f.wait(await f.submit({ ...base, input: vtt.input }, { source: vtt.source }));
    expect(errorOf(refused)).toMatchObject({ code: "FILE_TYPE_REFUSED", details: { accepts: IMPORT.accepts } });
    // An input without the source the submit resolved (a host that lost it): refused.
    const lost = await f.wait(await f.submit(base));
    expect(errorOf(lost)).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "input" } });
    for (const j of [other, refused, lost]) expect(seen(f, j)).toBeUndefined();
  });

  test("input_copied_into_in_before_spawn_with_hash", async () => {
    const f = await fileRig();
    f.file("My Subs.srt");
    const { source, input } = await personSource(f, "My Subs.srt");
    expect(input).toEqual({ name: "My-Subs.srt", mediaType: "application/x-subrip", bytes: Buffer.byteLength(SRT), blake3: blake3Hex(Buffer.from(SRT)) });
    const job = await f.wait(await f.submit({ command: "srt", direction: "import", args: {}, input, snapshot: await f.hold(3) }, { source }));
    // The process found exactly the staged file, the bytes the run declares.
    expect(seen(f, job)).toMatchObject({ entries: ["My-Subs.srt"], input: { bytes: Buffer.byteLength(SRT), sha256: sha256(SRT) } });
    expect(job.attempts).toBe(1);
    // Tasks 5-6 commit and place: until then a checked answer is refused, never committed.
    expect(errorOf(job)).toMatchObject({ code: "PLUGIN_RUNTIME_UNAVAILABLE", details: { kind: FILE_KIND, reason: "importNotServed" } });
    // The source changed after submit: refused at the stage, before the process starts.
    f.file("My Subs.srt", SRT.replace("hello", "jello"));
    const changed = await f.wait(await f.submit({ command: "srt", direction: "import", args: {}, input, snapshot: await f.hold(3) }, { source }));
    expect(errorOf(changed)).toMatchObject({ code: "JOB_INPUT_INVALID", details: { reason: "changed", file: "in/My-Subs.srt" } });
    expect(seen(f, changed)).toBeUndefined();
  });

  test("on_output_checks_the_answer_and_dispatches_by_direction", async () => {
    const got: unknown[] = [];
    const f = await fileRig({
      directions: {
        import: ({ result }) => Effect.sync(() => (got.push(result), { committed: true })),
      },
    });
    f.file("subs.srt");
    const { source, input } = await personSource(f, "subs.srt");
    const base: FileRun = { command: "srt", direction: "import", args: {}, input, snapshot: await f.hold(3) };
    const ok = await f.wait(await f.submit(base, { source }));
    expect(ok.state, JSON.stringify(ok.error)).toBe("succeeded");
    expect(ok.result).toEqual({ committed: true });
    expect(got).toEqual([{ direction: "import", tx: { ops: [] } }]);
    // An answer of another direction, or one that does not decode: refused without the plugin's text.
    const wrong = await f.wait(await f.submit({ ...base, snapshot: await f.hold(3), args: { probe: { answer: { direction: "publish", receipt: {} } } } }, { source }));
    expect(errorOf(wrong)).toMatchObject({ code: "PLUGIN_OUTPUT_INVALID", details: { reason: "schema", rule: "direction" } });
    const garbled = await f.wait(await f.submit({ ...base, snapshot: await f.hold(3), args: { probe: { answer: { direction: "import", tx: { ops: [] }, secret: "PLUGIN-TEXT" } } } }, { source }));
    expect(errorOf(garbled)).toMatchObject({ code: "PLUGIN_OUTPUT_INVALID", details: { reason: "schema", rule: "decode" } });
    expect(JSON.stringify(garbled.error)).not.toContain("PLUGIN-TEXT");
    expect(got).toHaveLength(1);
    // The refused answer stays on the row (a restart replays the hook), but no client is shown it.
    expect(wrong.result).toBeDefined();
    const client = rpc({ engine: f.rig.engine } as TestEngine).as({ ...PERSON, kind: "local", scopes: [...SCOPES], projects: "*", branches: "*", human: true } as Principal);
    for (const j of [wrong, garbled]) expect((await client.ok("jobs.get", { job: j.id })).result).toBeUndefined();
    expect((await client.ok("jobs.get", { job: ok.id })).result).toEqual({ committed: true });
    const raw = { ...wrong, state: "running" as const, result: { direction: "publish", receipt: { url: "javascript:x" } } };
    expect(checkedOnly(raw).result).toBeUndefined();
    expect(checkedOnly({ ...raw, state: "succeeded" }).result).toBeDefined();
    const { via: _via, ...notPlugin } = raw;
    expect(checkedOnly({ ...notPlugin, family: "media" }).result).toBeDefined();
  });

  test("link_or_non_regular_source_refused", async () => {
    const f = await fileRig();
    const real = f.file("real.srt");
    symlinkSync(real, join(f.dir, "link.srt"));
    expect((await flip(f.source(LOCAL, "link.srt").pipe(Effect.flatMap((s) => measureFileInput(s, IMPORT.accepts))))).code).toBe("PATH_NOT_ALLOWED");
    mkdirSync(join(f.dir, "folder.srt"));
    expect((await flip(f.source(LOCAL, "folder.srt").pipe(Effect.flatMap((s) => measureFileInput(s, IMPORT.accepts))))).code).toBe("ASSET_UNREADABLE");
    // A source swapped for a link after submit: refused at the stage, the plugin never runs.
    const { source, input } = await personSource(f, "real.srt");
    rmSync(real);
    writeFileSync(join(f.dir, "other.srt"), SRT);
    symlinkSync(join(f.dir, "other.srt"), real);
    const job = await f.wait(await f.submit({ command: "srt", direction: "import", args: {}, input, snapshot: await f.hold(3) }, { source }));
    expect(errorOf(job)?.code).toBe("PATH_NOT_ALLOWED");
    expect(seen(f, job)).toBeUndefined();
  });

  test("agent_source_outside_workspace_refused", async () => {
    const f = await fileRig();
    const outside = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-out-")));
    scratch.push(outside);
    writeFileSync(join(outside, "x.srt"), SRT);
    f.file("subs.srt");
    f.file("workspace/s1/mine.srt");
    f.file("workspace/s2/theirs.srt");
    f.file("workspace/shared/ours.srt");
    symlinkSync(join(f.dir, "subs.srt"), join(f.dir, "workspace/s1/escape.srt"));
    const measured = (path: string) => f.source(AGENT, path).pipe(Effect.flatMap((s) => measureFileInput(s, IMPORT.accepts)));
    for (const path of ["subs.srt", join(f.dir, "subs.srt"), "workspace/s2/theirs.srt", "workspace/s1/../../subs.srt", join(outside, "x.srt"), "workspace/s1/escape.srt"]) {
      const e = await flip(measured(path));
      expect(e.code, path).toBe("PATH_NOT_ALLOWED");
    }
    expect((await run(measured("workspace/s1/mine.srt"))).name).toBe("mine.srt");
    expect((await run(measured(join(f.dir, "workspace/shared/ours.srt")))).name).toBe("ours.srt");
    // A person reads where the server does (the project folder, elsewhere).
    expect((await personSource(f, join(outside, "x.srt"))).input.bytes).toBe(Buffer.byteLength(SRT));
  });

  test("extension_not_in_accepts_refused", async () => {
    const f = await fileRig();
    for (const name of ["subs.vtt", "subs.txt", "subs", "subs.srt.exe"]) {
      f.file(name);
      const e = await flip(f.source(LOCAL, name).pipe(Effect.flatMap((s) => measureFileInput(s, IMPORT.accepts))));
      expect(e, name).toMatchObject({ code: "FILE_TYPE_REFUSED", details: { accepts: IMPORT.accepts } });
      expect(JSON.stringify(e)).not.toContain(f.dir);
    }
  });

  test("input_over_cap_refused", async () => {
    const f = await fileRig();
    const big = f.file("big.srt", "");
    // Sparse: over the cap in size, not in blocks.
    truncateSync(big, 2 ** 31 + 1);
    const e = await flip(f.source(LOCAL, "big.srt").pipe(Effect.flatMap((s) => measureFileInput(s, IMPORT.accepts))));
    expect(e).toMatchObject({ code: "FILE_INPUT_TOO_LARGE", details: { max: 2 ** 31 } });
  });

  test(
    "snapshot_held_at_submit",
    async () => {
      const f = await fileRig();
      f.file("subs.srt");
      const { source, input } = await personSource(f, "subs.srt");
      const reads = { probe: { calls: [{ method: "project.snapshot", params: {} }, { method: "project.view", params: {} }] } };
      // The branch moved on to rev 9 after the submits held rev 3: both directions read rev 3,
      // and nothing reads the live branch.
      const imported = await f.wait(await f.submit({ command: "srt", direction: "import", args: reads, input, snapshot: await f.hold(3) }, { source }));
      const exported = await f.wait(await f.submit({ command: "vtt", direction: "export", args: reads, snapshot: await f.hold(3) }));
      for (const j of [imported, exported]) {
        const calls = seen(f, j)?.calls;
        expect(calls?.[0], JSON.stringify(calls)).toEqual({ rev: 3 });
        expect(calls?.[1]?.error).toBeUndefined();
      }
      expect(f.world.reads).toBe(0);
      // A run whose hold is gone (released, or held by an earlier server process): refused at
      // prepare, never served from the live branch.
      const gone = await f.hold(3);
      gone.release();
      const { release: _r, ...snapshot } = gone;
      const refused = await f.wait(await f.submit({ command: "vtt", direction: "export", args: reads, snapshot }));
      expect(errorOf(refused)).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "snapshot" } });
      expect(seen(f, refused)).toBeUndefined();
      // A snapshot of another project than the job's: refused too.
      const elsewhere = { ...(await f.hold(3)), project: "01project0000000000000000b" };
      const { release: _e, ...other } = elsewhere;
      const wrong = await f.wait(await f.submit({ command: "vtt", direction: "export", args: reads, snapshot: other }));
      expect(errorOf(wrong)).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "snapshot" } });
      expect(f.world.reads).toBe(0);
    },
    LONG,
  );

  test(
    "egress_refused_outside_publish",
    async () => {
      const f = await fileRig();
      const grants = [...GRANTS, NET, SECRETS];
      // The submit's rights: no origin and no secret name for an import or an export, whatever
      // the plugin holds; a publish keeps them.
      const rights = (direction: FileRun["direction"]) =>
        (fileSubmit(f.rig.host, { owner: PERSON, invoker: { ...PERSON, scopes: [...SCOPES], projects: "*" }, plugin: { id: ID, version: VERSION, grants }, run: { command: "x", direction, args: {} } }).rights as { grants: Permission[] }).grants;
      for (const d of ["import", "export"] as const) {
        expect(rights(d).flatMap((g) => (g.perm === "net" ? g.origins : g.perm === "secrets" ? g.names : []))).toEqual([]);
      }
      expect(rights("publish")).toEqual(expect.arrayContaining([NET, SECRETS]));
      f.file("subs.srt");
      const { source, input } = await personSource(f, "subs.srt");
      const calls = {
        probe: {
          calls: [
            { method: "net.fetch", params: { request: { url: "https://example.org/x", method: "GET" } } },
            { method: "net.fetch", params: { request: { url: "https://example.org/x", method: "GET" }, grant: "token" } },
          ],
        },
      };
      const imported = await f.wait(await f.submit({ command: "srt", direction: "import", args: calls, input, snapshot: await f.hold(3) }, { source, grants }));
      const exported = await f.wait(await f.submit({ command: "vtt", direction: "export", args: calls, snapshot: await f.hold(3) }, { grants }));
      for (const j of [imported, exported]) {
        const c = seen(f, j)?.calls;
        expect(c?.[0]?.error, JSON.stringify(c)).toMatchObject({ code: "EGRESS_DENIED", details: { origin: "https://example.org" } });
        expect(c?.[1]?.error?.code).toBe("SECRET_MISSING");
      }
      // A submit that hands an import egress anyway (not through `fileSubmit`): refused at prepare.
      const leaky = f.rig.rightsOf(PERSON, grants);
      const refused = await f.wait(await f.submit({ command: "srt", direction: "import", args: calls, input, snapshot: await f.hold(3) }, { source, grants, rights: leaky }));
      expect(errorOf(refused)).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "rights" } });
      expect(seen(f, refused)).toBeUndefined();
    },
    LONG,
  );

  test(
    "never_retried_on_crash",
    async () => {
      const f = await fileRig();
      f.file("subs.srt");
      const { source, input } = await personSource(f, "subs.srt");
      const job = await f.wait(await f.submit({ command: "srt", direction: "import", args: { probe: { crash: true } }, input, snapshot: await f.hold(3) }, { source }));
      expect(job.state).toBe("failed");
      expect(errorOf(job)?.code).toBe("PLUGIN_CRASHED");
      expect(job.attempts).toBe(1);
      // It ran once, with its input staged.
      expect(seen(f, job)?.input?.sha256).toBe(sha256(readFileSync(join(f.dir, "subs.srt"))));
    },
    LONG,
  );

  // Review of #937, finding 1: a paired device reads only inside the server's allowed roots, as `asset.probe` lets it.
  test("device_source_outside_allowed_roots_refused", async () => {
    const f = await fileRig();
    const outside = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-dev-")));
    scratch.push(outside);
    writeFileSync(join(outside, "x.srt"), SRT);
    f.file("subs.srt");
    const e = await flip(f.source(DEVICE, join(outside, "x.srt")));
    expect(e).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { reason: "outsideRoots" } });
    // No roots wired: a device reaches no path; inside its roots, it opens beneath the innermost.
    expect((await flip(f.source(DEVICE, "subs.srt", []))).code).toBe("PATH_NOT_ALLOWED");
    expect(await run(f.source(DEVICE, "subs.srt"))).toEqual({ root: f.dir, path: join(f.dir, "subs.srt") });
    // No roots provider: no path either.
    expect((await flip(f.source(DEVICE, "subs.srt", null))).code).toBe("PATH_NOT_ALLOWED");
    // Nested roots: the innermost that holds the file is the open's root.
    f.file("workspace/shared/ours.srt");
    const nested = await run(f.source(DEVICE, "workspace/shared/ours.srt", [f.dir, join(f.dir, "workspace")]));
    expect(nested.root).toBe(join(f.dir, "workspace"));
    // A root given through a link is its real folder.
    const linkedRoot = join(outside, "linked-root");
    symlinkSync(f.dir, linkedRoot);
    expect(await run(f.source(DEVICE, "subs.srt", [linkedRoot]))).toEqual({ root: f.dir, path: join(f.dir, "subs.srt") });
    // The local person is unrestricted.
    expect((await run(f.source(LOCAL, join(outside, "x.srt")))).path).toBe(join(outside, "x.srt"));
  });

  // Review of #937, finding 2: an agent's file is opened beneath its own session's folder (or
  // `workspace/shared/`), not the whole workspace, so no junction on the way reaches another's.
  test("agent_source_opened_beneath_its_own_session_folder", async () => {
    const f = await fileRig();
    f.file("workspace/s1/mine.srt");
    f.file("workspace/shared/ours.srt");
    f.file("workspace/s2/theirs.srt");
    expect(await run(f.source(AGENT, "workspace/s1/mine.srt"))).toEqual({ root: join(f.dir, "workspace", "s1"), path: join(f.dir, "workspace", "s1", "mine.srt") });
    expect((await run(f.source(AGENT, "workspace/shared/ours.srt"))).root).toBe(join(f.dir, "workspace", "shared"));
    // A link inside the session's folder to another session's: refused by the confined open.
    symlinkSync(join(f.dir, "workspace", "s2"), join(f.dir, "workspace", "s1", "j"));
    const via = f.source(AGENT, "workspace/s1/j/theirs.srt").pipe(Effect.flatMap((s) => measureFileInput(s, IMPORT.accepts)));
    expect((await flip(via)).code).toBe("PATH_NOT_ALLOWED");
    // A session folder that is itself a link to another's is no root.
    const other = { ...AGENT, id: "s3" } as Principal;
    symlinkSync(join(f.dir, "workspace", "s2"), join(f.dir, "workspace", "s3"));
    expect(await flip(f.source(other, "workspace/s3/theirs.srt"))).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { reason: "linkedFolder" } });
  });

  // Review of #937, finding 5: a released hold is refused on every later page, not only the first.
  test(
    "released_hold_refused_on_a_later_page",
    async () => {
      const f = await fileRig();
      // Two pages: the later read is of page 1, past what the first read served.
      const snapshot = await f.hold(3, "main", (p) => ({ ...p, name: "x".repeat(PAGE_BYTES + 10) }));
      const { release, ...held } = snapshot;
      const calls = [{ method: "project.snapshot", params: { page: 0 } }, { waitFor: "released-937" }, { method: "project.snapshot", params: { page: 1 } }, { method: "project.view", params: {} }];
      const job = await f.submit({ command: "vtt", direction: "export", args: { probe: { calls } }, snapshot: held });
      // Its first page read and pinned, the hold goes, then the job reads on.
      await until(() => f.rig.host.calls.pinnedJobs() > 0, LONG);
      release();
      writeFileSync(join(probeDir(f.rig.serverData), "released-937"), "");
      const done = await f.wait(job);
      const c = seen(f, done)?.calls;
      expect(c?.[0], JSON.stringify(c)).toEqual({ rev: 3 });
      for (const later of [c?.[1], c?.[2]]) expect(later?.error, JSON.stringify(c)).toMatchObject({ code: "INVALID_REQUEST", details: { reason: "snapshotReleased" } });
      expect(f.world.reads).toBe(0);
    },
    LONG,
  );

  // Review of #937, finding 6: the command's own `timeoutS` is the job's, told to its process.
  test(
    "command_timeout_is_the_job_s",
    async () => {
      const f = await fileRig();
      // Held on a gate never opened: only its time limit ends it.
      const quick = await f.wait(await f.submit({ command: "quick", direction: "export", args: { probe: { gate: "gate-quick-937" } }, snapshot: await f.hold(3) }));
      // The plugin family's word for the engine's `JOB_TIMEOUT`.
      expect(errorOf(quick), JSON.stringify(quick.error)).toMatchObject({ code: "PLUGIN_TIMEOUT", details: { cause: "JOB_TIMEOUT" } });
      expect(quick.attempts).toBe(1);
      expect(seen(f, quick)?.limits?.timeoutS).toBe(1);
      // A stored limit that is not whole seconds is not the job's (the host's watch is integral).
      expect(jobTimeoutS(3600, { [JOB_TIMEOUT_EXTRA]: 1.2345 })).toBe(3600);
      expect(jobTimeoutS(3600, { [JOB_TIMEOUT_EXTRA]: 2 })).toBe(2);
      // A command that names none gets the default (Decision 2).
      const plain = await f.wait(await f.submit({ command: "vtt", direction: "export", args: {}, snapshot: await f.hold(3) }));
      expect(seen(f, plain)?.limits?.timeoutS).toBe(600);
    },
    LONG,
  );

  // Review of #937, finding 7: a restart's re-run of `onSucceeded` reaches the handler marked as one.
  test("rerun_reaches_the_handler_marked", async () => {
    const got: boolean[] = [];
    const f = await fileRig();
    const kind = fileKind({ serverData: f.rig.serverData, host: f.rig.host, tables: f.rig.tables, directions: { export: ({ rerun }) => Effect.sync(() => (got.push(rerun), "done")) } });
    const snapshot = await f.hold(3);
    const { release: _r, ...held } = snapshot;
    const job = { id: "job-937", kind: FILE_KIND, via: { plugin: `${ID}@${VERSION}` }, project: PROJECT, params: { command: "vtt", direction: "export", args: {}, snapshot: held } } as unknown as JobView & { params: FileRun };
    const result = { direction: "export", files: [{ name: "a.vtt", mediaType: "text/vtt", bytes: 1 }] };
    for (const rerun of [false, true]) {
      const ctx = { job, result, items: new Map(), rerun, extra: {}, attempt: 1, open: () => Promise.reject(new Error("unused")) };
      expect(await run(kind.onSucceeded!(ctx as never) as Effect.Effect<unknown, unknown>)).toBe("done");
    }
    expect(got).toEqual([false, true]);
  });

  // Review of #937 (optional a): rights are their owner's, so a person's run names its invoker.
  test("file_submit_names_the_invoker_of_a_person", async () => {
    const f = await fileRig();
    const plugin = { id: ID, version: VERSION, grants: GRANTS };
    const r: FileRun = { command: "vtt", direction: "export", args: {} };
    expect(() => fileSubmit(f.rig.host, { owner: PERSON, plugin, run: r })).toThrow(/names its invoker/);
    expect((fileSubmit(f.rig.host, { owner: SYSTEM, plugin, run: r }).rights as { principal: { kind: string } }).principal.kind).toBe("system");
  });

  // Review of #937 (re-review, finding 2): a stall and a time limit falling due together end the
  // job at its time limit, not as stalled.
  test(
    "stall_and_timeout_tie_ends_as_timeout",
    async () => {
      const rig = await coldRig({
        register: (r, host, serverData) =>
          r.registerKind(coldPluginKind({ kind: "test.echo", version: 1, timeoutS: 1, stallS: 1, maxAttempts: 1, defaultPriority: "normal", jobsRoot: join(serverData, "jobs"), contextOf: (job, o) => host.contextOf(job, o), onOutput: ({ result }) => Effect.succeed(result) }) as unknown as KindSpec),
      });
      // It sends `alive`, never progress, for longer than both.
      // Held until a gate the test opens (after the job ended: nothing waits on the clock).
      const job = await rig.wait((await rig.submit("test.echo", { value: { op: "cold", sleepMs: 600_000, release: "gate-tie-937" } })).id, LONG);
      writeFileSync(join(probeDir(rig.serverData), "gate-tie-937"), "");
      expect(errorOf(job), JSON.stringify(job.error)).toMatchObject({ code: "PLUGIN_TIMEOUT", details: { cause: "JOB_TIMEOUT" } });
    },
    LONG,
  );

  // Review of #937 (re-review, finding 3): a running file job is never run twice: a graceful stop
  // ends it, and a pause lets it finish instead of pausing it for a second run.
  test(
    "graceful_stop_with_the_run_outstanding_ends_it",
    async () => {
      const f = await fileRig();
      // Held on a gate never opened: the stop finds it running, whatever the runner's speed.
      const job = await f.submit({ command: "vtt", direction: "export", args: { probe: { gate: "gate-close-937" } }, snapshot: await f.hold(3) });
      await runningHeld(f, job);
      await Effect.runPromise(f.rig.engine.close());
      // Not queued for the next server: it ended.
      const after = await Effect.runPromise(f.rig.engine.get(job.id));
      expect(after.state, JSON.stringify(after)).toBe("interrupted");
      expect(errorOf(after)?.code).toBe("JOB_INTERRUPTED");
    },
    LONG,
  );

  test(
    "pause_lets_a_running_file_job_finish_once",
    async () => {
      const f = await fileRig();
      const job = await f.submit({ command: "vtt", direction: "export", args: { probe: { gate: "gate-pause-937" } }, snapshot: await f.hold(3) });
      const first = (await runningHeld(f, job)).pid;
      // The pause returns while the worker is still held, and the job is still running (a
      // resumable run would be stopped after `PAUSE_GRACE_MS` and left paused for a second run).
      await Effect.runPromise(f.rig.engine.pause({ job: job.id }));
      expect((await Effect.runPromise(f.rig.engine.get(job.id))).state).toBe("running");
      await Effect.runPromise(f.rig.engine.resume({ job: job.id }));
      writeFileSync(join(probeDir(f.rig.serverData), "gate-pause-937"), "");
      const done = await f.wait(job);
      // One run, to its end (the probe's empty export is refused), never a second process.
      expect(errorOf(done)?.code, JSON.stringify(done.error)).toBe("PLUGIN_OUTPUT_INVALID");
      expect(done.attempts).toBe(1);
      expect(seen(f, done)?.pid).toBe(first);
    },
    LONG,
  );
});
