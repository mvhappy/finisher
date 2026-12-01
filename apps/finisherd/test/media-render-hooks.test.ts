// 7F's render hooks over the wire (6E plan Task 14; Decision 19; owner answer 10): `PreRender`
// fires in the `media.render` RPC after the preflight passed and before the job is submitted (a
// block, a timeout or a failure refuses with `HOOK_BLOCKED` and submits nothing; `onTimeout:
// allow` opts out; `HookNotRun` is a skip), `PostRender` once per committed job, with the
// destination in Decision 17's form, and neither is listed inert. A real server with user-layer
// hooks (the fake hook, `direct`), a project over an AV1 fixture; the whole renders run a real
// `fin-workers media` (lavapipe with `FIN_GPU=software`; skipped without an adapter unless
// `FIN_REQUIRE_GPU=1`).
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, HookEvent, JobView } from "@finisher/contracts";
import { probe, sandboxStatus } from "@finisher/fin-node";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { AgentServer, code } from "./support/agent-server.ts";
import { commit, type Exit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { makeAv1Fixture } from "./support/media.ts";

const FAKE = join(import.meta.dirname, "fixtures", "hooks", "fake-hook.mjs");
const DIRECT = () => ({ ...sandboxStatus(), hook: { kind: "disabled" as const, reason: "profileNotReady" as const } });
const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";

let work: string;
let clip: string;
let tmp: string;
let serverData: string;
let server: AgentServer | undefined;

beforeAll(() => {
  process.env.FIN_GPU ??= "software";
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-render-hooks-")));
  clip = join(work, "clip.mp4");
  makeAv1Fixture(clip, 15);
}, 600_000);
afterAll(() => rmSync(work, { recursive: true, force: true }));

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(work, "t-")));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  copyFileSync(FAKE, join(serverData, "fake-hook.mjs"));
});
afterEach(async () => {
  await server?.stop();
  server = undefined;
});

/** The fake hook in the user layer. */
const hook = (id: string, event: HookEvent, args: readonly string[], more: Record<string, unknown> = {}) => ({ id, event, run: ["node", "fake-hook.mjs", ...args], file: "fake-hook.mjs", ...more });
/** Appends each request it gets to `<tmp>/<name>.log`. */
const rec = (name: string) => ["--append", join(tmp, `${name}.log`)];
const requests = (name: string): Array<{ event: HookEvent; payload: Record<string, unknown> }> => {
  const p = join(tmp, `${name}.log`);
  return existsSync(p) ? readFileSync(p, "utf8").split("\n").filter((l) => l !== "").map((l) => JSON.parse(l)) : [];
};

interface Booted {
  readonly local: NdjsonClient;
  readonly projectId: string;
  readonly dir: string;
}

let boots = 0;

/** A server whose user layer holds `hooks`, a project whose `tl1` holds the AV1 clip over `[0, 1/2)`. */
async function boot(hooks: unknown[]): Promise<Booted> {
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ hooks }));
  server = new AgentServer(serverData, { timers: false, hooks: { status: DIRECT } });
  await server.start();
  const local = await server.local();
  const n = ++boots;
  const dir = join(tmp, `P${n}`);
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
  // Inside the project folder (arch D40: a location below it; no linked folder is mapped here).
  const media = join(dir, "clip.mp4");
  copyFileSync(clip, media);
  const fingerprint = (JSON.parse(await probe(media)) as { fingerprint: string }).fingerprint;
  ok(
    await commit(
      local,
      projectId,
      tx("01T00000000000000000000001", 0, [
        { op: "timeline.set", timeline: "tl1", path: "resolution", value: [160, 90] },
        { op: "asset.add", id: "$a1", location: { root: { kind: "project" }, path: "clip.mp4" }, duration: "1/2", video: { width: 160, height: 90, rate: "30" }, fingerprint },
        { op: "clip.insert", id: "$c1", track: "t1", at: "0", asset: "$a1", sourceIn: "0", duration: "1/2" },
      ]),
    ),
  );
  return { local, projectId, dir };
}

const renders = async (b: Booted): Promise<JobView[]> => ok<{ jobs: JobView[] }>(await b.local.call("jobs.list", {})).jobs.filter((j) => j.kind === "media.render");
const errorOf = (e: Exit): FinError => {
  if (e.ok) throw new Error(`expected a failure, got ${JSON.stringify(e.value)}`);
  return e.error as FinError;
};

