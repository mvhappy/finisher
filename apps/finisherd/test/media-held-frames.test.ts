// Frames held from agents (#365; owner decision 2026-11-26; `media/held-frames.ts`): with the
// owner's `agents.frames` withholding frames for a project, a look's frames go to a server-only
// folder (never `workspace/shared/look/`), an agent's `--out` is refused while a person's is
// kept, frames written while withheld stay where they are when the setting flips, and the folder
// is outside every agent root and read grant. The kind's `onSucceeded` over a fake job directory
// (no worker), the RPC's refusal before anything runs, and a real session sandbox's roots.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative, sep } from "node:path";
import type { FinError, JobOwner, JobView, Principal, Rule, Session } from "@finisher/contracts";
import type { LookParams, LookResult } from "@finisher/core-types";
import { sandboxAgentDenyRead, sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { providerPermissions } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { openSessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { localFrameReader } from "../src/agent/builtin/tool-images.ts";
import { lookDedupe, mediaLookKind } from "../src/jobs/kinds/media.look.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { testEngine } from "./support/jobs.ts";
import type { AgentOrigin } from "../src/connections.ts";
import type { JobEngine } from "../src/jobs/api.ts";
import { jobHandlers } from "../src/jobs/rpc.ts";
import { framesHeld, HELD_FRAMES_KEEP_MS, heldFramesDir, heldFramesRoot, heldFramesRoots, sweepHeldFrames } from "../src/media/held-frames.ts";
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
  /**
   * One look's `onSucceeded`: a fresh job directory holding `out/look-0.png` (or, `rerun`, the
   * job `id` again with nothing left in `out/`, as after a crash past the move).
   */
  const finish = (owner: JobOwner, outDir?: string, o: { readonly host?: unknown; readonly rerun?: string } = {}): Promise<Exit.Exit<LookResult, FinError>> => {
    const id = o.rerun ?? `j${++n}`;
    mkdirSync(join(jobsRoot, id, "out"), { recursive: true });
    if (o.rerun === undefined) writeFileSync(join(jobsRoot, id, "out", "look-0.png"), `png ${id}`);
    const params = { timeline: "tl1", at: ["0"], outName: "look", projectId, branch: "main", rev: 1, planSamples: [], ...(outDir === undefined ? {} : { outDir }) };
    const frames = [{ at: "0", file: "look-0.png", width: 8, height: 8, plan: h, source: "original" }];
    const ctx = {
      job: { id, params, owner },
      ...(o.host === undefined ? {} : { host: o.host }),
      result: { frames, skipped: [], adapter: {}, stats: {} },
      extra: { planSamples: [{ at: "0", blake3: h }], rev: 1 },
      items: new Map(),
      rerun: o.rerun !== undefined,
      attempt: 1,
      open: () => fail(0),
    };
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

  test("an_agents_out_while_frames_are_sent_is_refused_if_they_are_withheld_by_the_move (review S1)", async () => {
    // The request was a person's principal from an agent's process while frames were sent: it
    // left `agentOut` in the host state; the owner withholds frames before the frames move.
    const w = world();
    const out = join(w.dir, "agent-picked");
    expect(error(await w.finish(PERSON, out, { host: { agentOut: true } }))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "framesWithheld" } });
    expect(existsSync(out)).toBe(false);
    // Still sent at the move: the folder is the agent's to use.
    w.setHeld(false);
    expect(value(await w.finish(PERSON, out, { host: { agentOut: true } })).frames[0]!.file).toBe(join(out, NAME));
    // A person's own look carries no mark: their folder stays theirs when withheld.
    w.setHeld(true);
    expect(value(await w.finish(PERSON, join(w.dir, "mine"), { host: { other: 1 } })).frames[0]!.file).toBe(join(w.dir, "mine", NAME));
  });

  test("a_rerun_after_a_crash_finds_frames_where_the_earlier_run_moved_them (review N5)", async () => {
    const w = world();
    // Moved to the held folder, then the server crashed; frames are sent when the job reruns.
    expect(value(await w.finish(AGENT)).frames[0]!.file).toBe(join(w.heldDir, NAME));
    w.setHeld(false);
    expect(value(await w.finish(AGENT, undefined, { rerun: "j1" })).frames[0]!.file).toBe(join(w.heldDir, NAME));
    expect(existsSync(w.shared)).toBe(true);
    expect(readdirSync(w.shared)).toEqual([]);
    // The other way (a world of its own: equal looks share a name): moved to the workspace while
    // sent, withheld at the rerun: found there, not moved.
    const v = world();
    v.setHeld(false);
    expect(value(await v.finish(AGENT)).frames[0]!.file).toBe(join(v.shared, NAME));
    v.setHeld(true);
    expect(value(await v.finish(AGENT, undefined, { rerun: "j1" })).frames[0]!.file).toBe(join(v.shared, NAME));
    expect(readdirSync(v.heldDir)).toEqual([]);
    // Nowhere at all: the job fails as before.
    rmSync(join(v.shared, NAME));
    expect(Exit.isFailure(await v.finish(AGENT, undefined, { rerun: "j1" }))).toBe(true);
  });

  test("an_agent_marked_look_never_shares_a_job_with_an_unmarked_one (re-check 1)", async () => {
    const base = { timeline: "tl1", at: ["0"], outName: "look", projectId: "P1", branch: "main", rev: 1, planSamples: [], outDir: "/x/frames" } as unknown as LookParams;
    // Unmarked keys are as before (no host, or another host state); the mark keys apart.
    expect(lookDedupe(base, undefined)).toBe(lookDedupe(base));
    expect(lookDedupe(base, { other: 1 })).toBe(lookDedupe(base));
    expect(lookDedupe(base, { agentOut: true })).not.toBe(lookDedupe(base));
    // Through the engine: one owner (a person's key, from an agent's process or not), dispatch paused.
    const t = await testEngine({ register: (r) => registerMediaKinds(r, { serverData: work, projects: { prepareMediaJob: () => fail(0), dirOf: () => undefined } }) });
    try {
      await Effect.runPromise(t.engine.pause({ all: true }));
      const person = await t.submit("media.look", base, { project: "P1" });
      const marked = await t.submit("media.look", base, { project: "P1", host: { agentOut: true } });
      const again = await t.submit("media.look", base, { project: "P1" });
      const markedAgain = await t.submit("media.look", base, { project: "P1", host: { agentOut: true } });
      expect(marked.id).not.toBe(person.id);
      expect(again.id).toBe(person.id);
      expect(markedAgain.id).toBe(marked.id);
    } finally {
      await t.close();
    }
  });

  test("a_held_folder_failure_names_no_path (re-check 2)", async () => {
    // Server data that cannot be resolved (gone): the job's error names neither it nor the held folder.
    const missing = join(work, "gone-sd");
    const dir = realpathSync(mkdtempSync(join(work, "proj-")));
    const jobsRoot = realpathSync(mkdtempSync(join(work, "jobs-")));
    mkdirSync(join(jobsRoot, "j1", "out"), { recursive: true });
    writeFileSync(join(jobsRoot, "j1", "out", "look-0.png"), "png");
    const k = mediaLookKind({ serverData: missing, jobsRoot, projects: { prepareMediaJob: () => fail(0), dirOf: () => dir }, framesHeld: () => true });
    const params = { timeline: "tl1", at: ["0"], outName: "look", projectId: "P1", branch: "main", rev: 1, planSamples: [] };
    const ctx = { job: { id: "j1", params, owner: AGENT }, result: { frames: [{ at: "0", file: "look-0.png", width: 8, height: 8, plan: h, source: "original" }], skipped: [], adapter: {}, stats: {} }, extra: { planSamples: [{ at: "0", blake3: h }], rev: 1 }, items: new Map(), rerun: false, attempt: 1, open: () => fail(0) };
    const err = error(await Effect.runPromiseExit(k.onSucceeded!(ctx as never) as Effect.Effect<LookResult, FinError>));
    expect(err).toMatchObject({ code: "JOB_FAILED", details: { reason: "heldFramesIo", cause: "ENOENT" } });
    expect(`${err.message} ${JSON.stringify(err.details)} ${err.fix ?? ""}`).not.toContain(work);
    // A folder in the way (not a folder): unsafe, no path either.
    const w = world();
    mkdirSync(heldFramesRoot(w.serverData), { recursive: true });
    writeFileSync(w.heldDir, "x");
    const unsafe = error(await w.finish(AGENT));
    expect(unsafe).toMatchObject({ code: "JOB_FAILED", details: { reason: "heldFramesUnsafe" } });
    expect(`${unsafe.message} ${JSON.stringify(unsafe.details)}`).not.toContain(work);
  });

  test("held_folders_are_made_owner_only_and_a_link_among_them_is_refused (review N2)", async () => {
    const w = world();
    value(await w.finish(PERSON));
    if (process.platform !== "win32") for (const d of [join(w.serverData, "media"), heldFramesRoot(w.serverData), w.heldDir]) expect(statSync(d).mode & 0o777, d).toBe(0o700);
    // Found looser (re-check 3): tightened to owner only.
    if (process.platform !== "win32") {
      const l = world("P3");
      mkdirSync(l.heldDir, { recursive: true });
      for (const d of [join(l.serverData, "media"), heldFramesRoot(l.serverData), l.heldDir]) chmodSync(d, 0o755);
      value(await l.finish(PERSON));
      for (const d of [join(l.serverData, "media"), heldFramesRoot(l.serverData), l.heldDir]) expect(statSync(d).mode & 0o777, d).toBe(0o700);
    }
    // A project folder swapped for a link elsewhere: nothing is written through it.
    const w2 = world("P2");
    const elsewhere = mkdtempSync(join(work, "elsewhere-"));
    mkdirSync(heldFramesRoot(w2.serverData), { recursive: true });
    symlinkSync(elsewhere, w2.heldDir, process.platform === "win32" ? "junction" : "dir");
    expect(error(await w2.finish(PERSON))).toMatchObject({ code: "JOB_FAILED", details: { reason: "heldFramesUnsafe" } });
    expect(readdirSync(elsewhere)).toEqual([]);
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

describe("the RPC: an agent's --out and an agent's answers", () => {
  const SESSION: AgentOrigin = { session: "01S0000000000000000000000A" };
  const NO_PEER = { unverified: "noPeer" } as AgentOrigin;
  /** Deps whose registry answers a sentinel: a request that gets past the refusal reaches it. */
  const deps = (held: boolean): LookDeps => ({
    framesHeld: () => held,
    engine: { submit: () => fail(0), wait: () => fail(0) },
    registry: { ensure: () => Effect.fail({ code: "PAST_THE_REFUSAL" } as unknown as FinError), resolveBranch: () => fail(0), snapshot: () => fail(0) },
  });
  const run = (d: LookDeps, owner: JobOwner, out: string | undefined, origin?: AgentOrigin, wait?: boolean) =>
    Effect.runPromiseExit(look(d, owner, { projectId: "P1", at: ["0"], ...(out === undefined ? {} : { out }), ...(wait === undefined ? {} : { wait }) }, () => origin));

  test("agent_or_mcp_principal_or_an_agent_process_is_refused_a_person_is_not", async () => {
    for (const [owner, origin] of [
      [AGENT, undefined],
      [MCP, undefined],
      [PERSON, SESSION],
    ] as const) {
      expect(error(await run(deps(true), owner, "/x/frames", origin))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "framesWithheld", dir: "/x/frames" } });
    }
    expect(error(await run(deps(true), PERSON, "/x/frames", SESSION)).details).toMatchObject({ session: SESSION.session });
    // A peer that could not be checked is told so (review N4).
    const unchecked = error(await run(deps(true), PERSON, "/x/frames", NO_PEER));
    expect(unchecked).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "framesWithheld", cause: "noPeer" } });
    expect(unchecked.message).toMatch(/could not be told apart from an agent's \(noPeer\)/);
    // A person at the server keeps --out; no --out is never refused; frames sent: as before.
    expect(error(await run(deps(true), PERSON, "/x/frames"))).toMatchObject({ code: "PAST_THE_REFUSAL" });
    expect(error(await run(deps(true), AGENT, undefined))).toMatchObject({ code: "PAST_THE_REFUSAL" });
    expect(error(await run(deps(false), AGENT, "/x/frames"))).toMatchObject({ code: "PAST_THE_REFUSAL" });
    const { framesHeld: _, ...unwired } = deps(true);
    expect(error(await run(unwired, AGENT, "/x/frames"))).toMatchObject({ code: "PAST_THE_REFUSAL" });
  });

  /** The generation of the head the fake registry reads. */
  const GEN = { incarnation: "i1", n: 0 };
  /** Deps over one timeline whose submit is recorded and whose job ends with `result`. */
  const submitting = (held: boolean, result: unknown) => {
    const submitted: unknown[] = [];
    const d: LookDeps = {
      framesHeld: () => held,
      heldRoots: ["/sd/media/held-frames", "/real/sd/media/held-frames"],
      engine: {
        submit: (_owner, spec) => (submitted.push(spec), Effect.succeed({ id: "j1" } as JobView)),
        wait: () => Effect.succeed([{ id: "j1", state: "succeeded", result } as unknown as JobView]),
      },
      registry: { ensure: () => Effect.void, resolveBranch: (_p, b) => Effect.succeed(b), snapshot: () => Effect.succeed({ rev: 1, project: { timelines: [{ id: "tl1" }] }, generation: GEN } as never) },
    };
    return { d, submitted };
  };

  test("an_agents_out_while_frames_are_sent_marks_its_job (review S1)", async () => {
    for (const [owner, origin, marked] of [
      [AGENT, undefined, true],
      [MCP, undefined, true],
      [PERSON, SESSION, true],
      [PERSON, NO_PEER, true],
      [PERSON, undefined, false],
    ] as const) {
      const { d, submitted } = submitting(false, {});
      value(await run(d, owner, "/x/frames", origin, false));
      // The head read is the job's host state too (#688, `head-host.ts`).
      expect(submitted, `${owner.kind} ${JSON.stringify(origin)}`).toEqual([expect.objectContaining({ host: marked ? { generation: GEN, agentOut: true } : { generation: GEN } })]);
    }
    // No --out: nothing to mark.
    const { d, submitted } = submitting(false, {});
    value(await run(d, AGENT, undefined, undefined, false));
    expect(submitted[0]).toMatchObject({ host: { generation: GEN } });
    expect((submitted[0] as { host?: object }).host).not.toHaveProperty("agentOut");
  });

  test("an_agents_answer_names_no_held_frame_a_persons_does (review S3)", async () => {
    const result = { frames: [{ at: "0", file: `/real/sd/media/held-frames/p1/${NAME}`, width: 8, height: 8, plan: h, source: "original" }, { at: "1", file: `/p/workspace/shared/look/${NAME}`, width: 8, height: 8, plan: h, source: "original" }], skipped: [] };
    // Decided by the path, not by the setting now.
    for (const held of [true, false]) {
      const { d } = submitting(held, result);
      for (const [owner, origin] of [
        [AGENT, undefined],
        [PERSON, SESSION],
      ] as const) {
        const stills = (value(await run(d, owner, undefined, origin)) as { stills: Array<{ path: string }> }).stills;
        expect(stills.map((x) => x.path)).toEqual(["", `/p/workspace/shared/look/${NAME}`]);
      }
      const mine = (value(await run(d, PERSON, undefined)) as { stills: Array<{ path: string }> }).stills;
      expect(mine.map((x) => x.path)).toEqual([`/real/sd/media/held-frames/p1/${NAME}`, `/p/workspace/shared/look/${NAME}`]);
    }
  });

  test("jobs_views_of_a_look_name_no_held_frame_for_an_agent (review S3)", async () => {
    const roots = heldFramesRoots(realpathSync(mkdtempSync(join(work, "sd-"))));
    const file = join(roots[0]!, "p1", NAME);
    const view = { id: "j1", kind: "media.look", state: "succeeded", owner: { kind: "local", id: "local" }, result: { frames: [{ file, at: "0" }, { file: "/p/x.png", at: "1" }] } } as unknown as JobView;
    const other = { ...view, id: "j2", kind: "media.thumbs", result: { frames: [{ file }] } } as unknown as JobView;
    const engine = {
      get: (id: string) => Effect.succeed(id === "j1" ? view : other),
      list: () => ({ jobs: [view, other] }),
      wait: () => Effect.succeed([view]),
      kinds: { kind: () => undefined },
    } as unknown as JobEngine;
    const handlers = jobHandlers({ engine, guard: (_t, e) => e, heldRoots: roots }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
    const person: Principal = { kind: "local", id: "local", scopes: ["jobs.read", "jobs.control", "jobs.submit"], projects: "*", branches: "*", human: false };
    const agentP: Principal = { ...person, kind: "agent", id: "01S0000000000000000000000A" };
    const as = (principal: Principal, origin?: AgentOrigin) => ({ client: { id: 1 }, headers: {}, guard: {}, principal, ...(origin === undefined ? {} : { origin: () => origin }) });
    const files = (v: unknown) => ((v as JobView).result as { frames: Array<{ file: string }> }).frames.map((f) => f.file);
    for (const [o, hidden] of [
      [as(agentP), true],
      [as(person, SESSION), true],
      [as(person), false],
    ] as const) {
      const want = hidden ? ["", "/p/x.png"] : [file, "/p/x.png"];
      expect(files(await Effect.runPromise(handlers["jobs.get"]!({ job: "j1" }, o)))).toEqual(want);
      const listed = (await Effect.runPromise(handlers["jobs.list"]!({}, o))) as { jobs: JobView[] };
      expect(files(listed.jobs[0])).toEqual(want);
      // Another kind's result is never touched.
      expect(files(listed.jobs[1])).toEqual([file]);
      const waited = (await Effect.runPromise(handlers["jobs.wait"]!({ ids: ["j1"] }, o))) as { jobs: JobView[] };
      expect(files(waited.jobs[0])).toEqual(want);
    }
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
