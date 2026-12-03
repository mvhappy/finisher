// The `media.render` RPC (6E plan Task 14; Decisions 9, 17, 19; owner answers 6 (b), 10, 12):
// the timeline (the first when none is named), the template (a first-party name, a content
// pack's `@pub/pack:name`, or picked by the timeline's aspect among the templates this machine
// supports), the preflight (a dry run answers it; a refusal fails with every refusal listed, a
// missing original's row saying where a proxy exists), then `PreRender` and the submit (`{job}`
// with `wait: false`, else the export report). The scopes row and its parity with
// `exportScopes`. A real project engine over an AV1 fixture; whole jobs through a real
// `fin-workers media` (lavapipe with `FIN_GPU=software`; skipped without an adapter unless
// `FIN_REQUIRE_GPU=1`).
import { appendFileSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type FinError, type JobView, type Principal, requiredScopes, ruleOf, type Session } from "@finisher/contracts";
import { type FormatTemplate, type PreflightReport, type RenderParams, SCHEMA_VERSION } from "@finisher/core-types";
import { Engine, probe } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { DEFAULT_RULES } from "../src/agent/default-rules.ts";
import { commandRules } from "../src/agent/command-rules.ts";
import { renderMinutes } from "../src/agent/render-minutes.ts";
import type { HeadRead } from "../src/chain/policy.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { finErrorRaw, toFinError } from "../src/errors.ts";
import { HookConfig } from "../src/hooks/config.ts";
import { type HookAt, type HookOutcome, makeHookEngine } from "../src/hooks/engine.ts";
import { sandboxStatus } from "@finisher/fin-node";
import { registerMediaFamily } from "../src/jobs/kinds/media.look.ts";
import { MEDIA_RENDER, mediaRenderKind } from "../src/jobs/kinds/media.render.ts";
import { exportScopes } from "../src/media/destination.ts";
import { type PackTemplate, render, type RenderRpcDeps } from "../src/media/render.ts";
import { closeTestEngines, failure, OWNER, run, testEngine } from "./support/jobs.ts";
import { makeAv1Fixture } from "./support/media.ts";
import { packTemplate } from "./support/pack-templates.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";
const LOCAL = { kind: "local", id: "local", human: true, scopes: [] } as unknown as Principal;
const AGENT = { kind: "agent", id: "s1", human: false, scopes: [], projects: "*", branches: "*" } as unknown as Principal;
const SESSION = { id: "s1", projectId: "p1", harness: "fake", role: "editor", mode: "draft", rootBranch: "b1" } as unknown as Session;

let work: string;
let clip: string;
const engines: Engine[] = [];

beforeAll(() => {
  process.env.FIN_GPU ??= "software";
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-render-rpc-")));
  clip = join(work, "clip.mp4");
  makeAv1Fixture(clip, 15);
}, 600_000);

afterEach(async () => {
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });
/** The linked folder the clip outside the project is named below (arch D40). */
const CLIP_FOLDER = "01jf000000000000000000c1p1";

const FORMATS = "@finisher/formats";
const FORMAT_NAMES = ["social-9x16-1080p", "master-16x9-1080p", "master-16x9-2160p", "av1-web"];
const first = (name: string): FormatTemplate => {
  const t = packTemplate(name);
  if (t === null) throw new Error(`${name} is in the formats pack`);
  return t;
};

interface Project {
  readonly engine: Engine;
  readonly dir: string;
  readonly id: string;
  readonly media: string;
  readonly asset: string;
  /** The model's fingerprint of `a1`. */
  readonly fingerprint: string;
  /** The `Roots` JSON its locations resolve under (fin-node's). */
  readonly roots: string;
}

/** A project whose `tl1` (`size`, 30 fps) holds its own copy of the AV1 clip (outside the folder) over `[0, 1/2)`. */
async function project(serverData: string, o: { size?: [number, number] } = {}): Promise<Project> {
  const parent = realpathSync(mkdtempSync(join(work, "proj-")));
  const dir = join(parent, "p");
  mkdirSync(dir);
  const media = join(parent, "clip.mp4");
  copyFileSync(clip, media);
  const engine = await Engine.create(serverData, dir, "Render", "30");
  engines.push(engine);
  const fingerprint = (JSON.parse(await probe(media)) as { fingerprint: string }).fingerprint;
  const ops: unknown[] = [
    { op: "timeline.set", timeline: "tl1", path: "resolution", value: o.size ?? [160, 90] },
    { op: "asset.add", id: "$a1", location: { root: { kind: "folder", id: CLIP_FOLDER }, path: "clip.mp4" }, duration: "1/2", video: { width: 160, height: 90, rate: "30" }, fingerprint },
    { op: "clip.insert", id: "$c1", track: "t1", at: "0", asset: "$a1", sourceIn: "0", duration: "1/2" },
  ];
  const added = JSON.parse(await engine.commit(tx("t1", 0, ops))) as { bindings: Record<string, string> };
  const roots = JSON.stringify({ project: dir, libraries: {}, folders: { [CLIP_FOLDER]: parent } });
  await engine.setRoots(roots);
  return { engine, dir, id: engine.projectId, media, fingerprint, roots, asset: added.bindings.$a1! };
}

