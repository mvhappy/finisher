// Frames held from agents (#365; owner decision 2026-11-26; `media/held-frames.ts`): with the
// owner's `agents.frames` withholding frames for a project, a look's frames go to a server-only
// folder (never `workspace/shared/look/`), an agent's `--out` is refused while a person's is
// kept, frames written while withheld stay where they are when the setting flips, and the folder
// is outside every agent root and read grant. The kind's `onSucceeded` over a fake job directory
// (no worker), the RPC's refusal before anything runs, and a real session sandbox's roots.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative, sep } from "node:path";
import type { FinError, JobOwner, Rule, Session } from "@finisher/contracts";
import type { LookResult } from "@finisher/core-types";
import { sandboxAgentDenyRead, sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { providerPermissions } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { openSessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { localFrameReader } from "../src/agent/builtin/tool-images.ts";
import { mediaLookKind } from "../src/jobs/kinds/media.look.ts";
import { framesHeld, HELD_FRAMES_KEEP_MS, heldFramesDir, heldFramesRoot, sweepHeldFrames } from "../src/media/held-frames.ts";
import { look, type LookDeps } from "../src/media/look.ts";

let work: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-held-frames-")));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const fail = (e: unknown): never => {
  throw e;
};
const h = "a".repeat(64);
const NAME = `tl1-0_1-8x8-${h.slice(0, 8)}.png`;
const PERSON: JobOwner = { kind: "local", id: "local" };
const AGENT: JobOwner = { kind: "agent", id: "01S0000000000000000000000A" };
const MCP: JobOwner = { kind: "mcp", id: "m1" };
/** Whether `path` is `dir` or below it. */
const under = (path: string, dir: string): boolean => {
  const r = relative(dir, path);
  return r === "" || (!r.startsWith("..") && !r.startsWith(sep) && !/^[A-Za-z]:/.test(r));
};

/** A project folder and server data of its own, and `onSucceeded` of a look over a fake job directory. */
function world(projectId = "P1") {
  const dir = realpathSync(mkdtempSync(join(work, "proj-")));
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  const jobsRoot = join(serverData, "jobs");
  let held = true;
  let n = 0;
  const k = mediaLookKind({ serverData, jobsRoot, projects: { prepareMediaJob: () => fail(0), dirOf: () => dir }, framesHeld: () => held });
  /** One look's `onSucceeded`: a fresh job directory holding `out/look-0.png`. */
  const finish = (owner: JobOwner, outDir?: string): Promise<Exit.Exit<LookResult, FinError>> => {
    const id = `j${++n}`;
    mkdirSync(join(jobsRoot, id, "out"), { recursive: true });
    writeFileSync(join(jobsRoot, id, "out", "look-0.png"), `png ${id}`);
    const params = { timeline: "tl1", at: ["0"], outName: "look", projectId, branch: "main", rev: 1, planSamples: [], ...(outDir === undefined ? {} : { outDir }) };
    const frames = [{ at: "0", file: "look-0.png", width: 8, height: 8, plan: h, source: "original" }];
    const ctx = { job: { id, params, owner }, result: { frames, skipped: [], adapter: {}, stats: {} }, extra: { planSamples: [{ at: "0", blake3: h }], rev: 1 }, items: new Map(), rerun: false, attempt: 1, open: () => fail(0) };
    return Effect.runPromiseExit(k.onSucceeded!(ctx as never) as Effect.Effect<LookResult, FinError>);
  };
  return {
    dir,
    serverData,
    finish,
    setHeld: (v: boolean) => void (held = v),
    shared: join(dir, "workspace", "shared", "look"),
    heldDir: join(serverData, "media", "held-frames", projectId.toLowerCase()),
  };
}

const value = <A>(x: Exit.Exit<A, FinError>): A => {
  if (Exit.isFailure(x)) throw new Error(`expected a success: ${JSON.stringify(x.cause)}`);
  return x.value;
};
const error = <A>(x: Exit.Exit<A, FinError>): FinError => {
  if (Exit.isSuccess(x)) throw new Error("expected a failure");
  const r = x.cause.reasons.find((c) => c._tag === "Fail");
  if (r === undefined || r._tag !== "Fail") throw new Error("expected a FinError");
  return r.error;
};

describe("a withheld project's looks (the kind, at write time)", () => {
  test("held_look_lands_in_the_server_only_folder_not_workspace_shared_look", async () => {
    const w = world();
    for (const owner of [PERSON, AGENT, MCP]) {
      const r = value(await w.finish(owner));
      expect(r.frames[0]!.file).toBe(join(w.heldDir, NAME));
    }
    expect(readdirSync(w.heldDir)).toEqual([NAME]);
    // Nothing of the workspace was made or written.
    expect(existsSync(join(w.dir, "workspace"))).toBe(false);
    // Under server data, never under the project.
    expect(under(w.heldDir, w.serverData)).toBe(true);
    expect(under(w.heldDir, w.dir)).toBe(false);
  });

  test("an_agents_out_is_refused_a_persons_is_kept", async () => {
    const w = world();
    const out = join(w.dir, "mine");
    for (const owner of [AGENT, MCP]) {
      expect(error(await w.finish(owner, out))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "framesWithheld" } });
      expect(error(await w.finish(owner, "workspace/shared/look"))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "framesWithheld" } });
    }
    // Nothing moved anywhere.
    expect(existsSync(out)).toBe(false);
    expect(existsSync(w.shared)).toBe(false);
    expect(existsSync(w.heldDir)).toBe(false);
    // A person names a folder: their frames go there.
    expect(value(await w.finish(PERSON, out)).frames[0]!.file).toBe(join(out, NAME));
    // Sent again (frames on), an agent's `--out` writes as before.
    w.setHeld(false);
    expect(value(await w.finish(AGENT, join(w.dir, "agent-out"))).frames[0]!.file).toBe(join(w.dir, "agent-out", NAME));
  });

  test("frames_held_before_the_setting_flips_stay_where_they_are", async () => {
    const w = world();
    expect(value(await w.finish(AGENT)).frames[0]!.file).toBe(join(w.heldDir, NAME));
    w.setHeld(false);
    // The next look goes to the workspace; the held frame is neither moved nor copied there.
    expect(value(await w.finish(AGENT)).frames[0]!.file).toBe(join(w.shared, NAME));
    expect(readdirSync(w.heldDir)).toEqual([NAME]);
    expect(readdirSync(w.shared)).toEqual([NAME]);
    expect(readdirSync(join(w.dir, "workspace"))).toEqual(["shared"]);
    // Withheld again: back to the held folder; the workspace's frame stays (it was written while sent).
    w.setHeld(true);
    value(await w.finish(PERSON));
    expect(readdirSync(w.shared)).toEqual([NAME]);
    // The built-in loop's reader never opens the held folder, so a held frame is not shown once
    // frames are sent again either; the workspace's frame it opens.
    const reader = localFrameReader(() => w.dir);
    const ctx = { projectId: "P1", sessionId: "01S0000000000000000000000A" };
    expect(await reader.read(ctx, join(w.heldDir, NAME), 1 << 20)).toEqual({ refused: "outside" });
    expect(await reader.read(ctx, join(w.shared, NAME), 1 << 20)).toEqual({ refused: "notPng" });
  });

  test("an_allowed_project_is_unchanged", async () => {
    const w = world();
    w.setHeld(false);
    expect(value(await w.finish(AGENT)).frames[0]!.file).toBe(join(w.shared, NAME));
    expect(existsSync(heldFramesRoot(w.serverData))).toBe(false);
    // No `framesHeld` at all (a kind the server did not wire): as before.
    const dir = realpathSync(mkdtempSync(join(work, "proj-")));
    const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
    const k = mediaLookKind({ serverData, jobsRoot: join(serverData, "jobs"), projects: { prepareMediaJob: () => fail(0), dirOf: () => dir } });
    mkdirSync(join(serverData, "jobs", "j1", "out"), { recursive: true });
    writeFileSync(join(serverData, "jobs", "j1", "out", "look-0.png"), "png");
    const params = { timeline: "tl1", at: ["0"], outName: "look", projectId: "P1", branch: "main", rev: 1, planSamples: [] };
    const ctx = { job: { id: "j1", params, owner: AGENT }, result: { frames: [{ at: "0", file: "look-0.png", width: 8, height: 8, plan: h, source: "original" }], skipped: [], adapter: {}, stats: {} }, extra: { planSamples: [{ at: "0", blake3: h }], rev: 1 }, items: new Map(), rerun: false, attempt: 1, open: () => fail(0) };
    const r = await Effect.runPromise(k.onSucceeded!(ctx as never) as Effect.Effect<LookResult, FinError>);
    expect(r.frames[0]!.file).toBe(join(dir, "workspace", "shared", "look", NAME));
  });
});