/** Waits for job `id` to end; `undefined` when it failed for want of a GPU (and one is not required). */
async function ended(b: Booted, id: string): Promise<JobView | undefined> {
  const [v] = ok<{ jobs: JobView[] }>(await b.local.call("jobs.wait", { ids: [id], timeoutMs: 240_000 })).jobs;
  if (v!.state === "failed" && v!.error?.code === "GPU_UNAVAILABLE" && !GPU_REQUIRED) {
    console.warn("media.render: no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
    return undefined;
  }
  return v;
}

describe("PreRender over the wire", () => {
  test("pre_render_block_refuses: HOOK_BLOCKED, no job", { timeout: 60_000 }, async () => {
    const b = await boot([hook("gate", "PreRender", ["--reply", "block:not today", ...rec("gate")])]);
    const e = errorOf(await b.local.call("media.render", { projectId: b.projectId, template: "av1-web", wait: false }));
    expect(e).toMatchObject({ code: "HOOK_BLOCKED", details: { hook: "gate", event: "PreRender", layer: "user", reason: "not today" } });
    expect(await renders(b)).toEqual([]);
    // The payload of Decision 19.
    const [req] = requests("gate");
    expect(req!.event).toBe("PreRender");
    expect(req!.payload).toMatchObject({ projectId: b.projectId, timeline: "tl1", branch: expect.any(String), rev: 1, range: { from: "0", to: "1/2" }, template: "@finisher/formats:av1-web", purpose: "export", destination: { external: false, path: "workspace/shared/exports/tl1-av1-web.mp4" }, dryRun: false });
    // A dry run fires no hook.
    const dry = ok<{ preflight: { refusals: unknown[] } }>(await b.local.call("media.render", { projectId: b.projectId, template: "av1-web", dryRun: true }));
    expect(dry.preflight.refusals).toEqual([]);
    expect(requests("gate")).toHaveLength(1);
  });

  test("pre_render_timeout_blocks_by_default; onTimeout: allow renders with the notice", { timeout: 60_000 }, async () => {
    const b = await boot([hook("slow-render", "PreRender", ["--sleep", "5000"], { timeoutS: 1 })]);
    const e = errorOf(await b.local.call("media.render", { projectId: b.projectId, template: "av1-web", wait: false }));
    expect(e).toMatchObject({ code: "HOOK_BLOCKED", details: { hook: "slow-render", reason: "timeout", event: "PreRender", layer: "user", timeoutS: 1 } });
    expect(e.message).toContain("slow-render");
    expect(e.fix).toBe("fix or disable hook `slow-render` (`user`), or set its `onTimeout: allow` to export without it");
    expect(await renders(b)).toEqual([]);
    await server!.stop();
    server = undefined;
    const loose = await boot([hook("slow-render", "PreRender", ["--sleep", "5000"], { timeoutS: 1, onTimeout: "allow" })]);
    const out = ok<{ job: string }>(await loose.local.call("media.render", { projectId: loose.projectId, template: "av1-web", wait: false }));
    expect(ok<JobView>(await loose.local.call("jobs.get", { job: out.job })).kind).toBe("media.render");
    ok(await loose.local.call("jobs.cancel", { job: out.job }));
  });

  test("pre_render_failure_blocks_by_default: a non-zero exit or a garbage reply", { timeout: 60_000 }, async () => {
    const b = await boot([hook("crashy", "PreRender", ["--exit", "3"])]);
    const e = errorOf(await b.local.call("media.render", { projectId: b.projectId, template: "av1-web", wait: false }));
    expect(e).toMatchObject({ code: "HOOK_BLOCKED", details: { hook: "crashy", reason: "failed", failure: "exit", event: "PreRender" } });
    expect(e.message).toContain("exited with an error");
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ hooks: [hook("garbage", "PreRender", ["--raw", "not a reply"])] }));
    // The user layer is re-read on its file's change (7F Task 3); wait for the new one to apply.
    const t0 = Date.now();
    let again: FinError | undefined;
    for (;;) {
      again = errorOf(await b.local.call("media.render", { projectId: b.projectId, template: "av1-web", wait: false }));
      if ((again.details as { hook?: string }).hook === "garbage" || Date.now() - t0 > 15_000) break;
      await new Promise((r) => setTimeout(r, 200));
    }
    expect(again).toMatchObject({ code: "HOOK_BLOCKED", details: { hook: "garbage", reason: "failed", failure: "invalid" } });
    expect(await renders(b)).toEqual([]);
  });

  test("render_hooks_not_inert: agent.hooks.list shows no inert marker", { timeout: 60_000 }, async () => {
    const b = await boot([hook("pre", "PreRender", []), hook("post", "PostRender", [])]);
    const owner = await server!.console();
    const listed = ok<{ hooks: Array<Record<string, unknown>> }>(await owner.call("agent.hooks.list", { projectId: b.projectId })).hooks.filter((h) => h.event === "PreRender" || h.event === "PostRender");
    expect(listed.map((h) => h.id)).toEqual(["pre", "post"]);
    for (const h of listed) expect(h).not.toHaveProperty("inert");
  });
});

describe("PostRender", () => {
  test("post_render_observes_commit, and post_render_external_destination_names_file_only", { timeout: 300_000 }, async () => {
    const b = await boot([hook("post", "PostRender", rec("post"))]);
    const one = ok<{ job: string }>(await b.local.call("media.render", { projectId: b.projectId, template: "av1-web", wait: false }));
    if ((await ended(b, one.job)) === undefined) return;
    expect(existsSync(join(b.dir, "workspace", "shared", "exports", "tl1-av1-web.mp4"))).toBe(true);
    const outside = realpathSync(mkdtempSync(join(work, "elsewhere-")));
    const two = ok<{ job: string }>(await b.local.call("media.render", { projectId: b.projectId, template: "av1-web", wait: false, out: join(outside, "final.mp4") }));
    const v = await ended(b, two.job);
    expect(v?.state).toBe("succeeded");
    await server!.agents.hookWiring.engine.settled();
    const seen = requests("post");
    expect(seen.map((r) => r.event)).toEqual(["PostRender", "PostRender"]);
    expect(seen[0]!.payload).toEqual({
      jobId: one.job,
      projectId: b.projectId,
      timeline: "tl1",
      // P0 Decided here 4: the bare name reached the bundled pack; the hook names its qualified id.
      template: "@finisher/formats:av1-web",
      purpose: "export",
      destination: { external: false, path: "workspace/shared/exports/tl1-av1-web.mp4" },
      bytes: expect.any(Number),
      frames: 15,
      durationS: 0.5,
      warnings: expect.any(Array),
    });
    for (const w of seen[0]!.payload.warnings as unknown[]) expect(typeof w).toBe("string");
    expect(seen[1]!.payload.destination).toEqual({ external: true, name: "final.mp4" });
    expect(JSON.stringify(seen[1]!.payload)).not.toContain(outside);
    expect(code(await b.local.call("media.render", { projectId: b.projectId, template: "av1-web", out: join(outside, "final.mp4") }))).toBe("EXPORT_DESTINATION");
  });
});
