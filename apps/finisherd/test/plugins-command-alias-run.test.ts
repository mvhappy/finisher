// Running a plugin command by an old name (#727, owner decision (d) on #550; arch D54 parity with
// `fin`'s own aliases): a live alias of the installed manifest runs the command under its current
// name (job, `via`, journal) and the answer carries the host's `deprecated: {command, use}`,
// never the plugin's; a retired alias answers `COMMAND_RETIRED {command, use}` before any job; an
// approval card names the current command and the spelling used. Over the real plugin host
// (the test-only probe, `support/plugin-command-rig.ts`).
import { cpSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { JobView } from "@finisher/contracts";
import type { CommittedTx, PluginCommandList } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { subjectOf } from "../src/agent/approvals/index.ts";
import { LOCAL } from "../src/principal.ts";
import { addAsset, insert, tx } from "./support/ndjson-client.ts";
import { commandRig, errorOf, value } from "./support/plugin-command-rig.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ID = "@test/probe";
const P = (c: string) => `plugin:${ID}/${c}`;
const ARGS = { type: "object", properties: { op: { type: "string", enum: ["command"] }, out: { type: "string", maxLength: 100000 } }, required: ["op"], additionalProperties: false };
const COMMANDS = [{ name: "edit", title: "cmd.edit", args: ARGS, writes: true, aliases: [{ name: "change", state: "live" }, { name: "modify", state: "retired" }] }];

const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
});

async function rig() {
  return commandRig({
    id: ID,
    cleanups,
    grants: [{ perm: "project:read" }, { perm: "project:write" }],
    place: (full) => {
      cpSync(FIXTURE, full, { recursive: true });
      const manifest = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
      writeFileSync(
        join(full, "finisher-plugin.json"),
        JSON.stringify({ ...manifest, hostApi: "^1.6", requires: ["kind:commands", "field:commands[].aliases"], messages: "messages", locales: ["en"], contributes: { commands: COMMANDS } }),
      );
      mkdirSync(join(full, "messages"));
      writeFileSync(join(full, "messages", "en.json"), JSON.stringify({ "cmd.edit": "Edit" }));
    },
    setup: [() => tx("t-asset", 0, [addAsset()]), (_rev, ids) => tx("t-base", 1, [insert(0, 5, ids["$a"])])],
  });
}

const txOut = (ops: unknown[]): string => JSON.stringify({ kind: "tx", ops });

describe("a plugin command by an old name", () => {
  test("a live alias runs the command with the host's deprecated notice; a retired one answers COMMAND_RETIRED before any job", async () => {
    const r = await rig();
    r.as(LOCAL);
    const list = value(await r.call<PluginCommandList>("plugin.commands", {}));
    expect(list.commands[0]).toMatchObject({ name: P("edit"), aliases: COMMANDS[0]!.aliases });

    const base = await r.head();
    const done = value(await r.run("change", { op: "command", out: txOut([insert(5, 5, r.ids["$a"])]) }));
    expect(done).toMatchObject({ outcome: "accepted", rev: base + 1, deprecated: { command: P("change"), use: P("edit") } });
    const got = (await Effect.runPromise(r.projects.txGet(r.projectId, done.txId!))) as CommittedTx;
    expect(got.tx.via).toEqual({ plugin: `${ID}@1.0.0`, command: "edit" });
    expect(r.runs.at(-1)).toMatchObject({ command: "edit", outcome: "accepted" });
    // A data answer carries it too; the plugin's own `deprecated` stays inside its data.
    const data = value(await r.run("change", { op: "command", out: '{"kind":"data","value":{"deprecated":"mine"}}' }));
    expect(data).toEqual({ outcome: "data", data: { deprecated: "mine" }, deprecated: { command: P("change"), use: P("edit") } });
    // By its current name: no notice.
    expect(value(await r.run("edit", { op: "command", out: '{"kind":"data","value":1}' }))).toEqual({ outcome: "data", data: 1 });

    const jobs = (): JobView[] => r.engine.list({ limit: 50 }).jobs.filter((j) => j.kind === "plugin.command");
    const before = jobs().length;
    const retired = errorOf(await r.run("modify", { op: "command", out: txOut([]) }));
    expect(retired).toMatchObject({ code: "COMMAND_RETIRED", details: { command: P("modify"), use: P("edit") } });
    expect(retired?.fix).toContain(`fin ${ID} edit`);
    expect(jobs().length).toBe(before);
    expect(r.runs.at(-1)).toMatchObject({ outcome: "error", code: "COMMAND_RETIRED" });
    expect(errorOf(await r.run("never", { op: "command" }))?.code).toBe("PLUGIN_NOT_FOUND");
  });

  test("an approval card names the current command and the spelling used", () => {
    const card = (name: string) => subjectOf({ command: P("edit"), tag: "plugin.command.run", payload: { projectId: "01P", name, args: {} }, rule: "ask.edit", layer: "local" });
    expect(card(P("change"))).toMatchObject({ command: P("edit"), spelling: P("change") });
    expect(card(P("change")).text).toContain(`${P("edit")} (called as ${P("change")})`);
    expect(card(P("edit"))).not.toHaveProperty("spelling");
  });
});
