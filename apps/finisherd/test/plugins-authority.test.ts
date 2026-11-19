// Authority-keyed plugin processes and temp (sp8 spec §3.3, §12, Decision 28; sp8b plan
// Decisions 4 and 5 as amended 2026-11-09): the rights hash, the policy generations and what a
// bump retires (processes, temp). `pluginData` is keyed by its holder, not by the authority
// (arch D53, #310; `plugin-data.ts`): a bump never touches it, an ended holder's goes. The engine runs the test-only probe
// (`fixtures/plugins/probe`) under the real plugin host (`makePluginHost`); every process here
// is one this test's engine started.
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { JobOwner, JobView } from "@finisher/contracts";
import { SCOPES } from "@finisher/contracts";
import type { Permission } from "@finisher/core-types";
import { Effect, Layer } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { AgentStore, type NewSession } from "../src/agent/store.ts";
import { Credentials } from "../src/auth/credentials.ts";
import type { DeviceEvent } from "../src/auth/devices.ts";
import { Audit } from "../src/control/audit.ts";
import { type ControlStore, ControlStoreTag, openControlStore } from "../src/control/db.ts";
import type { JobEngine } from "../src/jobs/engine.ts";
import { JobEventSinkTag, memorySink } from "../src/jobs/events.ts";
import type { KindSpec } from "../src/jobs/kinds.ts";
import { buildJobEngine } from "../src/jobs/layer.ts";
import { authorityOfWarmKey, classSlug, memoryGenerations, parseAuthorityKey, storedGenerations } from "../src/plugins/host/authority.ts";
import { holderView, LEGACY_AUTHDATA, LEGACY_DATA, PLUGIN_DATA, sweepHolderData } from "../src/plugins/host/plugin-data.ts";
import { keyTmpDir, principalClass, sessionRoots, sessionRootsStrict } from "../src/plugins/host/keys.ts";
import { makePluginHost, type PluginHost } from "../src/plugins/host/processes.ts";
import { rightsFor, rightsHash } from "../src/plugins/host/rights.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { CONSOLE } from "../src/principal.ts";
import { run } from "./support/jobs.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ID = "@test/probe";
const PERSON: JobOwner = { kind: "local", id: "local" };
const ECHO: KindSpec = { kind: "test.echo", version: 1, family: "plugin", scopes: [], resources: [], warm: true, defaultPriority: "interactive", qos: "normal", timeoutS: 60, maxAttempts: 1 };
const DATA_RW: Permission = { perm: "fs", scope: "pluginData", access: "readWrite" };
const ALL_GRANTS: Permission[] = [{ perm: "project:read" }, { perm: "project:write" }, { perm: "media:read" }, { perm: "jobs:submit" }, DATA_RW];

const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
});

interface Rig {
  readonly serverData: string;
  readonly control: ControlStore;
  readonly engine: JobEngine;
  readonly host: PluginHost;
  readonly creds: Credentials;
  /** A device source the test revokes through. */
  revokeDevice(id: string): void;
  /** The job a submit of `o` would make (rights computed now, as the host does). */
  jobOf(o: RunOpts): JobView;
  echo(op: Record<string, unknown>, o: RunOpts, job?: JobView): Promise<Record<string, unknown>>;
}

type RunOpts = { owner: JobOwner; project?: string; sessionRoot?: string; scopes?: ReadonlyArray<string>; grants?: ReadonlyArray<Permission> };

async function rig(opts: { drainMs?: number } = {}): Promise<Rig> {
  const serverData = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-auth-")));
  const control = openControlStore(serverData, { serverId: "sid-test", checkpoint: false });
  const tables = new PluginTables(control);
  const host = makePluginHost({ serverData, control, tables, ...(opts.drainMs === undefined ? {} : { drainMs: opts.drainMs }) });
  const engine = await Effect.runPromise(
    buildJobEngine(serverData, {
      testKinds: false,
      cgroups: "off",
      cores: 4,
      timing: { killWaitMs: 2000, exitDrainMs: 100, hungMs: 1500 },
      register: (r) => {
        host.register(r);
        r.registerKind(ECHO);
      },
    }).pipe(Effect.provide(Layer.mergeAll(Layer.succeed(ControlStoreTag, control), Layer.succeed(JobEventSinkTag, memorySink())))),
  );
  host.bind(engine);
  const creds = new Credentials(control, Buffer.alloc(32, 7), new Audit(control));
  const deviceListeners = new Set<(e: DeviceEvent) => void>();
  const unwatch = host.watch({ credentials: creds, devices: { onEvent: (f) => (deviceListeners.add(f), () => void deviceListeners.delete(f)) } });
  cleanups.push(async () => {
    unwatch();
    creds.dispose();
    await run(engine.close());
    await control.close();
    rmSync(serverData, { recursive: true, force: true });
  });
  // The probe, installed by hand.
  const dir = `store/@test/probe/1.0.0-t`;
  const full = join(serverData, "plugins", ...dir.split("/"));
  mkdirSync(dirname(full), { recursive: true });
  cpSync(FIXTURE, full, { recursive: true });
  const manifest = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
  writeFileSync(join(full, "finisher-plugin.json"), JSON.stringify({ ...manifest, version: "1.0.0" }));
  tables.addPlugin({ id: ID, version: "1.0.0", source: "registry", treeHash: "t", dir, kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 });
  const roots = sessionRoots(control);
  const jobOf = (o: RunOpts): JobView => {
    const cls = principalClass(o.owner, roots);
    const rights = rightsFor({
      invoker: { ...o.owner, scopes: (o.scopes ?? SCOPES) as never, projects: "*" },
      grants: o.grants ?? ALL_GRANTS,
      class: cls,
      sessionRoot: o.owner.kind === "agent" ? (o.sessionRoot ?? "br1") : undefined,
      generation: host.generations.of(cls),
    });
    return { id: "k", owner: o.owner, via: { plugin: `${ID}@1.0.0` }, rights, ...(o.project === undefined ? {} : { project: o.project }) } as unknown as JobView;
  };
  return {
    serverData,
    control,
    engine,
    host,
    creds,
    revokeDevice: (id) => {
      for (const f of deviceListeners) f({ kind: "revoked", id });
    },
    jobOf,
    async echo(op, o, job) {
      const j = job ?? jobOf(o);
      const v = await run(engine.submit(o.owner, { kind: "test.echo", params: { value: op }, via: j.via!, rights: j.rights!, ...(o.project === undefined ? {} : { project: o.project }) }));
      const [done] = await run(engine.wait([v.id], { timeoutMs: 20_000 }));
      expect(done?.state, JSON.stringify(done?.error)).toBe("succeeded");
      return done!.result as Record<string, unknown>;
    },
  };
}

