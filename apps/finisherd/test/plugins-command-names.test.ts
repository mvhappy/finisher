// The plugin host's record of command names through the lifecycle (#550; migration plugins
// 0008): an install, update or downgrade records the placed version's command names and aliases
// with its row (sets never merged or split, #727; spellings never removed, `live` from the
// installed manifest); a plan re-pointing a spelling, or an update breaking the alias window, is
// refused even from a registry that skipped the publish gate (#727); an
// uninstall keeps them, none live (owner question (e), recommended); two plugins keep apart; a
// start records plugins installed before the table; a plan warns `commandsRemoved` for a running
// spelling the planned version lacks. Over verified registry targets and a real `control.db`.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Registry, testHooks } from "@finisher/fin-node";
import { Effect, Logger } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { commandNamesOf } from "../src/plugins/command-names.ts";
import { finError } from "../src/errors.ts";
import { makePlugins, type MakePluginsOptions } from "../src/plugins/registries.ts";
import { PluginTables } from "../src/plugins/tables.ts";

const hooks = testHooks!;
const CONSOLE = { kind: "console", id: "console", human: true, present: true } as const;
const TOOL = "@acme/tool";

let tmp: string;
let serverData: string;
let control: ControlStore;
let built = 0;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-command-names-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true });
  control = openControlStore(serverData, { serverId: "sid-1", checkpoint: false });
});

