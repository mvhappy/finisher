// A session's role is pinned to the definition it started with (8J Task 12 review;
// plugins-first-class §4.1): agent 0025's `roleSnapshot` keeps its rules, prompt and spawn roles,
// so a changed role never silently swaps any of them (`roleChanged`, `pinned: true`). A role whose
// pack is removed, disabled or revoked fails closed: every call is denied (`role.unreadable`),
// whatever was stored. A session from agent formats 22 to 24 (a recorded hash, no snapshot) runs
// the updated definition and says so (`roleChanged`, `pinned: false`). A reader below 25 refuses
// the database, so a rollback never enforces the current role over a stored one.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { canonicalSha256 } from "@finisher/fin-node";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { sessionControlLine } from "../src/agent/console.ts";
import { credentialPath } from "../src/agent/credentials.ts";
import { inMemoryPackContent, type InMemoryPack, type PackContent } from "../src/agent/definitions/pack-content.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { ROLE_UNAVAILABLE_PROMPT, sessionEnvironment } from "../src/agent/session-environment.ts";
import { ChainRegistry, CONTROL_CHAINS } from "../src/control/migrations.ts";
import { controlDbPath, openControlStore } from "../src/control/db.ts";
import { settingsPath } from "../src/config.ts";
import { agentsPack, ROLES_DIR } from "./support/agents-pack.ts";
import { AgentServer } from "./support/agent-server.ts";
import { type Exit, ok } from "./support/ndjson-client.ts";

const PACK = "@third/clips";
const ROLE = `${PACK}:cutter`;