describe("the setting and the folder", () => {
  test("frames_held_reads_settings_json_and_fails_closed", () => {
    const sd = mkdtempSync(join(work, "sd-"));
    // No settings file: frames are sent.
    expect(framesHeld(sd, "P1")).toBe(false);
    writeFileSync(join(sd, "settings.json"), JSON.stringify({ agents: { frames: { send: true, projects: { p1: false } } } }));
    expect(framesHeld(sd, "P1")).toBe(true);
    expect(framesHeld(sd, "P2")).toBe(false);
    // An unusable file withholds for every project.
    writeFileSync(join(sd, "settings.json"), "{");
    expect(framesHeld(sd, "P2")).toBe(true);
  });

  test("held_folder_names_the_project_in_lower_case_and_refuses_an_id_that_is_no_name", () => {
    expect(heldFramesDir("/sd", "AbC_1-2")).toBe(join("/sd", "media", "held-frames", "abc_1-2"));
    for (const id of ["", "..", "a/b", "a\\b", "x".repeat(65)]) expect(() => heldFramesDir("/sd", id), id).toThrow(/cannot name a folder/);
  });

  test("sweep_removes_held_frames_older_than_a_week_per_project_or_all", async () => {
    const sd = mkdtempSync(join(work, "sd-"));
    const now = Date.now();
    const old = (now - HELD_FRAMES_KEEP_MS - 60_000) / 1000;
    for (const p of ["p1", "p2"]) {
      mkdirSync(join(heldFramesRoot(sd), p), { recursive: true });
      for (const f of ["old.png", "new.png"]) writeFileSync(join(heldFramesRoot(sd), p, f), "x");
      utimesSync(join(heldFramesRoot(sd), p, "old.png"), old, old);
    }
    expect(await sweepHeldFrames(sd, { projectId: "P1", now })).toBe(1);
    expect(readdirSync(join(heldFramesRoot(sd), "p1"))).toEqual(["new.png"]);
    expect(readdirSync(join(heldFramesRoot(sd), "p2")).sort()).toEqual(["new.png", "old.png"]);
    expect(await sweepHeldFrames(sd, { now })).toBe(1);
    expect(readdirSync(join(heldFramesRoot(sd), "p2"))).toEqual(["new.png"]);
    // No root yet: nothing to do.
    expect(await sweepHeldFrames(join(sd, "none"))).toBe(0);
  });
});