afterEach(async () => {
  await control.close();
  rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

type Commands = ReadonlyArray<readonly [name: string, aliases?: ReadonlyArray<readonly [string, "live" | "retired"]>]>;

/** A code plugin `id` `version` contributing `commands`, requiring what it uses. */
function tool(version: string, commands: Commands, id = TOOL) {
  const list = commands.map(([name, aliases = []]) => ({
    name,
    title: "cmd.title",
    args: { type: "object", additionalProperties: false },
    ...(aliases.length === 0 ? {} : { aliases: aliases.map(([n, state]) => ({ name: n, state })) }),
  }));
  return {
    id,
    version,
    kind: "code",
    files: { "i18n/en.json": JSON.stringify({ "cmd.title": "A command" }) },
    manifest: { contributes: { commands: list }, messages: "i18n", locales: ["en"], hostApi: "^1.6", requires: ["kind:commands", "field:commands[].aliases"] },
  };
}

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);

/** A service over registry `team` publishing `packages`, added and refreshed by the owner. */
async function setup(packages: object[], options: MakePluginsOptions = {}) {
  const dir = join(tmp, `registry-${++built}`);
  const keys = join(tmp, `keys-${built}`);
  const { rootSha256 } = JSON.parse(hooks.buildRegistry(dir, keys, JSON.stringify({ packages }))) as { rootSha256: string };
  const tables = new PluginTables(control);
  const plugins = makePlugins(serverData, Registry.open(serverData), tables, Date.now, options);
  await run(plugins.add({ cfg: { id: "team", path: dir }, root: { kind: "sha256", sha256: rootSha256 } }, CONSOLE));
  await run(plugins.refresh("team", CONSOLE));
  /** Publishes `more`; `ungated`: as a registry that skips the publish gate (#727). */
  const publish = async (more: object[], ungated = false) => {
    hooks.publishToRegistry(dir, keys, JSON.stringify({ packages: more, ...(ungated ? { ungated } : {}) }));
    await run(plugins.refresh("team", CONSOLE));
  };
  /** Plans (an update when installed; a downgrade to `version` when asked) and installs as the owner. */
  const install = async (id: string, o: { version?: string; downgrade?: boolean } = {}) => {
    const update = tables.installedOne(id) !== undefined;
    const { plan } = await run(plugins.lifecycle.plan({ id, ...(update ? { update: true } : {}), ...(o.version === undefined ? {} : { version: o.version }), ...(o.downgrade === true ? { allowDowngrade: true } : {}) }, CONSOLE));
    await run(plugins.lifecycle.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
    return plan;
  };
  return { plugins, tables, publish, install };
}

/** `id`'s rows as `[spelling, setId, command or null]`. */
const rows = (id = TOOL) => commandNamesOf(control).all(id).map((r) => [r.spelling, r.setId, r.command ?? null] as const);
const retiredIn = (plan: { warnings?: ReadonlyArray<{ code: string; details?: Record<string, unknown> }> }) => plan.warnings?.find((w) => w.code === "commandsRetired")?.details?.names;
const removed = (plan: { warnings?: ReadonlyArray<{ code: string; details?: Record<string, unknown> }> }) => plan.warnings?.find((w) => w.code === "commandsRemoved")?.details?.names;

describe("the record through the lifecycle", () => {
  test("an install records names and aliases; a major update retiring one and removing a command keeps their names, not live, and its plan says so", async () => {
    const s = await setup([tool("1.0.0", [["tidy", [["clean", "live"], ["neat", "retired"]]], ["sort"]])]);
    const first = await s.install(TOOL);
    expect(removed(first)).toBeUndefined();
    expect(rows()).toEqual([
      ["clean", 1, "tidy"],
      ["neat", 1, null],
      ["tidy", 1, "tidy"],
      ["sort", 2, "sort"],
    ]);
    await s.publish([tool("2.0.0", [["tidy", [["clean", "retired"], ["neat", "retired"]]]])]);
    const plan = await s.install(TOOL);
    expect(plan.action).toBe("update");
    expect(removed(plan)).toEqual(["sort"]);
    expect(retiredIn(plan)).toEqual(["clean"]);
    expect(rows()).toEqual([
      ["clean", 1, null],
      ["neat", 1, null],
      ["tidy", 1, "tidy"],
      ["sort", 2, null],
    ]);
  });

  test("a rename with an alias warns nothing; a downgrade keeps the newer version's names, not live", async () => {
    const s = await setup([tool("1.0.0", [["tidy"]])]);
    await s.install(TOOL);
    await s.publish([tool("2.0.0", [["sweep", [["tidy", "live"]]]])]);
    const up = await s.install(TOOL);
    expect(removed(up)).toBeUndefined();
    expect(rows()).toEqual([
      ["sweep", 1, "sweep"],
      ["tidy", 1, "sweep"],
    ]);
    const down = await s.install(TOOL, { version: "1.0.0", downgrade: true });
    expect(down.action).toBe("downgrade");
    expect(removed(down)).toEqual(["sweep"]);
    expect(rows()).toEqual([
      ["sweep", 1, null],
      ["tidy", 1, "tidy"],
    ]);
  });

  test("an uninstall keeps the names, none live; a reinstall marks them again", async () => {
    const s = await setup([tool("1.0.0", [["tidy", [["clean", "live"]]]])]);
    await s.install(TOOL);
    await run(s.plugins.lifecycle.remove(TOOL, false));
    expect(s.tables.installedOne(TOOL)).toBeUndefined();
    expect(rows()).toEqual([
      ["clean", 1, null],
      ["tidy", 1, null],
    ]);
    await s.install(TOOL);
    expect(rows()).toEqual([
      ["clean", 1, "tidy"],
      ["tidy", 1, "tidy"],
    ]);
  });

  test("a spelling of one set offered for another command is refused: by the publish gate, and by the host's plan also after an uninstall", async () => {
    const s = await setup([tool("1.0.0", [["tidy"], ["sort"]])]);
    await s.install(TOOL);
    const folded = tool("2.0.0", [["tidy", [["sort", "retired"]]]]);
    await expect(s.publish([folded])).rejects.toThrow(/PLUGIN_COMMAND_REPOINTED/);
    await s.publish([folded], true);
    const refusal = { code: "PLUGIN_COMMAND_REPOINTED", details: { id: TOOL, version: "2.0.0", names: [{ name: "sort", command: "tidy", was: "sort" }] } };
    await expect(s.install(TOOL)).rejects.toMatchObject(refusal);
    await run(s.plugins.lifecycle.remove(TOOL, false));
    await expect(s.install(TOOL)).rejects.toMatchObject(refusal);
    expect(rows()).toEqual([
      ["tidy", 1, null],
      ["sort", 2, null],
    ]);
  });

  test("the commit checks the record again: a set never merges, whatever the plan said", () => {
    const names = commandNamesOf(control);
    control.tx(() => names.record(TOOL, [{ name: "a", aliases: [{ name: "z", state: "live" }] }, { name: "c" }]));
    const moved = () => control.tx(() => names.record(TOOL, [{ name: "a" }, { name: "c", aliases: [{ name: "z", state: "live" }] }], "2.0.0"));
    expect(moved).toThrow(expect.objectContaining({ code: "PLUGIN_COMMAND_REPOINTED", details: { id: TOOL, version: "2.0.0", names: [{ name: "z", command: "c", was: "a" }] } }));
    // Split too: `z` as a command of its own.
    expect(() => control.tx(() => names.record(TOOL, [{ name: "a" }, { name: "z" }]))).toThrow(expect.objectContaining({ code: "PLUGIN_COMMAND_REPOINTED" }));
    expect(names.sets(TOOL)).toEqual([
      { command: "a", spellings: ["a", "z"] },
      { command: "c", spellings: ["c"] },
    ]);
  });

  test("a set is named for the command that runs it, never a dropped old name", () => {
    const names = commandNamesOf(control);
    control.tx(() => names.record(TOOL, [{ name: "tidy" }]));
    control.tx(() => names.record(TOOL, [{ name: "sweep", aliases: [{ name: "tidy", state: "live" }] }]));
    control.tx(() => names.record(TOOL, [{ name: "sweep" }]));
    expect(names.sets(TOOL)).toEqual([{ command: "sweep", spellings: ["sweep", "tidy"] }]);
  });

  test("two plugins keep their names apart", async () => {
    const s = await setup([tool("1.0.0", [["tidy", [["clean", "live"]]]]), tool("1.0.0", [["tidy"]], "@acme/other")]);
    await s.install(TOOL);
    await s.install("@acme/other");
    expect(rows()).toEqual([
      ["clean", 1, "tidy"],
      ["tidy", 1, "tidy"],
    ]);
    expect(rows("@acme/other")).toEqual([["tidy", 1, "tidy"]]);
    await run(s.plugins.lifecycle.remove("@acme/other", false));
    expect(rows("@acme/other")).toEqual([["tidy", 1, null]]);
    expect(rows()).toEqual([
      ["clean", 1, "tidy"],
      ["tidy", 1, "tidy"],
    ]);
  });

  test("a start records plugins installed before the table", async () => {
    const s = await setup([tool("1.0.0", [["tidy", [["clean", "live"]]]])]);
    await s.install(TOOL);
    // As a database migrated from plugins 0007: the plugin's row without its names.
    control.db.prepare("DELETE FROM plugin_command_names").run();
    expect(rows()).toEqual([]);
    await Effect.runPromise(s.plugins.recordCommandNames());
    expect(rows()).toEqual([
      ["clean", 1, "tidy"],
      ["tidy", 1, "tidy"],
    ]);
    // Idempotent.
    await Effect.runPromise(s.plugins.recordCommandNames());
    expect(rows()).toHaveLength(2);
  });

  test("a live alias retired in the next major: the plan says so and it stops running; in a minor the update is refused", async () => {
    const s = await setup([tool("1.0.0", [["tidy", [["clean", "live"]]]])]);
    await s.install(TOOL);
    await s.publish([tool("1.1.0", [["tidy", [["clean", "retired"]]]])], true);
    await expect(s.install(TOOL)).rejects.toMatchObject({ code: "PLUGIN_COMMAND_RENAMED", details: { from: "1.0.0", changes: [{ reason: "retiredEarly", name: "clean", command: "tidy" }] } });
    await s.publish([tool("2.0.0", [["tidy", [["clean", "retired"]]]])]);
    const plan = await s.install(TOOL, { version: "2.0.0" });
    expect(removed(plan)).toBeUndefined();
    expect(retiredIn(plan)).toEqual(["clean"]);
    expect(rows()).toEqual([
      ["clean", 1, null],
      ["tidy", 1, "tidy"],
    ]);
  });

  test("a start clears the live names of a plugin no longer installed (an older build's uninstall)", async () => {
    const s = await setup([tool("1.0.0", [["tidy", [["clean", "live"]]]])]);
    await s.install(TOOL);
    // As an older build's uninstall: the row goes, the names stay live.
    control.tx(() => s.tables.deletePlugin(TOOL));
    expect(rows()).toEqual([
      ["clean", 1, "tidy"],
      ["tidy", 1, "tidy"],
    ]);
    await Effect.runPromise(s.plugins.recordCommandNames());
    expect(rows()).toEqual([
      ["clean", 1, null],
      ["tidy", 1, null],
    ]);
  });

  test("a start keeps the names of a plugin whose manifest no longer validates, with a warning", async () => {
    let refuse = false;
    const real = await import("../src/plugins/manifest-check.ts");
    const commandsOf: MakePluginsOptions["commandsOf"] = (row) =>
      refuse ? Effect.fail(finError("PLUGIN_HOST_API", "this host lacks field:commands[].aliases", { wanted: "^1.0.0", host: "1.0.0", missing: ["field:commands[].aliases"], plugin: row.id })) : real.makeCommandsOf(serverData)(row);
    const s = await setup([tool("1.0.0", [["tidy", [["clean", "live"]]]])], { commandsOf });
    await s.install(TOOL);
    refuse = true;
    const warnings: string[] = [];
    await Effect.runPromise(s.plugins.recordCommandNames().pipe(Effect.provide(Logger.layer([Logger.make((o) => void warnings.push(String(o.message)))]))));
    expect(warnings.join("\n")).toContain(`the command names of ${TOOL} could not be recorded: PLUGIN_HOST_API`);
    expect(rows()).toEqual([
      ["clean", 1, "tidy"],
      ["tidy", 1, "tidy"],
    ]);
  });

  test("a failing record inside the commit writes no plugins row and leaves no version in the store", async () => {
    // A command whose name the table refuses (NOT NULL): the transaction rolls back.
    const s = await setup([tool("1.0.0", [["tidy"]])], { commandsOf: () => Effect.succeed([{ name: null as unknown as string }]) });
    await expect(s.install(TOOL)).rejects.toBeDefined();
    expect(s.tables.installedOne(TOOL)).toBeUndefined();
    expect(s.tables.grants(TOOL)).toEqual([]);
    expect(rows()).toEqual([]);
    const store = join(serverData, "plugins", "store", "@acme", "tool");
    expect(existsSync(store) ? readdirSync(store).filter((n) => !n.startsWith(".")) : []).toEqual([]);
  });
});
