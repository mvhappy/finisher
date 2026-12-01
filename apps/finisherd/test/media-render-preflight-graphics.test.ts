// The export preflight's template and SVG checks (6E Task 19; sub-project 6 spec §11.1, #238):
// over a real engine and real files, each Lottie template in range is checked directly before the
// job (the base check, then `checkSized` at the class its raster reaches in this export), and an
// SVG without a kept pass is checked too. The job engine the checks submit to is a fake whose
// jobs end at once as each test says (a pass, a crash of the worker), so the verdict path from a
// job's end (`templateVerdictOf`) is the real one.
import { mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import type { FinError, JobView } from "@finisher/contracts";
import { type FormatTemplate, SCHEMA_VERSION } from "@finisher/core-types";
import { Engine, probe } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { toFinError } from "../src/errors.ts";
import type { CheckEngine } from "../src/media/look-check-wait.ts";
import { exportPreflightOf } from "../src/media/preflight.ts";
import { makeTemplateChecks } from "../src/media/template-check.ts";
import { lottieTemplate, writeDotLottie } from "./support/dotlottie.ts";
import { packTemplate } from "./support/pack-templates.ts";

let work: string;
const engines: Engine[] = [];
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-render-graphics-")));
});
afterEach(async () => {
  for (const e of engines.splice(0)) await e.close();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });
const WORK_FOLDER = "01jf0000000000000000000wk1";
const inWork = (name: string) => ({ root: { kind: "folder", id: WORK_FOLDER }, path: name });

const template = (name: string): FormatTemplate => {
  const t = packTemplate(name);
  if (t === null) throw new Error(`${name} is in the formats pack`);
  return t;
};

const run = (e: ReturnType<typeof exportPreflightOf>) => Effect.runPromise(e);

type Verdict = (kind: string, params: { blake3: string; side?: number }) => Partial<JobView>;

/** A check engine whose every job ends at once with `verdict`'s answer; `submitted` lists them. */
function checkEngine(verdict: Verdict) {
  const submitted: Array<{ kind: string; side?: number }> = [];
  const ends = new Map<string, JobView>();
  const engine: CheckEngine = {
    submit: (_owner, spec) =>
      Effect.sync(() => {
        const params = spec.params as { blake3: string; side?: number };
        const id = `j${submitted.length}`;
        submitted.push({ kind: spec.kind, ...(params.side === undefined ? {} : { side: params.side }) });
        ends.set(id, { id, kind: spec.kind, ...verdict(spec.kind, params) } as JobView);
        return { id, kind: spec.kind, state: "queued" } as unknown as JobView;
      }),
    wait: (ids) => Effect.succeed([ends.get(ids[0] as string) as JobView]),
  };
  return { engine, submitted };
}

const pass: Verdict = (_kind, p) => ({ state: "succeeded", result: { blake3: p.blake3, frames: 2, millis: 1, ...(p.side === undefined ? {} : { side: p.side }) } });
const crashed: Partial<JobView> = { state: "failed", error: { code: "WORKER_CRASHED", message: "the worker crashed", details: { signal: "segv" } } };

