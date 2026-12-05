// File commands over RPC (8L Task 7, Decisions 1 and 4): `plugin.file.list` and `plugin.file.run`
// through a whole server in this process (`server.ts`'s `serve`: the real `HandlersLive`, plugin
// host, job engine, chain and project registry), the test-only probe (`fixtures/plugins/probe`)
// installed and enabled by writing its rows into the running server's `control.db`, now through
// real manifest validation (`fileCommands` is consumable). Then the handlers alone, with a
// paired device's platform, for what a phone or web client sees.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError, Principal } from "@finisher/contracts";
import type { PluginCommandList, PluginFileList, PluginFileRunResult } from "@finisher/core-types";
import { serverIdentity } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { openControlStore } from "../src/control/db.ts";
import { exitCodeOf } from "@finisher/contracts/errors";
import { fileHandlers } from "../src/plugins/files/rpc.ts";
import { makeFileRegistry } from "../src/plugins/files/registry.ts";
import { makeCommandRegistry } from "../src/plugins/host/commands.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { closeColdRigs, coldRig, probeDir } from "./support/plugin-cold-rig.ts";
import { addAsset, commit, confirmed, insert, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const SRT = "1\n00:00:00,000 --> 00:00:01,000\nhello\n";
/** The probe drives itself by `args.script` (JSON); `offsetMs` is the command's own argument. */
const ARGS = { type: "object", properties: { offsetMs: { type: "integer", minimum: 0 }, script: { type: "string", maxLength: 100000 } }, additionalProperties: false };
const FILE_COMMANDS = [
  { name: "import-srt", title: "file.importSrt", direction: "import", accepts: ["application/x-subrip", "text/vtt"], args: ARGS },
  { name: "export-edl", title: "file.exportEdl", direction: "export", produces: ["text/x-edl"], args: ARGS, timeoutS: 120 },
];
const MESSAGES = { "file.importSrt": "Import SRT", "file.exportEdl": "Export EDL" };
const MANIFEST = {
  messages: "messages",
  locales: ["en"],
  requires: ["kind:fileCommands"],
  permissions: [{ perm: "project:read" }, { perm: "project:write" }],
  contributes: { fileCommands: FILE_COMMANDS },
};

/** The probe with `MANIFEST` written beside it, as a package folder. */
function placeProbe(full: string): void {
  mkdirSync(dirname(full), { recursive: true });
  cpSync(FIXTURE, full, { recursive: true });
  const own = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
  writeFileSync(join(full, "finisher-plugin.json"), JSON.stringify({ ...own, ...MANIFEST }));
  writeFileSync(join(full, "kinds.json"), JSON.stringify([{ kind: "plugin.file", version: 1 }]));
  mkdirSync(join(full, "messages"), { recursive: true });
  writeFileSync(join(full, "messages", "en.json"), JSON.stringify(MESSAGES));
}

let dir: string;
let server: AgentServer;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "plugin-file-rpc-"));
  const serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
});

afterEach(async () => {
  await server.stop();
  await closeColdRigs();
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

/** Installs the probe as `@test/probe` in the running server's store and control.db, enabled with read and write grants. */
async function installProbe(net = false): Promise<void> {
  const sd = server.serverData;
  const rel = "store/@test/probe/1.0.0-t";
  placeProbe(join(sd, "plugins", ...rel.split("/")));
  const control = openControlStore(sd, { serverId: serverIdentity(sd).id, checkpoint: false });
  try {
    const tables = new PluginTables(control);
    tables.addPlugin({ id: "@test/probe", version: "1.0.0", source: "registry", treeHash: "t", dir: rel, kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 });
    // `net` makes it a plugin that can send data out: an agent's call into it asks (`default.plugin-egress`).
    const grants = [{ perm: "project:read" }, { perm: "project:write" }, ...(net ? [{ perm: "net", origins: ["https://example.org"] }] : [])];
    tables.setGrants("@test/probe", "1.0.0", grants.map((g) => JSON.stringify(g)), "console:console", 0);
  } finally {
    await control.close();
  }
}

async function setUp(net = false) {
  await server.start();
  await installProbe(net);
  const local = await server.local();
  const projectDir = join(dir, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: projectDir, name: "P", rate: "30" })).projectId;
  const asset = ok<{ bindings: Record<string, string> }>(await commit(local, projectId, tx("01T00000000000000000000001", 0, [addAsset()]))).bindings["$a"]!;
  writeFileSync(join(projectDir, "subs.srt"), SRT);
  return { local, projectId, projectDir, asset };
}

