// Jobs in the modes (plan 7G Task 13, Decision 18; OD6, OD10): `draft` and `auto` sessions hold
// `jobs.submit` and render; a `plan` session holds it for the read-only kinds only (perception,
// `media.look|listen|thumbs|waveform`, and what perception may need, `media.proxy|pcm|probeDeep`,
// and the capability probe a look waits for). The check sits where every job is admitted, the job
// engine's submit for a session-owned job (`agentJobPolicy`), so the typed media RPCs meet it too;
// the chain answers it ahead of the scopes for `media.render` and `jobs.submit`, so a plan
// session's render is `MODE_FORBIDS {mode: plan, command: render}` with or without `out`. There
// is no render budget: a render reserves nothing and writes no ledger row.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobOwner, JobView, Mode, Principal, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { MODE_SCOPES } from "../src/agent/credentials.ts";
import { agentJobPolicy, PLAN_JOB_KINDS, planRefusal } from "../src/agent/job-policy.ts";
import { BUDGET_KINDS } from "../src/agent/ledger.ts";
import type { KindRegistry } from "../src/jobs/kinds.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { MEDIA_RENDER } from "../src/jobs/kinds/media.render.ts";
import { closeTestEngines, failure, testEngine } from "./support/jobs.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { commit, type Exit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { fastFingerprint, inProject, projectLocation } from "./support/media.ts";

const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";
// `plugin.analyze`: transcription is plan-mode perception (owner, 2026-11-27); its job reads only
// `ready` models, so a plan session's analysis never downloads one.
const READ_KINDS = ["media.look", "media.listen", "media.thumbs", "media.waveform", "media.proxy", "media.pcm", "media.probeDeep", "plugin.analyze"];

let work: string;
let tone: string;