/** A root agent session and its child in `control`; their ids (7A-2's session tree). */
async function agentTree(control: ControlStore, dir: string): Promise<{ root: string; child: string }> {
  const clock = manualClock(Date.now());
  const store = new AgentStore(control, dir, clock, systemIds(clock));
  const base: Omit<NewSession, "id"> = {
    projectId: "01project0000000000000000a",
    harness: "builtin",
    provider: "openrouter",
    model: "anthropic/claude-sonnet-5.5",
    weights: "closed",
    role: "editor",
    mode: "draft",
    rootBranch: "br1",
    base: { branch: "main", seq: 1 },
    budget: {},
    createdBy: { principal: { kind: "local", id: "local" } },
  };
  const root = await store.createSession({ ...base, id: systemIds(clock).ulid() });
  const child = await store.createSession({ ...base, id: systemIds(clock).ulid(), role: "fixer", rootBranch: "br2", parent: root.id, rootSession: root.id, depth: 1, createdBy: { principal: { kind: "agent", id: root.id } } });
  return { root: root.id, child: child.id };
}

const plugin = (r: Rig) => r.engine.workers().warm.filter((w) => w.family === "plugin");

async function until(f: () => boolean, ms = 15_000): Promise<void> {
  for (let waited = 0; !f(); waited += 25) {
    if (waited > ms) throw new Error("timed out");
    await new Promise((x) => setTimeout(x, 25));
  }
}

const processGone = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return false;
  } catch {
    return true;
  }
};

describe("authority keys", () => {
  test("rights_hash: order-insensitive, principal-free, every plugin-relevant field counts", () => {
    const base = rightsFor({ invoker: { kind: "mcp", id: "m", scopes: ["project.read", "library.read"], projects: ["p2", "p1"] }, grants: [{ perm: "media:read" }, { perm: "project:read" }], class: "mcp:m" });
    const reordered = rightsFor({ invoker: { kind: "mcp", id: "m", scopes: ["library.read", "project.read"], projects: ["p1", "p2"] }, grants: [{ perm: "project:read" }, { perm: "media:read" }], class: "mcp:m" });
    expect(reordered.rightsHash).toBe(base.rightsHash);
    expect(rightsHash({ ...base, principal: { kind: "mcp", id: "other" } } as never)).toBe(base.rightsHash);
    for (const changed of [{ class: "mcp:n" }, { scopes: ["project.read"] }, { projects: ["p1"] }, { libraries: [] }, { branch: { root: "b", subtree: true } }, { branch: { root: "b", subtree: false } }, { grants: [{ perm: "project:read" }] }]) {
      expect(rightsHash({ ...base, ...changed } as never), JSON.stringify(changed)).not.toBe(base.rightsHash);
    }
    expect(classSlug("agent:01ABC")).toBe("agent-01ABC");
    expect(classSlug("odd/class")).toMatch(/^x[0-9a-f]{16}$/);
    expect(parseAuthorityKey(`agent-01ABC.${base.rightsHash}.3`)).toEqual({ slug: "agent-01ABC", hash: base.rightsHash, generation: 3 });
    expect(parseAuthorityKey("../x")).toBeUndefined();
  });

  test("generations persist in control.db", async () => {
    const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-gen-")));
    cleanups.push(() => rmSync(sd, { recursive: true, force: true }));
    let control = openControlStore(sd, { serverId: "sid-test", checkpoint: false });
    const gens = storedGenerations(control);
    expect(gens.of("agent:R")).toBe(0);
    expect([gens.bump("agent:R"), gens.bump("agent:R")]).toEqual([1, 2]);
    await control.close();
    control = openControlStore(sd, { serverId: "sid-test", checkpoint: false });
    cleanups.push(() => control.close());
    const again = storedGenerations(control);
    expect(again.of("agent:R")).toBe(2);
    // Memory generations (families built without a store) start at 0 too.
    expect(memoryGenerations().of("person")).toBe(0);
  });
});

