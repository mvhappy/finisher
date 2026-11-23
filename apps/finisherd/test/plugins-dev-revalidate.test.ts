// Developer mode revalidates the plugin's manifest (plan arch-plugins Task 9, #437): the folder is
// the developer's and changes, so what is activated is what was loaded last, and a manifest that
// changed after the person saw it is shown and asked again: after the answer on the console, and
// at activation inside `serve`. One budget of three screens per start; a refusal at activation is
// reported as the console reports the first prompt's.
import { cpSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Effect, Exit, Scope } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { ConsoleError } from "../src/console/client.ts";
import { approveDevPlugin, devRefused, devRefusedAtStart } from "../src/console/dev-plugin.ts";
import type { Prompt } from "../src/console/prompt.ts";
import type { AuditInput } from "../src/control/audit.ts";
import { openControlStore } from "../src/control/db.ts";
import { type ApprovedDevPlugin, DevRefusal, devPluginForRun } from "../src/plugins/host/dev.ts";
import { PluginTables } from "../src/plugins/tables.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ID = "@dev/probe";
const MANIFEST = "finisher-plugin.json";
const READ = { perm: "project:read" };
const WRITE = { perm: "project:write" };
const CHANGED = "!! THE PLUGIN'S MANIFEST CHANGED AFTER IT WAS SHOWN. Read it again:";

const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
});

const temp = (prefix: string): string => {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), prefix)));
  cleanups.push(() => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));
  return dir;
};

/** The probe as `@dev/probe` with `more` merged in, in a folder of its own. */
function devFolder(more: Record<string, unknown> = {}): string {
  const dir = temp("fin-dev-reval-");
  cpSync(FIXTURE, dir, { recursive: true });
  edit(dir, { permissions: [READ], ...more });
  return dir;
}

/** Rewrites `dir`'s manifest with `more` merged into the fixture's. */
function edit(dir: string, more: Record<string, unknown>): void {
  const base = JSON.parse(readFileSync(join(FIXTURE, MANIFEST), "utf8")) as Record<string, unknown>;
  writeFileSync(join(dir, MANIFEST), JSON.stringify({ ...base, id: ID, ...more }));
}

/** A prompt answering `answers` in turn; `during[i]` runs while the i-th question is open. */
function prompt(answers: string[], during: Array<(() => void) | undefined> = []): Prompt & { readonly screens: string[] } {
  const screens: string[] = [];
  let asked = 0;
  return {
    screens,
    isInteractive: () => true,
    show: (t) => void screens.push(t),
    ask: async () => {
      during[asked++]?.();
      return answers.shift() ?? "";
    },
  };
}

const codeOf = (e: unknown): string | undefined => (e instanceof ConsoleError ? e.error.code : (e as { code?: string }).code);
const detailsOf = (e: unknown): Record<string, unknown> | undefined => (e instanceof ConsoleError ? e.error.details : (e as { details?: Record<string, unknown> }).details) as Record<string, unknown> | undefined;
const failure = async (p: Promise<unknown>): Promise<unknown> => p.then(() => undefined, (e: unknown) => e);
/** The screens that showed a plugin (the first line of each). */
const pluginScreens = (p: { screens: string[] }): string[] => p.screens.filter((s) => s.includes("DEVELOPER PLUGIN"));

function tables(): { tables: PluginTables; serverData: string } {
  const serverData = temp("fin-dev-reval-sd-");
  const control = openControlStore(serverData, { serverId: "sid-test", checkpoint: false });
  cleanups.push(() => control.close());
  return { tables: new PluginTables(control), serverData };
}

/** Runs `serve`'s developer-mode step for `dev`; answers its exit and the audit rows. */
async function activate(t: PluginTables, dev: ApprovedDevPlugin): Promise<{ exit: Exit.Exit<void, unknown>; audits: AuditInput[] }> {
  const audits: AuditInput[] = [];
  const scope = Effect.runSync(Scope.make());
  cleanups.push(() => Effect.runPromise(Scope.close(scope, Exit.void)));
  const exit = await Effect.runPromiseExit(Scope.provide(scope)(devPluginForRun(t, dev, () => {}, { append: (e) => void audits.push(e) })));
  return { exit, audits };
}
const refusalOf = (exit: Exit.Exit<void, unknown>): unknown => {
  const e = Exit.isFailure(exit) ? (Exit.findErrorOption(exit) as { value?: unknown }).value : undefined;
  expect(e).toBeInstanceOf(DevRefusal);
  return (e as DevRefusal).refusal;
};

