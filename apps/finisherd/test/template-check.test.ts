// `media.templateCheck` and the template commit gate (6D Decisions 17 and 27): the kind's shape
// (cold, cpu, one attempt, 15 s, the SVG check's memory rule, identity by content); the whole
// path through a real test-hooks `fin-workers media`: `asset.probe` stages the bytes the probe
// read, submits the check and waits, and the verdict is kept by the staged bytes' BLAKE3 (a second
// probe submits nothing; a template that only shares another's fingerprint is checked on its own). A crash and a hang, made by the test-hooks marker, end only that worker and become
// `TEMPLATE_INVALID {reason: crashed|hung}`. The commit path (`ProjectRegistry.commit` with the
// gate) waits for one check before it commits a client's `asset.add` of kind `lottieTemplate`,
// refuses a failed one with nothing committed, and answers `TEMPLATE_UNCHECKED` (exit 5) when no
// check can run; records imported from another server are never gated.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join, relative, sep } from "node:path";
import type { FinError, JobView, Principal } from "@finisher/contracts";
import { probe as fileProbe, stagedBlake3, validateJobParams } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { exitCodeOf } from "@finisher/contracts/errors";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { finError, finErrorRaw } from "../src/errors.ts";
import { assetProbe } from "../src/handlers-asset.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { MEDIA_TEMPLATE_CHECK, mediaTemplateCheckKind, TEMPLATE_CHECK_RULES, TEMPLATE_CHECK_TIMEOUT_S, templateCheckTimeoutS } from "../src/jobs/kinds/media.templateCheck.ts";
import { makeLookCheckQueue } from "../src/media/look-check-queue.ts";
import type { CheckEngine } from "../src/media/svg-check.ts";
import { makeTemplateChecks, type TemplateChecks, templateVerdictOf, writeLookTemplateChecks } from "../src/media/template-check.ts";
import { LinkedFolders } from "../src/media/linked-folders.ts";
import { VettedOriginals } from "../src/media/vetted.ts";
import { commitGateOf } from "../src/media/wiring.ts";
import { type CommitGate, type CommitReach, templateAdds, templateGate } from "../src/media/template-gate.ts";
import type { CataloguedFile } from "../src/library/reach.ts";
import { makeProjectRegistry, type ProjectRegistryShape, type RegistryOptions } from "../src/projects.ts";
import { lottieTemplate, writeDotLottie } from "./support/dotlottie.ts";
import { symlinkOrSkip } from "./support/link-or-skip.ts";
import { templateTwins } from "./support/fingerprint-twins.ts";
import { libraryExpect } from "./support/library-expect.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";
import { writeBoundManifest } from "./support/bound-manifest.ts";

let work: string;
const scopes: Scope.Closeable[] = [];
const controls: ControlStore[] = [];
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-template-check-")));
});
afterEach(async () => {
  for (const s of scopes.splice(0)) await Effect.runPromise(Scope.close(s, Exit.void));
  for (const c of controls.splice(0)) await c.close();
  await closeTestEngines();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const LOCAL = { kind: "local", id: "local", human: true, projects: "*", scopes: [] } as unknown as Principal;
const projects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_: string, b: string) => Effect.succeed(b), branches: () => Effect.succeed([]) } as unknown as ChainProjects;
/** A commit by `local` (unrestricted: the gate's probe opens the path as `asset.probe` does). */
const AS_LOCAL: CommitReach = { principal: LOCAL, projects };
let n = 0;
const write = (animation: unknown = lottieTemplate()) => {
  const path = join(work, `t${n++}.lottie`);
  writeDotLottie(path, animation);
  return path;
};
const reasonOf = (e: FinError) => [e.code, (e.details as { reason?: string }).reason];
/** Two templates with one fingerprint: the first passes, the second crashes the check (`templateTwins`). */
const twins = (): [string, string] => {
  const paths: [string, string] = [join(work, `t${n++}.lottie`), join(work, `t${n++}.lottie`)];
  templateTwins(paths);
  return paths;
};
const fingerprintOf = async (path: string) => (JSON.parse(await fileProbe(path)) as { fingerprint: string }).fingerprint;

/** A test engine whose media family runs `media.templateCheck`, and the server's checks over it. */
async function setup(opts: { timeoutS?: number; serverData?: string; engine?: boolean; backoffMs?: number; submitBarrier?: number } = {}) {
  const serverData = opts.serverData ?? mkdtempSync(join(work, "sd-"));
  let engine: TestEngine | undefined;
  // `submitBarrier`: the checks' submits are held until that many have arrived, then reach the
  // engine back to back (so checks that would race really overlap); the jobs they got, in order.
  const submittedIds: string[] = [];
  let arrived = 0;
  let open!: () => void;
  const barrier = new Promise<void>((r) => (open = r));
  const engineOf = (): CheckEngine | undefined => {
    const e = engine?.engine;
    if (e === undefined || opts.submitBarrier === undefined) return e;
    return {
      submit: (owner, spec) =>
        Effect.promise(() => {
          arrived += 1;
          if (arrived >= (opts.submitBarrier as number)) open();
          return barrier;
        }).pipe(
          Effect.flatMap(() => e.submit(owner, spec)),
          Effect.tap((j) => Effect.sync(() => void submittedIds.push(j.id))),
        ),
      wait: (ids, o) => e.wait(ids, o),
      workers: () => e.workers(),
    };
  };
  // A look's reads of an original, counted: its in-place hashes and its staging probes.
  const reads = { hashes: 0, stages: 0 };
  const checks = makeTemplateChecks({
    serverData,
    engine: engineOf,
    ...(opts.backoffMs === undefined ? {} : { backoffMs: opts.backoffMs }),
    hash: (path) => {
      reads.hashes += 1;
      return stagedBlake3(path);
    },
    stage: (path, stage) => {
      reads.stages += 1;
      return fileProbe(path, stage);
    },
  });
  if (opts.engine !== false) {
    engine = await testEngine({
      serverData,
      keepData: true,
      register: (r) =>
        registerMediaKinds(r, {
          serverData,
          projects: { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined },
          templateChecks: checks,
          templateCheckLimits: opts.timeoutS === undefined ? {} : { timeoutS: opts.timeoutS },
        }),
    });
  }
  // Checks submitted: distinct jobs of the kind the engine published a state for.
  const submitted = () => new Set((engine?.events ?? []).filter((e) => e.type === "state" && e.job.kind === MEDIA_TEMPLATE_CHECK).map((e) => e.job.id)).size;
  const deps = { registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {}, generation: { incarnation: "i", n: 0 } }) }, projects, templateChecks: checks };
  const probe = (path: string) => Effect.runPromise(assetProbe(deps, LOCAL, "p1", path));
  const fail = (path: string) => Effect.runPromise(Effect.flip(assetProbe(deps, LOCAL, "p1", path))) as Promise<FinError>;
  return { engine, checks, serverData, probe, fail, submitted, reads, submittedIds };
}

/** The linked folder at `work` the templates outside a project are named below (arch D40), mapped by every registry here. */
const WORK_FOLDER = "01jf0000000000000000000wk1";

async function registry(serverData: string, options?: RegistryOptions): Promise<ProjectRegistryShape> {
  const scope = Effect.runSync(Scope.make());
  scopes.push(scope);
  return Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(serverData, { rootDirs: () => ({ libraries: {}, folders: { [WORK_FOLDER]: work } }), ...options })));
}