describe("authority-keyed processes", () => {
  test("two agent sessions, a child narrower than its root: separate processes; person shares one", async () => {
    const r = await rig();
    const t1 = await agentTree(r.control, r.serverData);
    const t2 = await agentTree(r.control, r.serverData);
    const pid = async (o: RunOpts) => (await r.echo({ op: "pid" }, o)).pid as number;
    const a = await pid({ owner: { kind: "agent", id: t1.root }, project: "p1" });
    const b = await pid({ owner: { kind: "agent", id: t2.root }, project: "p1" });
    // The child holds fewer scopes and its own root branch: never its root's process.
    const child = await pid({ owner: { kind: "agent", id: t1.child }, project: "p1", sessionRoot: "br2", scopes: ["project.read"] });
    expect(new Set([a, b, child]).size).toBe(3);
    // The person's principals share one process.
    const local = await pid({ owner: PERSON, project: "p1" });
    expect(await pid({ owner: { kind: "console", id: "console" }, project: "p1" })).toBe(local);
    expect(await pid({ owner: { kind: "device", id: "d1" }, project: "p1" })).toBe(local);
    expect(await pid({ owner: { kind: "agent", id: t1.root }, project: "p1" })).toBe(a);
  });

  test("revoking a credential bumps its generation: the old process is retired, its temp and its holder's data removed", async () => {
    const r = await rig();
    const { credential } = r.creds.mint(CONSOLE, { kind: "mcp", label: "m", scopes: ["project.read"], projects: ["p1"] });
    const owner: JobOwner = { kind: "mcp", id: credential.id };
    const cls = `mcp:${credential.id}`;
    // Minting it bumped its class once already.
    expect(r.host.generations.of(cls)).toBe(1);
    const o: RunOpts = { owner, project: "p1" };
    const key = r.host.warmKeyOf(r.jobOf(o));
    const before = (await r.echo({ op: "env" }, o)) as { pid: number; env: Record<string, string> };
    expect(before.env.TMPDIR).toBe(keyTmpDir(r.serverData, key));
    const data = r.host.dataDirOf(r.jobOf(o))!;
    expect(data.path).toBe(join(r.serverData, ...PLUGIN_DATA, "@test", "probe", "p1", `cred-mcp-${credential.id}`));
    expect(authorityOfWarmKey(key)).toMatchObject({ slug: `mcp-${credential.id}`, generation: 1 });
    expect(existsSync(data.path)).toBe(true);
    r.creds.end({ kind: "mcp", id: credential.id }, "owner");
    expect(r.host.generations.of(cls)).toBe(2);
    await until(() => plugin(r).length === 0 && !existsSync(keyTmpDir(r.serverData, key)) && !existsSync(data.path));
    await until(() => processGone(before.pid));
    // Its next key is another (the generation is in it); a job under it never meets the old process.
    expect(r.host.warmKeyOf(r.jobOf(o))).not.toBe(key);
  });

  test("a child session starting bumps its tree's generation and keeps its data (#310); a device revoked bumps person", async () => {
    const r = await rig();
    const tree = await agentTree(r.control, r.serverData);
    // The root session's credential (its data has a live holder).
    r.creds.mintWithId(CONSOLE, tree.root, { kind: "agent", label: "root", scopes: ["project.read"], projects: ["p1"], branches: ["br1"] });
    await until(() => r.host.generations.of(`agent:${tree.root}`) === 1);
    const root: RunOpts = { owner: { kind: "agent", id: tree.root }, project: "p1" };
    const rootKey = r.host.warmKeyOf(r.jobOf(root));
    const rootPid = (await r.echo({ op: "pid" }, root)).pid as number;
    // The root session stores something in its plugin data.
    const rootData = r.host.dataDirOf(r.jobOf(root))!.path;
    writeFileSync(join(rootData, "note"), "kept");
    // The child's credential (minted with its session's id) belongs to the root's class.
    r.creds.mintWithId({ kind: "agent", id: tree.root, scopes: [], projects: ["p1"], branches: ["br1"], human: false }, tree.child, { kind: "agent", label: "child", scopes: ["project.read"], projects: ["p1"], branches: ["br2"] });
    expect(r.host.generations.of(`agent:${tree.root}`)).toBe(2);
    await until(() => !plugin(r).some((w) => w.key === rootKey) && !existsSync(keyTmpDir(r.serverData, rootKey)));
    expect((await r.echo({ op: "pid" }, root)).pid).not.toBe(rootPid);
    // The bump retired the process and its temp, never the tree's data: root and child read it.
    expect(readFileSync(join(rootData, "note"), "utf8")).toBe("kept");
    expect(r.host.dataDirOf(r.jobOf({ owner: { kind: "agent", id: tree.child }, project: "p1", sessionRoot: "br2", scopes: ["project.read"] }))?.path).toBe(rootData);
    // person: one device revoked retires the class's processes too.
    const person: RunOpts = { owner: PERSON, project: "p1" };
    const personKey = r.host.warmKeyOf(r.jobOf(person));
    const personPid = (await r.echo({ op: "pid" }, person)).pid as number;
    r.revokeDevice("d1");
    await until(() => !plugin(r).some((w) => w.key === personKey));
    expect(r.host.generations.of("person")).toBe(1);
    expect((await r.echo({ op: "pid" }, person)).pid).not.toBe(personPid);
  });
});