const run = (c: NdjsonClient, projectId: string, name: string, more: Record<string, unknown> = {}) => c.call("plugin.file.run", { projectId, name, ...more });
/** What the probe does, as a command's `script` argument. */
const script = (probe: unknown) => ({ script: JSON.stringify(probe) });
const NAME = { import: "plugin:@test/probe/import-srt", export: "plugin:@test/probe/export-edl" };

describe("plugin.file over RPC", () => {
  test("list_shows_direction_and_types", async () => {
    const { local } = await setUp();
    const list = ok<PluginFileList>(await local.call("plugin.file.list", {}));
    expect(list.commands.map((c) => [c.name, c.direction, c.accepts ?? [], c.produces ?? [], c.timeoutS])).toEqual([
      [NAME.export, "export", [], ["text/x-edl"], 120],
      [NAME.import, "import", ["application/x-subrip", "text/vtt"], [], 600],
    ]);
    expect(list.commands[0]).toMatchObject({ plugin: "@test/probe@1.0.0", command: "export-edl", title: "file.exportEdl" });
    expect(list.digest).toMatch(/^[0-9a-f]{64}$/);
    // The same list has the same digest; commands and file commands are two lists of one namespace.
    expect(ok<PluginFileList>(await local.call("plugin.file.list", {})).digest).toBe(list.digest);
    expect(ok<PluginCommandList>(await local.call("plugin.commands", {})).commands).toEqual([]);
    // A file command is served by `plugin.file.run` alone.
    expect(code(await local.call("plugin.command.run", { projectId: "x", name: NAME.import, args: {} }))).toBe("PLUGIN_NOT_FOUND");
  });

  test("run_resolves_name_and_checks_args", async () => {
    const { local, projectId } = await setUp();
    expect(code(await run(local, projectId, "plugin:@test/probe/nope", { from: "subs.srt" }))).toBe("PLUGIN_NOT_FOUND");
    expect(code(await run(local, projectId, "plugin:@nobody/none/import-srt", { from: "subs.srt" }))).toBe("PLUGIN_NOT_FOUND");
    expect(code(await run(local, projectId, "not-a-name", { from: "subs.srt" }))).toBe("PLUGIN_NOT_FOUND");
    const bad = await run(local, projectId, NAME.import, { from: "subs.srt", args: { offsetMs: "soon" } });
    expect(code(bad)).toBe("PLUGIN_COMMAND_ARGS");
    expect(bad.ok ? undefined : (bad.error.details as { problems?: unknown[] }).problems?.length).toBeGreaterThan(0);
    // The request names what its direction needs, before any job.
    const need = await run(local, projectId, NAME.import, { args: {} });
    expect(need.ok ? undefined : { code: need.error.code, field: (need.error.details as { field?: string }).field }).toEqual({ code: "INVALID_REQUEST", field: "from" });
    expect(code(await run(local, projectId, NAME.import, { from: "subs.srt", out: "x" }))).toBe("INVALID_REQUEST");
    expect(code(await run(local, projectId, NAME.export, { from: "subs.srt" }))).toBe("INVALID_REQUEST");
    expect(code(await run(local, projectId, NAME.export, { dryRun: true }))).toBe("INVALID_REQUEST");
    // Every refusal came before a job.
    expect(server.jobEngine!.list({ limit: 50 }).jobs.filter((j) => j.kind === "plugin.file")).toEqual([]);
  });

  test("import_and_export_run_through_the_handlers", async () => {
    const { local, projectId, projectDir, asset } = await setUp();
    const ops = [insert(0, 5, asset)];
    const probe = { answer: { direction: "import", tx: { ops } } };
    const planned = ok<PluginFileRunResult>(await run(local, projectId, NAME.import, { from: "subs.srt", args: script(probe), dryRun: true }));
    expect(planned).toMatchObject({ direction: "import", result: { outcome: "data", dryRun: true, rev: 1 } });
    const done = ok<PluginFileRunResult>(await run(local, projectId, NAME.import, { from: join(projectDir, "subs.srt"), args: script(probe) }));
    expect(done).toMatchObject({ direction: "import", result: { outcome: "accepted", rev: 2 } });
    const txId = (done as { result: { txId: string } }).result.txId;
    const got = ok<{ record: { tx: { via?: unknown } } }>(await local.call("tx.get", { projectId, txId })).record;
    expect(got.tx.via).toEqual({ plugin: "@test/probe@1.0.0", command: "import-srt" });
    // A file of a type the command does not accept is refused with what it accepts.
    writeFileSync(join(projectDir, "notes.txt"), "x");
    const refused = await run(local, projectId, NAME.import, { from: "notes.txt", args: {} });
    expect(refused.ok ? undefined : { code: refused.error.code, accepts: (refused.error.details as { accepts?: unknown }).accepts }).toEqual({ code: "FILE_TYPE_REFUSED", accepts: ["application/x-subrip", "text/vtt"] });

    const exported = ok<PluginFileRunResult>(
      await run(local, projectId, NAME.export, { args: script({ outputs: [{ name: "cut.edl", text: "TITLE" }], answer: { direction: "export", files: [{ name: "cut.edl", mediaType: "text/x-edl", bytes: 5 }] } }) }),
    );
    expect(exported).toMatchObject({ direction: "export", files: [{ name: "cut.edl", mediaType: "text/x-edl", bytes: 5, placed: { external: false, path: "workspace/shared/exports/probe/cut.edl" } }] });
    expect(readFileSync(join(projectDir, "workspace", "shared", "exports", "probe", "cut.edl"), "utf8")).toBe("TITLE");
    expect(readdirSync(join(projectDir, "workspace", "shared", "exports", "probe"))).toEqual(["cut.edl"]);
    // `dryRun: false` is the default for either direction: an export takes it, `true` it refuses.
    const again = ok<PluginFileRunResult>(
      await run(local, projectId, NAME.export, { dryRun: false, args: script({ outputs: [{ name: "cut.edl", text: "TITLE" }], answer: { direction: "export", files: [{ name: "cut.edl", mediaType: "text/x-edl", bytes: 5 }] } }) }),
    );
    expect(again).toMatchObject({ direction: "export", files: [{ placed: { path: "workspace/shared/exports/probe/cut-1.edl" } }] });
    expect(ok<PluginFileRunResult>(await run(local, projectId, NAME.import, { from: "subs.srt", dryRun: false, args: script({ answer: { direction: "import", tx: { ops: [] } } }) }))).toMatchObject({ direction: "import", result: { outcome: "data" } });
    expect(code(await run(local, projectId, NAME.export, { dryRun: true }))).toBe("INVALID_REQUEST");
  });
});

