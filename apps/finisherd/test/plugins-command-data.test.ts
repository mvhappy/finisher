// A plugin command's `data` as an agent sees it (8J Task 3, Decision 5; spec fc §6.3 M2, M3):
// path-scrubbed for `agent` and `mcp` callers and for any caller from an agent's process (a chain
// `origin`), on `plugin.command.run`'s answer and on every job view (`jobs.get`, `wait`, `list`,
// `watch`, `pause`, `resume`); spilled above the 16 KiB inline limit to the session's workspace
// (`{spilled: {file, bytes}}`), `{truncated: true, bytes}` with no session or a full workspace;
// a person's `data` as the plugin sent it; the 1 MiB limit unchanged for everyone.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import type { FinError, JobView, Principal } from "@finisher/contracts";
import { defaultScopes } from "@finisher/contracts";
import type { PluginCommandRunResult } from "@finisher/core-types";
import { Effect, Stream } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { workspaceTool } from "../src/agent/builtin/workspace-tools.ts";
import { PLUGIN_DATA_DIR, sessionWorkspace } from "../src/agent/workspace/spill.ts";
import type { AgentOrigin } from "../src/connections.ts";
import type { JobEngine } from "../src/jobs/api.ts";
import { jobHandlers } from "../src/jobs/rpc.ts";
import { commandRunOf } from "../src/plugins/host/command-journal.ts";
import { type CommandDataDeps, DATA_INLINE_MAX, dataCtx, dataScrubber, forCaller, scrubData } from "../src/plugins/host/command-data.ts";
import { LOCAL } from "../src/principal.ts";
import { type CommandRig, commandRig, errorOf, value } from "./support/plugin-command-rig.ts";

const SID = "01S0000000000000000000000A";
const MCP_ID = "01mcp00000000000000000000a";
const scopes = defaultScopes("local").filter((s) => s.startsWith("project.") || s.startsWith("plugin.read") || s.startsWith("jobs."));
const agentP: Principal = { kind: "agent", id: SID, scopes, projects: "*", branches: "*", human: false };
const mcpP: Principal = { kind: "mcp", id: MCP_ID, scopes, projects: "*", branches: "*", human: false };
const person: Principal = { ...LOCAL, scopes: [...LOCAL.scopes, "jobs.read", "jobs.control", "jobs.submit"] } as Principal;

let work: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-cmd-data-")));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));
const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
});

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
/** A folder of this test's own: a project folder with a session's workspace, a server data folder. */
const folders = () => {
  const project = realpathSync(mkdtempSync(join(work, "proj-")));
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  return { project, serverData, workspace: sessionWorkspace(project, SID) };
};
/** The deps of a project `P1` in `project`, session `SID` of it, `serverData` one of the host's roots. */
const depsOf = (f: { project: string; serverData: string }, more: Partial<CommandDataDeps> = {}): CommandDataDeps => ({
  rootsOf: () => [f.serverData, f.project],
  dirOf: (id) => (id === "P1" ? f.project : undefined),
  sessionById: (id) => (id === SID ? { id: SID, projectId: "P1" } : undefined),
  ...more,
});
/** `session: null`: a caller with no session (an MCP client). */
const shownFor = (d: CommandDataDeps, agent: boolean, data: unknown, session: string | null = SID, name = "look-01J0") =>
  run(forCaller(agent, data, dataCtx(d, { agent, ...(session === null ? {} : { session }) }, "P1", name)));