/** Where `path` is as a record names it: below the project folder of `projectId`, else below `work`'s linked folder; a relative path is the project's. */
function locationIn(r: ProjectRegistryShape, projectId: string, path: string) {
  const below = (root: string) => {
    const rel = relative(root, path);
    return rel !== "" && !rel.startsWith("..") && !isAbsolute(rel) ? rel.split(sep).join("/") : undefined;
  };
  if (!isAbsolute(path)) return { root: { kind: "project" }, path };
  const dir = r.dirOf(projectId);
  const inProject = dir === undefined ? undefined : below(dir);
  if (inProject !== undefined) return { root: { kind: "project" }, path: inProject };
  return { root: { kind: "folder", id: WORK_FOLDER }, path: below(work) ?? path };
}

/** A client's tx adding the template at `path` (its probe's fields), at the branch head. */
async function addTemplate(r: ProjectRegistryShape, projectId: string, path: string, txId: string) {
  const probed = JSON.parse(await fileProbe(path)) as { fingerprint: string; duration: unknown; lottie: unknown };
  const snap = await Effect.runPromise(r.snapshot(projectId, "main"));
  const schemaVersion = (snap.project as { schemaVersion: number }).schemaVersion;
  const op = { op: "asset.add", id: "$t", kind: "lottieTemplate", location: locationIn(r, projectId, path), fingerprint: probed.fingerprint, duration: probed.duration, lottie: probed.lottie };
  return { txId, author: "test", branch: "main", baseRev: snap.rev, schemaVersion, ops: [op] };
}
const assetsOf = async (r: ProjectRegistryShape, projectId: string) =>
  Object.keys(((await Effect.runPromise(r.snapshot(projectId, "main"))).project as { assets?: Record<string, unknown> }).assets ?? {});

describe("the kind", () => {
  test("cold, cpu, one attempt, 15 s, the SVG check's memory rule, one check per content (v2)", () => {
    const k = mediaTemplateCheckKind({ staged: () => undefined });
    expect(k).toMatchObject({
      kind: MEDIA_TEMPLATE_CHECK,
      version: 2,
      family: "media",
      resources: ["cpu"],
      warm: false,
      timeoutS: 15,
      maxAttempts: 1,
      files: [{ name: "in/template.lottie", mode: "read" }],
      memory: { fixedMiB: 512, sampledMiB: 1024 },
    });
    expect(TEMPLATE_CHECK_TIMEOUT_S).toBe(15);
    // A test env shortens it in test-hooks builds only.
    expect(templateCheckTimeoutS({ FIN_TEST_TEMPLATE_CHECK_TIMEOUT_S: "2" }, true)).toBe(2);
    expect(templateCheckTimeoutS({ FIN_TEST_TEMPLATE_CHECK_TIMEOUT_S: "2" }, false)).toBe(15);
    // By the staged bytes' BLAKE3, never the fingerprint (6D Decision 29, owner 2026-11-17).
    const blake3 = "b".repeat(64);
    expect(k.dedupe?.({ fingerprint: "fp1:a", blake3 })).toBe(JSON.stringify([MEDIA_TEMPLATE_CHECK, blake3]));
    expect(validateJobParams(MEDIA_TEMPLATE_CHECK, 2, { asset: "a1", fingerprint: "fp1:a", blake3 })).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_TEMPLATE_CHECK, 2, { asset: "a1", fingerprint: "fp1:a" })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_TEMPLATE_CHECK, 2, { fingerprint: "fp1:a", blake3, path: "/etc/passwd" })).toMatchObject({ ok: false });
    // v1 is gone (no shim).
    expect(validateJobParams(MEDIA_TEMPLATE_CHECK, 1, { fingerprint: "fp1:a" })).toMatchObject({ ok: false });
  });

  test("TEMPLATE_INVALID is exit 3 (validation), TEMPLATE_UNCHECKED exit 5 (unavailable)", () => {
    expect(exitCodeOf("TEMPLATE_INVALID")).toBe(3);
    expect(exitCodeOf("TEMPLATE_UNCHECKED")).toBe(5);
  });
});

describe("templateVerdictOf", () => {
  const job = (state: JobView["state"], error?: { code: string; details?: unknown }) =>
    ({ id: "j1", state, ...(error === undefined ? {} : { error: { message: "m", details: {}, ...error } }) }) as unknown as JobView;
  const of = (v: ReturnType<typeof templateVerdictOf>) =>
    "verdict" in v ? (v.verdict.ok ? ["ok", v.keep] : [v.verdict.error.code, (v.verdict.error.details as { reason: string }).reason, v.keep]) : [v.unchecked.code, (v.unchecked.details as { reason: string }).reason];
  test("each end of the worker is a verdict", () => {
    expect(of(templateVerdictOf(job("failed", { code: "WORKER_CRASHED", details: { signal: "abrt" } }), "f"))).toEqual(["TEMPLATE_INVALID", "crashed", true]);
    expect(of(templateVerdictOf(job("failed", { code: "WORKER_CRASHED", details: { signal: "segv" } }), "f"))).toEqual(["TEMPLATE_INVALID", "crashed", true]);
    expect(of(templateVerdictOf(job("failed", { code: "WORKER_CRASHED", details: { exitCode: 0xc0000409 } }), "f"))).toEqual(["TEMPLATE_INVALID", "crashed", true]);
    expect(of(templateVerdictOf(job("failed", { code: "WORKER_CRASHED", details: { signal: "abrt", stderrTail: "memory allocation of 67108864 bytes failed\n" } }), "f"))).toEqual(["TEMPLATE_INVALID", "memory", true]);
    expect(of(templateVerdictOf(job("failed", { code: "WORKER_CRASHED", details: { signal: "kill", killed: "timeout" } }), "f"))).toEqual(["TEMPLATE_UNCHECKED", "interrupted"]);
    expect(of(templateVerdictOf(job("failed", { code: "WORKER_OOM" }), "f"))).toEqual(["TEMPLATE_INVALID", "memory", true]);
    expect(of(templateVerdictOf(job("failed", { code: "WORKER_OOM", details: { sampled: true } }), "f"))).toEqual(["TEMPLATE_INVALID", "memory", false]);
    for (const code of ["WORKER_HUNG", "JOB_TIMEOUT", "JOB_STALLED"]) expect(of(templateVerdictOf(job("failed", { code }), "f"))).toEqual(["TEMPLATE_INVALID", "hung", false]);
    expect(of(templateVerdictOf(job("failed", { code: "TEMPLATE_INVALID", details: { reason: "loadFailed" } }), "f"))).toEqual(["TEMPLATE_INVALID", "loadFailed", true]);
    expect(of(templateVerdictOf(job("failed", { code: "WORKER_UNAVAILABLE" }), "f"))).toEqual(["TEMPLATE_UNCHECKED", "workerUnavailable"]);
    expect(of(templateVerdictOf(job("cancelled"), "f"))).toEqual(["TEMPLATE_UNCHECKED", "cancelled"]);
    // A pass under the sampled policy is kept only below half the sampler's limit.
    const ok = Object.assign(job("succeeded"), { result: { blake3: "b".repeat(64), frames: 4, millis: 3, peakRssBytes: 900 * 1024 * 1024 } }) as JobView;
    expect(of(templateVerdictOf(ok, "f", "sampled"))).toEqual(["ok", false]);
    expect(of(templateVerdictOf(ok, "f", "cgroup"))).toEqual(["ok", true]);
    // A pass of other bytes than the key's is no verdict of them (landing review of b8cbee63, 5).
    expect(of(templateVerdictOf(ok, "f", "cgroup", "b".repeat(64)))).toEqual(["ok", true]);
    expect(of(templateVerdictOf(ok, "f", "cgroup", "c".repeat(64)))).toEqual(["TEMPLATE_UNCHECKED", "failed"]);
  });
});