describe("an agent's plugin.file.run through the real chain (egress)", () => {
  const EDL = { outputs: [{ name: "cut.edl", text: "TITLE" }], answer: { direction: "export", files: [{ name: "cut.edl", mediaType: "text/x-edl", bytes: 5 }] } };
  const COMMAND = NAME.export;
  const answerCard = (owner: NdjsonClient, id: string, remember?: string) => confirmed(owner, "agent.approval.answer", { id, decision: "allow", ...(remember === undefined ? {} : { remember }) });
  const fileJobs = () => server.jobEngine!.list({ limit: 50 }).jobs.filter((j) => j.kind === "plugin.file");

  test("egress_grant_spent_once_and_a_remembered_allow_lifts: a net plugin's file command asks on its own card; the allow runs it once; a remembered allow lifts the ask", async () => {
    const { local, projectId } = await setUp(true);
    const owner = await server.console();
    const opened = await open(server.core, local, projectId);
    server.core.store.startRun(opened.session.id, { trigger: "prompt" });
    const a = await server.agent(opened.credentialPath);
    const callWith = (probe: unknown) => run(a, projectId, COMMAND, { branch: opened.session.rootBranch!, args: script(probe) });
    // An export whose plugin ran and then failed (it wrote a file but declared an empty file list: `PLUGIN_OUTPUT_INVALID`), and one that works.
    const failing = () => callWith({ outputs: [{ name: "stray.edl", text: "x" }], answer: { direction: "export", files: [] } });
    const call = () => callWith(EDL);
    const card = (e: Awaited<ReturnType<typeof call>>) => server.core.store.approval(String((e.ok ? undefined : (e.error.details as { approval?: string }).approval)))!;
    // No plugin job before the card is answered, and the card is the egress rule's, naming the plugin's command.
    const first = await failing();
    expect(code(first)).toBe("APPROVAL_PENDING");
    expect(fileJobs()).toHaveLength(0);
    const asked = card(first);
    expect(asked.subject).toMatchObject({ command: COMMAND, rules: expect.arrayContaining(["default.plugin-egress"]) });
    // Allowed once, the command runs and fails after the plugin ran: the one-time grant is spent
    // at the submit (`spendGrant`), not given back with the failure …
    ok(await answerCard(owner, asked.id));
    expect(code(await failing())).toBe("PLUGIN_OUTPUT_INVALID");
    expect(fileJobs()).toHaveLength(1);
    expect(server.core.store.approval(asked.id)!.consumedAt).toBeDefined();
    // … so the same call asks again, on a new card, and runs nothing.
    const again = await failing();
    expect(code(again)).toBe("APPROVAL_PENDING");
    expect(card(again).id).not.toBe(asked.id);
    expect(fileJobs()).toHaveLength(1);
    // A call that works: allowed once it runs once; the grant is no standing one.
    const second = await call();
    expect(code(second)).toBe("APPROVAL_PENDING");
    ok(await answerCard(owner, card(second).id));
    ok(await call());
    expect(fileJobs()).toHaveLength(2);
    const third = await call();
    expect(code(third)).toBe("APPROVAL_PENDING");
    // A remembered allow lifts the ask for the plugin's later calls, with no new card.
    ok(await answerCard(owner, card(third).id, "session"));
    const cards = server.core.store.approvals(opened.session.id).length;
    ok(await call());
    ok(await call());
    expect(fileJobs()).toHaveLength(4);
    expect(server.core.store.approvals(opened.session.id).length).toBe(cards);
  });
});

