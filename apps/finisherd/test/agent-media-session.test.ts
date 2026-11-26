// Perception and render from a session, end to end (plan 7G Task 14; Decisions 18, 19; OD6, OD10):
// a session runs `fin look`, `fin listen` and `fin render` as its harness does, against a real
// server and the real `fin`. The built-in agent's `fin` tool (`builtinTools`, the executor of a
// session on the `fake` harness's credential) and Claude Code's own `Bash` over `fake-claude`.
// A frame lands in `workspace/shared/look/` written by the server's job, never by the agent; a
// short render lands in `workspace/shared/exports/` with no card; an 11-minute one in `draft`
// asks (`default.render-long-draft`); `--out` outside the project is refused. Renders are of an
// audio-only timeline (the cheapest render there is: no frame is drawn, 120 s of tone).
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobView, Mode, Node, Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { builtinTools } from "../src/agent/builtin/tools.ts";
import { IMAGE_LIMITS, localFrameReader } from "../src/agent/builtin/tool-images.ts";
import { childEnv } from "../src/env.ts";
import { type SandboxStatus, setSandboxStatusSource } from "../src/sandbox/status.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { claudeHomeOf, signInClaude } from "./support/claude-sign-in.ts";
import { debugBin, needBin, skipWithoutBin } from "./support/debug-bin.ts";
import { fastFingerprint, inProject, projectLocation } from "./support/media.ts";
import { commit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

const FIN = debugBin("fin");
const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";
const posixOnly = process.platform === "win32";
const finTest = test.skipIf(posixOnly || skipWithoutBin(FIN));

let work: string;
let tone: string;
const TONE_SECONDS = 120;

/** A 16-bit stereo WAV at 48 kHz of a 1 kHz tone, `seconds` long (one second repeated). */
function writeWav(path: string, seconds: number): void {
  const second = Buffer.alloc(48_000 * 4);
  for (let i = 0; i < 48_000; i++) {
    const v = Math.round(0.1414 * Math.sin((2 * Math.PI * 1000 * i) / 48_000) * 32767);
    second.writeInt16LE(v, i * 4);
    second.writeInt16LE(v, i * 4 + 2);
  }
  const bytes = second.length * seconds;
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + bytes, 4);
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
  h.writeUInt32LE(bytes, 40);
  writeFileSync(path, Buffer.concat([h, ...Array.from({ length: seconds }, () => second)]));
}

const savedGpu = process.env.FIN_GPU;
beforeAll(() => {
  // lavapipe on Linux; elsewhere the host's own adapter (macOS has no software one).
  if (process.platform === "linux") process.env.FIN_GPU ??= "software";
  // Real paths: a job's files under a linked segment (macOS `/tmp`) are SHM_REFUSED.
  work = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-media-session-")));
  tone = join(work, "tone.wav");
  writeWav(tone, TONE_SECONDS);
});
afterAll(() => {
  if (savedGpu === undefined) delete process.env.FIN_GPU;
  else process.env.FIN_GPU = savedGpu;
  rmSync(work, { recursive: true, force: true });
});

let tmp: string;
let server: AgentServer;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-media-session-")));
  mkdirSync(join(tmp, "sd"), { recursive: true, mode: 0o700 });
  server = new AgentServer(join(tmp, "sd"));
});
afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const txId = () => `01T${String(++n).padStart(23, "0")}`;
const callId = () => `01JC${String(++n).padStart(22, "0")}`;

interface FinResult {
  readonly ok: boolean;
  readonly exit: number;
  readonly stdout: any;
}

/** `GPU_UNAVAILABLE` is the host's (no adapter: lavapipe or a driver): the mode and the rules passed, the draw could not run. */
const noGpu = (exit: number, stdout: any): boolean => {
  const gone = exit === 5 && stdout?.error?.code === "GPU_UNAVAILABLE";
  if (gone && GPU_REQUIRED) throw new Error(`FIN_REQUIRE_GPU=1 but the host has no adapter: ${JSON.stringify(stdout)}`);
  return gone;
};