describe("developer mode revalidates the manifest (#437)", () => {
  test("an edit while the prompt is open is shown and asked again; the answer to it is what is approved", async () => {
    const sd = temp("fin-dev-reval-data-");
    const dir = devFolder();
    const p = prompt(["y", "y"], [() => edit(dir, { permissions: [READ, WRITE] })]);
    const dev = await approveDevPlugin(dir, sd, p);
    const screens = pluginScreens(p);
    expect(screens).toHaveLength(2);
    expect(screens[0]).not.toContain(CHANGED);
    expect(screens[0]).toContain("Permissions (1)");
    expect(screens[1]!.startsWith(CHANGED)).toBe(true);
    expect(screens[1]).toContain("  [medium] project:write");
    expect(dev?.manifest.permissions).toEqual([READ, WRITE]);
  });

  test("a whitespace or key-order rewrite is no change: one screen", async () => {
    const dir = devFolder();
    const p = prompt(["y"], [() => {
      const m = JSON.parse(readFileSync(join(dir, MANIFEST), "utf8")) as Record<string, unknown>;
      const reordered = Object.fromEntries(Object.entries(m).reverse());
      writeFileSync(join(dir, MANIFEST), `${JSON.stringify(reordered, null, 4)}\n\n`);
    }]);
    await approveDevPlugin(dir, temp("fin-dev-reval-data-"), p);
    expect(pluginScreens(p)).toHaveLength(1);
  });

  test("an edit that this host refuses (a required feature it lacks) fails the approval, nothing more is asked", async () => {
    const dir = devFolder();
    const p = prompt(["y", "y"], [() => edit(dir, { permissions: [READ], requires: ["call:zz.neverProvided"] })]);
    const e = await failure(approveDevPlugin(dir, temp("fin-dev-reval-data-"), p));
    expect(codeOf(e)).toBe("PLUGIN_HOST_API");
    expect(detailsOf(e)).toMatchObject({ missing: ["call:zz.neverProvided"] });
    expect(pluginScreens(p)).toHaveLength(1);
  });

  test.skipIf(process.platform === "win32")("a link re-pointed while the prompt is open is a change: the new folder is shown", async () => {
    const a = devFolder();
    const b = devFolder();
    const link = join(temp("fin-dev-reval-link-"), "plugin");
    symlinkSync(a, link);
    const p = prompt(["y", "y"], [() => (rmSync(link), symlinkSync(b, link))]);
    const dev = await approveDevPlugin(link, temp("fin-dev-reval-data-"), p);
    expect(pluginScreens(p)).toHaveLength(2);
    expect(pluginScreens(p)[1]).toContain(b);
    expect(dev?.dir).toBe(b);
  });

  test("activation: an unchanged plugin is installed from the activation load without asking", async () => {
    const { tables: t, serverData } = tables();
    const dir = devFolder();
    const p = prompt(["y"]);
    const dev = (await approveDevPlugin(dir, serverData, p))!;
    const { exit, audits } = await activate(t, dev);
    expect(Exit.isSuccess(exit)).toBe(true);
    expect(pluginScreens(p)).toHaveLength(1);
    expect(t.installedFull(ID)).toMatchObject({ source: "dev", dir });
    expect(audits.map((a) => a.kind)).toEqual(["plugin.install", "plugin.grant"]);
  });

  test("activation: a manifest changed after approval is asked again; declined installs nothing, approved installs the new grants", async () => {
    const { tables: t, serverData } = tables();
    const dir = devFolder();
    const declined = prompt(["y", "n"]);
    const dev = (await approveDevPlugin(dir, serverData, declined))!;
    edit(dir, { permissions: [READ, WRITE] });
    const no = await activate(t, dev);
    expect(codeOf(refusalOf(no.exit))).toBe("CONFIRMATION_REQUIRED");
    expect(pluginScreens(declined)).toHaveLength(2);
    expect(pluginScreens(declined)[1]!.startsWith(CHANGED)).toBe(true);
    expect(t.installedOne(ID)).toBeUndefined();
    expect(t.grants(ID)).toEqual([]);
    expect(no.audits).toEqual([]);

    edit(dir, { permissions: [READ] });
    const approved = prompt(["y", "y"]);
    const again = (await approveDevPlugin(dir, serverData, approved))!;
    edit(dir, { permissions: [READ, WRITE] });
    const yes = await activate(t, again);
    expect(Exit.isSuccess(yes.exit)).toBe(true);
    expect(pluginScreens(approved)).toHaveLength(2);
    expect(t.grants(ID).map((g) => JSON.parse(g) as unknown)).toEqual([READ, WRITE]);
  });

  test("activation: a change to a high-risk permission asks for the id typed back, not y", async () => {
    const { tables: t, serverData } = tables();
    const dir = devFolder();
    const p = prompt(["y", "y", ID]);
    const dev = (await approveDevPlugin(dir, serverData, p))!;
    edit(dir, { permissions: [READ, { perm: "net", origins: ["https://api.example.org"] }] });
    const { exit } = await activate(t, dev);
    expect(Exit.isSuccess(exit)).toBe(true);
    expect(p.screens.join("\n")).toContain(`To confirm, type the plugin's id: ${ID}`);
    expect(t.grants(ID)).toHaveLength(2);
    // Answered y only: refused.
    const dir2 = devFolder();
    const q = prompt(["y", "y"]);
    const dev2 = (await approveDevPlugin(dir2, temp("fin-dev-reval-data-"), q))!;
    edit(dir2, { permissions: [READ, { perm: "net", origins: ["https://api.example.org"] }] });
    const t2 = tables();
    expect(codeOf(refusalOf((await activate(t2.tables, { ...dev2, serverData: t2.serverData })).exit))).toBe("CONFIRMATION_REQUIRED");
    expect(t2.tables.installedOne(ID)).toBeUndefined();
  });

  test("activation: a manifest made invalid after approval fails the start with the validator's code, nothing installed", async () => {
    const { tables: t, serverData } = tables();
    const dir = devFolder();
    const dev = (await approveDevPlugin(dir, serverData, prompt(["y"])))!;
    edit(dir, { permissions: [READ], requires: ["call:zz.neverProvided"] });
    const { exit, audits } = await activate(t, dev);
    expect(codeOf(refusalOf(exit))).toBe("PLUGIN_HOST_API");
    expect(t.installedOne(ID)).toBeUndefined();
    expect(audits).toEqual([]);
    writeFileSync(join(dir, MANIFEST), "{");
    expect(codeOf(refusalOf((await activate(t, dev)).exit))).toBe("PLUGIN_MANIFEST_INVALID");
  });

  test("activation: a folder gone after approval fails the start, nothing installed", async () => {
    const { tables: t, serverData } = tables();
    const dir = devFolder();
    const dev = (await approveDevPlugin(dir, serverData, prompt(["y"])))!;
    renameSync(dir, `${dir}-moved`);
    cleanups.push(() => rmSync(`${dir}-moved`, { recursive: true, force: true }));
    expect(codeOf(refusalOf((await activate(t, dev)).exit))).toBe("PLUGIN_NOT_FOUND");
    expect(t.installedOne(ID)).toBeUndefined();
  });

  test("three screens per start, shared by the approval and the activation; then devManifestChanging", async () => {
    const { tables: t, serverData } = tables();
    const dir = devFolder();
    let n = 0;
    const bump = () => edit(dir, { version: `1.0.${++n}` });
    const p = prompt(["y", "y", "y", "y"], [bump, undefined, bump]);
    const dev = (await approveDevPlugin(dir, serverData, p))!;
    expect(pluginScreens(p)).toHaveLength(2);
    bump();
    const refusal = refusalOf((await activate(t, dev)).exit);
    expect(codeOf(refusal)).toBe("CONFIRMATION_REQUIRED");
    expect(detailsOf(refusal)).toMatchObject({ reason: "devManifestChanging" });
    expect(pluginScreens(p)).toHaveLength(3);
    expect(t.installedOne(ID)).toBeUndefined();
  });

  test("an activation refusal is reported as the first prompt's: its code, made plain, its exit code", async () => {
    const { tables: t, serverData } = tables();
    const dir = devFolder();
    const dev = (await approveDevPlugin(dir, serverData, prompt(["y"])))!;
    edit(dir, { permissions: [READ], requires: ["call:zz.never\u001b[2JProvided"] });
    const refusal = refusalOf((await activate(t, dev)).exit);
    const written: string[] = [];
    const code = devRefused(refusal, (s) => void written.push(s));
    expect(written[0]).toMatch(/^finisherd: PLUGIN_MANIFEST_INVALID: |^finisherd: PLUGIN_HOST_API: /);
    expect(written.join("")).not.toMatch(/\u001b/);
    expect(code).not.toBe(1);
    // `start` reports the wrapped refusal the same way, and any other failure is not its.
    const atStart: string[] = [];
    expect(devRefusedAtStart(new DevRefusal(refusal), (s) => void atStart.push(s))).toBe(code);
    expect(atStart).toEqual(written);
    expect(devRefusedAtStart(refusal, () => {})).toBeUndefined();
    expect(devRefusedAtStart(new Error("other"), () => {})).toBeUndefined();
  });
});