describe("import_hidden_on_phone_and_web_clients", () => {
  const device = (id: string): Principal => ({ kind: "device", id, scopes: ["project.read", "project.write", "jobs.submit"] as never, projects: "*", branches: "*", human: true }) as Principal;
  const LOCAL_P = { kind: "local", id: "local", scopes: ["project.read", "project.write", "jobs.submit"], projects: "*", branches: "*", human: true } as unknown as Principal;

  async function rig() {
    const cold = await coldRig({ manifest: MANIFEST });
    mkdirSync(join(probeDir(cold.serverData), "messages"), { recursive: true });
    writeFileSync(join(probeDir(cold.serverData), "messages", "en.json"), JSON.stringify(MESSAGES));
    const commands = makeCommandRegistry({ serverData: cold.serverData, tables: cold.tables });
    const registry = makeFileRegistry({ commands, grantsOf: () => [] });
    const platforms: Record<string, string> = { phone: "ios", tablet: "android", browser: "web", mac: "macos", pc: "windows", box: "linux", odd: "other" };
    const runner = new Proxy({}, { get: () => () => Effect.die(new Error("the runner must not be reached")) });
    const h = fileHandlers({
      service: { registry, runner: runner as never, bindCaller() {} },
      projects: {} as never,
      chained: () => ({}),
      platformOf: (p) => (p.kind === "device" ? platforms[p.id] : undefined),
      guard: (_t, e) => e,
    });
    const options = (principal: Principal) => ({ client: { id: 1 }, headers: {}, guard: { denyBranches: [] }, principal, facts: {} });
    return {
      list: (p: Principal) => Effect.runPromise(h["plugin.file.list"]({}, options(p)) as Effect.Effect<PluginFileList, FinError>),
      run: (p: Principal, name: string) => Effect.runPromiseExit(h["plugin.file.run"]({ projectId: "p", name, from: "subs.srt" } as never, options(p)) as Effect.Effect<unknown, FinError>),
    };
  }

  test("a phone or web client sees exports only, and cannot run an import", async () => {
    const r = await rig();
    for (const id of ["phone", "tablet", "browser"]) {
      const list = await r.list(device(id));
      expect(list.commands.map((c) => [c.name, c.direction]), id).toEqual([[NAME.export, "export"]]);
      const exit = await r.run(device(id), NAME.import);
      expect(Exit.isFailure(exit), id).toBe(true);
      expect(Exit.isFailure(exit) && (Exit.findErrorOption(exit) as { value?: FinError }).value?.code, id).toBe("PLUGIN_NOT_FOUND");
    }
    // A desktop device, another platform and a local `fin` see both.
    for (const p of [device("mac"), device("pc"), device("box"), device("odd"), LOCAL_P]) {
      expect((await r.list(p)).commands.map((c) => c.direction), p.id).toEqual(["export", "import"]);
    }
  });
});

describe("exit_codes_parity", () => {
  test("every code a file command run answers has the class `fin` gives its exit", () => {
    // The catalogue's classes (`fin-errors`) are the one source of `fin`'s exit codes and the console's.
    const want: Record<string, number> = {
      PLUGIN_NOT_FOUND: 3, PLUGIN_COMMAND_ARGS: 3, INVALID_REQUEST: 3, FILE_TYPE_REFUSED: 3, FILE_INPUT_TOO_LARGE: 3, FILE_OUTPUT_INVALID: 4,
      PATH_NOT_ALLOWED: 7, CONFLICT: 4, PLUGIN_PERMISSION_DENIED: 7, PLUGIN_RUNTIME_UNAVAILABLE: 5, PLUGIN_TIMEOUT: 4, EXPORT_DESTINATION: 3,
    };
    for (const [c, exit] of Object.entries(want)) expect(exitCodeOf(c), c).toBe(exit);
  });
});
