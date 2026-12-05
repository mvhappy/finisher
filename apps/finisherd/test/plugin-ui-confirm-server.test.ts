// Surface writes through a whole server in this process (plan 8K Task 10): `main.ts`'s `serve`,
// so the real RPC schemas (strict: a field a request does not name is a schema error), the
// generated handler index, the chain, the UI service and the plugin host. The test-only probe is
// installed by writing its rows into the running server's `control.db`, its manifest validated
// on read as any installed plugin's (`storedUi`); the console renders its pane, acts on the
// button's reference, is asked to confirm and confirms.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { PluginCommandRunResult, PluginUiRenderResult } from "@finisher/core-types";
import { serverIdentity } from "@finisher/fin-node";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { openControlStore } from "../src/control/db.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { AgentServer, code } from "./support/agent-server.ts";
import { addAsset, commit, insert, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ID = "@test/probe";
const ARGS = { type: "object", properties: { op: { type: "string", enum: ["command"] }, out: { type: "string", maxLength: 100000 } }, required: ["op"], additionalProperties: false };
const DOC = { type: "object", properties: { op: { type: "string", enum: ["command"] }, out: { type: "string", maxLength: 100000 } }, required: ["op", "out"], additionalProperties: false };
const UI = {
  surfaces: {
    panes: [{ id: "takes", title: "pane.title", state: DOC, tree: [{ type: "button", label: "btn.apply", command: { name: "write", args: { op: { state: "/op" }, out: { state: "/out" } } } }] }],
  },
};
const txOut = (ops: unknown[]): string => JSON.stringify({ kind: "tx", ops });

let dir: string;
let server: AgentServer;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "plugin-ui-confirm-server-"));
  const serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
});

afterEach(async () => {
  await server.stop();
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

/** The probe installed and enabled with read and write grants; its pane `takes` answers `state`. */
async function installProbe(state: object): Promise<void> {
  const sd = server.serverData;
  const rel = `store/${ID}/1.0.0-t`;
  const full = join(sd, "plugins", ...rel.split("/"));
  mkdirSync(dirname(full), { recursive: true });
  cpSync(FIXTURE, full, { recursive: true });
  const manifest = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
  const permissions = [{ perm: "project:read" }, { perm: "project:write" }];
  writeFileSync(
    join(full, "finisher-plugin.json"),
    JSON.stringify({
      ...manifest,
      id: ID,
      hostApi: "^1.6.0",
      messages: "messages",
      locales: ["en"],
      permissions,
      preview: ["ui.surfaces"],
      requires: ["kind:commands", "kind:ui.surfaces", "field:preview"],
      contributes: { commands: [{ name: "write", title: "cmd.write", args: ARGS, writes: true }], ui: UI },
    }),
  );
  mkdirSync(join(full, "messages"));
  writeFileSync(join(full, "messages", "en.json"), JSON.stringify({ "cmd.write": "Write", "pane.title": "Takes", "btn.apply": "Apply" }));
  writeFileSync(join(full, "kinds.json"), JSON.stringify([{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }]));
  writeFileSync(join(full, "ui.json"), JSON.stringify({ surfaces: { takes: { state } } }));
  const control = openControlStore(sd, { serverId: serverIdentity(sd).id, checkpoint: false });
  try {
    const tables = new PluginTables(control);
    tables.addPlugin({ id: ID, version: "1.0.0", source: "registry", treeHash: "t", dir: rel, kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 });
    tables.setGrants(ID, "1.0.0", permissions.map((p) => JSON.stringify(p)), "console:console", 0);
  } finally {
    await control.close();
  }
}

async function setUp() {
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(dir, "P"), name: "P", rate: "30" })).projectId;
  const asset = ok<{ bindings: Record<string, string> }>(await commit(local, projectId, tx("01T00000000000000000000001", 0, [addAsset()]))).bindings["$a"]!;
  ok(await commit(local, projectId, tx("01T00000000000000000000002", 1, [insert(0, 5, asset)])));
  await installProbe({ op: "command", out: txOut([insert(5, 1, asset)]) });
  const console = await server.console();
  return { local, console, projectId };
}

const commandJobs = async (c: NdjsonClient): Promise<number> => ok<{ jobs: unknown[] }>(await c.call("jobs.list", { kind: "plugin.command" })).jobs.length;