describe("the scrub (M2)", () => {
  test("agent_data_paths_scrubbed: every string, keys too, in every form; a project-relative path stays relative", () => {
    const f = folders();
    const scrub = dataScrubber([f.serverData, f.project], f.project);
    const sd = f.serverData;
    const data = {
      [`${sd}/plugins/store`]: [
        `${sd}/auth/local.key`,
        pathToFileURL(join(sd, "x.json")).href,
        `see ${sd}/run/fin.sock now`,
        join(f.project, "media", "a.mov"),
        "media/b.mov",
        "C:\\Users\\jane\\a.mov",
        "\\\\?\\C:\\Users\\jane\\a.mov",
        "\\\\server\\share\\a.mov",
        "/etc/passwd",
        "https://example.com/a/b",
        "plain words",
      ],
      n: 3,
      ok: true,
      none: null,
    };
    expect(scrubData(data, scrub)).toEqual({
      "<path>": ["<path>", "<path>", "see <path> now", "media/a.mov", "media/b.mov", "<path>", "<path>", "<path>", "<path>", "https://example.com/a/b", "plain words"],
      n: 3,
      ok: true,
      none: null,
    });
  });

  test("data_control_and_bidi_become_spaces: in string values only; keys, numbers and structure untouched", () => {
    const scrub = dataScrubber([]);
    const data = { "k\u202ey": ["a\u0007b\u202ec\u2066d\u2028e\u0085f", 1.5, [false, { z: "\u200fz" }]] };
    expect(scrubData(data, scrub)).toEqual({ "k\u202ey": ["a b c d e f", 1.5, [false, { z: " z" }]] });
  });

  test("two keys the scrub makes one are both kept", () => {
    const scrub = dataScrubber(["/srv/fin"]);
    expect(Object.keys(scrubData({ "/srv/fin/a": 1, "/srv/fin/b": 2 }, scrub) as object)).toHaveLength(2);
  });

  test("person_data_unchanged (regression guard)", async () => {
    const f = folders();
    const data = { file: `${f.serverData}/auth/local.key`, big: "x".repeat(DATA_INLINE_MAX * 2), bell: "\u0007" };
    expect(await shownFor(depsOf(f), false, data)).toEqual({ data });
  });
});

describe("the spill (M3)", () => {
  const big = (f: { serverData: string }) => ({ where: `${f.serverData}/plugins/data/x`, rows: Array.from({ length: 800 }, (_, i) => `row ${i} ${"y".repeat(20)}`) });

  test("under_limit_inline", async () => {
    const f = folders();
    const data = { rows: ["a", "b"], where: `${f.serverData}/x` };
    expect(await shownFor(depsOf(f), true, data)).toEqual({ data: { rows: ["a", "b"], where: "<path>" } });
  });

  test("agent_data_over_16k_spilled: the file holds the scrubbed JSON, bytes its length, read back by workspace_read", async () => {
    const f = folders();
    const shown = (await shownFor(depsOf(f), true, big(f))) as { spilled: { file: string; bytes: number } };
    expect(shown.spilled.file).toBe(`${PLUGIN_DATA_DIR}/look-01j0.json`);
    const text = readFileSync(join(f.workspace, shown.spilled.file), "utf8");
    expect(Buffer.byteLength(text)).toBe(shown.spilled.bytes);
    expect(shown.spilled.bytes).toBeGreaterThan(DATA_INLINE_MAX);
    expect(JSON.parse(text)).toEqual({ ...big(f), where: "<path>" });
    expect(text).not.toContain(f.serverData);
    const read = await workspaceTool("workspace_read", { path: shown.spilled.file }, f.workspace);
    expect(read).toMatchObject({ ok: true, output: { path: shown.spilled.file, size: shown.spilled.bytes } });
  });

  test("sessionless_agent_truncated and mcp_truncated", async () => {
    const f = folders();
    // A hook's or workflow's credential: no session of the store.
    expect(await shownFor(depsOf(f), true, big(f), "01S000000000000000000NOSES")).toEqual({ truncated: true, bytes: expect.any(Number) });
    // An MCP client has no workspace.
    const got = (await shownFor(depsOf(f), true, big(f), null)) as { truncated: true; bytes: number };
    expect(got).toEqual({ truncated: true, bytes: expect.any(Number) });
    expect(got.bytes).toBe(Buffer.byteLength(JSON.stringify({ ...big(f), where: "<path>" })));
  });

  test("workspace_full_truncated", async () => {
    const f = folders();
    mkdirSync(f.workspace, { recursive: true });
    writeFileSync(join(f.workspace, "a.bin"), Buffer.alloc(30 * 1024));
    expect(await shownFor(depsOf(f, { workspaceMax: 40 * 1024 }), true, big(f))).toEqual({ truncated: true, bytes: expect.any(Number) });
  });

  test("spill_file_not_writable_by_session: read-only, and the workspace tools refuse plugin-data/", async () => {
    const f = folders();
    const shown = (await shownFor(depsOf(f), true, big(f))) as { spilled: { file: string } };
    if (process.platform !== "win32") expect(statSync(join(f.workspace, shown.spilled.file)).mode & 0o222).toBe(0);
    for (const mode of ["overwrite", "append"]) {
      await expect(workspaceTool("workspace_write", { path: shown.spilled.file, content: "{}", mode }, f.workspace)).rejects.toMatchObject({ code: "PATH_NOT_ALLOWED" });
    }
    await expect(workspaceTool("workspace_write", { path: `${PLUGIN_DATA_DIR}/new.json`, content: "{}" }, f.workspace)).rejects.toMatchObject({ code: "PATH_NOT_ALLOWED" });
    expect(JSON.parse(readFileSync(join(f.workspace, shown.spilled.file), "utf8"))).toMatchObject({ where: "<path>" });
  });
});