interface Fired {
  readonly event: string;
  readonly at: HookAt;
  readonly payload: Record<string, unknown>;
}

/** The RPC's deps over `p`, a job engine, hooks answering `outcome`, and the proxies `proxied` names. */
function depsOf(serverData: string, p: Project, engine: RenderRpcDeps["engine"], o: { outcome?: HookOutcome; proxied?: boolean; packs?: RenderRpcDeps["packs"]; caps?: RenderRpcDeps["caps"] } = {}) {
  const fired: Fired[] = [];
  /** The fingerprints the media cache was asked about. */
  const asked: string[] = [];
  const delivered: Array<{ at: HookAt; outcome: HookOutcome }> = [];
  const deps: RenderRpcDeps = {
    serverData,
    registry: {
      ensure: (id) => (id === p.id ? Effect.void : Effect.fail(toFinError(new Error("unknown project")))),
      resolveBranch: (_id, b) => Effect.succeed(b),
      snapshot: (_id, b) => Effect.promise(async () => JSON.parse(await p.engine.snapshot(b)) as { rev: number; project: unknown; generation: { incarnation: string; n: number } }),
      onBranch: <A>(projectId: string, branch: string, f: (engine: Engine, branch: string, roots: string) => Promise<string>) =>
        projectId !== p.id ? Effect.fail(toFinError(new Error("unknown project"))) : Effect.tryPromise({ try: async () => JSON.parse(await f(p.engine, branch, p.roots)) as A, catch: toFinError }),
      dirOf: (id) => (id === p.id ? p.dir : undefined),
    },
    engine,
    hooks: {
      engine: {
        fire: (event, at, payload) =>
          Effect.sync(() => {
            fired.push({ event, at, payload: payload as Record<string, unknown> });
            return o.outcome ?? { ran: 0 };
          }),
      },
      notices: { deliver: (at, _event, outcome) => void delivered.push({ at, outcome }) },
      sessions: { get: (id) => (id === SESSION.id ? SESSION : undefined) },
    },
    ...(o.proxied === undefined
      ? {}
      : {
          proxyOf: (_projectId: string, fingerprint: string) =>
            Effect.sync(() => {
              asked.push(fingerprint);
              return o.proxied === true;
            }),
        }),
    // P0 Task 8: bare names reach the bundled formats pack, a stand-in over the same files.
    packs: (ref: string) => (ref.startsWith(`${FORMATS}:`) ? Effect.succeed({ id: FORMATS, version: "1.0.0", template: first(ref.slice(FORMATS.length + 1)) }) : (o.packs ?? ((r: string) => Effect.fail(toFinError(new Error(`no pack ${r}`)))))(ref)),
    bare: (name: string) => (FORMAT_NAMES.includes(name) ? Effect.succeed(`${FORMATS}:${name}`) : Effect.fail(finErrorRaw("NAME_UNQUALIFIED", `no ${name}`, { kind: "formatTemplate", name, candidates: [] }))),
    ...(o.caps === undefined ? {} : { caps: o.caps }),
  };
  return { deps, fired, delivered, asked };
}

/** A job engine that records submits and never runs them. */
function recordingEngine() {
  const submitted: Array<{ kind: string; params: RenderParams }> = [];
  const engine: RenderRpcDeps["engine"] = {
    submit: (_owner, spec) =>
      Effect.sync(() => {
        submitted.push({ kind: spec.kind, params: spec.params as RenderParams });
        return { id: `job-${submitted.length}`, kind: spec.kind, state: "queued" } as unknown as JobView;
      }),
    wait: () => Effect.die("unused"),
  };
  return { engine, submitted };
}

const caller = { owner: OWNER, principal: LOCAL };
const agent = { owner: { kind: "agent", id: "s1" } as const, principal: AGENT };

