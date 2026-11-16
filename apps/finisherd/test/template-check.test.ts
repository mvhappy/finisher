// `media.templateCheck` and the template commit gate (6D Decisions 17 and 27): the kind's shape
// (cold, cpu, one attempt, 15 s, the SVG check's memory rule, identity by fingerprint); the whole
// path through a real test-hooks `fin-workers media`: `asset.probe` stages the bytes the probe
// read, submits the check and waits, and the verdict is kept by fingerprint (a second probe submits
// nothing). A crash and a hang, made by the test-hooks marker, end only that worker and become
// `TEMPLATE_INVALID {reason: crashed|hung}`. The commit path (`ProjectRegistry.commit` with the
// gate) waits for one check before it commits a client's `asset.add` of kind `lottieTemplate`,
// refuses a failed one with nothing committed, and answers `TEMPLATE_UNCHECKED` (exit 5) when no
// check can run; records imported from another server are never gated.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobView, Principal } from "@finisher/contracts";
import { probe as fileProbe, validateJobParams } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { exitCodeOf } from "../src/console/exit-codes.ts";
import { assetProbe } from "../src/handlers-asset.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.look.ts";
import { MEDIA_TEMPLATE_CHECK, mediaTemplateCheckKind, TEMPLATE_CHECK_TIMEOUT_S, templateCheckTimeoutS } from "../src/jobs/kinds/media.templateCheck.ts";
import { makeTemplateChecks, type TemplateChecks, templateVerdictOf } from "../src/media/template-check.ts";
import { type CommitGate, templateAdds, templateGate } from "../src/media/template-gate.ts";
import { makeProjectRegistry, type ProjectRegistryShape, type RegistryOptions } from "../src/projects.ts";
import { lottieTemplate, writeDotLottie } from "./support/dotlottie.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";

let work: string;
const scopes: Scope.Closeable[] = [];
beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "fin-template-check-"));
});
afterEach(async () => {
  for (const s of scopes.splice(0)) await Effect.runPromise(Scope.close(s, Exit.void));
  await closeTestEngines();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const LOCAL = { kind: "local", id: "local", human: true, projects: "*", scopes: [] } as unknown as Principal;
const projects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_: string, b: string) => Effect.succeed(b), branches: () => Effect.succeed([]) } as unknown as ChainProjects;
let n = 0;
const write = (animation: unknown = lottieTemplate()) => {
  const path = join(work, `t${n++}.lottie`);
  writeDotLottie(path, animation);
  return path;
};
const reasonOf = (e: FinError) => [e.code, (e.details as { reason?: string }).reason];

/** A test engine whose media family runs `media.templateCheck`, and the server's checks over it. */
async function setup(opts: { timeoutS?: number; serverData?: string; engine?: boolean } = {}) {
  const serverData = opts.serverData ?? mkdtempSync(join(work, "sd-"));
  let engine: TestEngine | undefined;
  const checks = makeTemplateChecks({ serverData, engine: () => engine?.engine });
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
  const deps = { registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {} }) }, projects, templateChecks: checks };
  const probe = (path: string) => Effect.runPromise(assetProbe(deps, LOCAL, "p1", path));
  const fail = (path: string) => Effect.runPromise(Effect.flip(assetProbe(deps, LOCAL, "p1", path))) as Promise<FinError>;
  return { engine, checks, serverData, probe, fail, submitted };
}

async function registry(serverData: string, options?: RegistryOptions): Promise<ProjectRegistryShape> {
  const scope = Effect.runSync(Scope.make());
  scopes.push(scope);
  return Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(serverData, options)));
}

/** A client's tx adding the template at `path` (its probe's fields), at the branch head. */
async function addTemplate(r: ProjectRegistryShape, projectId: string, path: string, txId: string) {
  const probed = JSON.parse(await fileProbe(path)) as { fingerprint: string; duration: unknown; lottie: unknown };
  const snap = await Effect.runPromise(r.snapshot(projectId, "main"));
  const schemaVersion = (snap.project as { schemaVersion: number }).schemaVersion;
  const op = { op: "asset.add", id: "$t", kind: "lottieTemplate", path, fingerprint: probed.fingerprint, duration: probed.duration, lottie: probed.lottie };
  return { txId, author: "test", branch: "main", baseRev: snap.rev, schemaVersion, ops: [op] };
}
const assetsOf = async (r: ProjectRegistryShape, projectId: string) =>
  Object.keys(((await Effect.runPromise(r.snapshot(projectId, "main"))).project as { assets?: Record<string, unknown> }).assets ?? {});