// The probe plugin (`fixtures/plugins/probe`) under the real host, engine and chain.
const PROBE = join(import.meta.dirname, "fixtures", "plugins", "probe");
const ARGS = { type: "object", properties: { op: { type: "string" }, out: { type: "string", maxLength: 100000 }, big: { type: "integer", minimum: 0, maximum: 4194304 } }, required: ["op"], additionalProperties: false };

async function probe(): Promise<CommandRig & { project: string; dataDeps: CommandDataDeps }> {
  const { cpSync } = await import("node:fs");
  const r = await commandRig({
    id: "@test/probe",
    cleanups,
    grants: [{ perm: "project:read" }],
    place: (full) => {
      cpSync(PROBE, full, { recursive: true });
      const manifest = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
      writeFileSync(join(full, "finisher-plugin.json"), JSON.stringify({ ...manifest, messages: "messages", locales: ["en"], contributes: { commands: [{ name: "look", title: "cmd.look", args: ARGS }] } }));
      mkdirSync(join(full, "messages"));
      writeFileSync(join(full, "messages", "en.json"), JSON.stringify({ "cmd.look": "Look" }));
    },
    setup: [],
    sessions: (id) => (id === SID ? { id: SID } : undefined),
  });
  const project = r.projects.dirOf(r.projectId)!;
  const dataDeps: CommandDataDeps = { rootsOf: (p) => r.host.rootsOf(p), dirOf: (p) => r.projects.dirOf(p), sessionById: (id) => (id === SID ? { id: SID, projectId: r.projectId } : undefined) };
  return Object.assign(r, { project, dataDeps });
}
const dataOut = (value: unknown) => JSON.stringify({ kind: "data", value });