async function setup(o: { size?: [number, number]; outcome?: HookOutcome; proxied?: boolean; packs?: RenderRpcDeps["packs"]; caps?: RenderRpcDeps["caps"] } = {}) {
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  const p = await project(serverData, o);
  const rec = recordingEngine();
  return { serverData, p, ...rec, ...depsOf(serverData, p, rec.engine, o) };
}

describe("the request", () => {
  test("render_rpc_dry_run_answers_preflight: nothing submitted, no hook fired", async () => {
    const s = await setup();
    const out = (await run(render(s.deps, caller, { projectId: s.p.id, template: "av1-web", dryRun: true }))) as { preflight: PreflightReport };
    expect(out.preflight).toEqual({ refusals: [], warnings: expect.any(Array) });
    expect(s.submitted).toEqual([]);
    expect(s.fired).toEqual([]);
    // A dry run with a refusal answers it too, as the report.
    const h264 = (await run(render(s.deps, caller, { projectId: s.p.id, template: "master-16x9-1080p", dryRun: true }))) as { preflight: PreflightReport };
    expect(h264.preflight.refusals.map((r) => r.code)).toEqual(["EXPORT_TEMPLATE_UNSUPPORTED"]);
    expect(s.fired).toEqual([]);
  });

  test("render_rpc_no_wait_answers_job: the params hold the checked rev, the digest and the template's copy", async () => {
    const s = await setup();
    const out = (await run(render(s.deps, caller, { projectId: s.p.id, template: "av1-web", wait: false }))) as { job: string; state: string };
    // The job by its id, with its state (#571 item 4).
    expect(out.job).toBe("job-1");
    expect(out.state).toBeTypeOf("string");
    expect(s.submitted).toHaveLength(1);
    const p = s.submitted[0]!.params;
    expect(s.submitted[0]!.kind).toBe(MEDIA_RENDER);
    expect(p).toMatchObject({ projectId: s.p.id, branch: "main", rev: 1, timeline: "tl1", from: "0", to: "1/2", purpose: "export", outName: "export.mp4", template: first("av1-web") });
    expect(p.factsDigest).toMatch(/^[0-9a-f]{64}$/);
    // The timeline's size at the checked rev (the facts'), which `prepare` holds against the timeline.
    expect(p.resolution).toEqual({ width: 160, height: 90 });
    // And its rate, which the commit hook's bound counts the range's frames at.
    expect(p.rate).toBe("30");
    // P0 Task 8: the bare name reached the bundled formats pack, copied in with it.
    expect(p.pack).toEqual({ id: FORMATS, version: "1.0.0" });
    expect(p).not.toHaveProperty("out");
    // `--out`, `--overwrite` and `--qa` reach the params.
    await run(render(s.deps, caller, { projectId: s.p.id, template: "av1-web", wait: false, out: "cuts/a.mp4", overwrite: true, purpose: "qaRender", from: "0", to: "1/3" }));
    expect(s.submitted[1]!.params).toMatchObject({ out: "cuts/a.mp4", overwrite: true, purpose: "qaRender", from: "0", to: "1/3" });
  });

  test("an unknown timeline, a time that is not a rational, a range past the end", async () => {
    const s = await setup();
    expect((await failure(render(s.deps, caller, { projectId: s.p.id, timeline: "nope", template: "av1-web" }))).code).toBe("NOT_FOUND");
    expect((await failure(render(s.deps, caller, { projectId: s.p.id, from: "half", template: "av1-web" }))).code).toBe("INVALID_TIME");
    expect((await failure(render(s.deps, caller, { projectId: s.p.id, from: "1", to: "2", template: "av1-web" }))).code).toBe("INVALID_RANGE");
    expect(s.submitted).toEqual([]);
  });
});