/** The project of every test: `tl1` (160x90) holding the tone on `t2` over `[0, seconds)`. */
async function seed(local: NdjsonClient, dir: string, seconds: number) {
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
  const path = inProject(dir, tone);
  // Its real fingerprint: a render's preflight checks the file is the one added.
  const fingerprint = fastFingerprint(join(dir, path));
  const audio = { sampleRate: 48000, channels: 2 };
  ok(await commit(local, projectId, tx(txId(), 0, [{ op: "timeline.set", timeline: "tl1", path: "resolution", value: [160, 90] }, { op: "asset.add", id: "$a1", location: projectLocation(path), duration: String(Math.max(seconds, 4)), audio, fingerprint }])));
  const snap = ok<{ rev: number; project: { assets: object } }>(await local.call("snapshot.get", { projectId, branch: "main" }));
  const asset = Object.keys(snap.project.assets)[0]!;
  ok(await commit(local, projectId, tx(txId(), snap.rev, [{ op: "item.insert", id: "$i1", track: "t2", at: "0", duration: String(seconds), mode: "overwrite", kind: "clip", asset, sourceIn: "0" }])));
  return { projectId, asset };
}

/** The server, a project over `seconds` of tone, and sessions of any mode on the `fake` harness running the built-in `fin` tool. */
async function setUp(seconds = TONE_SECONDS) {
  await server.start();
  const local = await server.local();
  const dir = join(tmp, "P");
  const { projectId, asset } = await seed(local, dir, seconds);
  const exec = builtinTools({ finPath: needBin(FIN), projectDirOf: () => dir });
  const as = async (mode: Mode) => {
    const opened = await open(server.core, local, projectId, { mode, harness: "fake" });
    const session: Session = opened.session;
    server.core.store.startRun(session.id, { trigger: "prompt" });
    const cwd = join(dir, "workspace", session.id);
    mkdirSync(cwd, { recursive: true });
    const env = { ...childEnv({ FIN_SERVER: server.info.socket, FIN_SESSION: session.id }), FIN_CREDENTIAL: opened.credentialPath };
    /** One call of the built-in `fin` tool, as the loop makes it. */
    const fin = async (...argv: string[]): Promise<FinResult> => {
      const r = await exec.run({ sessionId: session.id, projectId, runId: "R1", callId: callId(), providerId: "p", tool: "fin", input: { argv }, cwd, env }, new AbortController().signal);
      const o = r.output as { exit: number; stdout: unknown };
      return { ok: r.ok, exit: o.exit, stdout: o.stdout };
    };
    return { session, fin, cwd, client: () => server.agent(opened.credentialPath) };
  };
  return { local, dir, projectId, asset, as };
}

const jobsOf = (sessionId: string, kind: string): JobView[] => server.jobEngine!.list({ limit: 500 }).jobs.filter((j) => j.owner.id === sessionId && j.kind === kind);
const cards = (sessionId: string) => server.core.store.approvals(sessionId).filter((a) => a.status === "open");
const rejection = async (p: Promise<unknown>) => ((await p.then(() => undefined, (e: FinError) => e)) as FinError | undefined)?.code;