describe("surface writes on a server", () => {
  test("act_without_action_ref_is_schema_error, and the confirmed write commits once", async () => {
    const { local, console, projectId } = await setUp();
    const rendered = ok<PluginUiRenderResult>(await console.call("plugin.ui.render", { projectId, plugin: ID, surface: "takes" }));
    expect(rendered.actions).toEqual([{ actionRef: expect.stringMatching(/^[0-9a-f]{32}$/), pointer: "/surfaces/panes/0/tree/0/command", command: "write" }]);
    const ref = rendered.actions![0]!.actionRef;
    // No reference, or a field the request may not carry beside it: the schema refuses it, nothing runs.
    for (const bad of [{}, { via: "pane:takes" }, { actionRef: ref, via: "person" }, { actionRef: ref, args: { op: "command" } }, { actionRef: ref, projectId }, { actionRef: ref, branch: "main" }, { actionRef: ref, instance: "i" }, { actionRef: ref, card: "j" }]) {
      expect(code(await console.call("plugin.ui.act", bad)), JSON.stringify(bad)).toBe("INVALID_REQUEST");
    }
    expect(await commandJobs(local)).toBe(0);
    // `fin` has no surface: refused by the chain.
    expect(code(await local.call("plugin.ui.act", { actionRef: ref }))).toBe("SCOPE_DENIED");
    // The console's act is challenged; its confirm commits, once.
    const asked = await console.call("plugin.ui.act", { actionRef: ref });
    expect(asked.ok ? undefined : asked.error).toMatchObject({ code: "UI_CONFIRMATION_REQUIRED", details: { plugin: ID, command: "write", title: "cmd.write", origin: "person", via: "pane:takes" } });
    const token = (asked.ok ? "" : (asked.error.details as { token: string }).token) as string;
    for (const bad of [{ actionRef: ref, token, via: "x" }, { actionRef: ref, instance: "i", token }, { token }]) expect(code(await console.call("plugin.ui.confirm", bad))).toBe("INVALID_REQUEST");
    const one = ok<PluginCommandRunResult>(await console.call("plugin.ui.confirm", { actionRef: ref, token }));
    const two = ok<PluginCommandRunResult>(await console.call("plugin.ui.confirm", { actionRef: ref, token }));
    expect(one).toMatchObject({ outcome: "accepted" });
    expect(two.txId).toBe(one.txId);
    expect(await commandJobs(local)).toBe(1);
  });

  test("ordinary_command_run_judged_as_before: plugin.command.run carries no reference, inputs or token", async () => {
    const { console, projectId } = await setUp();
    const name = `plugin:${ID}/write`;
    for (const extra of [{ actionRef: "a" }, { inputs: {} }, { token: "t" }]) {
      expect(code(await console.call("plugin.command.run", { projectId, name, args: { op: "command", out: txOut([]) }, ...extra }))).toBe("INVALID_REQUEST");
    }
    // As before: unconfirmed, with a client context.
    expect(ok<PluginCommandRunResult>(await console.call("plugin.command.run", { projectId, name, args: { op: "command", out: txOut([]) }, clientContext: { playhead: "1" } }))).toMatchObject({ outcome: "data" });
  });

  test("the surfaces-edit record over the RPCs (people only)", async () => {
    const { local, console, projectId } = await setUp();
    expect(code(await local.call("plugin.ui.edit.set", { projectId, plugin: ID, allow: true }))).toBe("SCOPE_DENIED");
    expect(ok<{ records: unknown[] }>(await console.call("plugin.ui.edit.set", { projectId, plugin: ID, allow: true })).records).toEqual([{ plugin: ID, setBy: "console:console", setAt: expect.any(Number) }]);
    const rendered = ok<PluginUiRenderResult>(await console.call("plugin.ui.render", { projectId, plugin: ID, surface: "takes" }));
    expect(ok<PluginCommandRunResult>(await console.call("plugin.ui.act", { actionRef: rendered.actions![0]!.actionRef }))).toMatchObject({ outcome: "accepted" });
    const audit = ok<{ entries: Array<{ kind: string; details?: unknown }> }>(await console.call("auth.audit.list", { kind: "plugin.uiEdit" }));
    expect(audit.entries.map((e) => [e.kind, e.details])).toEqual([["plugin.uiEdit", expect.objectContaining({ rpc: "plugin.ui.edit.set", pluginId: ID, projectId, allow: true })]]);
  });
});