/** A real engine over a 1080p project holding one 300 × 100 Lottie template drawn at `scale` over 0–1 s. */
async function setup(scale = 1) {
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  const dir = join(realpathSync(mkdtempSync(join(work, "p-"))), "p");
  const engine = await Engine.create(serverData, dir, "Graphics", "30");
  engines.push(engine);
  const file = join(work, `t${engines.length}.lottie`);
  writeDotLottie(file, lottieTemplate(`t${engines.length}`));
  const probed = JSON.parse(await probe(file)) as { fingerprint: string; lottie: object };
  const roots = JSON.stringify({ project: dir, libraries: {}, folders: { [WORK_FOLDER]: work } });
  await engine.commit(tx("t1", 0, [{ op: "asset.add", id: "$t", kind: "lottieTemplate", location: inWork(basename(file)), fingerprint: probed.fingerprint, lottie: probed.lottie, duration: "1" }]));
  const snap = JSON.parse(await engine.snapshot("main")) as { rev: number; project: { assets: Record<string, unknown>; timelines: Array<{ tracks: Array<{ id: string; kind: string }> }> } };
  const asset = Object.keys(snap.project.assets)[0] as string;
  const video = snap.project.timelines[0]?.tracks.find((t) => t.kind === "video")?.id as string;
  await engine.commit(tx("t2", snap.rev, [{ op: "item.insert", id: "$g", track: video, at: "0", duration: "1", mode: "overwrite", kind: "graphic", asset }]));
  if (scale !== 1) {
    const s2 = JSON.parse(await engine.snapshot("main")) as { rev: number; project: { timelines: Array<{ tracks: Array<{ items: Array<{ id: string }> }> }> } };
    const item = s2.project.timelines[0]?.tracks.flatMap((t) => t.items).find(() => true)?.id as string;
    await engine.commit(tx("t3", s2.rev, [{ op: "param.set", item, path: "transform.scale", value: [scale, scale] }]));
  }
  const projects = {
    onBranch: <A>(projectId: string, branch: string, f: (e: Engine, b: string, roots: string) => Promise<string>) =>
      projectId !== engine.projectId ? Effect.fail(toFinError(new Error("unknown project"))) : Effect.tryPromise({ try: async () => JSON.parse(await f(engine, branch, roots)) as A, catch: toFinError }),
    dirOf: () => dir,
    rootsOf: () => ({ project: dir, libraries: {}, folders: { [WORK_FOLDER]: work } }),
  };
  const head = JSON.parse(await engine.snapshot("main")) as { rev: number; project: { assets: Record<string, unknown> } };
  return { serverData, dir, engine, projects, pid: engine.projectId, asset, file, head };
}

async function preflight(s: Awaited<ReturnType<typeof setup>>, verdict: Verdict, tpl = template("av1-web")) {
  const { engine, submitted } = checkEngine(verdict);
  const checks = makeTemplateChecks({ serverData: s.serverData, engine: () => engine, waitMs: 10_000 });
  const deps = { serverData: s.serverData, projects: s.projects as never, freeBytes: async () => 1e12, graphics: { templateChecks: checks } };
  const r = await run(exportPreflightOf(deps, { projectId: s.pid, branch: "main", timeline: "tl1", rev: s.head.rev, template: tpl, purpose: "export", assets: s.head.project.assets }));
  return { r, submitted };
}

describe("templates before an export (Task 19)", () => {
  test("a template that passes its checks is drawn: no refusal; the class of its raster is checked", async () => {
    const s = await setup();
    const { r, submitted } = await preflight(s, pass);
    expect(r.report.refusals).toEqual([]);
    // 300 × 100 contained in 1920 × 1080 at ×1: a 1920-wide raster, class 2048, after the base check.
    expect(submitted).toEqual([{ kind: "media.templateCheck" }, { kind: "media.templateSizeCheck", side: 2048 }]);
    // Checked once: a second export finds both verdicts kept.
    const again = await preflight(s, () => {
      throw new Error("nothing is checked again");
    });
    expect(again.r.report.refusals).toEqual([]);
  });

  test("lottie_crash_refuses_template_invalid", async () => {
    const s = await setup();
    const { r } = await preflight(s, () => crashed);
    expect(r.report.refusals.map((e) => e.code)).toEqual(["TEMPLATE_INVALID"]);
    expect(r.report.refusals[0]?.details).toMatchObject({ asset: s.asset, reason: "crashed" });
    expect((r.report.refusals[0]?.details as { side?: unknown }).side).toBeUndefined();
  });

  test("lottie_size_class_refuses_export", async () => {
    const s = await setup();
    // A template the checks crash only at a large class: it passes at 256 px, refused at export.
    const { r, submitted } = await preflight(s, (kind, p) => (kind === "media.templateSizeCheck" ? crashed : pass(kind, p)));
    expect(submitted.map((j) => j.kind)).toEqual(["media.templateCheck", "media.templateSizeCheck"]);
    expect(r.report.refusals.map((e) => e.code)).toEqual(["TEMPLATE_INVALID"]);
    expect(r.report.refusals[0]?.details).toMatchObject({ asset: s.asset, reason: "crashed", side: 2048 });
  });

  test("a small raster needs only the base check; no worker: TEMPLATE_UNCHECKED, retryable", async () => {
    // ×0.1: a 192 × 64 raster, under the base check's 256 px.
    const s = await setup(0.1);
    const { r, submitted } = await preflight(s, pass);
    expect(r.report.refusals).toEqual([]);
    expect(submitted).toEqual([{ kind: "media.templateCheck" }]);
    // No checks wired: the template is refused unchecked, never drawn unchecked.
    const bare = await run(exportPreflightOf({ serverData: s.serverData, projects: s.projects as never, freeBytes: async () => 1e12 }, { projectId: s.pid, branch: "main", timeline: "tl1", template: template("av1-web"), purpose: "export", assets: s.head.project.assets }));
    expect(bare.report.refusals.map((e) => e.code)).toEqual(["TEMPLATE_UNCHECKED"]);
    expect(bare.report.refusals[0]?.details).toMatchObject({ asset: s.asset, retryable: true });
  });
});

