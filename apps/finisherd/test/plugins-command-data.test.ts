// A plugin command's `data` as an agent sees it (8J Task 3, Decision 5; spec fc §6.3 M2, M3):
// path-scrubbed for `agent` and `mcp` callers and for any caller from an agent's process (a chain
// `origin`), on `plugin.command.run`'s answer and on every job view (`jobs.get`, `wait`, `list`,
// `watch`, `pause`, `resume`); spilled above the 16 KiB inline limit to the session's workspace
// (`{spilled: {file, bytes}}`), `{truncated: true, bytes}` with no session or a full workspace;
// a person's `data` as the plugin sent it; the 1 MiB limit unchanged for everyone.
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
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
import { stripRoots } from "../src/plugins/scrub.ts";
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
        // After any separator, an unseen character too, one part, drive-relative, spaces and all.
        "a;/srv/x",
        "{/srv/x}",
        "</srv/x>",
        "a|/srv/x",
        "a→/srv/x",
        "a\u200b/srv/x",
        "/srv",
        "C:secret\\x",
        "/srv/My Project/cut.mov",
        `${sd}/My Dir/cut.mov`,
        "a/b ./c ~/d 10:30",
      ],
      n: 3,
      ok: true,
      none: null,
    };
    expect(scrubData(data, scrub)).toEqual({
      // Relative to the project, the rest kept as written: the native separator (#228).
      "<path>": ["<path>", "<path>", "see <path> now", join("media", "a.mov"), "media/b.mov", "<path>", "<path>", "<path>", "<path>", "https://example.com/a/b", "plain words", "a;<path>", "{<path>}", "<<path>>", "a|<path>", "a→<path>", "a <path>", "<path>", "<path>", "<path>", "<path>", "a/b ./c ~/d 10:30"],
      n: 3,
      ok: true,
      none: null,
    });
  });

  test("the data scrub is stricter than stripRoots (what it replaced): a path after `;` or `|`, one part, spaces", () => {
    const text = "x;/srv/a | /srv | /srv/My Project/cut.mov";
    expect(stripRoots(text, [])).toBe("x;/srv/a | /srv | <path> Project/cut.mov");
    expect(dataScrubber([])(text)).toBe("x;<path> | <path> | <path>");
  });

  test("data_control_and_bidi_become_spaces: in string values only; keys, numbers and structure untouched", () => {
    const scrub = dataScrubber([]);
    const data = { "k\u202ey": ["a\u0007b\u202ec\u2066d\u2028e\u0085f", 1.5, [false, { z: "\u200fz" }]] };
    expect(scrubData(data, scrub)).toEqual({ "k\u202ey": ["a b c d e f", 1.5, [false, { z: " z" }]] });
    // Zero-width and other format characters (`\p{Cf}`), the tag characters, U+E0000.
    const unseen = "a\u200bd\u2060e\u2064f\ufeffg\u{E0001}h\u{E0041}i\u{E007F}j\u{E0000}k\u00adl";
    expect(scrubData(unseen, scrub)).toBe("a d e f g h i j k l");
    // ZWJ (U+200D) and ZWNJ (U+200C) stay: joined emoji and Persian or Indic words need them.
    const joined = "\u{1F469}\u200d\u{1F4BB} \u0645\u06cc\u200c\u062e\u0648\u0627\u0647\u0645";
    expect(scrubData(joined, scrub)).toBe(joined);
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

  test("spills_never_crowd_out_the_agent: plugin-data/ keeps a quarter of the limit, the oldest spills removed first", async () => {
    const f = folders();
    const max = 400 * 1024;
    const d = depsOf(f, { workspaceMax: max });
    const row = (n: number) => ({ n, rows: Array.from({ length: 700 }, (_, i) => `row ${i} ${"y".repeat(20)}`) });
    const files: string[] = [];
    for (let n = 0; n < 12; n++) {
      const shown = (await shownFor(d, true, row(n), SID, `look-${n}`)) as { spilled: { file: string } };
      expect(shown.spilled.file).toBe(`${PLUGIN_DATA_DIR}/look-${n}.json`);
      files.push(shown.spilled.file);
    }
    const left = readdirSync(join(f.workspace, PLUGIN_DATA_DIR));
    const held = left.reduce((n, name) => n + statSync(join(f.workspace, PLUGIN_DATA_DIR, name)).size, 0);
    expect(held).toBeLessThanOrEqual(max / 4);
    // The newest is kept, the oldest went.
    expect(left).toContain("look-11.json");
    expect(left).not.toContain("look-0.json");
    // The agent's own file, as large as three quarters allow less a little, still fits.
    const own = await workspaceTool("workspace_write", { path: "notes.txt", content: "z".repeat(max * 0.75 - 1024) }, f.workspace, { workspaceMax: max });
    expect(own).toMatchObject({ ok: true });
  });

  test("spill_file_not_writable_by_session: read-only, and the workspace tools refuse plugin-data/", async () => {
    const f = folders();
    const shown = (await shownFor(depsOf(f), true, big(f))) as { spilled: { file: string } };
    if (process.platform !== "win32") expect(statSync(join(f.workspace, shown.spilled.file)).mode & 0o222).toBe(0);
    for (const mode of ["overwrite", "append"]) {
      await expect(workspaceTool("workspace_write", { path: shown.spilled.file, content: "{}", mode }, f.workspace)).rejects.toMatchObject({ code: "PATH_NOT_ALLOWED" });
    }
    await expect(workspaceTool("workspace_write", { path: `${PLUGIN_DATA_DIR}/new.json`, content: "{}" }, f.workspace)).rejects.toMatchObject({
      code: "PATH_NOT_ALLOWED",
      details: { reason: "hostWritten" },
      fix: expect.stringContaining("workspace_read"),
    });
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
    expect(value(await r.run("look", { op: "command", out }))).toEqual({ outcome: "data", data: { key: "<path>", media: join("media", "a.mov") } });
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
    const got = resultOf(await run(viewHandlers(r)["jobs.get"]!({ job: job.id }, as(agentP)))) as { kind: string; spilled: { file: string; bytes: number } };
    // Marked as the run's answer is: `kind` kept, the handle beside it.
    expect(got.kind).toBe("data");
    expect(got.spilled.file).toBe(`plugin-data/look-${job.id.toLowerCase()}.json`);
    expect(JSON.parse(readFileSync(join(sessionWorkspace(r.project, SID), got.spilled.file), "utf8"))).toEqual((job.result as { value: unknown }).value);
  });

  test("a view reuses the run's spill: one file, and ten jobs.get write it never again", async () => {
    const r = await probe();
    r.as(agentP);
    const ran = value(await r.run("look", { op: "command", big: 64 * 1024 })) as { spilled: { file: string; bytes: number } };
    const job = r.engine.list({ kind: "plugin.command" }).jobs[0]!;
    const dir = join(sessionWorkspace(r.project, SID), PLUGIN_DATA_DIR);
    const file = join(sessionWorkspace(r.project, SID), ran.spilled.file);
    const first = statSync(file);
    const h = viewHandlers(r);
    for (let i = 0; i < 10; i++) {
      const got = resultOf(await run(h["jobs.get"]!({ job: job.id }, as(agentP)))) as { spilled: { file: string; bytes: number } };
      expect(got.spilled).toEqual(ran.spilled);
    }
    const after = statSync(file);
    expect([after.ino, after.mtimeMs]).toEqual([first.ino, first.mtimeMs]);
    expect(readdirSync(dir)).toEqual([ran.spilled.file.slice(PLUGIN_DATA_DIR.length + 1)]);
  });

  test("an other plugin result spilled in a view is marked by its kind", async () => {
    const f = folders();
    const big = { rows: Array.from({ length: 800 }, (_, i) => `row ${i} ${"y".repeat(20)}`) };
    const view = { id: "j1", kind: "plugin.analyze", kindVersion: 1, family: "plugin", params: {}, owner: { kind: "agent", id: SID }, via: { plugin: "@test/probe@1.0.0" }, project: "P1", priority: "interactive", state: "succeeded", attempts: 1, maxAttempts: 1, warm: true, createdAt: 0, result: big } as unknown as JobView;
    const engine = { get: () => Effect.succeed(view), kinds: { kind: () => undefined } } as unknown as JobEngine;
    const h = jobHandlers({ engine, guard: (_t, e) => e, commandData: depsOf(f) }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<JobView, FinError>>;
    expect((await run(h["jobs.get"]!({ job: "j1" }, as(agentP)))).result).toEqual({ kind: "spilled", spilled: { file: `${PLUGIN_DATA_DIR}/plugin-analyze-j1.json`, bytes: expect.any(Number) } });
    expect((await run(h["jobs.get"]!({ job: "j1" }, as(mcpP)))).result).toEqual({ kind: "truncated", truncated: true, bytes: expect.any(Number) });
  });

  test("an idemKey replay of a finished job is shown as any view is", async () => {
    const raw = { kind: "data", value: { key: "/srv/fin-sd/auth/local.key" } };
    const view = { id: "j1", kind: "plugin.command", kindVersion: 1, family: "plugin", params: { command: "look" }, owner: { kind: "agent", id: SID }, via: { plugin: "@test/probe@1.0.0" }, project: "P1", priority: "interactive", state: "succeeded", attempts: 1, maxAttempts: 1, warm: true, createdAt: 0, result: raw } as unknown as JobView;
    const engine = { submit: () => Effect.succeed(view), kinds: { kind: () => ({ rpc: true }) } } as unknown as JobEngine;
    const h = jobHandlers({ engine, guard: (_t, e) => e, commandData: { rootsOf: () => ["/srv/fin-sd"] } }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<JobView, FinError>>;
    const req = { kind: "plugin.command", params: {}, idemKey: "k1" };
    expect((await run(h["jobs.submit"]!(req, as(agentP)))).result).toEqual({ kind: "data", value: { key: "<path>" } });
    expect((await run(h["jobs.submit"]!(req, as(person)))).result).toEqual(raw);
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
    const view = { id: "j1", kind: "plugin.command", kindVersion: 1, family: "plugin", params: { command: "look" }, owner: { kind: "agent", id: SID }, via: { plugin: "@test/probe@1.0.0" }, project: "P1", priority: "interactive", state: "succeeded", attempts: 1, maxAttempts: 1, warm: true, createdAt: 0, result: raw } as unknown as JobView;
    const engine = { get: () => Effect.succeed(view), pause: () => Effect.void, resume: () => Effect.void, pausedAll: false, kinds: { kind: () => undefined } } as unknown as JobEngine;
    const h = jobHandlers({ engine, guard: (_t, e) => e, commandData: { rootsOf: () => ["/srv/fin-sd"] } }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<{ jobs: JobView[] }, FinError>>;
    for (const tag of ["jobs.pause", "jobs.resume"]) {
      expect((await run(h[tag]!({ job: "j1" }, as(agentP)))).jobs[0]!.result, tag).toEqual({ kind: "data", value: { key: "<path>" } });
      expect((await run(h[tag]!({ job: "j1" }, as(person)))).jobs[0]!.result, tag).toEqual(raw);
    }
  });

  test("a running plugin job's progress phase, as an agent views it: scrubbed (M2); a person's unchanged", async () => {
    const progress = { done: 1, total: 2, unit: "items", updatedAt: 0, phase: "reading /srv/fin-sd/jobs/j1/in" };
    const view = { id: "j1", kind: "plugin.file", kindVersion: 1, family: "plugin", params: { command: "srt" }, owner: { kind: "agent", id: SID }, via: { plugin: "@test/probe@1.0.0" }, project: "P1", priority: "interactive", state: "running", attempts: 1, maxAttempts: 1, warm: false, createdAt: 0, progress } as unknown as JobView;
    const engine = { get: () => Effect.succeed(view), kinds: { kind: () => undefined } } as unknown as JobEngine;
    const h = jobHandlers({ engine, guard: (_t, e) => e, commandData: { rootsOf: () => ["/srv/fin-sd"] } }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<JobView, FinError>>;
    expect((await run(h["jobs.get"]!({ job: "j1" }, as(agentP)))).progress).toEqual({ ...progress, phase: "reading <path>" });
    expect((await run(h["jobs.get"]!({ job: "j1" }, as(person)))).progress).toEqual(progress);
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
