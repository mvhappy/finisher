// A plugin whose sandbox refuses its start, through the real job host and fin-node (#461, the
// #443 review): a developer package in a personal folder of the home is refused by the
// `plugin` profile (fin-sandbox `dev_package_check`). On Windows that refusal is the spawner's
// grant table (`aclGrants`, before the native spawn), which fin-node spells as a spawner's
// refusal (`spawner refused: SANDBOX_UNAVAILABLE: the plugin profile: …`); on Linux and macOS
// it is the spawn's own `prepare`. Either way a cold and a warm start fail `SANDBOX_UNAVAILABLE
// {profile: plugin}`, naming the package (`storeDir`), and the exit event's cause is `sandbox`.
// The home is a temporary one (`HOME`, or `USERPROFILE` on Windows, read when the job host
// starts), so no real personal folder is touched. Where the profile is not enforced the case is skipped, and it fails under
// `FIN_REQUIRE_SANDBOX=1` (or `FIN_REQUIRE_LANDLOCK=1` on Linux).
import { cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { JobOwner, JobView } from "@finisher/contracts";
import { afterEach, describe, expect, test } from "vitest";
import type { KindSpec } from "../src/jobs/kinds.ts";
import { registerPluginFamily } from "../src/plugins/host/family.ts";
import { memoryGenerations } from "../src/plugins/host/authority.ts";
import { principalClass, sessionRoots } from "../src/plugins/host/keys.ts";
import { rightsFor } from "../src/plugins/host/rights.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { closeTestEngines, run, type TestEngine, testEngine } from "./support/jobs.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ID = "@test/probe";
const PERSON: JobOwner = { kind: "local", id: "local" };
const HOME_VAR = process.platform === "win32" ? "USERPROFILE" : "HOME";
const REQUIRE = process.env.FIN_REQUIRE_SANDBOX === "1" || process.env.FIN_REQUIRE_LANDLOCK === "1";
/** `test.echo` (its params type is the one the job host knows) as a plugin kind, cold or warm. */
const echo = (warm: boolean): KindSpec => ({ kind: "test.echo", version: 1, family: "plugin", scopes: [], resources: [], warm, defaultPriority: "interactive", qos: "normal", timeoutS: 60, maxAttempts: 1 });
const saved = process.env[HOME_VAR];
const dirs: string[] = [];

afterEach(async () => {
  await closeTestEngines();
  if (saved === undefined) delete process.env[HOME_VAR];
  else process.env[HOME_VAR] = saved;
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

const temp = (prefix: string) => {
  const d = realpathSync(mkdtempSync(join(tmpdir(), prefix)));
  dirs.push(d);
  return d;
};

/** An engine whose job host sees a temporary home, the probe plugin a developer package in its `Documents`. */
async function engine(warm: boolean): Promise<{ t: TestEngine; submit: () => Promise<JobView> }> {
  const home = temp("fin-plugin-refusal-home-");
  const dev = join(home, "Documents", "probe");
  mkdirSync(dirname(dev), { recursive: true });
  cpSync(FIXTURE, dev, { recursive: true });
  const manifest = JSON.parse(readFileSync(join(dev, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
  writeFileSync(join(dev, "finisher-plugin.json"), JSON.stringify({ ...manifest, version: "1.0.0" }));
  process.env[HOME_VAR] = home;
  const serverData = temp("fin-plugin-refusal-");
  let tables: PluginTables | undefined;
  const gens = memoryGenerations();
  const t = await testEngine({
    serverData,
    testKinds: false,
    timing: { hungMs: 1500 },
    register: (r) => {
      registerPluginFamily(r, { serverData, installed: (id) => tables?.installedFull(id), generations: gens });
      r.registerKind(echo(warm));
    },
  });
  tables = new PluginTables(t.control);
  tables.addPlugin({ id: ID, version: "1.0.0", source: "dev", treeHash: "t", dir: dev, kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 });
  const roots = sessionRoots(t.control);
  const cls = principalClass(PERSON, (id) => roots(id));
  const rights = rightsFor({ invoker: { ...PERSON, scopes: [], projects: "*" }, grants: [], class: cls, sessionRoot: undefined, generation: gens.of(cls) });
  const submit = async () => {
    const v = await run(t.engine.submit(PERSON, { kind: "test.echo", params: { value: { op: "env" } }, via: { plugin: `${ID}@1.0.0` }, rights }));
    return t.wait(v.id);
  };
  return { t, submit };
}

describe("a plugin whose sandbox refuses its start (#461)", () => {
  for (const warm of [false, true]) {
    test(`a ${warm ? "warm" : "cold"} start of a developer package in a personal folder: SANDBOX_UNAVAILABLE {profile: plugin}, its exit's cause is sandbox`, async ({ skip }) => {
      const { t, submit } = await engine(warm);
      const profile = t.engine.workers().caps.profiles.plugin;
      if (profile !== "enforced") {
        expect(REQUIRE, `FIN_REQUIRE_SANDBOX=1 but the plugin profile is ${profile}`).toBe(false);
        return skip(`the plugin profile is ${profile} on this host`);
      }
      const v = await submit();
      expect(v.state, JSON.stringify(v)).toBe("failed");
      expect(v.error).toMatchObject({ code: "SANDBOX_UNAVAILABLE", details: { profile: "plugin" } });
      const need = (v.error?.details as { need?: string }).need;
      // The package's own refusal, not another reason the profile could give.
      expect(need).toMatch(/storeDir/);
      if (process.platform === "win32") expect(need).toMatch(/^spawner refused: SANDBOX_UNAVAILABLE: the plugin profile/);
      // The process never started; its exit carries the sandbox cause to the journal.
      expect(t.sink.exits.find((e) => e.pluginId === ID)).toMatchObject({ reason: "spawnFailed", cause: "sandbox" });
    });
  }
});
