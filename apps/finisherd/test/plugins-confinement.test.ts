// Plugins under 7C's `plugin` profile (sp8b plan Task 16): where the profile is in `READY` and
// enforced every plugin process starts confined (warm, without re-approval); in `READY` with
// the mechanism unavailable the start fails `SANDBOX_UNAVAILABLE` and the journal's
// `plugin.exit` says `sandbox`; not in `READY` or with Landlock disabled plugins run
// unconfined. The test-hooks fin-node's `FIN_TEST_SANDBOX_READY` and `FIN_TEST_SANDBOX_STATUS`
// stand for the table and the host. Linux and macOS (Windows proves its container elsewhere).
import { cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { JobOwner, JobView } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { afterEach, describe, expect, test } from "vitest";
import type { KindSpec } from "../src/jobs/kinds.ts";
import { registerPluginFamily } from "../src/plugins/host/family.ts";
import { bareKey, principalClass, sessionRoots } from "../src/plugins/host/keys.ts";
import { memoryGenerations } from "../src/plugins/host/authority.ts";
import { rightsFor } from "../src/plugins/host/rights.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { closeTestEngines, run, type TestEngine, testEngine } from "./support/jobs.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ID = "@test/probe";
const PERSON: JobOwner = { kind: "local", id: "local" };
const UNIX = process.platform !== "win32";
const LANDLOCK = process.platform !== "linux" || sandboxStatus().plugin.kind !== "unavailable";
const ECHO: KindSpec = { kind: "test.echo", version: 1, family: "plugin", scopes: [], resources: [], warm: true, defaultPriority: "interactive", qos: "normal", timeoutS: 60, maxAttempts: 1 };
const HOOKS = ["FIN_TEST_SANDBOX_READY", "FIN_TEST_SANDBOX_STATUS"] as const;
const saved = Object.fromEntries(HOOKS.map((k) => [k, process.env[k]]));
const dirs: string[] = [];
const servers: Server[] = [];

afterEach(async () => {
  await closeTestEngines();
  for (const s of servers.splice(0)) s.close();
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  for (const k of HOOKS) {
    if (saved[k] === undefined) delete process.env[k];
    else process.env[k] = saved[k];
  }
});

/** The test hooks for this engine: `ready` puts `plugin` in `READY`, `status` stubs the mechanism. */
function host(ready: boolean, status?: "enforced" | "disabled" | "unavailable"): void {
  if (ready) process.env.FIN_TEST_SANDBOX_READY = "plugin";
  else delete process.env.FIN_TEST_SANDBOX_READY;
  if (status === undefined) delete process.env.FIN_TEST_SANDBOX_STATUS;
  else process.env.FIN_TEST_SANDBOX_STATUS = status;
}

async function engine(): Promise<{ t: TestEngine; submit: (op: Record<string, unknown>) => Promise<JobView> }> {
  const serverData = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-confine-")));
  dirs.push(serverData);
  let tables: PluginTables | undefined;
  const gens = memoryGenerations();
  const t = await testEngine({
    serverData,
    testKinds: false,
    timing: { hungMs: 1500 },
    register: (r) => {
      registerPluginFamily(r, { serverData, installed: (id) => tables?.installedFull(id), generations: gens });
      r.registerKind(ECHO);
    },
  });
  tables = new PluginTables(t.control);
  const roots = sessionRoots(t.control);
  const dir = "store/@test/probe/1.0.0-t";
  const full = join(serverData, "plugins", ...dir.split("/"));
  mkdirSync(dirname(full), { recursive: true });
  cpSync(FIXTURE, full, { recursive: true });
  const manifest = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
  writeFileSync(join(full, "finisher-plugin.json"), JSON.stringify({ ...manifest, version: "1.0.0" }));
  tables.addPlugin({ id: ID, version: "1.0.0", source: "registry", treeHash: "t", dir, kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 });
  const cls = principalClass(PERSON, (id) => roots(id));
  const rights = rightsFor({ invoker: { ...PERSON, scopes: [], projects: "*" }, grants: [], class: cls, sessionRoot: undefined, generation: gens.of(cls) });
  const submit = async (op: Record<string, unknown>) => {
    const v = await run(t.engine.submit(PERSON, { kind: "test.echo", params: { value: op }, via: { plugin: `${ID}@1.0.0` }, rights }));
    return t.wait(v.id);
  };
  return { t, submit };
}

async function listener(): Promise<number> {
  const s = createServer((c) => c.destroy());
  servers.push(s);
  await new Promise<void>((r) => s.listen(0, "127.0.0.1", r));
  const a = s.address();
  if (a === null || typeof a === "string") throw new Error("no port");
  return a.port;
}

describe.skipIf(!UNIX || !LANDLOCK)("plugins under the plugin profile (sp8b Task 16)", () => {
  test("profile_applied_automatically_where_enforced: confined, warm, no socket", async () => {
    host(true);
    const { t, submit } = await engine();
    expect(t.engine.workers().caps.profiles.plugin).toBe("enforced");
    const port = await listener();
    const first = await submit({ op: "connect", port });
    expect(first.state, JSON.stringify(first.error)).toBe("succeeded");
    // Refused: Node 26's permission model refuses sockets (ERR_ACCESS_DENIED) before the profile
    // (EACCES, EPERM) sees them; under Node 24 it did not, so there only the profile refused it.
    // fin-sandbox's spawner tests observe the profile's own denials with these grants
    // (`a_plugin_with_finisherds_grants_starts_native_and_node`).
    expect(first.result).toMatchObject({ connected: false });
    expect((first.result as { error: string }).error).toBe("ERR_ACCESS_DENIED");
    // warm_plugin_stays_warm_under_profile: the next job is served by the same process.
    const a = (await submit({ op: "env" })).result as { pid: number };
    const b = (await submit({ op: "env" })).result as { pid: number };
    expect(b.pid).toBe(a.pid);
    expect(t.engine.workers().warm.filter((w) => w.family === "plugin").map((w) => bareKey(w.key)).length).toBe(1);
  });

  test("not_ready_runs_with_warning: unconfined, it runs", async () => {
    host(false);
    const { t, submit } = await engine();
    // A production `READY` row for this OS makes the profile enforced without the hook.
    if (t.engine.workers().caps.profiles.plugin === "enforced") return;
    expect(t.engine.workers().caps.profiles.plugin).toBe("disabled");
    const v = await submit({ op: "env" });
    expect(v.state, JSON.stringify(v.error)).toBe("succeeded");
    // Unconfined, Node 26's permission model still refuses a socket (under Node 24 it connected).
    const c = await submit({ op: "connect", port: await listener() });
    expect(c.state, JSON.stringify(c.error)).toBe("succeeded");
    expect(c.result).toMatchObject({ connected: false, error: "ERR_ACCESS_DENIED" });
  });

  test("landlock_disabled_runs_with_warning: in READY but the mechanism disabled, plugins run unconfined", async () => {
    host(true, "disabled");
    const { t, submit } = await engine();
    expect(t.engine.workers().caps.profiles.plugin).toBe("disabled");
    const v = await submit({ op: "env" });
    expect(v.state, JSON.stringify(v.error)).toBe("succeeded");
  });

  test("ready_but_mechanism_unavailable_refuses: SANDBOX_UNAVAILABLE, and plugin.exit says sandbox", async () => {
    host(true, "unavailable");
    const { t, submit } = await engine();
    expect(t.engine.workers().caps.profiles.plugin).toBe("unavailable");
    const v = await submit({ op: "env" });
    expect(v.state).toBe("failed");
    expect(v.error?.code).toBe("SANDBOX_UNAVAILABLE");
    // The process never started; its exit carries the sandbox cause to the journal.
    const exit = t.sink.exits.find((e) => e.pluginId === ID);
    expect(exit).toMatchObject({ reason: "spawnFailed", cause: "sandbox" });
  });
});