describe("pluginData per holder (arch D53, #310)", () => {
  test("owner for people and system, the tree's session for agents, removed when the tree's last session ends", async () => {
    const r = await rig();
    const tree = await agentTree(r.control, r.serverData);
    // The root session's credential and the child's (the start bumps the tree's generation).
    r.creds.mintWithId(CONSOLE, tree.root, { kind: "agent", label: "root", scopes: ["project.read"], projects: ["p1"], branches: ["br1"] });
    r.creds.mintWithId({ kind: "agent", id: tree.root, scopes: [], projects: ["p1"], branches: ["br1"], human: false }, tree.child, { kind: "agent", label: "child", scopes: ["project.read"], projects: ["p1"], branches: ["br2"] });
    await until(() => r.host.generations.of(`agent:${tree.root}`) === 2);
    const owner = join(r.serverData, ...PLUGIN_DATA, "@test", "probe", "p1", "owner");
    expect(r.host.dataDirOf(r.jobOf({ owner: PERSON, project: "p1" }))?.path).toBe(owner);
    expect(r.host.dataDirOf(r.jobOf({ owner: { kind: "device", id: "d1" }, project: "p1" }))?.path).toBe(owner);
    expect(r.host.dataDirOf(r.jobOf({ owner: { kind: "system", id: "lib" }, project: "p1" }))?.path).toBe(owner);
    // A person with fewer rights is still the owner: data is not keyed by rights any more.
    expect(r.host.dataDirOf(r.jobOf({ owner: PERSON, project: "p1", scopes: ["project.read"] }))?.path).toBe(owner);
    expect(r.host.dataDirOf(r.jobOf({ owner: PERSON }))?.path).toBe(join(r.serverData, ...PLUGIN_DATA, "@test", "probe", "_", "owner"));
    // An agent root and its narrower child: one directory, the tree's; each its own process.
    const rootJob = r.jobOf({ owner: { kind: "agent", id: tree.root }, project: "p1" });
    const childJob = r.jobOf({ owner: { kind: "agent", id: tree.child }, project: "p1", sessionRoot: "br2", scopes: ["project.read"] });
    const treeDir = join(r.serverData, ...PLUGIN_DATA, "@test", "probe", "p1", `session-${tree.root}`);
    expect(r.host.dataDirOf(rootJob)?.path).toBe(treeDir);
    expect(r.host.dataDirOf(childJob)?.path).toBe(treeDir);
    expect(r.host.warmKeyOf(childJob)).not.toBe(r.host.warmKeyOf(rootJob));
    // The process can use its own directory (Node's flags name it) and nothing of the owner's.
    const probe = await r.echo({ op: "probe", read: [], write: [join(treeDir, "note"), join(owner, "planted")] }, { owner: { kind: "agent", id: tree.root }, project: "p1" });
    expect(probe).toMatchObject({ [`write ${join(treeDir, "note")}`]: "ok", [`write ${join(owner, "planted")}`]: "ERR_ACCESS_DENIED" });
    // The child ends: the tree's data stays (the root still runs).
    r.creds.end({ kind: "agent", id: tree.child }, "owner");
    await until(() => r.host.generations.of(`agent:${tree.root}`) === 3);
    await Effect.runPromise(r.host.authorityChanged(`agent:${tree.root}`));
    expect(existsSync(join(treeDir, "note"))).toBe(true);
    // The root ends: nobody can reach the tree's data, it goes; the owner's stays.
    r.creds.end({ kind: "agent", id: tree.root }, "owner");
    await until(() => !existsSync(treeDir));
    expect(existsSync(owner)).toBe(true);
    // An ended holder's directory is never made again.
    expect(r.host.dataDirOf(rootJob)).toBeUndefined();
    expect(existsSync(treeDir)).toBe(false);
  });

  test("no directory without an fs pluginData grant", async () => {
    const r = await rig();
    const read = r.jobOf({ owner: PERSON, project: "p2", grants: [{ perm: "fs", scope: "pluginData", access: "read" }] });
    expect(r.host.dataDirOf(read)).toMatchObject({ write: false });
    const none = r.jobOf({ owner: { kind: "mcp", id: "m" }, project: "p3", grants: [{ perm: "project:read" }] });
    expect(r.host.dataDirOf(none)).toBeUndefined();
    expect(existsSync(join(r.serverData, ...PLUGIN_DATA, "@test", "probe", "p3"))).toBe(false);
    // A process without the grant gets no data flag either.
    const env = (await r.echo({ op: "env" }, { owner: PERSON, project: "p4", grants: [] })) as { execArgv: string[] };
    expect(env.execArgv.some((a) => a.includes(join("plugins", "pdata")))).toBe(false);
    expect(existsSync(join(r.serverData, ...PLUGIN_DATA, "@test", "probe", "p4"))).toBe(false);
  });
});