/** A 16-bit stereo WAV at 48 kHz of a 1 kHz tone, `frames` long. */
function writeWav(path: string, frames: number): void {
  const data = Buffer.alloc(frames * 4);
  for (let i = 0; i < frames; i++) {
    const v = Math.round(0.1414 * Math.sin((2 * Math.PI * 1000 * i) / 48_000) * 32767);
    data.writeInt16LE(v, i * 4);
    data.writeInt16LE(v, i * 4 + 2);
  }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVE", 8);
  h.write("fmt ", 12);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(2, 22);
  h.writeUInt32LE(48_000, 24);
  h.writeUInt32LE(48_000 * 4, 28);
  h.writeUInt16LE(4, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  writeFileSync(path, Buffer.concat([h, data]));
}

beforeAll(() => {
  if (process.platform === "linux") process.env.FIN_GPU ??= "software";
  work = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-jobs-modes-")));
  tone = join(work, "tone.wav");
  writeWav(tone, 4 * 48_000);
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

const session = (mode: Mode, id = `01S${mode.toUpperCase().padEnd(23, "0")}`) => ({ id, projectId: "01P", role: "editor", mode, rootBranch: "br1" }) as unknown as Session;

describe("the policy (units)", () => {
  test("the modes' scopes: jobs.submit in every mode, the read kinds in plan only", () => {
    for (const mode of ["plan", "draft", "auto"] as const) expect(MODE_SCOPES[mode], mode).toContain("jobs.submit");
    expect([...PLAN_JOB_KINDS].sort()).toEqual([...READ_KINDS].sort());
    const sessions = new Map([session("plan"), session("draft"), session("auto")].map((s) => [s.id, s]));
    const admit = agentJobPolicy({ get: (id) => sessions.get(id) });
    const as = (mode: Mode): JobOwner => ({ kind: "agent", id: session(mode).id });
    for (const kind of READ_KINDS) expect(admit(as("plan"), { kind }), kind).toBeUndefined();
    // The capability probe is the server's own job (`media/caps.ts`), never a session's: not on the list.
    expect(admit(as("plan"), { kind: "media.capabilities" })).toMatchObject({ code: "MODE_FORBIDS" });
    // A job the plugin host submits for the session (`via`: a guard's, a plugin command's) is admitted as before 7G.
    expect(admit(as("plan"), { kind: "plugin.hook", via: { plugin: "@p/x@1.0.0" } })).toBeUndefined();
    expect(admit(as("plan"), { kind: "plugin.command", via: { plugin: "@p/x@1.0.0" }, host: { egress: { plugin: "@p/x", version: "1.0.0", grants: "g", entry: "c" } } })).toBeUndefined();
    // Without its egress check (8J Task 4 review) an agent's plugin command job is refused.
    expect(admit(as("plan"), { kind: "plugin.command", via: { plugin: "@p/x@1.0.0" } })).toMatchObject({ code: "INTERNAL", details: { reason: "egressUnchecked" } });
    expect(admit(as("plan"), { kind: "plugin.hook" })).toMatchObject({ code: "MODE_FORBIDS" });
    // Only those two kinds: any other kind carrying `via` meets the mode (defence in depth).
    expect(admit(as("plan"), { kind: MEDIA_RENDER, via: { plugin: "@p/x@1.0.0" } })).toMatchObject({ code: "MODE_FORBIDS", details: { mode: "plan", command: "render" } });
    expect(admit(as("plan"), { kind: MEDIA_RENDER })).toMatchObject({ code: "MODE_FORBIDS", details: { mode: "plan", command: "render" } });
    expect(admit(as("plan"), { kind: "media.matteEncode" })).toMatchObject({ code: "MODE_FORBIDS", details: { mode: "plan", command: "media.matteEncode" } });
    expect(admit(as("plan"), { kind: "library.scan" })).toMatchObject({ code: "MODE_FORBIDS", details: { mode: "plan", command: "library.scan" } });
    // A model download is never a plan session's (owner, 2026-11-27): `models.fetch` is the mode's refusal.
    const principal = (mode: Mode) => ({ ...as(mode), scopes: [], projects: "*", branches: "*", human: false }) as unknown as Principal;
    const fetched = planRefusal("models.fetch", principal("plan"), { models: ["vad"] }, (p) => sessions.get(p.id));
    expect(fetched).toMatchObject({ code: "MODE_FORBIDS", details: { mode: "plan", command: "models.fetch" } });
    expect(fetched?.fix).toMatch(/draft or auto session/);
    for (const mode of ["draft", "auto"] as const) expect(planRefusal("models.fetch", principal(mode), { models: ["vad"] }, (p) => sessions.get(p.id)), mode).toBeUndefined();
    for (const mode of ["draft", "auto"] as const) expect(admit(as(mode), { kind: MEDIA_RENDER }), mode).toBeUndefined();
    // Not a session's: a person, the server, a session-less agent credential (its scopes bound it).
    for (const owner of [{ kind: "local", id: "local" }, { kind: "system", id: "finisherd" }, { kind: "agent", id: "01MINTED" }, { kind: "mcp", id: session("plan").id }]) {
      expect(admit(owner, { kind: MEDIA_RENDER }), JSON.stringify(owner)).toBeUndefined();
    }
  });
});

describe("the job engine's admission", () => {
  afterEach(() => closeTestEngines());

  /** An engine with the media kinds and the test kinds, the session policy over `sessions` installed. */
  async function engine(sessions: readonly Session[]) {
    const serverData = mkdtempSync(join(work, "sd-"));
    const projects = { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined, onBranch: () => Effect.die("unused") };
    const t = await testEngine({ serverData, testKinds: true, register: (r) => registerMediaKinds(r, { serverData, projects, proxy: { cache: () => undefined, report: () => undefined } }) });
    const by = new Map(sessions.map((s) => [s.id, s]));
    t.engine.admit(agentJobPolicy({ get: (id) => by.get(id) }));
    return t;
  }

  test("plan_cannot_submit_other_kinds (the engine): every kind of the table but the read ones is refused for a plan session's job", async () => {
    const plan = session("plan");
    const draft = session("draft");
    const t = await engine([plan, draft]);
    const kinds = t.engine.kinds.kinds().map((k) => k.kind);
    expect(kinds).toEqual(expect.arrayContaining([MEDIA_RENDER, "media.look", "media.listen", "media.capabilities", "test.sleep"]));
    for (const kind of kinds) {
      const asPlan = await Effect.runPromiseExit(t.engine.submit({ kind: "agent", id: plan.id }, { kind, params: {} }));
      const err = asPlan._tag === "Failure" ? (asPlan.cause.reasons.find((r) => r._tag === "Fail") as { error: FinError } | undefined)?.error : undefined;
      if (PLAN_JOB_KINDS.has(kind)) expect(err?.code, kind).not.toBe("MODE_FORBIDS");
      else expect(err, kind).toMatchObject({ code: "MODE_FORBIDS", details: { mode: "plan" } });
      // A draft session's job of the same kind passes the admission (its params are its own business).
      const asDraft = await Effect.runPromiseExit(t.engine.submit({ kind: "agent", id: draft.id }, { kind, params: {} }));
      const derr = asDraft._tag === "Failure" ? (asDraft.cause.reasons.find((r) => r._tag === "Fail") as { error: FinError } | undefined)?.error : undefined;
      expect(derr?.code, kind).not.toBe("MODE_FORBIDS");
    }
    // A refused job is never inserted.
    expect(t.engine.list({ limit: 500 }).jobs.filter((j) => j.owner.id === plan.id && !PLAN_JOB_KINDS.has(j.kind))).toEqual([]);
  });

  test("the typed path (engine.submit, as media/render.ts calls it): a plan session's render job is MODE_FORBIDS, an auto one's is admitted", async () => {
    const plan = session("plan");
    const auto = session("auto");
    const t = await engine([plan, auto]);
    expect(await failure(t.engine.submit({ kind: "agent", id: plan.id }, { kind: MEDIA_RENDER, params: {}, project: "01P" }))).toMatchObject({ code: "MODE_FORBIDS", details: { mode: "plan", command: "render" } });
    // The mode is checked before anything of the job's own (its params here).
    expect(await failure(t.engine.submit({ kind: "agent", id: plan.id }, { kind: "test.sleep", params: { ms: 1 } }))).toMatchObject({ code: "MODE_FORBIDS" });
    expect((await failure(t.engine.submit({ kind: "agent", id: auto.id }, { kind: MEDIA_RENDER, params: {}, project: "01P" }))).code).toBe("JOB_PARAMS_INVALID");
  });
});

// --- On a server --------------------------------------------------------------------------

let tmp: string;
let server: AgentServer;
let registry: KindRegistry | undefined;

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-jobs-modes-")));
  mkdirSync(join(tmp, "sd"), { recursive: true, mode: 0o700 });
  server = new AgentServer(join(tmp, "sd"));
  server.jobOptions = { register: (r) => void (registry = r) };
});

afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const txId = () => `01T${String(++n).padStart(23, "0")}`;

/** A project whose `tl1` holds the tone on `t2` over `[0, seconds)` (the asset is declared as long as that). */
async function setUp(seconds = 3) {
  await server.start();
  const local = await server.local();
  const dir = join(tmp, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
  const path = inProject(dir, tone);
  // Its real fingerprint: a render's preflight checks the file is the one added.
  const fingerprint = fastFingerprint(join(dir, path));
  ok(await commit(local, projectId, tx(txId(), 0, [{ op: "asset.add", id: "$a1", location: projectLocation(path), duration: String(Math.max(seconds, 4)), audio: { sampleRate: 48000, channels: 2 }, fingerprint }])));
  const snap = ok<{ rev: number; project: { assets: object } }>(await local.call("snapshot.get", { projectId, branch: "main" }));
  const asset = Object.keys(snap.project.assets)[0]!;
  ok(await commit(local, projectId, tx(txId(), snap.rev, [{ op: "item.insert", id: "$i1", track: "t2", at: "0", duration: String(seconds), mode: "overwrite", kind: "clip", asset, sourceIn: "0" }])));
  const as = async (mode: Mode) => {
    const opened = await open(server.core, local, projectId, { mode });
    return { client: await server.agent(opened.credentialPath), session: opened.session };
  };
  return { local, projectId, asset, as };
}

const forbids = (e: Exit) => (e.ok ? undefined : { code: e.error.code, ...(e.error.details as object) });
/** A `wait: false` answer carries the job's id (#571); its view through `jobs.get`. */
const jobIdOf = (e: Exit) => ok<{ job: string }>(e).job;
const jobOf = async (c: NdjsonClient, e: Exit) => ok<JobView>(await c.call("jobs.get", { job: jobIdOf(e) }));

/** Waits for `id` through `c` (`jobs.wait`, its own jobs). */
async function waitJob(c: NdjsonClient, id: string): Promise<JobView> {
  for (;;) {
    const e = await c.call("jobs.wait", { ids: [id], timeoutMs: 60_000 });
    if (e.ok) return (e.value as { jobs: JobView[] }).jobs[0]!;
    if (e.error.code !== "WAIT_TIMEOUT") throw new Error(JSON.stringify(e.error));
  }
}

describe("sessions on a server", () => {
  test("draft_session_can_render (and auto): media.render is admitted and the job is the session's", async () => {
    const { projectId, as } = await setUp();
    for (const mode of ["draft", "auto"] as const) {
      const { client, session: s } = await as(mode);
      const exit = await client.call("media.render", { projectId, template: "av1-web", wait: false });
      expect(forbids(exit)?.code, `${mode}: ${JSON.stringify(forbids(exit))}`).toBeUndefined();
      const job = await jobOf(client, exit);
      expect(job).toMatchObject({ kind: MEDIA_RENDER, owner: { kind: "agent", id: s.id } });
      // `jobs.submit` is its scope now: a kind clients may not submit is unknown, not a missing scope.
      expect(code(await client.call("jobs.submit", { kind: MEDIA_RENDER, project: projectId, params: {} }))).toBe("JOB_KIND_UNKNOWN");
    }
  }, 120_000);

  test("plan_session_can_look_and_listen_not_render: the perception kinds are admitted; a render, with or without out, and jobs.submit of one are MODE_FORBIDS", async () => {
    const { projectId, asset, as } = await setUp();
    const { client, session: s } = await as("plan");
    expect(s.rootBranch).toBeUndefined();
    const look = await jobOf(client, await client.call("media.look", { projectId, at: ["1"], wait: false }));
    expect(look).toMatchObject({ kind: "media.look", owner: { kind: "agent", id: s.id } });
    const listen = await jobOf(client, await client.call("media.listen", { projectId, wait: false }));
    expect(listen).toMatchObject({ kind: "media.listen", owner: { kind: "agent", id: s.id } });
    // `job` is null when the waveform is cached or the server's own background job makes it (#571).
    const wave = ok<{ job: string | null; state: string }>(await client.call("media.waveform", { projectId, asset, wait: false }));
    expect(wave.job === null ? "media.waveform" : ok<JobView>(await client.call("jobs.get", { job: wave.job })).kind).toBe("media.waveform");
    // Thumbnails of an audio asset are the kind's own refusal, never the mode's.
    for (const tag of ["media.thumbs", "media.pcm", "media.proxy", "media.probeDeep"]) {
      const e = await client.call(tag, { projectId, asset, ...(tag === "media.thumbs" ? { at: ["0"] } : {}), ...(tag === "media.probeDeep" ? {} : { wait: false }) });
      expect(code(e), `${tag}: ${JSON.stringify(forbids(e))}`).not.toBe("MODE_FORBIDS");
      expect(code(e), tag).not.toBe("SCOPE_DENIED");
    }
    // A render: without `out` (the scopes it needs, plan holds) and with it; and through jobs.submit.
    const refused = { code: "MODE_FORBIDS", mode: "plan", command: "render" };
    expect(forbids(await client.call("media.render", { projectId, template: "av1-web", wait: false }))).toMatchObject(refused);
    expect(forbids(await client.call("media.render", { projectId, template: "av1-web", out: join(tmp, "P", "x.mp4"), wait: false }))).toMatchObject(refused);
    expect(forbids(await client.call("jobs.submit", { kind: MEDIA_RENDER, project: projectId, params: {} }))).toMatchObject(refused);
    // A `via` in the payload changes nothing: refused here by the chain's `planRefusal` on the kind.
    // That a client never sets a job's `via` is structural (`jobs/rpc.ts` never passes one).
    expect(forbids(await client.call("jobs.submit", { kind: MEDIA_RENDER, project: projectId, params: {}, via: { plugin: "@p/x@1.0.0" } }))?.code).toBe("MODE_FORBIDS");
    expect(forbids(await client.call("jobs.submit", { kind: "plugin.hook", project: projectId, params: {}, via: { plugin: "@p/x@1.0.0" } }))?.code).toBe("MODE_FORBIDS");
    // Exit 7: do not retry.
    const e = await client.call("media.render", { projectId, wait: false });
    expect(e.ok ? undefined : e.error.fix).toMatch(/draft|auto/);
  }, 120_000);

  test("plan_look_and_listen_with_cold_cache: no proxy or pcm cached, look and listen still succeed in plan", async () => {
    const { projectId, asset, as } = await setUp();
    const { client, session: s } = await as("plan");
    const listened = await client.call("media.listen", { projectId });
    expect(code(listened), JSON.stringify(forbids(listened))).toBeUndefined();
    // Listen attaches the pcm48 the cache holds and decodes the rest; the server's own first-use
    // pcm48 (NODE-4, the setUp's item on t2) may or may not have landed: one source either way.
    const { stats } = ok<{ stats: { sourcesFromCache: number; sourcesDecoded: number } }>(listened);
    expect(stats.sourcesFromCache + stats.sourcesDecoded).toBe(1);
    // Cold by construction: first use never makes pcm16m, so this is the session's own media.pcm job.
    const feed = ok<{ state: string; cached: boolean; job: string | null }>(await client.call("media.pcm", { projectId, asset, recipe: "pcm16m" }));
    expect(feed).toMatchObject({ state: "ready" });
    expect(feed.cached).toBe(false);
    expect(typeof feed.job).toBe("string");
    expect(await waitJob(client, feed.job!)).toMatchObject({ kind: "media.pcm", owner: { kind: "agent", id: s.id } });
    // No proxy exists for this audio-only project (the proxy first-use finds nothing to proxy):
    // the look draws from the original.
    const look = await jobOf(client, await client.call("media.look", { projectId, at: ["1"], wait: false }));
    const done = await waitJob(client, look.id);
    // A host without a GPU adapter cannot draw (skipped there unless `FIN_REQUIRE_GPU=1`); the mode never refuses it.
    if (done.state !== "succeeded" && done.error?.code === "GPU_UNAVAILABLE" && !GPU_REQUIRED) return;
    expect(done.state, JSON.stringify(done.error)).toBe("succeeded");
  }, 240_000);

  test("the server's engine is wired with the session policy (server.ts): a plan session's media.render job is MODE_FORBIDS", async () => {
    const { projectId, as } = await setUp();
    const { session: s } = await as("plan");
    const exit = await Effect.runPromiseExit(server.jobEngine!.submit({ kind: "agent", id: s.id }, { kind: MEDIA_RENDER, params: {}, project: projectId }));
    const err = exit._tag === "Failure" ? (exit.cause.reasons.find((r) => r._tag === "Fail") as { error: FinError } | undefined)?.error : undefined;
    expect(err).toMatchObject({ code: "MODE_FORBIDS", details: { mode: "plan", command: "render" } });
    // The plugin host's own job for the session (`via`) passes the mode; it is refused next, on its
    // own params (these empty ones name no handler).
    const hosted = await Effect.runPromiseExit(server.jobEngine!.submit({ kind: "agent", id: s.id }, { kind: "plugin.hook", params: {}, project: projectId, via: { plugin: "@p/x@1.0.0" } }));
    const herr = hosted._tag === "Failure" ? (hosted.cause.reasons.find((r) => r._tag === "Fail") as { error: FinError } | undefined)?.error : undefined;
    expect(herr).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { errors: ["params: missing field `handler`"] } });
  }, 120_000);

  test("plan_cannot_submit_other_kinds (the server): every kind of the server's table but the read ones, through jobs.submit; the typed write RPCs too", async () => {
    const { projectId, asset, as } = await setUp();
    const { client } = await as("plan");
    const kinds = registry!.kinds().map((k) => k.kind);
    expect(kinds).toEqual(expect.arrayContaining([MEDIA_RENDER, "media.matteEncode", "library.scan", ...READ_KINDS]));
    for (const kind of kinds.filter((k) => !PLAN_JOB_KINDS.has(k))) {
      expect(forbids(await client.call("jobs.submit", { kind, project: projectId, params: {} })), kind).toMatchObject({ code: "MODE_FORBIDS", mode: "plan" });
    }
    // The typed RPCs that submit a write kind: a matte encode needs `project.write`, which plan has not.
    expect(code(await client.call("media.matte.encode", { projectId, branch: "main", source: asset, txId: txId(), author: "x" }))).toBe("SCOPE_DENIED");
    expect(forbids(await client.call("media.render", { projectId, from: "0", to: "1", wait: false }))).toMatchObject({ code: "MODE_FORBIDS", command: "render" });
  }, 120_000);

  test("no_render_budget: no render kind in a session's budget; a 3-hour render in auto is admitted with no reservation and no ledger row", async () => {
    expect(BUDGET_KINDS).not.toContain("render" as never);
    expect(BUDGET_KINDS).toEqual(["tokens", "money", "wallMs"]);
    const { projectId, as } = await setUp(3 * 3600);
    const { client, session: s } = await as("auto");
    const exit = await client.call("media.render", { projectId, template: "av1-web", wait: false });
    // Past the mode, the rules and any budget: what may still refuse it is the preflight's own
    // destination check (a 3-hour export needs tens of GB free), never a budget or an approval.
    const refused = forbids(exit);
    if (refused !== undefined) expect(refused, JSON.stringify(refused)).toMatchObject({ code: "EXPORT_DESTINATION", reason: "space" });
    if (refused === undefined) ok(await client.call("jobs.cancel", { job: jobIdOf(exit) }));
    // Nothing reserved or charged for it on any kind the ledger has (it has no other).
    const ledger = server.core.store.ledger();
    for (const kind of BUDGET_KINDS) expect(ledger.read(s.id, kind), kind).toMatchObject({ used: 0, reserved: 0 });
  }, 120_000);
});