describe("the built-in fin tool on the fake harness", () => {
  for (const mode of ["plan", "draft"] as const) {
    finTest(`session_look_writes_shared_look (${mode}): fin look --at 1s names a frame in workspace/shared/look/, the agent reads it, the server's job wrote it`, async (ctx) => {
      const { dir, as } = await setUp(3);
      const { session, fin, cwd } = await as(mode);
      const shared = join(realpathSync(dir), "workspace", "shared", "look");
      // The agent's own tools cannot put a file there, by the relative spelling from its workspace or the absolute one.
      const exec = builtinTools({ finPath: FIN, projectDirOf: () => dir });
      const base = { sessionId: session.id, projectId: session.projectId, runId: "R1", callId: callId(), providerId: "p", cwd, env: {} };
      for (const path of ["../shared/look/forged.png", join(dir, "workspace", "shared", "look", "forged.png")]) {
        const write = exec.run({ ...base, tool: "workspace_write", input: { path, content: "x" } }, new AbortController().signal);
        expect(await rejection(write), path).toBe("PATH_NOT_ALLOWED");
      }
      expect(existsSync(join(shared, "forged.png"))).toBe(false);
      const r = await fin("look", "--at", "1s");
      // The job is the session's whether or not this host can draw it.
      expect(jobsOf(session.id, "media.look")).toHaveLength(1);
      if (noGpu(r.exit, r.stdout)) return ctx.skip("no GPU adapter: the frame itself is not asserted");
      expect(r, JSON.stringify(r.stdout)).toMatchObject({ ok: true, exit: 0 });
      const frames = r.stdout.stills as { at: string; path: string; width: number; height: number }[];
      expect(frames).toHaveLength(1);
      expect(realpathSync(frames[0]!.path).startsWith(shared + "/")).toBe(true);
      expect(statSync(frames[0]!.path).size).toBeGreaterThan(0);
      // The agent reads it the way its loop does (an image result), not by a path of the workspace.
      const reader = localFrameReader((p) => (p === session.projectId ? dir : undefined));
      expect(await reader.read({ projectId: session.projectId, sessionId: session.id }, frames[0]!.path, IMAGE_LIMITS.bytes)).toMatchObject({ rel: expect.stringMatching(/^workspace\/shared\/look\/.+\.png$/), width: expect.any(Number) });
    }, 120_000);
  }

  finTest("session_render_into_exports (draft): a 2-minute render is admitted with no card and lands in workspace/shared/exports/", async (ctx) => {
    const { dir, as } = await setUp(TONE_SECONDS);
    const { session, fin } = await as("draft");
    const r = await fin("render", "--from", "0", "--to", String(TONE_SECONDS));
    expect(cards(session.id)).toEqual([]);
    expect(server.core.store.approvals(session.id)).toEqual([]);
    expect(jobsOf(session.id, "media.render")).toHaveLength(1);
    if (noGpu(r.exit, r.stdout)) return ctx.skip("no GPU adapter: the exported file is not asserted");
    expect(r, JSON.stringify(r.stdout)).toMatchObject({ ok: true, exit: 0 });
    const exports = join(dir, "workspace", "shared", "exports");
    const files = readdirSync(exports).filter((f) => f.endsWith(".mp4"));
    expect(files).toHaveLength(1);
    expect(statSync(join(exports, files[0]!)).size).toBeGreaterThan(0);
    expect(jobsOf(session.id, "media.render")[0]).toMatchObject({ state: "succeeded" });
  }, 300_000);

  finTest("long_render_asks_in_draft: an 11-minute render is APPROVAL_PENDING (exit 8) naming default.render-long-draft; 10 minutes is not asked", async () => {
    const { as } = await setUp(11 * 60);
    const { session, fin } = await as("draft");
    const asked = await fin("render", "--from", "0", "--to", "660");
    expect(asked).toMatchObject({ ok: false, exit: 8, stdout: { error: { code: "APPROVAL_PENDING" } } });
    const [card] = cards(session.id);
    expect(card).toMatchObject({ kind: "rule", subject: { command: "render", rule: "default.render-long-draft" } });
    expect(asked.stdout.error.details.approval).toBe(card!.id);
    // Nothing ran: the card holds the call.
    expect(jobsOf(session.id, "media.render")).toEqual([]);
    // Ten minutes is the limit, not over it.
    // The rule reads the range at admission, so the job is not waited for (10 minutes of output).
    const ten = await fin("render", "--from", "0", "--to", "600", "--no-wait");
    expect(ten, JSON.stringify(ten.stdout)).toMatchObject({ ok: true, exit: 0 });
    expect(cards(session.id)).toHaveLength(1);
    expect(jobsOf(session.id, "media.render")).toHaveLength(1);
  }, 120_000);

  finTest("render_out_confined: --out outside the project is PATH_NOT_ALLOWED, in the tool and at the server", async () => {
    const { projectId, as } = await setUp(4);
    const { session, fin, client } = await as("draft");
    const outside = join(work, "outside.mp4");
    // The tool's own check, before `fin` starts.
    expect(await rejection(fin("render", "--from", "0", "--to", "1", "--out", outside))).toBe("PATH_NOT_ALLOWED");
    // The server's, whoever sends it (Claude Code's `Bash` has no tool check): the RPC the CLI calls.
    const c = await client();
    expect(code(await c.call("media.render", { projectId, from: "0", to: "1", out: outside, wait: false }))).toBe("PATH_NOT_ALLOWED");
    expect(code(await c.call("media.render", { projectId, from: "0", to: "1", out: join(tmp, "elsewhere", "x.mp4"), wait: false }))).toBe("PATH_NOT_ALLOWED");
    expect(existsSync(outside)).toBe(false);
    expect(jobsOf(session.id, "media.render")).toEqual([]);
  }, 120_000);

  finTest("listen_from_plan: fin listen answers loudness and peaks in plan, as the session's own media.listen job", async () => {
    const { as } = await setUp(4);
    const { session, fin } = await as("plan");
    const r = await fin("listen");
    expect(r, JSON.stringify(r.stdout)).toMatchObject({ ok: true, exit: 0, stdout: { timeline: "tl1", lines: expect.arrayContaining([expect.stringMatching(/^mix: .*LUFS/)]) } });
    expect(jobsOf(session.id, "media.listen")).toHaveLength(1);
    // ... and still no render in plan, by `fin` or by the RPC.
    const refused = await fin("render", "--from", "0", "--to", "1");
    expect(refused).toMatchObject({ ok: false, exit: 7, stdout: { error: { code: "MODE_FORBIDS", details: { mode: "plan", command: "render" } } } });
    expect(jobsOf(session.id, "media.render")).toEqual([]);
  }, 120_000);
});