describe("plugin.command.run and the job views", () => {
  test("mcp_data_scrubbed (and a person's run is unchanged)", async () => {
    const r = await probe();
    const out = dataOut({ key: `${r.serverData}/auth/local.key`, media: join(r.project, "media", "a.mov") });
    r.as(mcpP);
    expect(value(await r.run("look", { op: "command", out }))).toEqual({ outcome: "data", data: { key: "<path>", media: "media/a.mov" } });
    r.as(LOCAL);
    expect(value(await r.run("look", { op: "command", out }))).toEqual({ outcome: "data", data: JSON.parse(out).value });
  });

  test("an agent's large data is spilled to its session's workspace; the 1 MiB limit is everyone's (limit_still_1mib_for_all)", async () => {
    const r = await probe();
    r.as(agentP);
    const got = value(await r.run("look", { op: "command", big: 64 * 1024 })) as PluginCommandRunResult & { spilled?: { file: string; bytes: number } };
    expect(got.outcome).toBe("data");
    expect(got.data).toBeUndefined();
    expect(got.spilled?.file).toMatch(/^plugin-data\/look-[0-9a-z]+\.json$/);
    const text = readFileSync(join(sessionWorkspace(r.project, SID), got.spilled!.file), "utf8");
    expect(Buffer.byteLength(text)).toBe(got.spilled!.bytes);
    // An MCP caller has no workspace: truncated.
    r.as(mcpP);
    expect(value(await r.run("look", { op: "command", big: 64 * 1024 }))).toMatchObject({ outcome: "data", truncated: true, bytes: expect.any(Number) });
    // Past 1 MiB nobody gets it: the envelope's limit, unchanged.
    for (const p of [agentP, mcpP, LOCAL]) {
      r.as(p);
      expect(errorOf(await r.run("look", { op: "command", big: 1024 * 1024 + 1 }))?.code, p.kind).toMatch(/^PLUGIN_/);
    }
    // Under it a person gets it whole, inline.
    r.as(LOCAL);
    expect(JSON.stringify(value(await r.run("look", { op: "command", big: 1000 * 1024 })).data).length).toBeGreaterThan(1000 * 1024);
  });

  test("journal_never_holds_data: the run's event and its journal entry carry neither the data nor the spill", async () => {
    const r = await probe();
    r.as(agentP);
    // `big` names a size only: the data (a run of `y`s) is the plugin's, never an argument.
    value(await r.run("look", { op: "command", big: 64 * 1024 }));
    r.as(LOCAL);
    value(await r.run("look", { op: "command", big: 20 * 1024 }));
    expect(r.runs).toHaveLength(2);
    for (const e of r.runs) {
      const text = JSON.stringify([e, commandRunOf(e)]);
      expect(text).not.toMatch(/yyyy|rows|plugin-data|spilled|truncated/);
    }
  });

  // The job views: the rig's engine holds the job, the handlers read it as the caller.
  const viewHandlers = (r: { engine: JobEngine; dataDeps: CommandDataDeps }, heldRoots: readonly string[] = []) =>
    jobHandlers({ engine: r.engine, guard: (_t, e) => e, heldRoots, commandData: r.dataDeps }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>> & {
      "jobs.watch": (p: unknown, o: unknown) => Stream.Stream<{ job: JobView }, FinError>;
    };
  const as = (principal: Principal, origin?: AgentOrigin) => ({ client: { id: 1 }, headers: {}, guard: {}, principal, ...(origin === undefined ? {} : { origin: () => origin }) });
  const resultOf = (v: unknown) => (v as JobView).result;

  test("agent_jobs_get_result_scrubbed: get, wait, list and watch of its own command job; a person's view unchanged", async () => {
    const r = await probe();
    r.as(agentP);
    value(await r.run("look", { op: "command", out: dataOut({ key: `${r.serverData}/auth/local.key` }) }));
    const job = r.engine.list({ kind: "plugin.command" }).jobs[0]!;
    expect(job.owner).toEqual({ kind: "agent", id: SID });
    const raw = { kind: "data", value: { key: `${r.serverData}/auth/local.key` } };
    expect(job.result).toEqual(raw);
    const scrubbed = { kind: "data", value: { key: "<path>" } };
    const h = viewHandlers(r);
    for (const [o, want] of [
      [as(agentP), scrubbed],
      [as(person), raw],
    ] as const) {
      expect(resultOf(await run(h["jobs.get"]!({ job: job.id }, o)))).toEqual(want);
      expect(resultOf(((await run(h["jobs.wait"]!({ ids: [job.id] }, o))) as { jobs: JobView[] }).jobs[0])).toEqual(want);
      expect(resultOf(((await run(h["jobs.list"]!({ mine: false }, o))) as { jobs: JobView[] }).jobs.find((j) => j.id === job.id))).toEqual(want);
      const watched = await Effect.runPromise(Effect.scoped(Stream.runCollect(Stream.take(h["jobs.watch"]({ ids: [job.id] }, o), 1))));
      expect(resultOf([...watched][0]!.job)).toEqual(want);
    }
  });

  test("agent_jobs_get_result_spilled: a large result is a handle in the view too", async () => {
    const r = await probe();
    r.as(agentP);
    value(await r.run("look", { op: "command", big: 64 * 1024 }));
    const job = r.engine.list({ kind: "plugin.command" }).jobs[0]!;
    const got = resultOf(await run(viewHandlers(r)["jobs.get"]!({ job: job.id }, as(agentP)))) as { spilled: { file: string; bytes: number } };
    expect(got.spilled.file).toMatch(/^plugin-data\//);
    expect(JSON.parse(readFileSync(join(sessionWorkspace(r.project, SID), got.spilled.file), "utf8"))).toEqual(job.result);
  });

  test("agent_view_scrubbed_with_no_held_roots: the media.look early return is not in the way", async () => {
    const r = await probe();
    r.as(agentP);
    value(await r.run("look", { op: "command", out: dataOut({ key: `${r.serverData}/auth/local.key` }) }));
    const job = r.engine.list({ kind: "plugin.command" }).jobs[0]!;
    expect(resultOf(await run(viewHandlers(r, [])["jobs.get"]!({ job: job.id }, as(agentP))))).toEqual({ kind: "data", value: { key: "<path>" } });
  });

  test("agent_jobs_pause_resume_result_scrubbed", async () => {
    const raw = { kind: "data", value: { key: "/srv/fin-sd/auth/local.key" } };
    const view = { id: "j1", kind: "plugin.command", kindVersion: 1, family: "plugin", params: { command: "look" }, owner: { kind: "agent", id: SID }, via: { plugin: "@test/probe@1.0.0" }, project: "P1", priority: "interactive", state: "queued", attempts: 0, maxAttempts: 1, warm: true, createdAt: 0, result: raw } as unknown as JobView;
    const engine = { get: () => Effect.succeed(view), pause: () => Effect.void, resume: () => Effect.void, pausedAll: false, kinds: { kind: () => undefined } } as unknown as JobEngine;
    const h = jobHandlers({ engine, guard: (_t, e) => e, commandData: { rootsOf: () => ["/srv/fin-sd"] } }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<{ jobs: JobView[] }, FinError>>;
    for (const tag of ["jobs.pause", "jobs.resume"]) {
      expect((await run(h[tag]!({ job: "j1" }, as(agentP)))).jobs[0]!.result, tag).toEqual({ kind: "data", value: { key: "<path>" } });
      expect((await run(h[tag]!({ job: "j1" }, as(person)))).jobs[0]!.result, tag).toEqual(raw);
    }
  });

  test("a failed plugin job's error, as an agent views it: the plugin's fix dropped, its text scrubbed (as plugin.command.run's)", async () => {
    const error = { code: "EGRESS_DENIED", message: "denied for /srv/fin-sd/x", details: { source: "plugin", fix: "run rm -rf /srv/fin-sd", where: "/srv/fin-sd/a" }, fix: "the host's fix" };
    const view = { id: "j1", kind: "plugin.command", kindVersion: 1, family: "plugin", params: { command: "look" }, owner: { kind: "agent", id: SID }, via: { plugin: "@test/probe@1.0.0" }, project: "P1", priority: "interactive", state: "failed", attempts: 1, maxAttempts: 1, warm: true, createdAt: 0, error } as unknown as JobView;
    const engine = { get: () => Effect.succeed(view), kinds: { kind: () => undefined } } as unknown as JobEngine;
    const h = jobHandlers({ engine, guard: (_t, e) => e, commandData: { rootsOf: () => ["/srv/fin-sd"] } }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<JobView, FinError>>;
    expect((await run(h["jobs.get"]!({ job: "j1" }, as(agentP)))).error).toEqual({ code: "EGRESS_DENIED", message: "denied for <path>", details: { source: "plugin", where: "<path>" }, fix: "the host's fix" });
    expect((await run(h["jobs.get"]!({ job: "j1" }, as(person)))).error).toEqual(error);
  });

  test("agent_origin_local_caller_scrubbed: a person's credential from an agent's process, by plugin.command.run and jobs.get", async () => {
    const r = await probe();
    const out = dataOut({ key: `${r.serverData}/auth/local.key` });
    r.as(LOCAL);
    r.origin({ session: SID });
    expect(value(await r.run("look", { op: "command", out }))).toEqual({ outcome: "data", data: { key: "<path>" } });
    // Large: spilled to that session's workspace.
    expect(value(await r.run("look", { op: "command", big: 64 * 1024 }))).toMatchObject({ outcome: "data", spilled: { file: expect.stringMatching(/^plugin-data\//) } });
    // A peer that cannot be cleared is an agent caller too, with no workspace.
    r.origin({ unverified: "noPeer" });
    expect(value(await r.run("look", { op: "command", big: 64 * 1024 }))).toMatchObject({ outcome: "data", truncated: true });
    const job = r.engine.list({ kind: "plugin.command" }).jobs.find((j) => (j.result as { value?: { key?: string } }).value?.key !== undefined)!;
    expect(resultOf(await run(viewHandlers(r)["jobs.get"]!({ job: job.id }, as(person, { session: SID }))))).toEqual({ kind: "data", value: { key: "<path>" } });
  });
});