describe("refusals (Decision 9)", () => {
  test("render_rpc_refusals_typed: each refusal with its list, the first's code, nothing submitted", async () => {
    const s = await setup({ proxied: true });
    // A template this machine cannot produce is refused, never switched (Decision 5).
    const h264 = await failure(render(s.deps, caller, { projectId: s.p.id, template: "master-16x9-1080p" }));
    expect(h264.code).toBe("EXPORT_TEMPLATE_UNSUPPORTED");
    expect((h264.details as { refusals: FinError[] }).refusals.map((r) => r.code)).toEqual(["EXPORT_TEMPLATE_UNSUPPORTED"]);
    // An existing destination and a missing original (whose proxy is in the cache) together.
    mkdirSync(join(s.p.dir, "cuts"));
    writeFileSync(join(s.p.dir, "cuts", "a.mp4"), "someone's");
    unlinkSync(s.p.media);
    const both = await failure(render(s.deps, caller, { projectId: s.p.id, template: "av1-web", out: "cuts/a.mp4" }));
    expect(both.code).toBe("EXPORT_DESTINATION");
    const all = (both.details as { refusals: FinError[] }).refusals;
    expect(all.map((r) => r.code)).toEqual(["EXPORT_DESTINATION", "ORIGINALS_MISSING"]);
    expect(all[1]!.details).toMatchObject({ assets: [{ asset: s.p.asset, reason: "missing", proxy: true }] });
    expect(all[1]!.message).toContain("never uses a proxy");
    // O4: the cache is asked by the fingerprint the model holds at the rev the facts were read at.
    expect(s.asked).toEqual([s.p.fingerprint]);
    expect(s.submitted).toEqual([]);
    expect(s.fired).toEqual([]);
  });

  test("a file touched since it was added is ASSET_CHANGED, listed apart from the missing", async () => {
    const s = await setup();
    appendFileSync(s.p.media, Buffer.alloc(16));
    const e = await failure(render(s.deps, caller, { projectId: s.p.id, template: "av1-web" }));
    expect(e.code).toBe("ASSET_CHANGED");
    expect((e.details as { refusals: FinError[] }).refusals.map((r) => r.code)).toEqual(["ASSET_CHANGED"]);
    expect(s.submitted).toEqual([]);
  });
});

describe("templates (owner answers 6 (b) and 12)", () => {
  test("render_default_template_by_aspect: 16:9 and 9:16 fall back to av1-web where H.264 is not supported, and say so", async () => {
    const wide = await setup();
    const out = (await run(render(wide.deps, caller, { projectId: wide.p.id, wait: false }))) as { job: string; picked: { template: string; wanted: string; reason: string } };
    expect(out.picked).toMatchObject({ template: `${FORMATS}:av1-web`, wanted: `${FORMATS}:master-16x9-1080p`, reason: "unsupported" });
    expect(wide.submitted[0]!.params.template.name).toBe("av1-web");
    const tall = await setup({ size: [90, 160] });
    const t = (await run(render(tall.deps, caller, { projectId: tall.p.id, dryRun: true }))) as { preflight: PreflightReport; picked: { template: string; wanted: string } };
    expect(t.picked).toMatchObject({ template: `${FORMATS}:av1-web`, wanted: `${FORMATS}:social-9x16-1080p` });
    expect(t.preflight.refusals).toEqual([]);
  });

  test("render_default_template_by_aspect_when_supported: the aspect's template, said so (a v2 answer with an OS H.264 encoder)", async () => {
    const backends = (name: string, cls: string, hw: boolean) => [
      { name, class: cls, direction: "decode", hw },
      { name, class: cls, direction: "encode", hw },
    ];
    const caps = {
      codecs: [
        { codec: "av1", profile: "main", bitDepth: 8, decode: "sw", encode: "sw", backends: [{ name: "dav1d", class: "software", direction: "decode", hw: false }, { name: "svt-av1", class: "software", direction: "encode", hw: false }] },
        { codec: "h264", profile: "high", bitDepth: 8, decode: "hw", encode: "hw", backends: backends("videotoolbox", "os", true) },
      ],
      audio: [
        { codec: "aac", decode: "sw", encode: "hw", backends: [{ name: "audiotoolbox", class: "os", direction: "encode", hw: true }] },
        { codec: "opus", decode: "sw", encode: "sw", backends: [{ name: "libopus", class: "software", direction: "decode", hw: false }] },
      ],
      // Qualified on this machine (OD4, 6E Task 31): an unchecked hardware encoder exports nothing.
      encoders: [{ backend: "videotoolbox", class: "os", codec: "h264", hw: true, intraOnly: true, exportQuality: { pass: true, psnr: 45, ssim: 0.99, at: "2026-11-18T16:00:00Z" } }],
      gpu: null,
      worker: { version: "0", renderVersion: 2, sandbox: "none", qualityCheck: 1 },
    } as unknown as NonNullable<ReturnType<NonNullable<RenderRpcDeps["caps"]>>>;
    const s = await setup({ caps: () => caps });
    const out = (await run(render(s.deps, caller, { projectId: s.p.id, dryRun: true }))) as { preflight: PreflightReport; picked: { template: string; wanted: string; reason: string } };
    expect(out.picked).toMatchObject({ template: `${FORMATS}:master-16x9-1080p`, wanted: `${FORMATS}:master-16x9-1080p`, reason: "aspect" });
    expect(out.preflight.refusals.map((r) => r.code)).not.toContain("EXPORT_TEMPLATE_UNSUPPORTED");
  });

  test("render_rpc_pack_template: the pack's template is copied in with its pack; 8A's codes otherwise", async () => {
    const reel: FormatTemplate = { ...first("av1-web"), name: "reel", title: "Reel" };
    const packs = (ref: string): Effect.Effect<PackTemplate, FinError> => {
      if (ref === "@acme/pack:reel") return Effect.succeed({ id: "@acme/pack", version: "1.2.0", template: reel });
      if (ref.startsWith("@acme/off:")) return Effect.fail({ code: "PLUGIN_DISABLED", message: "@acme/off is disabled", details: {} } as FinError);
      return Effect.fail({ code: "NOT_FOUND", message: `no ${ref}`, details: {} } as FinError);
    };
    const s = await setup({ packs });
    await run(render(s.deps, caller, { projectId: s.p.id, template: "@acme/pack:reel", wait: false }));
    expect(s.submitted[0]!.params).toMatchObject({ template: reel, pack: { id: "@acme/pack", version: "1.2.0" } });
    // The hook sees the template as the report names it.
    expect(s.fired[0]!.payload.template).toBe("@acme/pack:reel");
    expect((await failure(render(s.deps, caller, { projectId: s.p.id, template: "@acme/pack:nope" }))).code).toBe("NOT_FOUND");
    expect((await failure(render(s.deps, caller, { projectId: s.p.id, template: "@acme/off:reel" }))).code).toBe("PLUGIN_DISABLED");
    // A bare name reaches only the bundled pack's (P0 Task 8): a registry pack never takes it.
    expect((await failure(render(s.deps, caller, { projectId: s.p.id, template: "reel" }))).code).toBe("NAME_UNQUALIFIED");
    expect(s.submitted).toHaveLength(1);
  });
});