describe("SVGs before an export (Task 19)", () => {
  test("an SVG without a kept pass is checked; a refusal is the check's code, one that cannot run svgUnchecked", async () => {
    const s = await setup(0.1);
    const svg = join(work, `s${engines.length}.svg`);
    writeFileSync(svg, `<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>`);
    const probed = JSON.parse(await probe(svg)) as { fingerprint: string; image?: object };
    const snap = JSON.parse(await s.engine.snapshot("main")) as { rev: number };
    await s.engine.commit(tx("t9", snap.rev, [{ op: "asset.add", id: "$s", kind: "svg", location: inWork(basename(svg)), fingerprint: probed.fingerprint, image: probed.image ?? { width: 10, height: 10 } }]));
    const head = JSON.parse(await s.engine.snapshot("main")) as { rev: number; project: { assets: Record<string, { kind: string }>; timelines: Array<{ tracks: Array<{ id: string; kind: string }> }> } };
    const svgAsset = Object.entries(head.project.assets).find(([, a]) => a.kind === "svg")?.[0] as string;
    const track = head.project.timelines[0]?.tracks.filter((t) => t.kind === "video")[0]?.id as string;
    await s.engine.commit(tx("t10", head.rev, [{ op: "track.add", id: "$v2", timeline: "tl1", kind: "video" }, { op: "item.insert", id: "$i", track: "$v2", at: "0", duration: "1", mode: "overwrite", kind: "image", asset: svgAsset }]));
    expect(track).toBeDefined();
    const now = JSON.parse(await s.engine.snapshot("main")) as { rev: number; project: { assets: Record<string, unknown> } };
    const svgChecks = (answer: Effect.Effect<never, FinError> | Effect.Effect<object, never>) => ({
      stagePath: () => join(s.serverData, `stage-${Math.random()}.svg`),
      discard: async (stage: string) => rmSync(stage, { force: true }),
      check: () => answer as never,
      passing: async () => undefined,
    });
    const { engine } = checkEngine(pass);
    const templateChecks = makeTemplateChecks({ serverData: s.serverData, engine: () => engine, waitMs: 10_000 });
    const req = { projectId: s.pid, branch: "main", timeline: "tl1", template: template("av1-web"), purpose: "export", assets: now.project.assets } as const;
    const unsafe = Effect.fail({ code: "SVG_UNSAFE", message: "unsafe", details: { reason: "script" } } as unknown as FinError);
    const refused = await run(exportPreflightOf({ serverData: s.serverData, projects: s.projects as never, freeBytes: async () => 1e12, graphics: { templateChecks, svgChecks: svgChecks(unsafe) } }, req));
    expect(refused.report.refusals.map((e) => e.code)).toEqual(["SVG_UNSAFE"]);
    expect(refused.report.refusals[0]?.details).toMatchObject({ asset: svgAsset, reason: "script" });
    const down = Effect.fail({ code: "SVG_UNCHECKED", message: "no worker", details: { reason: "workerUnavailable" } } as unknown as FinError);
    const unchecked = await run(exportPreflightOf({ serverData: s.serverData, projects: s.projects as never, freeBytes: async () => 1e12, graphics: { templateChecks, svgChecks: svgChecks(down) } }, req));
    expect(unchecked.report.refusals.map((e) => e.code)).toEqual(["LAYER_UNAVAILABLE"]);
    expect((unchecked.report.refusals[0]?.details as { items: unknown[] }).items[0]).toMatchObject({ code: "LAYER_UNAVAILABLE", asset: svgAsset, reason: "svgUnchecked", retryable: true });
    const ok = await run(exportPreflightOf({ serverData: s.serverData, projects: s.projects as never, freeBytes: async () => 1e12, graphics: { templateChecks, svgChecks: svgChecks(Effect.succeed({})) } }, req));
    expect(ok.report.refusals).toEqual([]);
    expect(readFileSync(svg, "utf8")).toContain("<svg");
  });
});