describe("the RPC refuses an agent's --out before anything runs", () => {
  /** Deps whose registry answers a sentinel: a request that gets past the refusal reaches it. */
  const deps = (held: boolean): LookDeps => ({
    framesHeld: () => held,
    engine: { submit: () => fail(0), wait: () => fail(0) },
    registry: { ensure: () => Effect.fail({ code: "PAST_THE_REFUSAL" } as unknown as FinError), resolveBranch: () => fail(0), snapshot: () => fail(0) },
  });
  const run = (d: LookDeps, owner: JobOwner, out: string | undefined, fromAgent = false) =>
    Effect.runPromiseExit(look(d, owner, { projectId: "P1", at: ["0"], ...(out === undefined ? {} : { out }) }, () => fromAgent));

  test("agent_or_mcp_principal_or_an_agent_process_is_refused_a_person_is_not", async () => {
    for (const [owner, fromAgent] of [
      [AGENT, false],
      [MCP, false],
      [PERSON, true],
    ] as const) {
      expect(error(await run(deps(true), owner, "/x/frames", fromAgent))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "framesWithheld", dir: "/x/frames" } });
    }
    // A person at the server keeps --out; no --out is never refused; frames sent: as before.
    expect(error(await run(deps(true), PERSON, "/x/frames"))).toMatchObject({ code: "PAST_THE_REFUSAL" });
    expect(error(await run(deps(true), AGENT, undefined))).toMatchObject({ code: "PAST_THE_REFUSAL" });
    expect(error(await run(deps(false), AGENT, "/x/frames"))).toMatchObject({ code: "PAST_THE_REFUSAL" });
    const { framesHeld: _, ...unwired } = deps(true);
    expect(error(await run(unwired, AGENT, "/x/frames"))).toMatchObject({ code: "PAST_THE_REFUSAL" });
  });
});