describe("PreRender (Decision 19)", () => {
  test("pre_render_block_refuses: HOOK_BLOCKED, no job", async () => {
    const s = await setup({ outcome: { ran: 1, blocked: { hook: "gate", reason: "not today", layer: "project" } } });
    const e = await failure(render(s.deps, caller, { projectId: s.p.id, template: "av1-web" }));
    expect(e).toMatchObject({ code: "HOOK_BLOCKED", details: { hook: "gate", event: "PreRender", reason: "not today" } });
    expect(s.submitted).toEqual([]);
  });

  test("pre_render_context_reaches_session, and the payload of Decision 19", async () => {
    const s = await setup({ outcome: { ran: 1, context: "upload after 6pm", contextHooks: ["note"], contextTexts: ["upload after 6pm"] } });
    await run(render(s.deps, agent, { projectId: s.p.id, template: "av1-web", wait: false }));
    expect(s.delivered).toHaveLength(1);
    expect(s.delivered[0]!.outcome.context).toBe("upload after 6pm");
    // The agent's own session: where the context is steered.
    expect(s.delivered[0]!.at.session).toBe(SESSION);
    expect(s.fired).toHaveLength(1);
    expect(s.fired[0]!.event).toBe("PreRender");
    expect(s.fired[0]!.at).toMatchObject({ projectId: s.p.id, principal: AGENT, session: SESSION, names: [MEDIA_RENDER] });
    expect(s.fired[0]!.payload).toEqual({
      projectId: s.p.id,
      timeline: "tl1",
      branch: "main",
      rev: 1,
      range: { from: "0", to: "1/2" },
      template: `${FORMATS}:av1-web`,
      purpose: "export",
      destination: { external: false, path: "workspace/shared/exports/tl1-av1-web.mp4" },
      dryRun: false,
    });
    expect(s.submitted).toHaveLength(1);
  });

  test("pre_render_payload_destination_form: an external --out names the file only", async () => {
    const s = await setup();
    const outside = realpathSync(mkdtempSync(join(work, "elsewhere-")));
    await run(render(s.deps, caller, { projectId: s.p.id, template: "av1-web", wait: false, out: join(outside, "final.mp4") }));
    expect(s.fired[0]!.payload.destination).toEqual({ external: true, name: "final.mp4" });
    expect(JSON.stringify(s.fired[0]!.payload)).not.toContain(outside);
  });

  test("pre_render_not_run_is_skipped: a HookNotRun is no failure, the render proceeds", async () => {
    const s = await setup();
    const config = new HookConfig({ serverData: s.serverData, trustOf: () => undefined, dirOf: () => undefined, plugins: () => [{ plugin: "@x/p", event: "PreRender", handler: "h" }] });
    let runs = 0;
    const hooks = makeHookEngine({
      config,
      serverData: s.serverData,
      audit: { append: () => undefined },
      notices: { notice: () => undefined, deliver: () => undefined },
      process: { status: () => ({ ...sandboxStatus(), hook: { kind: "disabled" as const, reason: "profileNotReady" as const } }) },
      plugins: {
        run: async () => {
          runs++;
          return { notRun: "changed", detail: "the hooks file changed" };
        },
        digest: () => "d",
      },
    });
    try {
      await run(render({ ...s.deps, hooks: { engine: hooks } }, caller, { projectId: s.p.id, template: "av1-web", wait: false }));
      expect(runs).toBe(1);
      expect(s.submitted).toHaveLength(1);
    } finally {
      await hooks.close();
    }
  });
});