describe("asset.probe through a real worker", () => {
  test("verdict_cached_by_fingerprint: probe → job → kept verdict; a second probe submits no job", async () => {
    const s = await setup();
    const path = write();
    const p = await s.probe(path);
    expect(p.kind).toBe("lottieTemplate");
    expect(s.submitted()).toBe(1);
    await s.probe(path);
    expect(s.submitted()).toBe(1);
    // A restarted server over the same data reads the verdict from disk.
    await closeTestEngines();
    const again = await setup({ serverData: s.serverData });
    await again.probe(path);
    expect(again.submitted()).toBe(0);
  }, 60_000);

  test("a verdict and a pass kept under older check rules are not reused (#239)", async () => {
    const s = await setup();
    const path = write();
    await s.probe(path);
    expect(s.submitted()).toBe(1);
    await closeTestEngines();
    // Each kept file moved to the key the previous rules made (no `TEMPLATE_CHECK_RULES` part),
    // the verdict turned into a refusal, so reusing it would fail the probe.
    const refusal = { ok: false, error: { code: "TEMPLATE_INVALID", message: "kept under the old rules", details: { reason: "slots" } } };
    for (const [dir, verdict] of [["template-checks", refusal], ["template-check-index", undefined]] as const) {
      const at = join(s.serverData, "media", dir);
      const names = readdirSync(at).filter((f) => f.endsWith(".json"));
      expect(names, dir).toHaveLength(1);
      const stored = JSON.parse(readFileSync(join(at, names[0]!), "utf8")) as { key: string; verdict: unknown };
      const parts = JSON.parse(stored.key) as unknown[];
      expect(parts[5], dir).toBe(TEMPLATE_CHECK_RULES);
      const old = JSON.stringify([...parts.slice(0, 5), ...parts.slice(6)]);
      rmSync(join(at, names[0]!));
      writeFileSync(join(at, `${createHash("sha256").update(old).digest("hex")}.json`), JSON.stringify({ key: old, verdict: verdict ?? stored.verdict }));
    }
    const again = await setup({ serverData: s.serverData });
    expect(await again.checks.passing(await fingerprintOf(path))).toBeUndefined();
    const p = await again.probe(path);
    expect(p.kind).toBe("lottieTemplate");
    expect(again.submitted()).toBe(1);
  }, 60_000);

  test("probe_refuses_invalid_template: what thorvg refuses is TEMPLATE_INVALID {reason: loadFailed}", async () => {
    const s = await setup();
    // A size past the shim's bounds: the probe takes it, thorvg's load refuses it.
    const e = await s.fail(write(lottieTemplate("ok", { w: 200_000 })));
    expect(reasonOf(e), JSON.stringify(e)).toEqual(["TEMPLATE_INVALID", "loadFailed"]);
    expect(exitCodeOf(e.code)).toBe(3);
  }, 60_000);

  test("crash_becomes_template_invalid: a crash is TEMPLATE_INVALID {reason: crashed}", async () => {
    const s = await setup();
    const e = await s.fail(write(lottieTemplate("fin-test:templateCheck:crash")));
    expect(reasonOf(e), JSON.stringify(e)).toEqual(["TEMPLATE_INVALID", "crashed"]);
    expect(exitCodeOf(e.code)).toBe(3);
  }, 60_000);

  test("hang_becomes_template_invalid: a hang is TEMPLATE_INVALID {reason: hung}, checked again on a re-add", async () => {
    const s = await setup({ timeoutS: 1 });
    const path = write(lottieTemplate("fin-test:templateCheck:hang"));
    const e = await s.fail(path);
    expect(reasonOf(e), JSON.stringify(e)).toEqual(["TEMPLATE_INVALID", "hung"]);
    expect((await s.fail(path)).code).toBe("TEMPLATE_INVALID");
    expect(s.submitted()).toBe(2);
  }, 60_000);

  // Owner decision 2026-11-17: the verdict is the whole file's (its BLAKE3), not the fingerprint's.
  test("verdict_keyed_by_content: a template sharing another's fingerprint is checked on its own", async () => {
    const s = await setup();
    const [a, b] = twins();
    expect(await fingerprintOf(a)).toBe(await fingerprintOf(b));
    expect((await s.probe(a)).kind).toBe("lottieTemplate");
    expect(s.submitted()).toBe(1);
    const e = await s.fail(b);
    expect(reasonOf(e), JSON.stringify(e)).toEqual(["TEMPLATE_INVALID", "crashed"]);
    expect(s.submitted()).toBe(2);
    // Each verdict is kept for its own bytes.
    await s.probe(a);
    expect((await s.fail(b)).code).toBe("TEMPLATE_INVALID");
    expect(s.submitted()).toBe(2);
  }, 60_000);

  test("verdict_keyed_by_content: twins probed at once are two checks, each of its own bytes", async () => {
    const s = await setup();
    const [a, b] = twins();
    const [pa, eb] = await Promise.all([s.probe(a), s.fail(b)]);
    expect(pa.kind).toBe("lottieTemplate");
    expect(reasonOf(eb), JSON.stringify(eb)).toEqual(["TEMPLATE_INVALID", "crashed"]);
    expect(s.submitted()).toBe(2);
  }, 60_000);

  test("without template checks a template is TEMPLATE_UNCHECKED", async () => {
    const deps = { registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {}, generation: { incarnation: "i", n: 0 } }) }, projects };
    const e = (await Effect.runPromise(Effect.flip(assetProbe(deps, LOCAL, "p1", write())))) as FinError;
    expect(reasonOf(e)).toEqual(["TEMPLATE_UNCHECKED", "workerUnavailable"]);
  });
});