describe("the held folder is outside every agent root and read grant", () => {
  const source = (rules: Rule[]): RuleSource => ({ layers: () => ({ rules, projects: new Map() }) });
  const allowAll: Rule = { id: "r1", effect: "allow", command: "tool:*", layer: "local", source: "test", createdAt: 0 };

  test("session_sandbox_roots_and_profile_grants_leave_it_out_and_the_guard_denies_it", async () => {
    const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
    const project = realpathSync(mkdtempSync(join(work, "proj-")));
    const home = realpathSync(mkdtempSync(join(work, "home-")));
    const held = heldFramesDir(serverData, "P1");
    mkdirSync(held, { recursive: true });
    writeFileSync(join(held, NAME), "png");
    const status = sandboxStatus();
    const deps: SessionSandboxDeps = {
      serverData,
      projectDirOf: () => project,
      finPath: process.execPath,
      localEndpoint: process.platform === "win32" ? "\\\\.\\pipe\\finisher-test" : join(serverData, "fin.sock"),
      // `direct`: the CLI's file tools are the only bound (agent sessions are not sandboxed yet).
      status: () => ({ ...status, agent: { kind: "disabled", reason: "profileNotReady" } }),
      platform: process.platform,
      parent: process.platform === "win32" ? { USERPROFILE: home } : { HOME: home },
    };
    const s = { id: "01S0000000000000000000000B", projectId: "P1", harness: "claudeCode", mode: "draft" } as unknown as Session;
    const scope = await Effect.runPromise(Scope.make());
    try {
      const box = await Effect.runPromise(Scope.provide(scope)(openSessionSandbox(s, "claudeCode", deps)));
      // Not below any root the session works in: its workspace, `shared/`, the project.
      for (const root of [box.workspace, box.shared!, project, ...(box.workspaceGiven === undefined ? [] : [box.workspaceGiven])]) {
        expect(under(held, root), root).toBe(false);
      }
      // The `agent` profile's input reads the project, libraries, toolchains and the session's own
      // files, and denies server data whole: the held folder is below a denied path, and below no
      // read the profile grants (`sandboxAgentDenyRead` is the profile's own list).
      const input = { sessionId: s.id, mode: "draft" as const, harness: "claudeCode" as const, projectDir: project, workspaceDir: box.workspace, sessionDir: join(serverData, "agents", s.id), serverData, home, libraryRoots: [], toolchains: [] };
      const denied = sandboxAgentDenyRead(status.os, input);
      expect(denied.some((d) => under(held, d))).toBe(true);
      expect(under(held, join(serverData, "agents", s.id))).toBe(false);
      // Finisher's own guard while the session runs unconfined: a Read of a held frame is refused.
      const perms = providerPermissions({ rules: source([allowAll]), dirOf: () => project, platform: process.platform });
      const session = { id: s.id, projectId: "P1", mode: "draft", role: "editor", provider: "claudeCode" } as unknown as Session;
      for (const unconfined of [true, "cli"] as const) {
        const got = await Effect.runPromise(perms.explain(session, { tool: "Read", input: { file_path: join(held, NAME) }, cliHome: box.cliHome!, unconfined }));
        expect(got, String(unconfined)).toMatchObject({ decision: "deny", rule: "cliHome.protected" });
      }
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });
});