describe("authority drains (review of f25e589e)", () => {
  /** An MCP credential's owner and class (minting it bumped the class to 1). */
  const mcp = (r: Rig) => {
    const { credential } = r.creds.mint(CONSOLE, { kind: "mcp", label: "m", scopes: ["project.read"], projects: ["p1"] });
    return { owner: { kind: "mcp", id: credential.id } as JobOwner, cls: `mcp:${credential.id}` };
  };
  /** Submits a `sleep` job under `o` without waiting for it. */
  const sleeper = async (r: Rig, o: RunOpts, ms: number) => {
    const j = r.jobOf(o);
    const v = await run(r.engine.submit(o.owner, { kind: "test.echo", params: { value: { op: "sleep", ms } }, via: j.via!, rights: j.rights!, project: "p1" }));
    await until(() => r.engine.list({ state: ["running"], limit: 10 }).jobs.some((x) => x.id === v.id));
    return v.id;
  };

  test("two_bumps_in_one_drain_keep_the_newest_generation: its temp and data survive the drain", async () => {
    const r = await rig();
    const { owner, cls } = mcp(r);
    const o: RunOpts = { owner, project: "p1" };
    const slow = await sleeper(r, o, 1500);
    // Two bumps while the generation-1 job still runs: one drain, its target moves to 3.
    const first = Effect.runPromise(r.host.authorityChanged(cls));
    const second = Effect.runPromise(r.host.authorityChanged(cls));
    expect(r.host.generations.of(cls)).toBe(3);
    // A process and data directory of generation 3 exist before the drain ends.
    const key = r.host.warmKeyOf(r.jobOf(o));
    expect(authorityOfWarmKey(key)?.generation).toBe(3);
    const env = (await r.echo({ op: "env" }, o)) as { env: Record<string, string> };
    expect(env.env.TMPDIR).toBe(keyTmpDir(r.serverData, key));
    const data = r.host.dataDirOf(r.jobOf(o))!.path;
    expect(await Promise.all([first, second])).toEqual([2, 3]);
    await run(r.engine.wait([slow], { timeoutMs: 20_000 }));
    expect(existsSync(keyTmpDir(r.serverData, key))).toBe(true);
    expect(existsSync(data)).toBe(true);
    expect(plugin(r).some((w) => w.key === key)).toBe(true);
  });

  test("drain_timeout_removes_nothing: a job still running keeps its temp and data for the start sweep", async () => {
    const r = await rig({ drainMs: 300 });
    const { owner, cls } = mcp(r);
    const o: RunOpts = { owner, project: "p1" };
    const key = r.host.warmKeyOf(r.jobOf(o));
    const data = r.host.dataDirOf(r.jobOf(o))!.path;
    const slow = await sleeper(r, o, 2500);
    // The credential ends while its job runs (that bump's drain), then a bump waits for it.
    r.creds.markEnded({ kind: owner.kind as "mcp", id: owner.id }, "owner");
    expect(await Effect.runPromise(r.host.authorityChanged(cls))).toBe(3);
    // The drain timed out with the job running: nothing of generation 1 is gone.
    expect(r.engine.list({ state: ["running"], limit: 10 }).jobs.some((x) => x.id === slow)).toBe(true);
    expect(existsSync(keyTmpDir(r.serverData, key))).toBe(true);
    expect(existsSync(data)).toBe(true);
    // The next start's sweep takes the data (temp is emptied at every start): its credential
    // is not live.
    await run(r.engine.wait([slow], { timeoutMs: 20_000 }));
    expect(sweepHolderData(r.serverData, holderView(r.creds, sessionRootsStrict(r.control)))).toBe(1);
    expect(existsSync(data)).toBe(false);
  });

  test("close_interrupts_drains: no drain outlives the host", async () => {
    const r = await rig();
    const { owner, cls } = mcp(r);
    const o: RunOpts = { owner, project: "p1" };
    const data = r.host.dataDirOf(r.jobOf(o))!.path;
    const slow = await sleeper(r, o, 2000);
    const bumped = Effect.runPromise(r.host.authorityChanged(cls));
    await Effect.runPromise(r.host.close());
    // The bump resolves (its drain was interrupted) without removing anything.
    expect(await bumped).toBe(2);
    expect(existsSync(data)).toBe(true);
    // A bump after close moves the generation and retires, but starts no drain.
    expect(await Effect.runPromise(r.host.authorityChanged(cls))).toBe(3);
    await run(r.engine.wait([slow], { timeoutMs: 20_000 }));
    expect(existsSync(data)).toBe(true);
  });

  test("queued_before_a_bump_adopts_the_new_generation: it never revives the retired key", async () => {
    const r = await rig();
    const { owner, cls } = mcp(r);
    const o: RunOpts = { owner, project: "p1" };
    // The job's rights were computed at generation 1, before the bump.
    const before = r.jobOf(o);
    const oldKey = r.host.warmKeyOf(before);
    expect(await Effect.runPromise(r.host.authorityChanged(cls))).toBe(2);
    const newKey = r.host.warmKeyOf(before);
    expect(authorityOfWarmKey(oldKey)?.generation).toBe(1);
    expect(authorityOfWarmKey(newKey)?.generation).toBe(2);
    const env = (await r.echo({ op: "env" }, o, before)) as { env: Record<string, string> };
    expect(env.env.TMPDIR).toBe(keyTmpDir(r.serverData, newKey));
    expect(plugin(r).some((w) => w.key === oldKey)).toBe(false);
    expect(existsSync(keyTmpDir(r.serverData, oldKey))).toBe(false);
  });

  test("register_moves_the_layout_before_310: data/ becomes the owner's, authdata/ goes, before any job", () => {
    const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-migrate-")));
    const control = openControlStore(sd, { serverId: "sid-test", checkpoint: false });
    cleanups.push(async () => {
      await control.close();
      rmSync(sd, { recursive: true, force: true });
    });
    const old = join(sd, ...LEGACY_DATA, "@test", "probe", "p1");
    mkdirSync(old, { recursive: true });
    writeFileSync(join(old, "state.json"), "{}");
    mkdirSync(join(sd, ...LEGACY_AUTHDATA, "@test", "probe", "p1", `agent-R.${"b".repeat(32)}.2`), { recursive: true });
    // The server's order: register (before the engine starts), then bind.
    const host = makePluginHost({ serverData: sd, control, tables: new PluginTables(control) });
    host.register({ registerFamily: () => {}, registerKind: () => {} } as unknown as Parameters<PluginHost["register"]>[0]);
    expect(existsSync(join(sd, ...PLUGIN_DATA, "@test", "probe", "p1", "owner", "state.json"))).toBe(true);
    expect(existsSync(join(sd, ...LEGACY_DATA)) || existsSync(join(sd, ...LEGACY_AUTHDATA))).toBe(false);
  });

  test("watch_sweeps_ended_holders: a holder whose credential is not live goes, owner stays; nothing without a list", () => {
    const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-sweep-")));
    const control = openControlStore(sd, { serverId: "sid-test", checkpoint: false });
    cleanups.push(async () => {
      await control.close();
      rmSync(sd, { recursive: true, force: true });
    });
    const dir = (h: string) => join(sd, ...PLUGIN_DATA, "@test", "probe", "p1", h);
    for (const h of ["owner", "session-GONE", "cred-mcp-LIVE"]) mkdirSync(dir(h), { recursive: true });
    const host = makePluginHost({ serverData: sd, control, tables: new PluginTables(control) });
    // Without a list of live credentials (fails closed): nothing goes.
    host.watch({ credentials: { onChange: () => () => {} } })();
    expect(["owner", "session-GONE", "cred-mcp-LIVE"].every((h) => existsSync(dir(h)))).toBe(true);
    host.watch({ credentials: { onChange: () => () => {}, list: () => [{ kind: "mcp", id: "LIVE" }] } })();
    expect(["owner", "cred-mcp-LIVE"].every((h) => existsSync(dir(h)))).toBe(true);
    expect(existsSync(dir("session-GONE"))).toBe(false);
  });

  test("bind_raises_generations_to_queued_jobs: a bump the store lost is not handed out again", () => {
    const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-raise-")));
    const control = openControlStore(sd, { serverId: "sid-test", checkpoint: false });
    cleanups.push(async () => {
      await control.close();
      rmSync(sd, { recursive: true, force: true });
    });
    const host = makePluginHost({ serverData: sd, control, tables: new PluginTables(control) });
    const owner: JobOwner = { kind: "mcp", id: "m1" };
    const rights = rightsFor({ invoker: { ...owner, scopes: ["project.read"], projects: "*" }, grants: [{ perm: "project:read" }], class: "mcp:m1", generation: 5 });
    const jobs = [{ id: "j", family: "plugin", owner, rights, via: { plugin: `${ID}@1.0.0` } }, { id: "k", family: "other", owner: { kind: "mcp", id: "m2" }, rights: { ...rights, class: "mcp:m2", generation: 9 } }];
    host.bind({ onDone: () => () => {}, list: () => ({ jobs }) } as unknown as JobEngine);
    expect(host.generations.of("mcp:m1")).toBe(5);
    expect(host.generations.of("mcp:m2")).toBe(0);
    // Raised in the store too; never lowered.
    expect(storedGenerations(control).of("mcp:m1")).toBe(5);
    host.generations.raise("mcp:m1", 2);
    expect(host.generations.of("mcp:m1")).toBe(5);
    expect(host.generations.bump("mcp:m1")).toBe(6);
  });
});