describe("the long-render rule's head (#20)", () => {
  test("render_renders_the_measured_rev: a commit between the policy and the render lengthens nothing rendered", async () => {
    const s = await setup();
    const projects: ChainProjects = { isOpen: () => true, dirOf: () => s.p.dir, resolveBranch: (_p, ref) => Effect.succeed(ref), branches: () => Effect.succeed([]) };
    const policy = commandRules({ layers: () => ({ rules: [...BUNDLED_ROLES.get("editor")!.rules, ...DEFAULT_RULES], projects: new Map() }) }, { get: (id) => (id === SESSION.id ? SESSION : undefined) }, { minutes: renderMinutes(s.deps.registry) });
    const req = { projectId: s.p.id, template: "av1-web", wait: false };
    const decide = () => Effect.runPromise(policy({ tag: "media.render", rule: ruleOf("media.render"), principal: AGENT, payload: req, projects, projectIds: [s.p.id] }));
    // The policy measures the whole timeline at rev 1 (half a second): no ask, the read carried.
    const through = await decide();
    expect(through).toMatchObject({ allow: true, read: { projectId: s.p.id, ref: "main", branch: "main", snapshot: { rev: 1 } } });
    // Then a commit makes the timeline end past 10 minutes (rev 2).
    await s.p.engine.commit(tx("t2", 1, [{ op: "clip.insert", id: "$c2", track: "t1", at: "700", asset: s.p.asset, sourceIn: "0", duration: "1/2" }]));
    // The render of the call let through renders rev 1, what the rule measured.
    await run(render(s.deps, agent, req, (through as { read: HeadRead }).read));
    expect(s.submitted[0]!.params).toMatchObject({ branch: "main", rev: 1, from: "0", to: "1/2" });
    // Reading the head again would have rendered rev 2's 700.5 s, over the limit; measured there, it asks.
    await run(render(s.deps, agent, req));
    expect(s.submitted[1]!.params).toMatchObject({ rev: 2, to: "1401/2" });
    expect(await decide()).toMatchObject({ ask: { rule: "default.render-long-draft" } });
    // A read of another project, or of another reference than the call sent, is not this call's: the head is read.
    const pinned = (through as { read: HeadRead }).read;
    await run(render(s.deps, agent, req, { ...pinned, projectId: "other" }));
    await run(render(s.deps, agent, req, { ...pinned, ref: "draft" }));
    expect(s.submitted.slice(2).map((j) => j.params.rev)).toEqual([2, 2]);
  });

  test("render_ends_where_measured: a rev that names another state since (a rewind's reused rev) renders no unmeasured end", async () => {
    const s = await setup();
    const short = JSON.parse(await s.p.engine.snapshot("main")) as { rev: number; project: unknown };
    await s.p.engine.commit(tx("t2", 1, [{ op: "clip.insert", id: "$c2", track: "t1", at: "700", asset: s.p.asset, sourceIn: "0", duration: "1/2" }]));
    const long = JSON.parse(await s.p.engine.snapshot("main")) as { rev: number; project: unknown };
    const req = { projectId: s.p.id, template: "av1-web", wait: false };
    // Measured at "rev 2" holding the short timeline; rev 2 now holds the long one: the render ends at 1/2.
    await run(render(s.deps, agent, req, { projectId: s.p.id, ref: "main", branch: "main", snapshot: { rev: 2, project: short.project } }));
    expect(s.submitted[0]!.params).toMatchObject({ rev: 2, from: "0", to: "1/2" });
    // Measured long, the rev now short: the measured end is past it, refused rather than rendered shorter or longer.
    const e = await failure(render(s.deps, agent, req, { projectId: s.p.id, ref: "main", branch: "main", snapshot: { rev: 1, project: long.project } }));
    expect(e.code).toBe("INVALID_RANGE");
    expect(s.submitted).toHaveLength(1);
    // A `to` the call sent is its own, pinned or not.
    await run(render(s.deps, agent, { ...req, to: "1/3" }, { projectId: s.p.id, ref: "main", branch: "main", snapshot: { rev: 2, project: short.project } }));
    expect(s.submitted[1]!.params).toMatchObject({ rev: 2, to: "1/3" });
  });
});

