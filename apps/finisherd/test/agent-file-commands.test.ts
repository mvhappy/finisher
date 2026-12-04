// Agents, modes and diagnostics for file commands (8L Task 8, Decision 8; fc §3.11, §6.3 M2):
// - a `plan` session's `plugin.file.run` (import or export) is `MODE_FORBIDS {mode: plan, command: plugin.file}`,
//   checked ahead of scope escalations (`job-policy.ts`) and at job admission (`draft`/`auto` allowed);
// - command rules match `plugin:<id>/<name>` (and `plugin.file`) for `plugin.file.run`;
// - an agent import reads only under its own session workspace or `workspace/shared/`;
// - plugin-authored strings (errors, job views, results) are M2-scrubbed for agent callers;
// - `plugin.file` v1 journal entries record direction, outcome, bundled-only plugin name and log₂
//   byte buckets, with no file names, paths or receipt text; when events are off nothing is built.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { hostname, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError, JobOwner, JobView, Mode, Principal, Session } from "@finisher/contracts";
import type { Envelope, ExportPage, PluginFileList, PluginFileRunResult } from "@finisher/core-types";
import { Journal, serverIdentity } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { commandOf, commandsOf } from "../src/agent/command-of.ts";
import { agentJobPolicy, planRefusal } from "../src/agent/job-policy.ts";
import { openControlStore } from "../src/control/db.ts";
import { FILE_KIND } from "../src/jobs/kinds/plugin.file.ts";
import { fileOutcome, journalPluginFile, type PluginFileRun } from "../src/plugins/files/journal.ts";
import { log2Bucket } from "../src/plugins/host/stats.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { entries as diskEntries } from "./support/agent-journal.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, confirmed, insert, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const SRT = "1\n00:00:00,000 --> 00:00:01,000\nhello\n";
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
const NAME = { import: "plugin:@test/probe/import-srt", export: "plugin:@test/probe/export-edl" };
const script = (probe: unknown) => ({ script: JSON.stringify(probe) });
const run = (c: NdjsonClient, projectId: string, name: string, more: Record<string, unknown> = {}) => c.call("plugin.file.run", { projectId, name, ...more });

function placeProbe(full: string): void {
  mkdirSync(dirname(full), { recursive: true });
  cpSync(FIXTURE, full, { recursive: true });
  const own = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
  writeFileSync(join(full, "finisher-plugin.json"), JSON.stringify({ ...own, ...MANIFEST }));
  writeFileSync(join(full, "kinds.json"), JSON.stringify([{ kind: FILE_KIND, version: 1 }]));
  mkdirSync(join(full, "messages"), { recursive: true });
  writeFileSync(join(full, "messages", "en.json"), JSON.stringify(MESSAGES));
}

let dir: string;
let server: AgentServer | undefined;
let openJournal: Journal | undefined;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "agent-file-cmds-"));
});

afterEach(async () => {
  if (server !== undefined) {
    await server.stop();
    server = undefined;
  }
  if (openJournal !== undefined) {
    await openJournal.close();
    openJournal = undefined;
  }
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

async function startServer(o: { diagnostics?: "on" | "off"; net?: boolean } = {}) {
  const serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  if (o.diagnostics !== undefined) {
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ privacy: { diagnostics: o.diagnostics } }));
  }
  server = new AgentServer(serverData);
  await server.start();
  const rel = "store/@test/probe/1.0.0-t";
  placeProbe(join(serverData, "plugins", ...rel.split("/")));
  const control = openControlStore(serverData, { serverId: serverIdentity(serverData).id, checkpoint: false });
  try {
    const tables = new PluginTables(control);
    tables.addPlugin({ id: "@test/probe", version: "1.0.0", source: "registry", treeHash: "t", dir: rel, kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 });
    const grants = [{ perm: "project:read" }, { perm: "project:write" }, ...(o.net ? [{ perm: "net", origins: ["https://example.org"] }] : [])];
    tables.setGrants("@test/probe", "1.0.0", grants.map((g) => JSON.stringify(g)), "console:console", 0);
  } finally {
    await control.close();
  }
  const local = await server.local();
  const projectDir = join(dir, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: projectDir, name: "P", rate: "30" })).projectId;
  const asset = ok<{ bindings: Record<string, string> }>(await commit(local, projectId, tx("01T00000000000000000000001", 0, [addAsset()]))).bindings["$a"]!;
  writeFileSync(join(projectDir, "subs.srt"), SRT);
  return { server, serverData, local, projectId, projectDir, asset };
}

