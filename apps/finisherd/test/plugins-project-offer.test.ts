// Per-project enablement at each surface (8I Task 11a; plugins-first-class §4.6): `plugin.commands
// {projectId}` lists only the offered plugins' commands, with that list's digest; a run of a
// command the project does not offer answers `PLUGIN_NOT_ENABLED_FOR_PROJECT` before any job; a
// content read that names the project and a project's analyzer choice are narrowed the same way;
// and a plugin's hooks are listed whatever the project offers (only a person's own per-project
// switch will stop them, Task 11b). The pure intersection is `customise-enablement.test.ts`; these
// load fin-node (the registry's digest, the content decoders, the analyzer languages).

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal } from "@finisher/contracts";
import type { PluginCommandList } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { type AnalyzerRow, chooseAnalyzer, setAnalyzerOffer, setAnalyzerSource } from "../src/analysis/choose.ts";
import { enablementOf } from "../src/customise/enablement.ts";
import { notEnabled, type Where } from "../src/customise/offered.ts";
import { makeContent } from "../src/plugins/content.ts";
import { commandHandlers } from "../src/plugins/host/command-rpc.ts";
import { makeCommandRun } from "../src/plugins/host/command-run.ts";
import { commandsDigest } from "../src/plugins/host/commands.ts";
import { makePluginHooks } from "../src/plugins/host/hooks.ts";
import { MANIFEST_FILE } from "../src/plugins/host/program.ts";

const P = "01P00000000000000000000001";
const OWNER = { kind: "console", id: "owner", scopes: ["project.read", "plugin.read"], projects: "*", branches: "*", human: true } as unknown as Principal;
const row = (id: string) => ({ id, enabled: true, state: "active" });
// `@c/filed` is in the trusted project file's `disable`; `@b/pack` a switched-on profile leaves out.
const OFFER = enablementOf({ rows: [row("@a/tools"), row("@c/filed"), row("@b/pack")], profiles: [{ id: "@x/p:q", plugins: { except: ["@b/pack"] } }], projectFile: { disable: ["@c/filed"] }, person: [] });
const check = (projectId: string | undefined, pluginId: string): Effect.Effect<void, FinError> => {
  // Without a project only `managed` narrows: it forbids nothing here.
  const o = projectId === undefined ? undefined : OFFER.get(pluginId);
  return o === undefined || o.offered ? Effect.void : Effect.fail(notEnabled(projectId, o));
};
const failure = async (e: Effect.Effect<unknown, FinError>): Promise<FinError> => {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) throw new Error("expected a failure");
  return (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error;
};

const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

describe("commands", () => {
  const info = (plugin: string, command: string) => ({ name: `plugin:${plugin}/${command}`, plugin: `${plugin}@1.0.0`, command, title: `msg.${command}`, args: {}, writes: false, timeoutS: 10 });
  const commands = [info("@a/tools", "cut"), info("@c/filed", "go")];
  const full: PluginCommandList = { digest: commandsDigest(commands as never), commands } as unknown as PluginCommandList;

  test("plugin_commands_filtered_by_project", async () => {
    const h = commandHandlers({
      service: { registry: { list: () => Effect.succeed(full) }, host: {}, engine: {} } as never,
      projects: {} as never,
      chained: () => ({}),
      guard: (_t, self) => self,
      offer: { offered: (projectId) => Effect.succeed((id: string) => projectId === undefined || OFFER.get(id)?.offered !== false), check },
    });
    // The chain's options as a call carries them (`chainOf`: a guard and the principal).
    const options = { guard: { denyBranches: [] }, principal: OWNER, facts: {} };
    const asked = (payload: { projectId?: string }) => Effect.runPromise(h["plugin.commands"](payload, options) as Effect.Effect<PluginCommandList, FinError>);
    expect(await asked({})).toBe(full);
    const mine = await asked({ projectId: P });
    expect(mine.commands.map((c) => c.name)).toEqual(["plugin:@a/tools/cut"]);
    // The digest is the filtered list's (the registry's hash), so `fin` caches each project's list apart.
    expect(mine.digest).toBe(commandsDigest(mine.commands));
    expect(mine.digest).not.toBe(full.digest);
  });

  test("not_enabled_call_answers_code", async () => {
    let submitted = 0;
    const events: Array<{ outcome: string; code?: string }> = [];
    const entry = { info: info("@c/filed", "go"), row: { id: "@c/filed", version: "1.0.0" }, grants: [], args: { validate: () => ({ ok: true }) } };
    const run = makeCommandRun({
      registry: { resolve: () => Effect.succeed(entry) } as never,
      host: { rightsOf: () => ({ projects: "all" }) as never, calls: { hold: () => Effect.die("no hold") } as never },
      engine: { submit: () => Effect.sync(() => ((submitted += 1), { id: "j" }) as never), wait: () => Effect.die("no wait"), cancel: () => Effect.void } as never,
      projects: { resolveBranch: () => Effect.die("no branch"), snapshot: () => Effect.die("no snapshot") },
      commit: () => Effect.die("no commit"),
      authorOf: () => "console:owner",
      offer: check,
      onRun: (e) => void events.push({ outcome: e.outcome, ...(e.code === undefined ? {} : { code: e.code }) }),
    });
    const e = await failure(run.run(OWNER, { projectId: P, name: "plugin:@c/filed/go" }));
    expect(e.code).toBe("PLUGIN_NOT_ENABLED_FOR_PROJECT");
    expect(e.details).toEqual({ plugin: "@c/filed", projectId: P, by: "projectFile" });
    expect(submitted).toBe(0);
    expect(events).toEqual([{ outcome: "error", code: "PLUGIN_NOT_ENABLED_FOR_PROJECT" }]);
  });
});