describe("scopes", () => {
  test("render_rpc_out_needs_project_write, and the row answers what exportScopes does", () => {
    expect(requiredScopes("media.render", { projectId: "p" })).toEqual([...exportScopes(undefined)]);
    expect(requiredScopes("media.render", { projectId: "p", out: "cuts/a.mp4" })).toEqual([...exportScopes("cuts/a.mp4")]);
    expect(requiredScopes("media.render", { projectId: "p", out: "/abs/a.mp4" })).toContain("project.write");
  });

  test("render_rpc_overwrite_needs_project_write (review S1): replacing a file writes too", () => {
    expect(requiredScopes("media.render", { projectId: "p" })).not.toContain("project.write");
    expect(requiredScopes("media.render", { projectId: "p", overwrite: false })).not.toContain("project.write");
    expect(requiredScopes("media.render", { projectId: "p", overwrite: true })).toEqual([...exportScopes(undefined, true)]);
    expect(exportScopes(undefined, true)).toContain("project.write");
    expect(requiredScopes("media.render", { projectId: "p", out: "x.mp4", overwrite: true })).toEqual([...exportScopes("x.mp4", true)]);
  });
});

describe("confinement (review B1)", () => {
  const destinationRefusal = (e: FinError) => (e.details as { refusals: FinError[] }).refusals.find((r) => r.code === "EXPORT_DESTINATION");

  test("an agent's export stays inside its project: its params say so, a person's do not", async () => {
    const s = await setup();
    await run(render(s.deps, agent, { projectId: s.p.id, template: "av1-web", wait: false }));
    expect(s.submitted[0]!.params.confine).toBe("project");
    await run(render(s.deps, agent, { projectId: s.p.id, template: "av1-web", wait: false, out: "cuts/inside.mp4" }));
    expect(s.submitted[1]!.params).toMatchObject({ confine: "project", out: "cuts/inside.mp4" });
    await run(render(s.deps, caller, { projectId: s.p.id, template: "av1-web", wait: false }));
    expect(s.submitted[2]!.params).not.toHaveProperty("confine");
  });

  test.skipIf(process.platform === "win32")("confined_default_destination_through_a_link: refused for an agent, a person's goes there", async () => {
    const s = await setup();
    const documents = realpathSync(mkdtempSync(join(work, "Documents-")));
    mkdirSync(join(s.p.dir, "workspace", "shared"), { recursive: true });
    symlinkSync(documents, join(s.p.dir, "workspace", "shared", "exports"));
    const e = await failure(render(s.deps, agent, { projectId: s.p.id, template: "av1-web" }));
    expect(e.code).toBe("EXPORT_DESTINATION");
    expect(destinationRefusal(e)?.details).toMatchObject({ reason: "protected" });
    const dry = (await run(render(s.deps, agent, { projectId: s.p.id, template: "av1-web", dryRun: true }))) as { preflight: PreflightReport };
    expect(dry.preflight.refusals.map((r) => [r.code, (r.details as { reason?: string }).reason])).toEqual([["EXPORT_DESTINATION", "protected"]]);
    expect(s.submitted).toEqual([]);
    expect(s.fired).toEqual([]);
    // A person keeps Decision 17's freedom: the link is followed.
    await run(render(s.deps, caller, { projectId: s.p.id, template: "av1-web", wait: false }));
    expect(s.submitted).toHaveLength(1);
  });

  test.skipIf(process.platform === "win32")("confined_dangling_links: an out folder, the default folder and the QA folder dangling out are refused for an agent", async () => {
    const s = await setup();
    const missing = join(realpathSync(mkdtempSync(join(work, "outside-"))), "missing");
    symlinkSync(missing, join(s.p.dir, "cuts"));
    const e = await failure(render(s.deps, agent, { projectId: s.p.id, template: "av1-web", out: "cuts/final.mp4" }));
    expect(destinationRefusal(e)?.details).toMatchObject({ reason: "protected" });
    mkdirSync(join(s.p.dir, "workspace", "shared"), { recursive: true });
    symlinkSync(missing, join(s.p.dir, "workspace", "shared", "exports"));
    symlinkSync(missing, join(s.p.dir, "workspace", "shared", "qa"));
    for (const purpose of ["export", "qaRender"] as const) {
      const d = await failure(render(s.deps, agent, { projectId: s.p.id, template: "av1-web", purpose }));
      expect(destinationRefusal(d)?.details, purpose).toMatchObject({ reason: "protected" });
    }
    expect(s.submitted).toEqual([]);
    expect(existsSync(missing)).toBe(false);
  });

  test("confined_out_outside_the_project: a library root or any other folder, refused for an agent; a person's absolute --out works", async () => {
    const s = await setup();
    const library = realpathSync(mkdtempSync(join(work, "library-")));
    for (const out of [join(library, "x.mp4"), "../next-door/x.mp4"]) {
      const e = await failure(render(s.deps, agent, { projectId: s.p.id, template: "av1-web", out }));
      expect(destinationRefusal(e)?.details, out).toMatchObject({ reason: "protected" });
    }
    expect(s.submitted).toEqual([]);
    await run(render(s.deps, caller, { projectId: s.p.id, template: "av1-web", wait: false, out: join(library, "x.mp4") }));
    expect(s.submitted[0]!.params).toMatchObject({ out: join(library, "x.mp4") });
    expect(s.submitted[0]!.params).not.toHaveProperty("confine");
  });
});