async function openAgent(s: AgentServer, local: NdjsonClient, projectId: string, mode: Mode) {
  const opened = await open(s.core, local, projectId, { mode });
  s.core.store.startRun(opened.session.id, { trigger: "prompt" });
  const client = await s.agent(opened.credentialPath);
  return { ...opened, client };
}

async function exportEntries(j: Journal, kinds: string[]): Promise<Envelope[]> {
  const page = JSON.parse(await j.export(JSON.stringify({ kinds }), null, 1000)) as ExportPage;
  return page.lines;
}

describe("agents and modes for file commands", () => {
  test("plan_session_file_command_mode_forbids", async () => {
    // Unit policy: `planRefusal` and `agentJobPolicy` forbid `plugin.file` in `plan` mode, admit `draft` and `auto`.
    const sess = (mode: Mode) => ({ id: `01S${mode.toUpperCase().padEnd(23, "0")}`, projectId: "01P", role: "editor", mode, rootBranch: "br1" }) as unknown as Session;
    const sessions = new Map([sess("plan"), sess("draft"), sess("auto")].map((s) => [s.id, s]));
    const asPrincipal = (mode: Mode) => ({ kind: "agent", id: sess(mode).id, scopes: ["project.read", "jobs.submit"], projects: "*", branches: "*", human: false }) as unknown as Principal;
    const asOwner = (mode: Mode): JobOwner => ({ kind: "agent", id: sess(mode).id });
    const admit = agentJobPolicy({ get: (id) => sessions.get(id) });

    const refused = planRefusal("plugin.file.run", asPrincipal("plan"), { projectId: "01P", name: NAME.import, from: "workspace/shared/a.srt" }, (p) => sessions.get(p.id));
    expect(refused).toMatchObject({ code: "MODE_FORBIDS", details: { mode: "plan", command: "plugin.file", kind: FILE_KIND } });
    for (const mode of ["draft", "auto"] as const) {
      expect(planRefusal("plugin.file.run", asPrincipal(mode), { projectId: "01P", name: NAME.import }, (p) => sessions.get(p.id)), mode).toBeUndefined();
    }
    const egress = { plugin: "@test/probe", version: "1.0.0", grants: "g", entry: "import-srt" };
    expect(admit(asOwner("plan"), { kind: FILE_KIND, via: { plugin: "@test/probe@1.0.0" }, host: { egress } })).toMatchObject({ code: "MODE_FORBIDS", details: { mode: "plan", command: "plugin.file" } });
    for (const mode of ["draft", "auto"] as const) {
      expect(admit(asOwner(mode), { kind: FILE_KIND, via: { plugin: "@test/probe@1.0.0" }, host: { egress } }), mode).toBeUndefined();
    }

    // End-to-end on the real server: a `plan` session gets `MODE_FORBIDS` for both import (before
    // `project.write` scope escalation!) and export (with or without `out`), with zero jobs created.
    const { server: s, local, projectId, projectDir, asset } = await startServer();
    mkdirSync(join(projectDir, "workspace", "shared"), { recursive: true });
    writeFileSync(join(projectDir, "workspace", "shared", "subs.srt"), SRT);

    const plan = await openAgent(s, local, projectId, "plan");
    // Listing still works in plan mode.
    expect(ok<PluginFileList>(await plan.client.call("plugin.file.list", {})).commands.length).toBe(2);

    const planImport = await run(plan.client, projectId, NAME.import, { branch: plan.session.rootBranch!, from: "workspace/shared/subs.srt", args: {} });
    expect(code(planImport)).toBe("MODE_FORBIDS");
    expect(planImport.ok ? undefined : planImport.error.details).toMatchObject({ mode: "plan", command: "plugin.file" });

    const planExport = await run(plan.client, projectId, NAME.export, { branch: plan.session.rootBranch!, args: {} });
    expect(code(planExport)).toBe("MODE_FORBIDS");
    expect(planExport.ok ? undefined : planExport.error.details).toMatchObject({ mode: "plan", command: "plugin.file" });

    const planExportOut = await run(plan.client, projectId, NAME.export, { branch: plan.session.rootBranch!, out: "workspace/shared/out", args: {} });
    expect(code(planExportOut)).toBe("MODE_FORBIDS");
    expect(s.jobEngine!.list({ limit: 50 }).jobs.filter((j) => j.kind === FILE_KIND)).toEqual([]);

    // `draft` and `auto` sessions can run file commands.
    for (const mode of ["draft", "auto"] as const) {
      const ag = await openAgent(s, local, projectId, mode);
      const imp = ok<PluginFileRunResult>(
        await run(ag.client, projectId, NAME.import, {
          branch: ag.session.rootBranch!,
          from: "workspace/shared/subs.srt",
          args: script({ answer: { direction: "import", tx: { ops: [insert(0, 5, asset)] } } }),
        }),
      );
      expect(imp, mode).toMatchObject({ direction: "import", result: { outcome: "accepted" } });
    }
  });

  test("rule_matches_plugin_name_for_file_command", async () => {
    expect(commandOf("plugin.file.run", { projectId: "01P", name: NAME.import, from: "workspace/shared/subs.srt" })).toBe(NAME.import);
    expect(commandsOf("plugin.file.run", { projectId: "01P", name: NAME.import, from: "workspace/shared/subs.srt" })).toEqual([NAME.import, "plugin.file", "rpc:plugin.file.run"]);

    const { server: s, local, projectId, projectDir } = await startServer();
    mkdirSync(join(projectDir, "workspace", "shared"), { recursive: true });
    writeFileSync(join(projectDir, "workspace", "shared", "subs.srt"), SRT);
    const owner = await s.console();
    const draft = await openAgent(s, local, projectId, "draft");

    // A deny rule naming the plugin's file command blocks it before any job runs.
    const { rule: deniedRule } = ok<{ rule: { id: string } }>(await confirmed(owner, "agent.rules.add", { effect: "deny", command: NAME.import, projectId }));
    const denied = await run(draft.client, projectId, NAME.import, { branch: draft.session.rootBranch!, from: "workspace/shared/subs.srt", args: {} });
    expect(code(denied)).toBe("RULE_DENIED");
    expect(denied.ok ? undefined : denied.error.details).toMatchObject({ rule: deniedRule.id });
    expect(s.jobEngine!.list({ limit: 50 }).jobs.filter((j) => j.kind === FILE_KIND)).toEqual([]);

    // An ask rule matching a plugin glob (`plugin:@test/probe/*`) opens an approval card naming the command.
    const { rule: askRule } = ok<{ rule: { id: string } }>(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "plugin:@test/probe/*", projectId }));
    const edl = script({ outputs: [{ name: "cut.edl", text: "TITLE" }], answer: { direction: "export", files: [{ name: "cut.edl", mediaType: "text/x-edl", bytes: 5 }] } });
    const pending = await run(draft.client, projectId, NAME.export, { branch: draft.session.rootBranch!, args: edl });
    expect(code(pending)).toBe("APPROVAL_PENDING");
    const approvalId = String(pending.ok ? "" : (pending.error.details as { approval?: string }).approval);
    expect(s.core.store.approval(approvalId)?.subject).toMatchObject({ command: NAME.export, rule: askRule.id });

    ok(await confirmed(owner, "agent.approval.answer", { id: approvalId, decision: "allow" }));
    const exported = ok<PluginFileRunResult>(await run(draft.client, projectId, NAME.export, { branch: draft.session.rootBranch!, args: edl }));
    expect(exported).toMatchObject({ direction: "export", files: [{ name: "cut.edl" }] });
  });

  test("agent_import_names_workspace_file_only", async () => {
    const { server: s, local, projectId, projectDir, asset } = await startServer();
    const draft = await openAgent(s, local, projectId, "draft");
    const other = await openAgent(s, local, projectId, "draft");

    const ownDir = join(projectDir, "workspace", draft.session.id);
    const otherDir = join(projectDir, "workspace", other.session.id);
    const sharedDir = join(projectDir, "workspace", "shared");
    mkdirSync(ownDir, { recursive: true });
    mkdirSync(otherDir, { recursive: true });
    mkdirSync(sharedDir, { recursive: true });
    writeFileSync(join(ownDir, "mine.srt"), SRT);
    writeFileSync(join(otherDir, "theirs.srt"), SRT);
    writeFileSync(join(sharedDir, "shared.srt"), SRT);
    const outside = join(dir, "external.srt");
    writeFileSync(outside, SRT);
    symlinkSync(outside, join(ownDir, "escape.srt"));

    const probe = script({ answer: { direction: "import", tx: { ops: [insert(0, 5, asset)] } } });

    // Project root, external path, and another session's workspace are all refused `PATH_NOT_ALLOWED`.
    expect(code(await run(draft.client, projectId, NAME.import, { branch: draft.session.rootBranch!, from: "subs.srt", args: probe }))).toBe("PATH_NOT_ALLOWED");
    expect(code(await run(draft.client, projectId, NAME.import, { branch: draft.session.rootBranch!, from: outside, args: probe }))).toBe("PATH_NOT_ALLOWED");
    expect(code(await run(draft.client, projectId, NAME.import, { branch: draft.session.rootBranch!, from: `workspace/${other.session.id}/theirs.srt`, args: probe }))).toBe("PATH_NOT_ALLOWED");
    // Symlink inside the session workspace pointing outside is refused (never followed).
    const linked = await run(draft.client, projectId, NAME.import, { branch: draft.session.rootBranch!, from: `workspace/${draft.session.id}/escape.srt`, args: probe });
    expect(linked.ok).toBe(false);
    expect(["PATH_NOT_ALLOWED", "FILE_TYPE_REFUSED"]).toContain(code(linked));

    // Own session workspace and `workspace/shared/` succeed.
    const fromOwn = ok<PluginFileRunResult>(await run(draft.client, projectId, NAME.import, { branch: draft.session.rootBranch!, from: `workspace/${draft.session.id}/mine.srt`, args: probe }));
    expect(fromOwn).toMatchObject({ direction: "import", result: { outcome: "accepted" } });
    const fromShared = ok<PluginFileRunResult>(await run(draft.client, projectId, NAME.import, { branch: draft.session.rootBranch!, from: "workspace/shared/shared.srt", args: probe }));
    expect(fromShared).toMatchObject({ direction: "import", result: { outcome: "accepted" } });

    // An export `out` outside workspace is refused `PATH_NOT_ALLOWED` for an agent too.
    expect(code(await run(draft.client, projectId, NAME.export, { branch: draft.session.rootBranch!, out: "exports-root", args: {} }))).toBe("PATH_NOT_ALLOWED");
  });

  test("agent_data_scrubbed", async () => {
    const { server: s, serverData, local, projectId, projectDir } = await startServer();
    const draft = await openAgent(s, local, projectId, "draft");
    const dirtyError = {
      fail: {
        code: "PLUGIN_COMMAND_FAILED",
        message: `failed;${serverData}/auth/local.key and /srv/My Secret/cut.mov and ${projectDir}/media/a.mov\u202e\u0007`,
        details: {
          hint: "see;/etc/passwd and /srv/hidden/x",
          fix: "run rm -rf /",
        },
      },
    };

    // For an agent caller: M2 scrub drops `details.fix`, replaces host paths (even after `;` or with spaces)
    // with `<path>`, rebases project paths to relative, and turns control/bidi chars into spaces.
    const agentRes = await run(draft.client, projectId, NAME.export, { branch: draft.session.rootBranch!, args: script(dirtyError) });
    expect(code(agentRes)).toBe("PLUGIN_COMMAND_FAILED");
    if (agentRes.ok) throw new Error("expected failure");
    expect(agentRes.error.fix).toBeUndefined();
    expect((agentRes.error.details as Record<string, unknown>)["fix"]).toBeUndefined();
    const errText = JSON.stringify(agentRes.error);
    for (const leak of [serverData, "/auth/local.key", "/srv/My Secret", "/etc/passwd", "/srv/hidden", "\u202e", "\u0007", "rm -rf"]) {
      expect(errText).not.toContain(leak);
    }
    expect(errText).toContain("<path>");

    // Viewing the failed `plugin.file` job through `jobs.get` as the agent is equally M2-scrubbed.
    const jobs = s.jobEngine!.list({ limit: 50 }).jobs.filter((j) => j.kind === FILE_KIND);
    expect(jobs.length).toBe(1);
    const viewed = ok<JobView>(await draft.client.call("jobs.get", { job: jobs[0]!.id }));
    const viewText = JSON.stringify(viewed.error);
    for (const leak of [serverData, "/auth/local.key", "/srv/My Secret", "/etc/passwd", "/srv/hidden", "\u202e", "\u0007", "rm -rf"]) {
      expect(viewText).not.toContain(leak);
    }
    expect(viewed.error?.fix).toBeUndefined();
    expect((viewed.error?.details as Record<string, unknown> | undefined)?.["fix"]).toBeUndefined();

    // A person calling the same failing command still gets the plugin's fix lifted.
    const personRes = await run(local, projectId, NAME.export, { args: script(dirtyError) });
    expect(code(personRes)).toBe("PLUGIN_COMMAND_FAILED");
    expect(personRes.ok ? undefined : personRes.error.fix).toBeTruthy();
  });
});