describe("the kind", () => {
  test("cold, cpu, one attempt, 15 s, the SVG check's memory rule, one check per fingerprint", () => {
    const k = mediaTemplateCheckKind({ staged: () => undefined });
    expect(k).toMatchObject({
      kind: MEDIA_TEMPLATE_CHECK,
      version: 1,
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
    expect(k.dedupe?.({ fingerprint: "fp1:a" })).toBe(JSON.stringify([MEDIA_TEMPLATE_CHECK, "fp1:a"]));
    expect(validateJobParams(MEDIA_TEMPLATE_CHECK, 1, { asset: "a1", fingerprint: "fp1:a" })).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_TEMPLATE_CHECK, 1, { fingerprint: "fp1:a", path: "/etc/passwd" })).toMatchObject({ ok: false });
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
    const ok = Object.assign(job("succeeded"), { result: { frames: 4, millis: 3, peakRssBytes: 900 * 1024 * 1024 } }) as JobView;
    expect(of(templateVerdictOf(ok, "f", "sampled"))).toEqual(["ok", false]);
    expect(of(templateVerdictOf(ok, "f", "cgroup"))).toEqual(["ok", true]);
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

  test("without template checks a template is TEMPLATE_UNCHECKED", async () => {
    const deps = { registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {} }) }, projects };
    const e = (await Effect.runPromise(Effect.flip(assetProbe(deps, LOCAL, "p1", write())))) as FinError;
    expect(reasonOf(e)).toEqual(["TEMPLATE_UNCHECKED", "workerUnavailable"]);
  });
});

describe("the commit gate", () => {
  const gated = async (checks: TemplateChecks, extra: { calls?: string[] } = {}) => {
    const gate: CommitGate = (projectId, dir, tx) => {
      extra.calls?.push(projectId);
      return templateGate({ checks })(projectId, dir, tx);
    };
    return registry(join(work, `reg-${n++}`), { commitGate: gate });
  };

  test("templateAdds: only asset.add ops of kind lottieTemplate", () => {
    const ops = [
      { op: "asset.add", id: "$a", kind: "media", path: "/a", fingerprint: "f" },
      { op: "asset.add", id: "$t", kind: "lottieTemplate", path: "t.lottie", fingerprint: "g" },
      { op: "marker.add", id: "$m" },
    ];
    expect(templateAdds({ ops })).toEqual([{ id: "$t", path: "t.lottie", fingerprint: "g" }]);
    expect(templateAdds(null)).toEqual([]);
  });

  test("commit_of_unchecked_template_runs_the_check: the commit waits for one check and commits", async () => {
    const s = await setup();
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const path = write();
    await Effect.runPromise(r.commit(projectId, await addTemplate(r, projectId, path, "tx-1")));
    expect(s.submitted()).toBe(1);
    expect(await assetsOf(r, projectId)).toHaveLength(1);
    // The same file again: the verdict is kept, no job.
    await Effect.runPromise(r.commit(projectId, await addTemplate(r, projectId, path, "tx-2")));
    expect(s.submitted()).toBe(1);
    expect(await assetsOf(r, projectId)).toHaveLength(2);
  }, 60_000);

  test("commit_of_failed_template_refused: TEMPLATE_INVALID, nothing committed", async () => {
    const s = await setup();
    const r = await gated(s.checks);
    const { projectId } = await Effect.runPromise(r.create(join(work, `p${n++}`), "Demo", "30"));
    const tx = await addTemplate(r, projectId, write(lottieTemplate("fin-test:templateCheck:crash")), "tx-1");
    const e = await Effect.runPromise(Effect.flip(r.commit(projectId, tx)));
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
    const e = await Effect.runPromise(Effect.flip(r.commit(projectId, await addTemplate(r, projectId, write(), "tx-1"))));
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
    (tx.ops[0] as { path: string }).path = write(lottieTemplate("other"));
    const e = await Effect.runPromise(Effect.flip(r.commit(projectId, tx)));
    expect(e.code, JSON.stringify(e)).toBe("ASSET_CHANGED");
    expect(await assetsOf(r, projectId)).toEqual([]);
  });

  test("synced_record_not_gated: a template another server committed is imported without a check", async () => {
    // The writer passes every template (its own gate is not under test here).
    const pass: TemplateChecks = { ...makeTemplateChecks({}), known: async () => ({ ok: true, result: { frames: 4, millis: 1 } }) };
    const writer = await gated(pass);
    const calls: string[] = [];
    const follower = await gated(makeTemplateChecks({}), { calls });
    const dir = join(work, `shared${n++}`);
    const { projectId } = await Effect.runPromise(writer.create(dir, "Demo", "30"));
    expect((await Effect.runPromise(follower.open(dir))).projectId).toBe(projectId);
    await Effect.runPromise(writer.commit(projectId, await addTemplate(writer, projectId, write(), "tx-1")));
    const deadline = Date.now() + 15_000;
    while ((await assetsOf(follower, projectId)).length === 0 && Date.now() < deadline) await new Promise((res) => setTimeout(res, 100));
    expect(await assetsOf(follower, projectId)).toHaveLength(1);
    expect(calls).toEqual([]);
  }, 30_000);
});