describe("content", () => {
  test("profile_except_hides_content_not_hooks: a pack read for the project", async () => {
    const pack = { id: "@b/pack", version: "1.0.0", dir: "store/@b/pack/1.0.0", kind: "content", enabled: true, state: "active", source: "registry" };
    const tables = { installed: () => [pack], installedFull: (id: string) => (id === pack.id ? pack : undefined) } as unknown as Parameters<typeof makeContent>[0]["tables"];
    const native = { packStyle: () => JSON.stringify({ id: pack.id, version: "1.0.0", available: ["bold"], found: { name: "bold", style: {} } }) } as unknown as Parameters<typeof makeContent>[0]["native"];
    const content = makeContent({ native, tables });
    content.useOffer(check);
    const refused = await failure(content.get({ id: "@b/pack", kind: "captionStyle", name: "bold", projectId: P }));
    expect([refused.code, refused.details]).toEqual(["PLUGIN_NOT_ENABLED_FOR_PROJECT", { plugin: "@b/pack", projectId: P, by: "profile" }]);
    // Without a project, as before.
    expect((await Effect.runPromise(content.get({ id: "@b/pack", kind: "captionStyle", name: "bold" }))).name).toBe("bold");
  });

  test("a content read with a project asks the offer from the folder the chain captured", async () => {
    const pack = { id: "@b/pack", version: "1.0.0", dir: "store/@b/pack/1.0.0", kind: "content", enabled: true, state: "active", source: "registry" };
    const tables = { installed: () => [pack], installedFull: (id: string) => (id === pack.id ? pack : undefined) } as unknown as Parameters<typeof makeContent>[0]["tables"];
    const native = { packStyle: () => JSON.stringify({ id: pack.id, version: "1.0.0", available: ["bold"], found: { name: "bold", style: {} } }) } as unknown as Parameters<typeof makeContent>[0]["native"];
    const content = makeContent({ native, tables });
    const where: Where[] = [];
    content.useOffer((_p, _id, w) => Effect.sync(() => void where.push(w)));
    await Effect.runPromise(content.get({ id: "@b/pack", kind: "captionStyle", name: "bold", projectId: P }, { captured: "/captured/P" }));
    // None captured: the read names no folder (the open one is never a fallback).
    await Effect.runPromise(content.get({ id: "@b/pack", kind: "captionStyle", name: "bold", projectId: P }));
    expect(where).toEqual([{ captured: "/captured/P" }, { captured: undefined }]);
  });

  test("project_file_disable_hides_commands_not_hooks: the plugin's hooks are still listed", () => {
    const sd = mkdtempSync(join(tmpdir(), "fin-offer-hooks-"));
    dirs.push(sd);
    const gate = { id: "@c/filed", version: "1.0.0", dir: "store/@c/filed/1.0.0", kind: "code", enabled: true, state: "active", source: "registry", treeHash: "t" };
    const folder = join(sd, "plugins", "store", "@c", "filed", "1.0.0");
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, MANIFEST_FILE), JSON.stringify({ contributes: { hooks: [{ event: "PreCommand", handler: "cmd" }] } }));
    const tables = { installed: () => [gate], installedFull: (id: string) => (id === gate.id ? gate : undefined), grants: () => [] } as never;
    const hooks = makePluginHooks({ serverData: sd, tables, rightsOf: () => ({ projects: "all" }) as never });
    expect(OFFER.get("@c/filed")?.offered).toBe(false);
    expect(hooks.rows()).toEqual([expect.objectContaining({ plugin: "@c/filed", event: "PreCommand", handler: "cmd" })]);
  });
});

describe("analyzers", () => {
  const a = (plugin: string, id: string, bundled: boolean) =>
    ({ id: `${plugin}:${id}`, plugin: { id: plugin, version: "1.0.0", source: bundled ? "bundled" : "registry", bundled }, grants: [], contribution: { id, artifact: "transcript", appliesTo: {} }, models: [] }) as unknown as AnalyzerRow;

  test("analyzers_for_project_narrowed", async () => {
    const refused = (projectId: string | undefined) => (id: string) => {
      // Without a project only `managed` narrows (Task 11b): it forbids nothing here.
      const o = projectId === undefined ? undefined : OFFER.get(id);
      return o === undefined || o.offered ? undefined : notEnabled(projectId, o);
    };
    const restore = [setAnalyzerSource(() => [a("@a/tools", "words", false), a("@c/filed", "scenes", false)]), setAnalyzerOffer((projectId) => Effect.succeed(refused(projectId)))];
    try {
      const named = await failure(chooseAnalyzer("transcript", undefined, P, "@c/filed:scenes"));
      expect([named.code, named.details]).toEqual(["PLUGIN_NOT_ENABLED_FOR_PROJECT", { plugin: "@c/filed", projectId: P, by: "projectFile" }]);
      expect((await Effect.runPromise(chooseAnalyzer("transcript", undefined, P, "@a/tools:words"))).id).toBe("@a/tools:words");
      // A library file's analysis names no project: only `managed` would narrow it.
      expect((await Effect.runPromise(chooseAnalyzer("transcript", undefined, undefined, "@c/filed:scenes"))).id).toBe("@c/filed:scenes");
    } finally {
      for (const r of restore.reverse()) r();
    }
  });
});