// Landing review of b8cbee63, S1: a look loads a template only with a passing check of the same
// bytes. finisherd lists, per fingerprint, the BLAKE3 a check last passed for it; a refused twin
// never moves it; a look meeting an unlisted template checks it in the background.
describe("looks: the passing check of a template's bytes", () => {
  test("a look lists the BLAKE3 a check passed for the fingerprint; a refused twin never moves it", async () => {
    const s = await setup();
    const [a, b] = twins();
    const fp = await fingerprintOf(a);
    expect(await s.checks.passing(fp)).toBeUndefined();
    await s.probe(a);
    const pass = await s.checks.passing(fp);
    expect(pass).toEqual({ fingerprint: fp, blake3: await stagedBlake3(a) });
    expect((await s.fail(b)).code).toBe("TEMPLATE_INVALID");
    expect(await s.checks.passing(fp)).toEqual(pass);
    // A look's ensure of the refused twin starts nothing (its bytes have a kept refusal) and lists only the pass.
    await s.checks.ensure(fp, b);
    expect(s.submitted()).toBe(2);
    expect(await s.checks.passing(fp)).toEqual(pass);
  }, 60_000);

  test("a look's ensure checks an unlisted template in the background, once for two looks", async () => {
    const s = await setup();
    const path = write();
    const fp = await fingerprintOf(path);
    await Promise.all([s.checks.ensure(fp, path), s.checks.ensure(fp, path)]);
    expect(s.submitted()).toBe(1);
    expect((await s.checks.passing(fp))?.blake3).toBe(await stagedBlake3(path));
    await s.checks.ensure(fp, path);
    expect(s.submitted()).toBe(1);
  }, 60_000);

  test("a hang is backed off for looks; a FIFO in a template's place is never opened", async () => {
    const s = await setup({ timeoutS: 1 });
    const path = write(lottieTemplate("fin-test:templateCheck:hang"));
    const fp = await fingerprintOf(path);
    await s.checks.ensure(fp, path);
    await s.checks.ensure(fp, path);
    expect(s.submitted()).toBe(1);
    expect(await s.checks.passing(fp)).toBeUndefined();
    if (process.platform !== "win32") {
      const fifo = join(work, `fifo${n++}.lottie`);
      execFileSync("mkfifo", [fifo]);
      await s.checks.ensure("fp1:fifo", fifo);
      expect(s.submitted()).toBe(1);
    }
  }, 60_000);

  // Re-check of the coordinator review: every exit of ensure that lists no pass backs looks off,
  // so they do not re-read (re-hash, re-stage) the original on the shared queue each time.
  test("a kept refusal backs looks off: the original is not read again until the hold expires", async () => {
    const s = await setup({ backoffMs: 300 });
    const path = write(lottieTemplate("fin-test:templateCheck:crash"));
    const fp = await fingerprintOf(path);
    expect((await s.fail(path)).code).toBe("TEMPLATE_INVALID");
    await s.checks.ensure(fp, path);
    expect(s.reads).toEqual({ hashes: 1, stages: 0 });
    await s.checks.ensure(fp, path);
    expect(s.reads).toEqual({ hashes: 1, stages: 0 });
    // The hold expires: the next look reads it once more, and holds again.
    await new Promise((r) => setTimeout(r, 400));
    await s.checks.ensure(fp, path);
    await s.checks.ensure(fp, path);
    expect(s.reads).toEqual({ hashes: 2, stages: 0 });
    expect(s.submitted()).toBe(1);
  }, 60_000);

  test("a file that is not the one the project names backs looks off", async () => {
    const s = await setup();
    const path = write();
    // The manifest's fingerprint is the asset's as added; the file on disk is another now.
    await s.checks.ensure("fp1:as-added", path);
    expect(s.reads).toEqual({ hashes: 1, stages: 1 });
    await s.checks.ensure("fp1:as-added", path);
    expect(s.reads).toEqual({ hashes: 1, stages: 1 });
    expect(s.submitted()).toBe(0);
  }, 60_000);

  test("writeLookTemplateChecks lists the passes and ensures the rest", async () => {
    const inDir = mkdtempSync(join(work, "in-"));
    const asset = (id: string, kind: string, fingerprint: string) => ({ asset: id, kind, fingerprint, original: { path: `/p/${id}`, size: 1, mtimeNs: "1" }, proxies: [] });
    const manifest = { version: 1, assets: [asset("a1", "lottieTemplate", "fp-pass"), asset("a2", "lottieTemplate", "fp-new"), asset("a3", "svg", "fp-svg")], fonts: {}, pcm: {} };
    writeBoundManifest(inDir, manifest);
    const ensured: string[] = [];
    const checks = {
      passing: async (fp: string) => (fp === "fp-pass" ? { fingerprint: fp, blake3: "b".repeat(64) } : undefined),
      ensure: async (fp: string, path: string) => void ensured.push(`${fp} ${path}`),
    };
    await writeLookTemplateChecks(inDir, checks);
    expect(JSON.parse(readFileSync(join(inDir, "template-checks.json"), "utf8"))).toEqual({ version: 1, checks: [{ fingerprint: "fp-pass", blake3: "b".repeat(64) }] });
    expect(ensured).toEqual(["fp-new /p/a2"]);
    await writeLookTemplateChecks(inDir, undefined);
    expect(JSON.parse(readFileSync(join(inDir, "template-checks.json"), "utf8"))).toEqual({ version: 1, checks: [] });
  });
});