describe("the waited answer without a GPU (#740 recheck B2)", () => {
  /** A job engine whose `wait` answers a succeeded job holding `result` as the worker stored it. */
  const finishedEngine = (result: unknown): RenderRpcDeps["engine"] => ({
    submit: (_owner, spec) => Effect.succeed({ id: "job-1", kind: spec.kind, state: "queued" } as unknown as JobView),
    wait: () => Effect.succeed([{ id: "job-1", kind: MEDIA_RENDER, state: "succeeded", result }] as unknown as JobView[]),
  });

  test("render_rpc_wait_answers_the_wire_names: a stored report's old keys leave as templateRef and dimensions", async () => {
    const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
    const p = await project(serverData);
    // As the worker stored it: `template` and `size`, `media.resolution`.
    const stored = Object.freeze({
      report: { file: { external: false, name: "export.mp4" }, frames: 15, size: { width: 160, height: 90 }, template: { name: "av1-web", version: 1 }, video: { codec: "av1", profile: "main", encoder: "svt", class: "software", hw: false } },
      media: { codec: "av1", backend: "svt", hw: false, resolution: "sd", frames: 15, rtFactorMilli: 1, cacheHit: false, copyPath: "copy" },
    });
    const s = depsOf(serverData, p, finishedEngine(stored));
    const out = (await run(render(s.deps, caller, { projectId: p.id, template: "av1-web" }))) as { report: Record<string, any>; media: Record<string, unknown> };
    expect(out.report.templateRef).toEqual({ name: "av1-web", templateVersion: 1 });
    expect(out.report.dimensions).toEqual({ width: 160, height: 90 });
    expect("template" in out.report).toBe(false);
    expect("size" in out.report).toBe(false);
    expect(out.report.video).toMatchObject({ codecProfile: "main", encoderName: "svt" });
    expect(out.media.resolutionClass).toBe("sd");
    // the stored result itself is untouched
    expect(Object.keys(stored.report)).toContain("template");
    expect(s.fired.map((f) => f.event)).toEqual(["PreRender"]);
  }, 60_000);
});

describe("a whole render", () => {
  test("render_rpc_waits_and_answers_report", async () => {
    const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
    const p = await project(serverData);
    const registry = depsOf(serverData, p, { submit: () => Effect.die(0), wait: () => Effect.die(0) }).deps.registry;
    const t = await testEngine({
      serverData,
      register: (r) => {
        registerMediaFamily(r);
        r.registerKind(mediaRenderKind({ serverData, projects: registry }));
      },
    });
    const s = depsOf(serverData, p, t.engine);
    const got = await Effect.runPromise(Effect.result(render(s.deps, caller, { projectId: p.id, template: "av1-web" })));
    if (got._tag === "Failure") {
      if (got.failure.code === "GPU_UNAVAILABLE" && !GPU_REQUIRED) return void console.warn("media.render: no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
      throw new Error(`the render failed: ${JSON.stringify(got.failure)}`);
    }
    // The stored report under the answers' names (#740 review B1): `templateRef`, as `fin render --json`.
    const out = got.success as { report: Record<string, unknown> };
    expect(out.report).toMatchObject({ frames: 15, templateRef: { name: `${FORMATS}:av1-web` }, file: { external: false, path: "workspace/shared/exports/tl1-av1-web.mp4" } });
    expect("template" in out.report || "size" in out.report).toBe(false);
    expect(s.fired.map((f) => f.event)).toEqual(["PreRender"]);
  }, 300_000);
});