let tmp: string;
let serverData: string;
let server: AgentServer | undefined;
const hooks = process.env.FIN_TEST_HOOKS;

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
const TWO_TURNS: FakeScript = {
  name: "two-turns",
  turns: [
    [{ emit: [msg("first")] }, { awaitAnswer: "never" }],
    [{ emit: [msg("second")] }, { awaitAnswer: "never" }],
  ],
};

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "f12p-"));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});
afterEach(async () => {
  await server?.stop();
  server = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

const bundledRole = (name: string) => JSON.parse(readFileSync(new URL(`${name}.json`, ROLES_DIR), "utf8")) as Record<string, unknown> & { prompt: { text: string; skills: string[] } };
const roleDef = (name: string, more: Record<string, unknown> = {}) => {
  const { spawn: _spawn, ...editor } = bundledRole("editor");
  return { ...editor, name, title: name, ...more };
};
const promptOf = (text: string) => ({ ...bundledRole("editor").prompt, text });

/** `@finisher/agents` (unless `bundled: false`, as when an owner disables it) and `packs`, swappable mid-session. */
function mutablePacks(initial: readonly InMemoryPack[]): { content: PackContent; set: (next: readonly InMemoryPack[], o?: { bundled?: boolean }) => void } {
  let cur = inMemoryPackContent([agentsPack(), ...initial]);
  return {
    content: { prompts: () => cur.prompts(), roles: () => cur.roles(), skills: () => cur.skills() },
    set: (next, o = {}) => {
      cur = inMemoryPackContent([...(o.bundled === false ? [] : [agentsPack()]), ...next]);
    },
  };
}

async function boot(packContent: PackContent) {
  writeFileSync(settingsPath(serverData), JSON.stringify({ privacy: { diagnostics: "off" } }));
  server = new AgentServer(serverData, { timers: false, fakeScripts: [TWO_TURNS], packContent });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  return { local, projectId };
}

async function startRunning(local: Awaited<ReturnType<typeof boot>>["local"], projectId: string, role: string) {
  const s = ok<{ sessionInfo: Session }>(await local.call("agent.session.start", { projectId, harness: "fake", role, mode: "draft", prompt: "go" })).sessionInfo;
  await expect.poll(() => server!.core.store.get(s.id)?.status, { timeout: 8000 }).toBe("running");
  return { session: s, client: await server!.agent(credentialPath(server!.core.store.root, s.id)) };
}

async function interrupt(local: Awaited<ReturnType<typeof boot>>["local"], id: string) {
  ok(await local.call("agent.session.interrupt", { sessionId: id }));
  await expect.poll(() => server!.core.store.get(id)?.status, { timeout: 8000 }).toBe("interrupted");
}

const errOf = (e: Exit) => (e.ok ? undefined : e.error);
const checkpoint = (client: { call: (m: string, p: unknown) => Promise<Exit> }, projectId: string, branch: string, n: number) =>
  client.call("history.checkpoint", { projectId, branch, name: `c${n}`, txId: `01T${String(n).padStart(23, "0")}`, author: "someone" });

const UNREADABLE = { code: "RULE_DENIED", details: { rule: "role.unreadable", layer: "role" } };

/** The fake harness's system prompt for `s` as the server's catalogue builds it now. */
async function systemOf(s: Session): Promise<string> {
  const env = sessionEnvironment({ roles: server!.agents.roleCatalogue, topics: new Map(), finPath: "fin", server: "sock", projectDirOf: () => join(tmp, "P") });
  return (await env.prepare(s)).system;
}

const roleNotices = (id: string) =>
  server!.core.store
    .nodes(id, 1, 200)
    .filter((n) => n.kind === "notice" && (n.payload as { roleChanged?: unknown } | undefined)?.roleChanged !== undefined)
    .map((n) => n.payload);

describe("a session's role pinned at start (agent 0025 roleSnapshot)", () => {
  test("disabled_pack_fails_closed: a role with no rules, its pack disabled, denies every call; resume reports it", async () => {
    const v1 = roleDef("cutter", { rules: [] });
    const packs = mutablePacks([{ pack: PACK, source: "registry", roles: [v1] }]);
    const { local, projectId } = await boot(packs.content);
    const { session, client } = await startRunning(local, projectId, ROLE);
    // While the pack is enabled, nothing in the role layer denies it.
    ok(await checkpoint(client, projectId, session.rootBranch!, 1));
    // Disabled (a revoked or removed pack is not listed either): every call is denied, the snapshot notwithstanding.
    packs.set([]);
    expect(errOf(await checkpoint(client, projectId, session.rootBranch!, 2))).toMatchObject(UNREADABLE);
    await interrupt(local, session.id);
    const resumed = ok<{ sessionInfo: Session; notice?: string; roleChange?: unknown }>(await local.call("agent.session.resume", { sessionId: session.id, prompt: "continue" }));
    expect(resumed.notice).toBe("roleChanged");
    expect(resumed.roleChange).toEqual({ pinned: true, available: false });
    expect(sessionControlLine(resumed as never, "resume").err).toMatch(/no longer available.*every call is denied/);
    await expect.poll(() => server!.core.store.get(session.id)?.status, { timeout: 8000 }).toBe("running");
    expect(roleNotices(session.id)).toEqual([{ roleChanged: { roleId: ROLE, recordedSha256: canonicalSha256(JSON.stringify(v1)), pinned: true } }]);
    expect(errOf(await checkpoint(client, projectId, session.rootBranch!, 3))).toMatchObject(UNREADABLE);
    // Enabled again (unchanged): the pinned definition applies again.
    packs.set([{ pack: PACK, source: "registry", roles: [v1] }]);
    ok(await checkpoint(client, projectId, session.rootBranch!, 4));
  });

  test("changed_role_keeps_rules_prompt_and_spawn: an updated role never swaps the pinned rules, system prompt or spawn roles", async () => {
    const deny = { id: "pack.checkpoint", effect: "deny", command: "checkpoint" };
    const v1 = roleDef("cutter", { rules: [deny], prompt: promptOf("PROMPT-V1"), spawn: { roles: ["helper"] } });
    const v2 = roleDef("cutter", { rules: [], prompt: promptOf("PROMPT-V2"), spawn: { roles: ["other"] } });
    const helper = roleDef("helper");
    const other = roleDef("other");
    const packs = mutablePacks([{ pack: PACK, source: "registry", roles: [v1, helper, other] }]);
    const { local, projectId } = await boot(packs.content);
    const { session, client } = await startRunning(local, projectId, ROLE);
    expect(await systemOf(session)).toContain("PROMPT-V1");

    packs.set([{ pack: PACK, source: "registry", roles: [v2, helper, other] }]);
    // Rules: v1's deny still applies.
    expect(errOf(await checkpoint(client, projectId, session.rootBranch!, 1))).toMatchObject({ code: "RULE_DENIED", details: { rule: "pack.checkpoint", layer: "role" } });
    // The system prompt a reopened harness gets: v1's.
    const prompt = await systemOf(session);
    expect(prompt).toContain("PROMPT-V1");
    expect(prompt).not.toContain("PROMPT-V2");
    // Spawn roles: v1's list, not v2's.
    const spawn = (r: string) => client.call("agent.session.start", { projectId, role: r, prompt: `a ${r}`, harness: "fake" });
    ok(await spawn("helper"));
    expect(errOf(await spawn("other"))).toMatchObject({ code: "ROLE_UNKNOWN", details: { role: "other", roles: ["helper"] } });

    await interrupt(local, session.id);
    const resumed = ok<{ sessionInfo: Session; notice?: string; roleChange?: unknown }>(await local.call("agent.session.resume", { sessionId: session.id, prompt: "continue" }));
    expect(resumed.notice).toBe("roleChanged");
    expect(resumed.roleChange).toEqual({ pinned: true, available: true });
    expect(sessionControlLine(resumed as never, "resume").err).toMatch(/keeps the definition it started with/);
    await expect.poll(() => server!.core.store.get(session.id)?.status, { timeout: 8000 }).toBe("running");
    expect(roleNotices(session.id)).toEqual([
      { roleChanged: { roleId: ROLE, recordedSha256: canonicalSha256(JSON.stringify(v1)), currentSha256: canonicalSha256(JSON.stringify(v2)), pinned: true } },
    ]);
    // The snapshot is the whole role as it started.
    const db = new DatabaseSync(controlDbPath(serverData));
    try {
      const row = db.prepare("SELECT roleSnapshot FROM sessions WHERE id = ?").get(session.id) as { roleSnapshot: string };
      expect(JSON.parse(row.roleSnapshot)).toMatchObject({ id: ROLE, sha256: canonicalSha256(JSON.stringify(v1)), prompt: { text: "PROMPT-V1" }, spawn: { roles: ["helper"] }, rules: [{ id: "pack.checkpoint" }] });
    } finally {
      db.close();
    }
  });

  test("unpinned_session_from_format_24: a recorded hash with no snapshot runs the updated role and says so (pinned: false)", async () => {
    const deny = { id: "pack.checkpoint", effect: "deny", command: "checkpoint" };
    const v1 = roleDef("cutter", { rules: [deny], prompt: promptOf("PROMPT-V1") });
    const v2 = roleDef("cutter", { rules: [], prompt: promptOf("PROMPT-V2") });
    const packs = mutablePacks([{ pack: PACK, source: "registry", roles: [v1] }]);
    const { local, projectId } = await boot(packs.content);
    const { session, client } = await startRunning(local, projectId, ROLE);
    // As a session a format 22 to 24 server started: recorded id and hash, no snapshot.
    const db = new DatabaseSync(controlDbPath(serverData));
    try {
      db.prepare("UPDATE sessions SET roleSnapshot = NULL WHERE id = ?").run(session.id);
    } finally {
      db.close();
    }
    // Unchanged: v1 applies as before.
    expect(errOf(await checkpoint(client, projectId, session.rootBranch!, 1))).toMatchObject({ code: "RULE_DENIED", details: { rule: "pack.checkpoint" } });

    packs.set([{ pack: PACK, source: "registry", roles: [v2] }]);
    ok(await checkpoint(client, projectId, session.rootBranch!, 2));
    expect(await systemOf(session)).toContain("PROMPT-V2");
    await interrupt(local, session.id);
    const resumed = ok<{ sessionInfo: Session; notice?: string; roleChange?: unknown }>(await local.call("agent.session.resume", { sessionId: session.id, prompt: "continue" }));
    expect(resumed.notice).toBe("roleChanged");
    expect(resumed.roleChange).toEqual({ pinned: false, available: true });
    const line = sessionControlLine(resumed as never, "resume").err ?? "";
    expect(line).toMatch(/updated definition/);
    expect(line).not.toMatch(/keeps the definition it started with/);
    await expect.poll(() => server!.core.store.get(session.id)?.status, { timeout: 8000 }).toBe("running");
    expect(roleNotices(session.id)).toEqual([
      { roleChanged: { roleId: ROLE, recordedSha256: canonicalSha256(JSON.stringify(v1)), currentSha256: canonicalSha256(JSON.stringify(v2)), pinned: false } },
    ]);
    // Disabled: an unpinned session fails closed too.
    packs.set([]);
    expect(errOf(await checkpoint(client, projectId, session.rootBranch!, 3))).toMatchObject(UNREADABLE);
  });
});

describe("an unreadable pin", () => {
  test("corrupt_snapshot_reported_unavailable: every call is denied and resume says the role is unavailable, not kept", async () => {
    const v1 = roleDef("cutter", { rules: [] });
    const packs = mutablePacks([{ pack: PACK, source: "registry", roles: [v1] }]);
    const { local, projectId } = await boot(packs.content);
    const { session, client } = await startRunning(local, projectId, ROLE);
    const db = new DatabaseSync(controlDbPath(serverData));
    try {
      db.prepare("UPDATE sessions SET roleSnapshot = '{' WHERE id = ?").run(session.id);
    } finally {
      db.close();
    }
    // The role is unchanged and loaded, but the pin does not read back: fails closed.
    expect(errOf(await checkpoint(client, projectId, session.rootBranch!, 1))).toMatchObject(UNREADABLE);
    await interrupt(local, session.id);
    const resumed = ok<{ sessionInfo: Session; notice?: string; roleChange?: unknown }>(await local.call("agent.session.resume", { sessionId: session.id, prompt: "continue" }));
    expect(resumed.notice).toBe("roleChanged");
    expect(resumed.roleChange).toEqual({ pinned: true, available: false });
    const line = sessionControlLine(resumed as never, "resume").err ?? "";
    expect(line).toMatch(/every call is denied/);
    expect(line).not.toMatch(/keeps the definition/);
    await expect.poll(() => server!.core.store.get(session.id)?.status, { timeout: 8000 }).toBe("running");
    expect(roleNotices(session.id)).toEqual([{ roleChanged: { roleId: ROLE, recordedSha256: canonicalSha256(JSON.stringify(v1)), pinned: true } }]);
  });
});

describe("the bundled pack disabled", () => {
  test("bundled_role_gone_fails_closed_on_resume: a bundled editor session resumes, reports its role unavailable and is denied every call", async () => {
    const packs = mutablePacks([]);
    const { local, projectId } = await boot(packs.content);
    const { session, client } = await startRunning(local, projectId, "editor");
    expect(session.roleId).toBe("@finisher/agents:editor");
    await interrupt(local, session.id);
    packs.set([], { bundled: false });
    // Its system text is the fixed one: never a throw (`NAME_UNQUALIFIED` for the default's short name).
    expect(await systemOf(session)).toBe(ROLE_UNAVAILABLE_PROMPT);
    const resumed = ok<{ sessionInfo: Session; notice?: string; roleChange?: unknown }>(await local.call("agent.session.resume", { sessionId: session.id, prompt: "continue" }));
    expect(resumed.notice).toBe("roleChanged");
    expect(resumed.roleChange).toEqual({ pinned: true, available: false });
    // The resumed run opens and keeps running (it is not interrupted again by a failed open).
    await expect.poll(() => server!.core.store.get(session.id)?.status, { timeout: 8000 }).toBe("running");
    await expect.poll(() => roleNotices(session.id).length, { timeout: 8000 }).toBe(1);
    expect(server!.core.store.get(session.id)?.status).toBe("running");
    expect(errOf(await checkpoint(client, projectId, session.rootBranch!, 1))).toMatchObject(UNREADABLE);
  });
});

describe("a pin whose rules do not validate", () => {
  test("invalid_rule_in_snapshot_fails_closed: a stored rule without command or effect makes the pin unreadable", async () => {
    const v1 = roleDef("cutter", { rules: [] });
    const packs = mutablePacks([{ pack: PACK, source: "registry", roles: [v1] }]);
    const { local, projectId } = await boot(packs.content);
    const { session, client } = await startRunning(local, projectId, ROLE);
    ok(await checkpoint(client, projectId, session.rootBranch!, 1));
    const db = new DatabaseSync(controlDbPath(serverData));
    try {
      const row = db.prepare("SELECT roleSnapshot FROM sessions WHERE id = ?").get(session.id) as { roleSnapshot: string };
      const snap = JSON.parse(row.roleSnapshot) as { rules: unknown[] };
      for (const bad of [{}, { id: "x", effect: "deny" }, { id: "x", effect: "maybe", command: "checkpoint", layer: "role", source: "role:x", createdAt: 0 }]) {
        db.prepare("UPDATE sessions SET roleSnapshot = ? WHERE id = ?").run(JSON.stringify({ ...snap, rules: [bad] }), session.id);
        expect(server!.core.store.roleRecords.snapshotOf(session.id), JSON.stringify(bad)).toBe("corrupt");
      }
    } finally {
      db.close();
    }
    expect(errOf(await checkpoint(client, projectId, session.rootBranch!, 2))).toMatchObject(UNREADABLE);
  });
});

describe("agent migration 0025 (rollback)", () => {
  test("a_reader_at_24_is_refused: a server that does not pin roles never opens a database whose sessions rely on it", async () => {
    const agent = CONTROL_CHAINS.get("agent")!;
    const core = CONTROL_CHAINS.get("core")!;
    expect(agent).toMatchObject({ formatVersion: 25, minReaderVersion: 25 });
    const dir = mkdtempSync(join(tmpdir(), "agent-0025-"));
    try {
      await openControlStore(dir, { serverId: "sid-1", checkpoint: false }).close();
      const format24 = new ChainRegistry();
      format24.register("core", core.migrations, core);
      format24.register("agent", agent.migrations.slice(0, 24), { formatVersion: 24, minReaderVersion: 23 });
      let err: unknown;
      try {
        openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: format24 });
      } catch (e) {
        err = e;
      }
      expect(err).toMatchObject({ code: "CONTROL_DB_TOO_NEW", details: { chains: [{ chain: "agent", minReaderVersion: 25, readerVersion: 24 }] } });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