describe("plugin.file diagnostics journal (Decision 8)", () => {
  test("journal_entry_has_no_file_names", async () => {
    const jDir = join(dir, "j-on");
    mkdirSync(jDir, { recursive: true });
    const j = Journal.open(jDir, JSON.stringify({ diagnostics: "on" }), hostname());
    openJournal = j;

    // Direct `journalPluginFile` with third-party import and bundled export, plus forged extra fields.
    const forgedImport = {
      plugin: "@acme/fancy@1.2.3",
      command: "import-srt",
      direction: "import",
      outcome: "accepted",
      bytesIn: 2048,
      txId: "01JC0000000000000000000002",
      durationMs: 12.4,
      from: "/home/alice/secret-movie.srt",
      fileName: "secret-movie.srt",
      receipt: { url: "https://uploads.example.com/secret", message: "hello" },
    } as PluginFileRun;
    expect(journalPluginFile(j, forgedImport)).toBe(true);

    const forgedExport = {
      plugin: "@finisher/formats@1.0.0",
      command: "export-edl",
      direction: "export",
      outcome: "ok",
      bytesOut: 65_536,
      filesOut: 2,
      durationMs: 4.5,
      out: "/tmp/secret-export-dir",
      files: ["secret-cut.edl", "secret-cut-2.edl"],
    } as PluginFileRun;
    expect(journalPluginFile(j, forgedExport)).toBe(true);

    expect(fileOutcome("FILE_TYPE_REFUSED")).toBe("refused");
    expect(fileOutcome("FILE_INPUT_TOO_LARGE")).toBe("refused");
    expect(fileOutcome("FILE_OUTPUT_INVALID")).toBe("invalid");
    expect(fileOutcome("CONFLICT")).toBe("conflict");
    expect(fileOutcome("PLUGIN_TIMEOUT")).toBe("timeout");
    expect(fileOutcome("PLUGIN_CRASHED")).toBe("failed");

    const list = await exportEntries(j, ["plugin.file"]);
    expect(list).toHaveLength(2);
    const [imp, exp] = list;
    expect(imp).toMatchObject({
      kind: "plugin.file",
      kv: 1,
      source: "finisherd",
      payload: {
        plugin: { hashed: expect.stringMatching(/^k1:[0-9a-f]{32}$/) },
        command: expect.stringMatching(/^k1:[0-9a-f]{32}$/),
        direction: "import",
        outcome: "accepted",
        bytesInLog2: log2Bucket(2048),
        txId: "01JC0000000000000000000002",
        micros: 12_400,
      },
    });
    expect(exp).toMatchObject({
      kind: "plugin.file",
      kv: 1,
      source: "finisherd",
      payload: {
        plugin: { bundled: "finisher/formats" },
        command: expect.stringMatching(/^k1:[0-9a-f]{32}$/),
        direction: "export",
        outcome: "ok",
        bytesOutLog2: log2Bucket(65_536),
        filesOut: 2,
        micros: 4_500,
      },
    });
    const combined = JSON.stringify(list);
    for (const leak of ["acme", "fancy", "1.2.3", "import-srt", "export-edl", "secret-movie", "secret-export-dir", "secret-cut", "alice", "example.com", "receipt"]) {
      expect(combined).not.toContain(leak);
    }

    // End-to-end on the real server with diagnostics on: running import & export writes `plugin.file` entries without file names.
    const { server: s, serverData, local, projectId, projectDir, asset } = await startServer({ diagnostics: "on" });
    writeFileSync(join(projectDir, "secret-subtitles-name.srt"), SRT);
    ok<PluginFileRunResult>(
      await run(local, projectId, NAME.import, {
        from: "secret-subtitles-name.srt",
        args: script({ answer: { direction: "import", tx: { ops: [insert(0, 5, asset)] } } }),
      }),
    );
    ok<PluginFileRunResult>(
      await run(local, projectId, NAME.export, {
        args: script({
          outputs: [{ name: "secret-cut-name.edl", text: "TITLE" }],
          answer: { direction: "export", files: [{ name: "secret-cut-name.edl", mediaType: "text/x-edl", bytes: 5 }] },
        }),
      }),
    );
    await s.stop();
    server = undefined;

    const recorded = diskEntries(serverData, "events").filter((e) => e.kind === "plugin.file");
    expect(recorded.map((e) => [e.payload["direction"], e.payload["outcome"]])).toEqual([
      ["import", "accepted"],
      ["export", "ok"],
    ]);
    expect(recorded[0]?.payload["bytesInLog2"]).toBe(log2Bucket(Buffer.byteLength(SRT)));
    expect(recorded[1]?.payload["bytesOutLog2"]).toBe(log2Bucket(5));
    expect(recorded[1]?.payload["filesOut"]).toBe(1);
    const raw = JSON.stringify(recorded);
    for (const leak of ["secret-subtitles-name", "secret-cut-name", "probe", "import-srt", "export-edl", "workspace"]) {
      expect(raw).not.toContain(leak);
    }
  });

  test("events_off_builds_nothing", async () => {
    const jDir = join(dir, "j-off");
    mkdirSync(jDir, { recursive: true });
    const j = Journal.open(jDir, JSON.stringify({ diagnostics: "off" }), hostname());
    openJournal = j;

    const calls: string[] = [];
    const spy = {
      get enabled() {
        return j.enabled;
      },
      recordPlugin: (...a: Parameters<Journal["recordPlugin"]>) => {
        calls.push(a[0]);
        j.recordPlugin(...a);
      },
    };
    let touched = false;
    const lazyRun: PluginFileRun = {
      get plugin() {
        touched = true;
        return "@acme/fancy@1.0.0";
      },
      command: "import-srt",
      direction: "import",
      outcome: "accepted",
      bytesIn: 100,
      durationMs: 1,
    };
    expect(journalPluginFile(spy, lazyRun)).toBe(false);
    expect(calls).toEqual([]);
    expect(touched).toBe(false);

    // Direct fin-node `recordPlugin` also builds nothing when off.
    j.recordPlugin("plugin.file", 1, "@acme/fancy", JSON.stringify({ command: "import-srt", direction: "import", outcome: "accepted", micros: 1 }));
    expect(await exportEntries(j, ["plugin.file"])).toEqual([]);
  });
});