describe("the commit gate", () => {
  /**
   * A registry behind the server's own commit gate (`commitGateOf`: the linked folders claimed
   * first, then the templates), over a control store whose folders hold `work`'s.
   */
  const gatedWith = async (checks: TemplateChecks, extra: { calls?: string[] } = {}) => {
    const control = openControlStore(mkdtempSync(join(work, "ctl-")), { serverId: "sid", checkpoint: false });
    controls.push(control);
    const folders = new LinkedFolders(control.db);
    folders.register({ id: WORK_FOLDER, root: work }, LOCAL);
    const vetted = new VettedOriginals(control.db, { folders });
    const templates: CommitGate = (projectId, roots, tx, reach) => {
      extra.calls?.push(projectId);
      return templateGate({ checks })(projectId, roots, tx, reach);
    };
    return { r: await registry(join(work, `reg-${n++}`), { commitGate: commitGateOf(vetted, templates) }), folders, vetted };
  };
  const gated = async (checks: TemplateChecks, extra: { calls?: string[] } = {}) => (await gatedWith(checks, extra)).r;
  /** An image's `asset.add` fields (`fingerprint`, `image`), from fin-node's probe of a 1×1 PNG. */
  const pngProbe = async () => {
    const path = join(work, `i${n++}.png`);
    writeFileSync(path, Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64"));
    const { fingerprint, image } = JSON.parse(await fileProbe(path)) as { fingerprint: string; image: unknown };
    return { fingerprint, image };
  };

  test("templateAdds: only asset.add ops of kind lottieTemplate", () => {
    const ops = [
      { op: "asset.add", id: "$a", kind: "media", location: { root: { kind: "project" }, path: "a" }, fingerprint: "f" },
      { op: "asset.add", id: "$t", kind: "lottieTemplate", location: { root: { kind: "project" }, path: "t.lottie" }, fingerprint: "g" },
      { op: "asset.add", id: "$u", kind: "lottieTemplate", location: 7 },
      { op: "marker.add", id: "$m" },
    ];
    expect(templateAdds({ ops })).toEqual([
      { id: "$t", location: { root: { kind: "project" }, path: "t.lottie" }, fingerprint: "g" },
      { id: "$u", location: 7, fingerprint: "" },
    ]);
    expect(templateAdds(null)).toEqual([]);
  });

  test("commit_of_unchecked_template_runs_the_check: the commit waits for one check and commits", async () => {
    const s = await setup();
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const path = write();
    await Effect.runPromise(r.commit(projectId, await addTemplate(r, projectId, path, "tx-1"), undefined, undefined, AS_LOCAL));
    expect(s.submitted()).toBe(1);
    expect(await assetsOf(r, projectId)).toHaveLength(1);
    // The same file again: the verdict is kept, no job.
    await Effect.runPromise(r.commit(projectId, await addTemplate(r, projectId, path, "tx-2"), undefined, undefined, AS_LOCAL));
    expect(s.submitted()).toBe(1);
    expect(await assetsOf(r, projectId)).toHaveLength(2);
  }, 60_000);

  test("gate_keyed_by_content: a template sharing a checked one's fingerprint is checked before it commits", async () => {
    const s = await setup();
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const [a, b] = twins();
    await Effect.runPromise(r.commit(projectId, await addTemplate(r, projectId, a, "tx-1"), undefined, undefined, AS_LOCAL));
    expect(s.submitted()).toBe(1);
    const tx = await addTemplate(r, projectId, b, "tx-2");
    expect(tx.ops[0]?.fingerprint).toBe((await addTemplate(r, projectId, a, "tx-x")).ops[0]?.fingerprint);
    const e = await Effect.runPromise(Effect.flip(r.commit(projectId, tx, undefined, undefined, AS_LOCAL)));
    expect(reasonOf(e), JSON.stringify(e)).toEqual(["TEMPLATE_INVALID", "crashed"]);
    expect(e.details).toMatchObject({ asset: "$t", fingerprint: tx.ops[0]?.fingerprint });
    expect(s.submitted()).toBe(2);
    expect(await assetsOf(r, projectId)).toHaveLength(1);
  }, 60_000);

  test("commit_of_failed_template_refused: TEMPLATE_INVALID, nothing committed", async () => {
    const s = await setup();
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const tx = await addTemplate(r, projectId, write(lottieTemplate("fin-test:templateCheck:crash")), "tx-1");
    const e = await Effect.runPromise(Effect.flip(r.commit(projectId, tx, undefined, undefined, AS_LOCAL)));
    expect(reasonOf(e), JSON.stringify(e)).toEqual(["TEMPLATE_INVALID", "crashed"]);
    expect(e.details).toMatchObject({ asset: "$t", fingerprint: tx.ops[0]?.fingerprint });
    expect(e.fix).toMatch(/re-export the template/);
    expect(await assetsOf(r, projectId)).toEqual([]);
    expect((await Effect.runPromise(r.snapshot(projectId, "main"))).rev).toBe(0);
  }, 60_000);

  test("commit_when_no_worker_unchecked: TEMPLATE_UNCHECKED {reason: workerUnavailable}, retryable, nothing committed", async () => {
    const s = await setup({ engine: false });
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const e = await Effect.runPromise(Effect.flip(r.commit(projectId, await addTemplate(r, projectId, write(), "tx-1"), undefined, undefined, AS_LOCAL)));
    expect(reasonOf(e), JSON.stringify(e)).toEqual(["TEMPLATE_UNCHECKED", "workerUnavailable"]);
    expect(e.details).toMatchObject({ asset: "$t" });
    expect(exitCodeOf(e.code)).toBe(5);
    expect(await assetsOf(r, projectId)).toEqual([]);
  });

  test("a file that is not the template the op names is ASSET_CHANGED", async () => {
    const s = await setup({ engine: false });
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const tx = await addTemplate(r, projectId, write(), "tx-1");
    (tx.ops[0] as { location: unknown }).location = locationIn(r, projectId, write(lottieTemplate("other")));
    const e = await Effect.runPromise(Effect.flip(r.commit(projectId, tx, undefined, undefined, AS_LOCAL)));
    expect(e.code, JSON.stringify(e)).toBe("ASSET_CHANGED");
    expect(await assetsOf(r, projectId)).toEqual([]);
  });

  test("an op with no location or fingerprint fails closed: INVALID_OP, nothing committed", async () => {
    const s = await setup({ engine: false });
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const tx = await addTemplate(r, projectId, write(), "tx-1");
    for (const [field, value] of [["location", undefined], ["fingerprint", undefined]] as const) {
      const bad = { ...tx, ops: [{ ...tx.ops[0], [field]: value }] };
      const e = await Effect.runPromise(Effect.flip(r.commit(projectId, bad, undefined, undefined, AS_LOCAL)));
      expect([e.code, (e.details as { field?: string }).field], JSON.stringify(e)).toEqual(["INVALID_OP", field]);
    }
    expect(await assetsOf(r, projectId)).toEqual([]);
  });

  test("a location whose path the grammar refuses is INVALID_OP, not ASSET_ROOT_UNMAPPED", async () => {
    // Review of batch 2, item 3: a bad record, whatever its root (an unmapped one included).
    const s = await setup({ engine: false });
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const tx = await addTemplate(r, projectId, write(), "tx-1");
    for (const [root, path, reason] of [[{ kind: "folder", id: WORK_FOLDER }, "../t.json", "dotComponent"], [{ kind: "folder", id: "01jf00000000000000000000zz" }, "a/NUL.json", "reservedName"]] as const) {
      const bad = { ...tx, ops: [{ ...tx.ops[0], location: { root, path } }] };
      const e = await Effect.runPromise(Effect.flip(r.commit(projectId, bad, undefined, undefined, AS_LOCAL)));
      expect([e.code, e.details], JSON.stringify(e)).toEqual(["INVALID_OP", { asset: "$t", field: "location.path", reason }]);
    }
    expect(await assetsOf(r, projectId)).toEqual([]);
  });

  test("a_bad_location_claims_no_folder: grammar and id refusals are INVALID_OP and register nothing", async () => {
    // Re-review of batch 2, blocker: the folder claim must not answer for a bad record, nor
    // register a live pending folder for an op the engine then refuses.
    const s = await setup({ engine: false });
    const { r, folders, vetted } = await gatedWith(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    // A folder a probe minted and holds (as `noteProbe` reserves it), not registered yet.
    const live = "01jf00000000000000000000pp";
    vetted.ledger.reserve({ id: live, root: join(work, "away") });
    const before = folders.list();
    const snap = await Effect.runPromise(r.snapshot(projectId, "main"));
    const schemaVersion = (snap.project as { schemaVersion: number }).schemaVersion;
    const cases = [
      [{ kind: "folder", id: "01jf00000000000000000000zz" }, "a/NUL.json", "location.path", "reservedName"],
      [{ kind: "folder", id: "not-a-ulid" }, "a.png", "location.root.id", "notUlid"],
      [{ kind: "folder", id: live.toUpperCase() }, "a.png", "location.root.id", "notUlid"],
      [{ kind: "folder", id: live }, "../x.mov", "location.path", "dotComponent"],
    ] as const;
    const seen: unknown[] = [];
    const want: unknown[] = [];
    for (const [root, path, field, reason] of cases) {
      for (const kind of ["image", "lottieTemplate"]) {
        const op = { op: "asset.add", id: "$a", kind, location: { root, path }, ...(await pngProbe()) };
        const tx = { txId: `tx-${n++}`, author: "test", branch: "main", baseRev: snap.rev, schemaVersion, ops: [op] };
        const e = await Effect.runPromise(Effect.match(r.commit(projectId, tx, undefined, undefined, AS_LOCAL), { onFailure: (f) => f, onSuccess: () => undefined }));
        const details = e?.details as { field?: unknown; reason?: unknown } | undefined;
        seen.push([kind, path, e?.code ?? "committed", details?.field, details?.reason, folders.list().length]);
        want.push([kind, path, "INVALID_OP", field, reason, before.length]);
      }
    }
    expect(seen).toEqual(want);
    expect(await assetsOf(r, projectId)).toEqual([]);
  });

  test("a_dry_run_names_an_unmapped_folder_as_the_commit_would_and_registers_nothing", async () => {
    // Re-review of batch 2, fix 3: a dry run reads the folder check, never writes a row.
    const s = await setup({ engine: false });
    const { r, folders, vetted } = await gatedWith(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const snap = await Effect.runPromise(r.snapshot(projectId, "main"));
    const schemaVersion = (snap.project as { schemaVersion: number }).schemaVersion;
    const probed = await pngProbe();
    const txOf = (root: unknown) => ({ txId: `tx-${n++}`, author: "test", branch: "main", baseRev: snap.rev, schemaVersion, ops: [{ op: "asset.add", id: "$a", kind: "image", location: { root, path: "a.png" }, ...probed }] });
    const unknown = { kind: "folder", id: "01jf00000000000000000000zz" };
    const e = await Effect.runPromise(Effect.flip(r.commit(projectId, txOf(unknown), undefined, undefined, AS_LOCAL, true)));
    expect([e.code, e.details], JSON.stringify(e)).toEqual(["ASSET_ROOT_UNMAPPED", { asset: "$a", root: unknown }]);
    // A live pending folder passes the dry run and stays pending: only a commit registers it.
    const pending = { kind: "folder", id: "01jf00000000000000000000pp" };
    vetted.ledger.reserve({ id: pending.id, root: join(work, "away") });
    const before = folders.list();
    await Effect.runPromise(r.commit(projectId, txOf(pending), undefined, undefined, AS_LOCAL, true));
    expect(folders.list()).toEqual(before);
    expect(vetted.ledger.pendingFolder(pending.id)).toBeDefined();
    expect(await assetsOf(r, projectId)).toEqual([]);
  });

  test("a commit with no principal (the server's own) fails closed: PATH_NOT_ALLOWED", async () => {
    const s = await setup({ engine: false });
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const e = await Effect.runPromise(Effect.flip(r.commit(projectId, await addTemplate(r, projectId, write(), "tx-1"))));
    expect(e.code, JSON.stringify(e)).toBe("PATH_NOT_ALLOWED");
    expect(await assetsOf(r, projectId)).toEqual([]);
  });

  /** A principal whose reach is its own project's folder (an agent's, or a device's with no roots). */
  const restricted = (kind: "agent" | "device", projectIds: string[], scopes: string[] = []) =>
    ({ kind, id: "r", human: kind !== "agent", projects: projectIds, branches: "*", scopes }) as unknown as Principal;

  test("gate_probes_as_the_principal: outside its roots, a missing file or a symlink is PATH_NOT_ALLOWED and reads nothing", async () => {
    const s = await setup({ engine: false });
    // Checks the gate asked for (none: nothing was read).
    const asked: string[] = [];
    const r = await gated({ ...s.checks, check: (fp, stage, asset) => (asked.push(fp), s.checks.check(fp, stage, asset)) });
    const dir = join(work, `p${n++}`);
    const { projectId } = await Effect.runPromise(r.create(dir, "Demo", "30"));
    const reach: CommitReach = { principal: restricted("agent", [projectId]), projects: { ...projects, dirOf: (id: string) => r.dirOf(id) } };
    const outside = write();
    const link = join(dir, "link.lottie");
    symlinkOrSkip(outside, link, false);
    const tx = await addTemplate(r, projectId, outside, "tx-1");
    const refusals: FinError[] = [];
    for (const path of [outside, join(work, "missing.lottie"), link, "link.lottie"]) {
      const sent = { ...tx, ops: [{ ...tx.ops[0], location: locationIn(r, projectId, path) }] };
      refusals.push(await Effect.runPromise(Effect.flip(r.commit(projectId, sent, undefined, undefined, reach))));
    }
    for (const e of refusals) {
      expect(e.code, JSON.stringify(e)).toBe("PATH_NOT_ALLOWED");
      // Only what the client sent: no fingerprint, kind or existence of what is there.
      expect(Object.keys(e.details as object).sort()).toEqual(["path", "tag"]);
    }
    expect(asked).toEqual([]);
    expect(await assetsOf(r, projectId)).toEqual([]);
  });

  test("gate_probes_as_the_principal: a template in the principal's own folder is checked and committed", async () => {
    const s = await setup();
    const r = await gated(s.checks);
    const dir = join(work, `p${n++}`);
    const { projectId } = await Effect.runPromise(r.create(dir, "Demo", "30"));
    const reach: CommitReach = { principal: restricted("agent", [projectId]), projects: { ...projects, dirOf: (id: string) => r.dirOf(id) } };
    writeDotLottie(join(dir, "own.lottie"), lottieTemplate());
    const tx = await addTemplate(r, projectId, join(dir, "own.lottie"), "tx-1");
    await Effect.runPromise(r.commit(projectId, { ...tx, ops: [{ ...tx.ops[0], location: { root: { kind: "project" }, path: "own.lottie" } }] }, undefined, undefined, reach));
    expect(s.submitted()).toBe(1);
    expect(await assetsOf(r, projectId)).toHaveLength(1);
  }, 60_000);

  test("gate_reads_a_library_file_through_its_row: the library opener, never a plain probe (5D Decision 47)", async () => {
    const s = await setup();
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const root = join(work, `lib${n++}`);
    mkdirSync(root);
    const path = join(root, "t.lottie");
    writeDotLottie(path, lottieTemplate());
    const row = (over: Partial<CataloguedFile> = {}): CataloguedFile => ({
      library: "L1", root, fileId: 1, rel: { components: [Buffer.from("t.lottie").toString("base64")] }, display: "t.lottie",
      expect: libraryExpect(path), hydrate: false, state: "present", offline: false, ...over,
    });
    const reach = (r0: CataloguedFile | undefined): CommitReach => ({
      // A device with no roots of its own reaches a library file only through its row.
      principal: restricted("device", [], ["library.read"]),
      projects: { ...projects, libraryFile: (p: string) => Effect.succeed(p === path ? r0 : undefined) },
    });
    const tx = await addTemplate(r, projectId, path, "tx-1");
    const refused = async (r0: CataloguedFile | undefined) => Effect.runPromise(Effect.flip(r.commit(projectId, tx, undefined, undefined, reach(r0))));
    // No row: outside every root.
    expect((await refused(undefined)).code).toBe("PATH_NOT_ALLOWED");
    // The row's expectation is the opener's: a file that is not the catalogued one is refused
    // by it (a plain probe would read the file and check it).
    expect((await refused(row({ expect: { ...libraryExpect(path), size: statSync(path).size + 1 } }))).code).toBe("FILE_CHANGED");
    expect((await refused(row({ state: "cloudOnly" }))).code).toBe("FILE_CLOUD_ONLY");
    expect((await refused(row({ offline: true }))).code).toBe("LIBRARY_OFFLINE");
    expect(s.submitted()).toBe(0);
    await Effect.runPromise(r.commit(projectId, tx, undefined, undefined, reach(row())));
    expect(s.submitted()).toBe(1);
    expect(await assetsOf(r, projectId)).toHaveLength(1);
  }, 60_000);

  test("synced_record_not_gated: a template another server committed is imported without a check", async () => {
    // The writer passes every template (its own gate is not under test here).
    const pass: TemplateChecks = { ...makeTemplateChecks({}), stagePath: () => join(work, `stage-${n++}.lottie`), check: () => Effect.succeed({ blake3: "b".repeat(64), frames: 4, millis: 1 }) };
    const writer = await gated(pass);
    const calls: string[] = [];
    const follower = await gated(makeTemplateChecks({}), { calls });
    const dir = join(work, `shared${n++}`);
    const { projectId } = await Effect.runPromise(writer.create(dir, "Demo", "30"));
    expect((await Effect.runPromise(follower.open(dir))).projectId).toBe(projectId);
    await Effect.runPromise(writer.commit(projectId, await addTemplate(writer, projectId, write(), "tx-1"), undefined, undefined, AS_LOCAL));
    const deadline = Date.now() + 15_000;
    while ((await assetsOf(follower, projectId)).length === 0 && Date.now() < deadline) await new Promise((res) => setTimeout(res, 100));
    expect(await assetsOf(follower, projectId)).toHaveLength(1);
    expect(calls).toEqual([]);
  }, 30_000);
});

/**
 * A fake engine whose jobs end when the test says (`pass`, `fail`); a wait past its timeout is
 * `WAIT_TIMEOUT` and leaves the job running. A job is unfinished from its submit until it ends
 * (never when a waiter gives up). `pass` reads the input as the kind's `prepare` would
 * (`staged`): a job whose input went away ends `JOB_INPUT_INVALID` instead (`inputLost`).
 */
function fakeEngine() {
  type Job = { id: string; params: { fingerprint: string; blake3: string; asset?: string }; end: (v: JobView) => void; done: Promise<JobView>; ended: boolean };
  const jobs: Job[] = [];
  const peak = { active: 0 };
  const inputLost: string[] = [];
  let active = 0;
  let staged: (blake3: string) => string | undefined = () => undefined;
  /** Errors the engine answers instead: a refused submit, a wait that fails (not a timeout). */
  const faults: { submit?: string; wait?: string } = {};
  const calls = { submit: 0, wait: 0 };
  const engine = {
    submit: (_owner: unknown, spec: { params: Job["params"] }) =>
      Effect.suspend(() => {
        calls.submit += 1;
        return faults.submit === undefined ? Effect.void : Effect.fail(finErrorRaw(faults.submit, "refused"));
      }).pipe(Effect.andThen(() => Effect.sync(() => {
        let resolve!: (v: JobView) => void;
        const done = new Promise<JobView>((r) => (resolve = r));
        const job: Job = { id: `j${jobs.length + 1}`, params: spec.params, done, ended: false, end: () => {} };
        job.end = (v) => {
          if (job.ended) return;
          job.ended = true;
          active -= 1;
          resolve(v);
        };
        jobs.push(job);
        active += 1;
        peak.active = Math.max(peak.active, active);
        return { id: job.id } as JobView;
      }))),
    wait: (ids: readonly string[], opts: { timeoutMs: number }) => {
      calls.wait += 1;
      if (faults.wait !== undefined) return Effect.fail(finErrorRaw(faults.wait, "the wait failed"));
      const job = jobs.find((j) => j.id === ids[0]) as Job;
      return Effect.promise(() => job.done).pipe(
        Effect.map((v) => [v]),
        Effect.timeoutOrElse({ duration: opts.timeoutMs, orElse: () => Effect.fail(finError("WAIT_TIMEOUT", "the wait ran out")) }),
      );
    },
  };
  const fail = (job: Job, code: string) => job.end({ id: job.id, state: "failed", error: { code, message: code, details: {} } } as unknown as JobView);
  const pass = (job: Job) => {
    if (staged(job.params.blake3) === undefined) {
      inputLost.push(job.id);
      return fail(job, "JOB_INPUT_INVALID");
    }
    job.end({ id: job.id, state: "succeeded", result: { blake3: job.params.blake3, frames: 1, millis: 1 } } as unknown as JobView);
  };
  const reads = (f: (blake3: string) => string | undefined) => {
    staged = f;
  };
  return { engine: engine as unknown as CheckEngine, jobs, peak, inputLost, pass, fail, reads, faults, calls };
}

/** Polls `cond` until it holds (or fails the test after `ms`). */
async function until(cond: () => boolean, ms = 10_000): Promise<void> {
  const end = Date.now() + ms;
  while (!cond()) {
    if (Date.now() > end) throw new Error("timed out waiting");
    await new Promise((r) => setTimeout(r, 10));
  }
}

/** The server's checks over a fake engine; the stage hook counts the stage files at each staging. */
function fakeSetup(opts: { waitMs?: number; queueMax?: number; fingerprintOf?: (path: string) => string | undefined } = {}) {
  const serverData = mkdtempSync(join(work, "sd-"));
  const stageDir = join(serverData, "tmp", "template-check");
  const fake = fakeEngine();
  const stages = { calls: 0, peakFiles: 0 };
  const checks = makeTemplateChecks({
    serverData,
    engine: () => fake.engine,
    ...(opts.waitMs === undefined ? {} : { waitMs: opts.waitMs }),
    ...(opts.queueMax === undefined ? {} : { queueMax: opts.queueMax }),
    stage: async (path, stage) => {
      stages.calls += 1;
      const out = await fileProbe(path, stage);
      stages.peakFiles = Math.max(stages.peakFiles, readdirSync(stageDir).length);
      const fp = opts.fingerprintOf?.(path);
      return fp === undefined ? out : JSON.stringify({ ...JSON.parse(out), fingerprint: fp });
    },
  });
  fake.reads((blake3) => checks.staged(blake3));
  return { ...fake, checks, stages };
}

describe("looks: one look-started check at a time (#253)", () => {
  test("three templates through ensure: one stage file and one job at a time, all three listed", async () => {
    const s = fakeSetup();
    const paths = [write(lottieTemplate("q-a")), write(lottieTemplate("q-b")), write(lottieTemplate("q-c"))];
    const fps = await Promise.all(paths.map(fingerprintOf));
    expect(new Set(fps).size).toBe(3);
    const ensures = paths.map((p, i) => s.checks.ensure(fps[i] as string, p));
    for (let i = 0; i < 3; i += 1) {
      await until(() => s.jobs.length > i);
      // Room for the others to start too, if anything let them.
      await new Promise((r) => setTimeout(r, 100));
      expect(s.jobs).toHaveLength(i + 1);
      s.pass(s.jobs[i] as (typeof s.jobs)[number]);
    }
    await Promise.all(ensures);
    expect(s.peak.active).toBe(1);
    expect(s.stages.peakFiles).toBe(1);
    for (const fp of fps) expect(await s.checks.passing(fp)).toBeDefined();
  }, 30_000);

  test("a queued fingerprint is joined, not resubmitted, and not backed off when the head hangs", async () => {
    const s = fakeSetup({ waitMs: 300 });
    const [head, next] = [write(lottieTemplate("q-head")), write(lottieTemplate("q-next"))];
    const [fh, fn] = [await fingerprintOf(head), await fingerprintOf(next)];
    const ensures = [s.checks.ensure(fh, head), s.checks.ensure(fn, next)];
    await until(() => s.jobs.length > 0);
    // A second look meets the queued one: it joins it.
    expect(s.checks.ensure(fn, next)).toBe(ensures[1]);
    // The head hangs past its look's wait: the queued one waits, it does not start.
    await new Promise((r) => setTimeout(r, 500));
    expect(s.jobs).toHaveLength(1);
    // The engine ends the head's job at the kind's timeout: a hang.
    s.fail(s.jobs[0] as (typeof s.jobs)[number], "JOB_TIMEOUT");
    await until(() => s.jobs.length > 1);
    expect(s.jobs.map((j) => j.params.fingerprint)).toEqual([fh, fn]);
    s.pass(s.jobs[1] as (typeof s.jobs)[number]);
    await Promise.all(ensures);
    expect((await s.checks.passing(fn))?.fingerprint).toBe(fn);
    expect(await s.checks.passing(fh)).toBeUndefined();
    // The head ran its own check and kept nothing: backed off. The queued one is listed, not held.
    await s.checks.ensure(fh, head);
    await s.checks.ensure(fn, next);
    expect(s.jobs).toHaveLength(2);
    expect(s.peak.active).toBe(1);
  }, 30_000);

  test("a look's wait running out while its job runs: the next check starts only after that job ends, no input lost, no back-off", async () => {
    const s = fakeSetup({ waitMs: 200 });
    const [first, second] = [write(lottieTemplate("q-slow")), write(lottieTemplate("q-after"))];
    const [f1, f2] = [await fingerprintOf(first), await fingerprintOf(second)];
    const ensures = [s.checks.ensure(f1, first), s.checks.ensure(f2, second)];
    await until(() => s.jobs.length > 0);
    // Several of the look's waits run out; the job is still running.
    await new Promise((r) => setTimeout(r, 700));
    expect(s.jobs).toHaveLength(1);
    s.pass(s.jobs[0] as (typeof s.jobs)[number]);
    await until(() => s.jobs.length > 1);
    s.pass(s.jobs[1] as (typeof s.jobs)[number]);
    await Promise.all(ensures);
    expect(s.inputLost).toEqual([]);
    expect(s.peak.active).toBe(1);
    expect((await s.checks.passing(f1))?.fingerprint).toBe(f1);
    expect((await s.checks.passing(f2))?.fingerprint).toBe(f2);
    expect(s.stages.peakFiles).toBe(1);
  }, 30_000);

  test("a look's job that ended because its input went away backs nothing off", async () => {
    const s = fakeSetup();
    const path = write(lottieTemplate("q-lost"));
    const fp = await fingerprintOf(path);
    const ensured = s.checks.ensure(fp, path);
    await until(() => s.jobs.length > 0);
    // Both runs (the first and the one after a lost staging) end with the input gone.
    s.fail(s.jobs[0] as (typeof s.jobs)[number], "JOB_INPUT_INVALID");
    await until(() => s.jobs.length > 1);
    s.fail(s.jobs[1] as (typeof s.jobs)[number], "JOB_INPUT_INVALID");
    await ensured;
    // Not held off: the next look checks it again.
    const again = s.checks.ensure(fp, path);
    await until(() => s.jobs.length > 2);
    s.pass(s.jobs[2] as (typeof s.jobs)[number]);
    await again;
    expect((await s.checks.passing(fp))?.fingerprint).toBe(fp);
  }, 30_000);

  test("a submit refused with JOB_INPUT_INVALID (not a job's end) backs the fingerprint off", async () => {
    const s = fakeSetup();
    s.faults.submit = "JOB_INPUT_INVALID";
    const path = write(lottieTemplate("q-refused"));
    const fp = await fingerprintOf(path);
    await s.checks.ensure(fp, path);
    expect([s.calls.submit, s.stages.calls]).toEqual([1, 1]);
    // Held off: the next look neither stages nor submits again.
    await s.checks.ensure(fp, path);
    expect([s.calls.submit, s.stages.calls]).toEqual([1, 1]);
  }, 30_000);

  test("a look with a zero wait asks again for its job's end at a floor, never in a spin", async () => {
    const s = fakeSetup({ waitMs: 0 });
    const path = write(lottieTemplate("q-zero"));
    const fp = await fingerprintOf(path);
    const ensured = s.checks.ensure(fp, path);
    await until(() => s.jobs.length > 0);
    await new Promise((r) => setTimeout(r, 300));
    s.pass(s.jobs[0] as (typeof s.jobs)[number]);
    await ensured;
    // About one wait per 50 ms (a spin makes thousands).
    expect(s.calls.wait).toBeLessThan(20);
    expect((await s.checks.passing(fp))?.fingerprint).toBe(fp);
  }, 30_000);

  test("a look's wait that fails (not a timeout) lets the stage go and backs off", async () => {
    const s = fakeSetup({ waitMs: 0 });
    s.faults.wait = "JOB_NOT_FOUND";
    const path = write(lottieTemplate("q-pruned"));
    const fp = await fingerprintOf(path);
    await s.checks.ensure(fp, path);
    expect(s.jobs).toHaveLength(1);
    expect(s.checks.staged(s.jobs[0]?.params.blake3 as string)).toBeUndefined();
    await s.checks.ensure(fp, path);
    expect([s.calls.submit, s.stages.calls]).toEqual([1, 1]);
  }, 30_000);

  test("two fingerprints over the same bytes: one job, both listed", async () => {
    const [x, y] = [write(lottieTemplate("q-same")), write(lottieTemplate("q-same"))];
    const s = fakeSetup({ fingerprintOf: (p) => (p === x ? "fp1:x" : p === y ? "fp1:y" : undefined) });
    const ensures = [s.checks.ensure("fp1:x", x), s.checks.ensure("fp1:y", y)];
    await until(() => s.jobs.length > 0);
    await new Promise((r) => setTimeout(r, 100));
    for (const j of s.jobs) s.pass(j);
    await Promise.all(ensures);
    expect(s.jobs).toHaveLength(1);
    const blake3 = await stagedBlake3(x);
    expect(await s.checks.passing("fp1:x")).toEqual({ fingerprint: "fp1:x", blake3 });
    expect(await s.checks.passing("fp1:y")).toEqual({ fingerprint: "fp1:y", blake3 });
  }, 30_000);

  test("past the cap a look starts nothing and backs nothing off", async () => {
    const s = fakeSetup({ queueMax: 2 });
    const paths = [write(lottieTemplate("q-c1")), write(lottieTemplate("q-c2")), write(lottieTemplate("q-c3"))];
    const fps = await Promise.all(paths.map(fingerprintOf));
    const ensures = [s.checks.ensure(fps[0] as string, paths[0] as string), s.checks.ensure(fps[1] as string, paths[1] as string)];
    await until(() => s.jobs.length > 0);
    // The third finds the queue full: nothing read, nothing submitted, nothing joined.
    await s.checks.ensure(fps[2] as string, paths[2] as string);
    expect(s.stages.calls).toBe(1);
    s.pass(s.jobs[0] as (typeof s.jobs)[number]);
    await until(() => s.jobs.length > 1);
    s.pass(s.jobs[1] as (typeof s.jobs)[number]);
    await Promise.all(ensures);
    expect(s.jobs).toHaveLength(2);
    // Not backed off: the next look checks it.
    const third = s.checks.ensure(fps[2] as string, paths[2] as string);
    await until(() => s.jobs.length > 2);
    s.pass(s.jobs[2] as (typeof s.jobs)[number]);
    await third;
    expect(await s.checks.passing(fps[2] as string)).toBeDefined();
  }, 30_000);

  test("a probe's or the gate's check never waits behind the looks' queue", async () => {
    const s = fakeSetup();
    const [look, probed] = [write(lottieTemplate("q-look")), write(lottieTemplate("q-probe"))];
    const ensured = s.checks.ensure(await fingerprintOf(look), look);
    await until(() => s.jobs.length > 0);
    const stage = s.checks.stagePath() as string;
    const fp = (JSON.parse(await fileProbe(probed, stage)) as { fingerprint: string }).fingerprint;
    const checked = Effect.runPromise(s.checks.check(fp, stage, "$t"));
    await until(() => s.jobs.length > 1);
    s.pass(s.jobs[1] as (typeof s.jobs)[number]);
    expect((await checked).blake3).toBe(await stagedBlake3(probed));
    s.pass(s.jobs[0] as (typeof s.jobs)[number]);
    await ensured;
  }, 30_000);

  test("a commit's check and a look's on the same bytes at once are one job (engine dedupe by BLAKE3)", async () => {
    // Neither check submits until both have come to submit: no verdict of these bytes exists
    // yet, so each really submits, the second while the first's job is live.
    const s = await setup({ submitBarrier: 2 });
    const r = await registry(join(work, `reg-${n++}`), { commitGate: (id, dir, tx, reach) => templateGate({ checks: s.checks })(id, dir, tx, reach) });
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const path = write(lottieTemplate("q-gate"));
    const tx = await addTemplate(r, projectId, path, "tx-1");
    await Promise.all([Effect.runPromise(r.commit(projectId, tx, undefined, undefined, AS_LOCAL)), s.checks.ensure(await fingerprintOf(path), path)]);
    expect(s.submittedIds).toHaveLength(2);
    expect(new Set(s.submittedIds).size).toBe(1);
    expect(s.submitted()).toBe(1);
    expect(await assetsOf(r, projectId)).toHaveLength(1);
    expect((await s.checks.passing(await fingerprintOf(path)))?.blake3).toBe(await stagedBlake3(path));
  }, 60_000);
});

describe("makeLookCheckQueue", () => {
  test("one task at a time, in order; a failure lets the next run; past max nothing runs", async () => {
    const q = makeLookCheckQueue(2);
    const log: string[] = [];
    let release!: () => void;
    const first = q.offer(async () => {
      log.push("a start");
      await new Promise<void>((r) => (release = r));
      log.push("a end");
      throw new Error("a failed");
    });
    const second = q.offer(async () => void log.push("b"));
    expect(q.offer(async () => void log.push("c"))).toBeUndefined();
    expect(q.size).toBe(2);
    await until(() => log.length > 0);
    expect(log).toEqual(["a start"]);
    release();
    await expect(first).rejects.toThrow("a failed");
    await second;
    expect(log).toEqual(["a start", "a end", "b"]);
    expect(q.size).toBe(0);
    expect(await q.offer(async () => "d")).toBe("d");
  });
});