// --- Claude Code's own Bash over fake-claude -------------------------------------------------

const WIN = process.platform === "win32";
const FAKE = debugBin("fake-claude");
const REQUIRE = process.env.FIN_REQUIRE_SERVER === "1";
const VERSION = "2.1.321";
const claudeTest = test.skipIf(WIN || (!existsSync(FAKE) && !REQUIRE) || (!existsSync(FIN) && !REQUIRE));

describe("Claude Code's Bash(fin ...)", () => {
  const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY, home: process.env.HOME, shell: process.env.SHELL };
  let restore: (() => SandboxStatus) | undefined;
  beforeAll(() => {
    process.env.FIN_TEST_HOOKS = "1";
    process.env.FIN_TEST_SANDBOX_READY = "agent";
  });
  afterAll(() => {
    for (const [k, v] of Object.entries({ FIN_TEST_HOOKS: saved.hooks, FIN_TEST_SANDBOX_READY: saved.ready, HOME: saved.home, SHELL: saved.shell })) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
  });
  afterEach(() => {
    if (restore !== undefined) setSandboxStatusSource(restore);
    restore = undefined;
  });

  /** One turn of classifier-allowed `Bash` calls, each `fin ...` then its exit. */
  const bashTurn = (commands: string[]) => ({
    steps: [
      ...commands.map((command, i) => ({ ...(i === 0 ? { expect: "user" } : {}), ask: { tool: "Bash", bash: true, classifier: "allow", input: { command: `'${FIN}' ${command}; echo "exit=$?"` } } })),
      { cumulativeUsage: { inputTokens: 1, outputTokens: 1 } },
    ],
  });

  /** A server whose Claude Code is the fake running `script`, over the project of `seed`. */
  async function claudeServer(script: Record<string, unknown>, seconds: number) {
    restore ??= setSandboxStatusSource((): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } }));
    const dir = join(mkdtempSync(join(tmp, "cli-")), "claude", "versions");
    mkdirSync(dir, { recursive: true });
    const binary = join(dir, VERSION);
    copyFileSync(FAKE, binary);
    writeFileSync(join(dir, "script.json"), JSON.stringify(script));
    writeFileSync(join(dir, "fake-claude.json"), JSON.stringify({ script: "script.json", observed: "@config/observed.json", version: VERSION }));
    writeFileSync(join(server.serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: binary }, finPath: FIN } }));
    signInClaude(server.serverData);
    await server.start();
    // `Bash` is a login shell of `$SHELL` in `HOME`: a home of the test's own, so no rc file runs.
    mkdirSync(join(tmp, "home"));
    process.env.HOME = join(tmp, "home");
    process.env.SHELL = "/bin/bash";
    const local = await server.local();
    const projectDir = join(tmp, "P");
    const { projectId } = await seed(local, projectDir, seconds);
    return { local, projectId, projectDir };
  }

  async function until<T>(f: () => T | undefined, ms = 30_000): Promise<T> {
    for (const end = Date.now() + ms; ; await new Promise((res) => setTimeout(res, 20))) {
      const v = f();
      if (v !== undefined) return v;
      if (Date.now() > end) throw new Error("timed out");
    }
  }
  const store = () => server.core.store;
  const settle = (id: string) => until(() => (["idle", "interrupted", "ended"].includes(store().get(id)!.status) ? store().get(id)! : undefined));

  /** What each `Bash` call printed: `fin`'s JSON (when it printed any) and its exit. */
  const finResults = (id: string): { exit: number; json: any }[] =>
    (store().nodes(id, 1, 1000) as Node[])
      .filter((x) => x.kind === "toolResult")
      .map((x) => {
        const text = String((x.payload as { output: unknown }).output);
        // `fin`'s answer, then the exit the command echoes; a render's progress lines follow it.
        const m = /^exit=(\d+)$/m.exec(text)!;
        const body = text.slice(0, m.index).trim();
        return { exit: Number(m[1]), json: body === "" ? undefined : JSON.parse(body) };
      });

  claudeTest("claude_bash_perception_in_plan: fin look and fin listen answer in a plan session, fin render is MODE_FORBIDS; the frame is the server's", async () => {
    const r = await claudeServer(bashTurn(["look --at 1s", "listen", "render --from 0 --to 1"]), 3);
    const s = ok<{ sessionInfo: Session }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", mode: "plan", prompt: "go" })).sessionInfo;
    expect((await settle(s.id)).status).toBe("idle");
    const [look, listen, render] = finResults(s.id);
    expect(jobsOf(s.id, "media.look")).toHaveLength(1);
    if (!noGpu(look!.exit, look!.json)) {
      expect(look).toMatchObject({ exit: 0, json: { stills: [expect.objectContaining({ path: expect.stringContaining(join("workspace", "shared", "look")) })] } });
      const frame = look!.json.stills[0].path as string;
      expect(realpathSync(frame).startsWith(join(realpathSync(r.projectDir), "workspace", "shared", "look") + "/")).toBe(true);
    }
    expect(listen).toMatchObject({ exit: 0, json: { timeline: "tl1" } });
    expect(jobsOf(s.id, "media.listen")).toHaveLength(1);
    expect(render).toMatchObject({ exit: 7, json: { error: { code: "MODE_FORBIDS", details: { mode: "plan", command: "render" } } } });
    expect(jobsOf(s.id, "media.render")).toEqual([]);
  }, 120_000);

  claudeTest("claude_bash_render_in_draft: a 2-minute render asks nothing and --out outside the project is PATH_NOT_ALLOWED", async () => {
    const outside = join(work, "claude-outside.mp4");
    const r = await claudeServer(bashTurn([`render --from 0 --to ${TONE_SECONDS} --no-wait`, `render --from 0 --to 1 --out '${outside}'`]), TONE_SECONDS);
    const s = ok<{ sessionInfo: Session }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", mode: "draft", prompt: "go" })).sessionInfo;
    expect((await settle(s.id)).status).toBe("idle");
    const [two, out] = finResults(s.id);
    expect(store().approvals(s.id)).toEqual([]);
    expect(jobsOf(s.id, "media.render")).toHaveLength(1);
    // Admitted at once (`--no-wait`): the file is the built-in test's, where it is waited for.
    // `job` is the job's id (#571): the one render job the session owns.
    expect(two).toMatchObject({ exit: 0, json: { kind: "queued", job: jobsOf(s.id, "media.render")[0]!.id } });
    // `fin`'s own agent-session path check (`agent_paths::check_matches`), exit 7: Bash has no tool-side check.
    expect(out).toMatchObject({ exit: 7, json: { error: { code: "PATH_NOT_ALLOWED" } } });
    expect(existsSync(outside)).toBe(false);
  }, 300_000);

  claudeTest("claude_bash_long_render_asks: an 11-minute render in a draft session is a card naming default.render-long-draft, and nothing runs", async () => {
    const r = await claudeServer(bashTurn(["render --from 0 --to 660"]), 11 * 60);
    const s = ok<{ sessionInfo: Session }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", mode: "draft", prompt: "go" })).sessionInfo;
    // `fin` answers exit 8 at once and the turn goes on: the run may end (and the card with it) before this looks.
    expect((await settle(s.id)).status).toBe("idle");
    const [asked] = finResults(s.id);
    expect(asked).toMatchObject({ exit: 8, json: { error: { code: "APPROVAL_PENDING", details: { command: "render" } } } });
    const card = store().approval(asked!.json.error.details.approval)!;
    expect(card).toMatchObject({ kind: "rule", sessionId: s.id, subject: { command: "render", rule: "default.render-long-draft" } });
    expect(store().approvals(s.id)).toHaveLength(1);
    expect(jobsOf(s.id, "media.render")).toEqual([]);
  }, 120_000);
});