describe("holder liveness (review of #310)", () => {
  /** A host without an engine over fresh server data, with `creds` given at construction. */
  const standalone = (creds?: FakeCreds, drainMs?: number) => {
    const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-live-")));
    const control = openControlStore(sd, { serverId: "sid-test", checkpoint: false });
    cleanups.push(async () => {
      await control.close();
      rmSync(sd, { recursive: true, force: true });
    });
    const host = makePluginHost({ serverData: sd, control, tables: new PluginTables(control), ...(creds === undefined ? {} : { credentials: creds }), ...(drainMs === undefined ? {} : { drainMs }) });
    const dir = (h: string) => join(sd, ...PLUGIN_DATA, "@test", "probe", "p1", h);
    const register = () => host.register({ registerFamily: () => {}, registerKind: () => {} } as unknown as Parameters<PluginHost["register"]>[0]);
    return { sd, control, host, dir, register };
  };
  interface FakeCreds {
    live: Array<{ kind: string; id: string }>;
    unsaved: Set<string>;
    listeners: Set<(c: { kind: "agent" | "mcp"; id: string; change: "minted" | "ended" }) => void>;
    onChange(f: (c: never) => void): () => void;
    list(): ReadonlyArray<{ kind: string; id: string }>;
    endUnsaved(id: string): boolean;
    end(kind: "agent" | "mcp", id: string): void;
  }
  const fake = (live: Array<{ kind: string; id: string }>): FakeCreds => {
    const c: FakeCreds = {
      live,
      unsaved: new Set(),
      listeners: new Set(),
      onChange: (f) => (c.listeners.add(f as never), () => void c.listeners.delete(f as never)),
      list: () => c.live,
      endUnsaved: (id) => c.unsaved.has(id),
      end: (kind, id) => {
        c.live = c.live.filter((x) => x.id !== id);
        for (const f of c.listeners) f({ kind, id, change: "ended" });
      },
    };
    return c;
  };
  const mcpJob = (id: string): JobView =>
    ({
      id: "j",
      owner: { kind: "mcp", id },
      via: { plugin: `${ID}@1.0.0` },
      project: "p1",
      rights: rightsFor({ invoker: { kind: "mcp", id, scopes: ["project.read"], projects: "*" }, grants: [DATA_RW], class: `mcp:${id}` }),
    }) as unknown as JobView;

  test("restart: holders of credentials ended before the start are swept at register and never handed out again", () => {
    const creds = fake([{ kind: "mcp", id: "LIVE" }]);
    const s = standalone(creds);
    for (const h of ["cred-mcp-GONE", "cred-mcp-LIVE", "owner"]) mkdirSync(s.dir(h), { recursive: true });
    // Before the engine starts (a recovered job may dispatch before `watch`).
    s.register();
    expect([existsSync(s.dir("cred-mcp-GONE")), existsSync(s.dir("cred-mcp-LIVE")), existsSync(s.dir("owner"))]).toEqual([false, true, true]);
    // A recovered job of the ended credential gets no directory, and none is made.
    expect(s.host.dataDirOf(mcpJob("GONE"))).toBeUndefined();
    expect(existsSync(s.dir("cred-mcp-GONE"))).toBe(false);
    expect(s.host.dataDirOf(mcpJob("LIVE"))?.path).toBe(s.dir("cred-mcp-LIVE"));
  });

  test("an incomplete holder mapping removes nothing it cannot judge: a failed root lookup, or no list", async () => {
    // The session table is missing here, so every root lookup fails: an agent credential's
    // holder is unknown and the sweep keeps every session holder, but an MCP credential that
    // is not live is still known ended: swept, and never handed out.
    const creds = fake([{ kind: "agent", id: "CHILD" }]);
    const s = standalone(creds);
    s.control.db.exec("DROP TABLE IF EXISTS sessions");
    for (const h of ["session-ROOT", "session-CHILD", "cred-mcp-GONE"]) mkdirSync(s.dir(h), { recursive: true });
    s.register();
    expect([existsSync(s.dir("session-ROOT")), existsSync(s.dir("session-CHILD")), existsSync(s.dir("cred-mcp-GONE"))]).toEqual([true, true, false]);
    expect(s.host.dataDirOf(mcpJob("GONE"))).toBeUndefined();
    expect(existsSync(s.dir("cred-mcp-GONE"))).toBe(false);
    // An end seen without a list never marks its holder: nothing is removed by the drain.
    const listless = standalone();
    mkdirSync(listless.dir("session-ROOT"), { recursive: true });
    const listeners = new Set<(c: never) => void>();
    listless.host.watch({ credentials: { onChange: (f) => (listeners.add(f), () => void listeners.delete(f)) } });
    for (const f of listeners) f({ kind: "agent", id: "ROOT", change: "ended" } as never);
    await Effect.runPromise(listless.host.authorityChanged("agent:ROOT"));
    expect(existsSync(listless.dir("session-ROOT"))).toBe(true);
  });

  test("an end not yet written keeps the data until it is durable", async () => {
    const creds = fake([{ kind: "mcp", id: "M" }]);
    const s = standalone(creds, 200);
    s.register();
    mkdirSync(s.dir("cred-mcp-M"), { recursive: true });
    s.host.watch({ credentials: creds });
    creds.unsaved.add("M");
    creds.end("mcp", "M");
    // The drain waits for the end to be written; it times out with nothing removed.
    await Effect.runPromise(s.host.authorityChanged("mcp:M"));
    expect(existsSync(s.dir("cred-mcp-M"))).toBe(true);
    // Not handed out meanwhile either.
    expect(s.host.dataDirOf(mcpJob("M"))).toBeUndefined();
    // Once written, the next drain removes it.
    creds.unsaved.delete("M");
    await Effect.runPromise(s.host.authorityChanged("mcp:M"));
    expect(existsSync(s.dir("cred-mcp-M"))).toBe(false);
  });

  test("a credential minted for an ended tree (a resumed child) lives again: its data is handed out and not removed", async () => {
    const creds = fake([]);
    const s = standalone(creds, 200);
    const tree = await agentTree(s.control, s.sd);
    s.register();
    s.host.watch({ credentials: creds });
    mkdirSync(s.dir(`session-${tree.root}`), { recursive: true });
    // The root's credential ends with no other credential of the tree live: the holder ends.
    for (const f of creds.listeners) f({ kind: "agent", id: tree.root, change: "ended" });
    const childJob = {
      id: "c",
      owner: { kind: "agent", id: tree.child },
      via: { plugin: `${ID}@1.0.0` },
      project: "p1",
      rights: rightsFor({ invoker: { kind: "agent", id: tree.child, scopes: ["project.read"], projects: "*" }, grants: [DATA_RW], class: `agent:${tree.root}`, sessionRoot: "br2" }),
    } as unknown as JobView;
    expect(s.host.dataDirOf(childJob)).toBeUndefined();
    // The child is resumed: its credential is minted under the same root.
    creds.live = [{ kind: "agent", id: tree.child }];
    for (const f of creds.listeners) f({ kind: "agent", id: tree.child, change: "minted" });
    expect(s.host.dataDirOf(childJob)?.path).toBe(s.dir(`session-${tree.root}`));
    // A drain of the class (the mint's bump, or one still pending from the end) keeps it.
    await Effect.runPromise(s.host.authorityChanged(`agent:${tree.root}`));
    expect(existsSync(s.dir(`session-${tree.root}`))).toBe(true);
  });

  test("an end replayed after the start: the drain waits for the recovered job, then removes the data", async () => {
    const r = await rig();
    const { credential } = r.creds.mint(CONSOLE, { kind: "mcp", label: "m", scopes: ["project.read"], projects: ["p1"] });
    const o: RunOpts = { owner: { kind: "mcp", id: credential.id }, project: "p1" };
    const data = r.host.dataDirOf(r.jobOf(o))!.path;
    const j = r.jobOf(o);
    const v = await run(r.engine.submit(o.owner, { kind: "test.echo", params: { value: { op: "sleep", ms: 1500 } }, via: j.via!, rights: j.rights!, project: "p1" }));
    await until(() => r.engine.list({ state: ["running"], limit: 10 }).jobs.some((x) => x.id === v.id));
    r.creds.end({ kind: "mcp", id: credential.id }, "owner");
    // While its job runs, the data stays.
    await new Promise((x) => setTimeout(x, 300));
    expect(existsSync(data)).toBe(true);
    await run(r.engine.wait([v.id], { timeoutMs: 20_000 }));
    await until(() => !existsSync(data));
  });

  test("third review: a cached view ends at the first credential's expiry (no change event comes with the clock)", () => {
    let now = 1000;
    const creds = fake([{ kind: "mcp", id: "M", createdAt: 0, idleExpiryS: 1_000_000, absoluteExpiryAt: 2000 } as never]);
    const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-clock-")));
    const control = openControlStore(sd, { serverId: "sid-test", checkpoint: false });
    cleanups.push(async () => {
      await control.close();
      rmSync(sd, { recursive: true, force: true });
    });
    const host = makePluginHost({ serverData: sd, control, tables: new PluginTables(control), credentials: creds, clock: () => now });
    expect(host.dataDirOf(mcpJob("M"))).toBeDefined();
    // It expires by the clock: the list no longer has it, and no change was told.
    now = 2500;
    creds.live = [];
    expect(host.dataDirOf(mcpJob("M"))).toBeUndefined();
  });

  test("third review: the drain finds a running job by its rights' class, on every page", async () => {
    const creds = fake([]);
    const s = standalone(creds, 300);
    s.register();
    s.host.watch({ credentials: creds });
    mkdirSync(s.dir("session-ROOT"), { recursive: true });
    // A child's job of tree ROOT still runs; its session row is gone (its class now reads as
    // its own), and 500 other running jobs come first.
    const rights = rightsFor({ invoker: { kind: "agent", id: "CHILD", scopes: ["project.read"], projects: "*" }, grants: [DATA_RW], class: "agent:ROOT", sessionRoot: "br2" });
    const childJob = { id: "c", family: "plugin", state: "running", owner: { kind: "agent", id: "CHILD" }, via: { plugin: `${ID}@1.0.0` }, rights };
    const others = Array.from({ length: 500 }, (_, i) => ({ id: `o${i}`, family: "other", state: "running", owner: { kind: "mcp", id: "X" } }));
    let running: unknown[] = [...others, childJob];
    const list = (o: { cursor?: string; limit: number }) => {
      const at = o.cursor === undefined ? 0 : Number(o.cursor);
      const page = running.slice(at, at + o.limit);
      return { jobs: page, ...(at + o.limit < running.length ? { next: String(at + o.limit) } : {}) };
    };
    s.host.bind({ onDone: () => () => {}, list, workers: () => ({ warm: [] }), retireWarm: () => {} } as unknown as JobEngine);
    for (const f of creds.listeners) f({ kind: "agent", id: "ROOT", change: "ended" });
    // The drain waits for it (and times out): the directory stays.
    await Effect.runPromise(s.host.authorityChanged("agent:ROOT"));
    expect(existsSync(s.dir("session-ROOT"))).toBe(true);
    // Once it ended, the next drain removes it.
    running = others;
    await Effect.runPromise(s.host.authorityChanged("agent:ROOT"));
    expect(existsSync(s.dir("session-ROOT"))).toBe(false);
  });

  test("third review: a view that confirms the tree live wins over its mark (a mint whose lookup failed)", async () => {
    const creds = fake([]);
    const s = standalone(creds);
    const tree = await agentTree(s.control, s.sd);
    s.register();
    s.host.watch({ credentials: creds });
    for (const f of creds.listeners) f({ kind: "agent", id: tree.root, change: "ended" });
    const childJob = {
      id: "c",
      owner: { kind: "agent", id: tree.child },
      via: { plugin: `${ID}@1.0.0` },
      project: "p1",
      rights: rightsFor({ invoker: { kind: "agent", id: tree.child, scopes: ["project.read"], projects: "*" }, grants: [DATA_RW], class: `agent:${tree.root}`, sessionRoot: "br2" }),
    } as unknown as JobView;
    // The child's credential is minted while the session table cannot be read.
    s.control.db.exec("ALTER TABLE sessions RENAME TO sessions_away");
    creds.live = [{ kind: "agent", id: tree.child }];
    for (const f of creds.listeners) f({ kind: "agent", id: tree.child, change: "minted" });
    s.control.db.exec("ALTER TABLE sessions_away RENAME TO sessions");
    // The lookup works again: the tree is live, its data is handed out.
    expect(s.host.dataDirOf(childJob)?.path).toBe(s.dir(`session-${tree.root}`));
  });

  test("fourth review: the drain keeps a holder a running cold process was granted, whatever its job's stamped class", async () => {
    const creds = fake([]);
    const s = standalone(creds, 300);
    const tree = await agentTree(s.control, s.sd);
    // The probe, installed by hand (as `rig` does).
    const full = join(s.sd, "plugins", "store", "@test", "probe", "1.0.0-t");
    mkdirSync(dirname(full), { recursive: true });
    cpSync(FIXTURE, full, { recursive: true });
    new PluginTables(s.control).addPlugin({ id: ID, version: "1.0.0", source: "registry", treeHash: "t", dir: "store/@test/probe/1.0.0-t", kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 });
    let family: { program(job: JobView, key?: string): unknown } | undefined;
    s.host.register({ registerFamily: (f: never) => void (family = f), registerKind: () => {} } as unknown as Parameters<PluginHost["register"]>[0]);
    s.host.watch({ credentials: creds });
    // The child's rights were stamped while its root could not be looked up (its own class);
    // at spawn the lookup works and the process is granted the tree's directory.
    const job = {
      id: "cold1",
      family: "plugin",
      state: "running",
      owner: { kind: "agent", id: tree.child },
      via: { plugin: `${ID}@1.0.0` },
      project: "p1",
      rights: rightsFor({ invoker: { kind: "agent", id: tree.child, scopes: ["project.read"], projects: "*" }, grants: [DATA_RW], class: `agent:${tree.child}`, sessionRoot: "br2" }),
    } as unknown as JobView;
    creds.live = [{ kind: "agent", id: tree.child }];
    for (const f of creds.listeners) f({ kind: "agent", id: tree.child, change: "minted" });
    family!.program(job);
    expect(existsSync(s.dir(`session-${tree.root}`))).toBe(true);
    const done = new Set<(j: JobView) => void>();
    let running: JobView[] = [job];
    s.host.bind({ onDone: (f: (j: JobView) => void) => (done.add(f), () => void done.delete(f)), list: () => ({ jobs: running }), workers: () => ({ warm: [] }), retireWarm: () => {} } as unknown as JobEngine);
    // The tree's last credential ends while the cold process runs: its directory stays.
    creds.end("agent", tree.child);
    await Effect.runPromise(s.host.authorityChanged(`agent:${tree.root}`));
    expect(existsSync(s.dir(`session-${tree.root}`))).toBe(true);
    // The job ends: the next drain removes it.
    running = [];
    for (const f of done) f({ ...job, state: "succeeded" } as JobView);
    await Effect.runPromise(s.host.authorityChanged(`agent:${tree.root}`));
    expect(existsSync(s.dir(`session-${tree.root}`))).toBe(false);
  });
});
