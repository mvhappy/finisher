// Session's record of role and saved-prompt id and hash (8J Task 12; plugins-first-class §4.1).
//
// - A session records its role's qualified id and RFC 8785 hash (`roleId`, `roleSha256`), and when
//   started from a saved prompt its prompt's id and hash (`promptId`, `promptSha256`), exposed on
//   `Session` (`agent.session.start|get|list|resume`) while `Session.role` keeps the local name.
// - On resume when the role's hash changed, the session keeps its recorded id/hash, stored tool
//   allow-set (agent 0010) and pinned role definition (agent 0025), never refuses, and reports
//   `roleChanged` (`notice` and `roleChange` on `agent.session.resume` and a `notice` node
//   `{ roleChanged: { roleId, recordedSha256, currentSha256?, pinned } }` on the resumed run).
//   A disabled pack and sessions without a pin: `agent-session-role-pin.test.ts`.
// - The diagnostics journal stays unchanged (no new free text; `agent.session` keeps `AGENT_ROLES`
//   or `other`).
// - Pre-migration sessions with NULL ids/hashes read cleanly and pass schema decode.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Session } from "@finisher/contracts";
import { canonicalSha256 } from "@finisher/fin-node";
import { Schema } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { sessionLine } from "../src/agent/console.ts";
import { credentialPath } from "../src/agent/credentials.ts";
import { inMemoryPackContent, type InMemoryPack, type PackContent } from "../src/agent/definitions/pack-content.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { BUNDLED_ROLES } from "../src/agent/roles.ts";
import { AgentStore } from "../src/agent/store.ts";
import { settingsPath } from "../src/config.ts";
import { controlDbPath, openControlStore } from "../src/control/db.ts";
import { CONTROL_CHAINS } from "../src/control/migrations.ts";
import { AGENT_MIGRATIONS } from "../src/control/migrations/agent/index.ts";
import { agentEntries } from "./support/agent-journal.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, type Exit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

const BUNDLED_ROLES_DIR = new URL("../src/agent/roles/", import.meta.url);
const BUNDLED_PROMPTS_DIR = new URL("../src/agent/prompts/", import.meta.url);
const PACK = "@third/clips";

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
  tmp = mkdtempSync(join(tmpdir(), "f12-"));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});
afterEach(async () => {
  await server?.stop();
  server = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

const bundledRole = (name: string) => JSON.parse(readFileSync(new URL(`${name}.json`, BUNDLED_ROLES_DIR), "utf8")) as Record<string, unknown>;
const roleDef = (name: string, more: Record<string, unknown> = {}) => {
  const { spawn: _spawn, ...editor } = bundledRole("editor");
  return { ...editor, name, title: name, ...more };
};
const promptDef = (name: string, more: Record<string, unknown> = {}) => ({
  name,
  title: `Prompt ${name}`,
  role: "editor",
  mode: "draft",
  template: "Tighten the {{scope}} pass",
  params: [{ name: "scope", type: "enum", values: ["intro", "outro"], default: "intro" }],
  ...more,
});

/** Mutable pack content so a test can swap a pack's role definition or disable it mid-session. */
function mutablePacks(initial: readonly InMemoryPack[]): { content: PackContent; set: (next: readonly InMemoryPack[]) => void } {
  let cur = inMemoryPackContent(initial);
  return {
    content: {
      prompts: () => cur.prompts(),
      roles: () => cur.roles(),
      skills: () => cur.skills(),
    },
    set: (next) => {
      cur = inMemoryPackContent(next);
    },
  };
}

async function boot(packContent: PackContent, o: { diagnostics?: boolean; savedPrompts?: unknown[] } = {}) {
  writeFileSync(
    settingsPath(serverData),
    JSON.stringify({
      privacy: { diagnostics: o.diagnostics === true ? "on" : "off" },
      ...(o.savedPrompts === undefined ? {} : { agents: { savedPrompts: o.savedPrompts } }),
    }),
  );
  server = new AgentServer(serverData, { timers: false, fakeScripts: [TWO_TURNS], packContent });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaa0", 0, [addAsset()])));
  return { local, projectId };
}

const errOf = (e: Exit) => (e.ok ? undefined : e.error);

const dbRow = (sessionId: string) => {
  const db = new DatabaseSync(controlDbPath(serverData));
  try {
    return db
      .prepare("SELECT role, roleId, roleSha256, promptId, promptSha256, tools, roleSnapshot FROM sessions WHERE id = ?")
      .get(sessionId) as {
      role: string;
      roleId: string | null;
      roleSha256: string | null;
      promptId: string | null;
      promptSha256: string | null;
      tools: string | null;
      roleSnapshot: string | null;
    };
  } finally {
    db.close();
  }
};

describe("session record of role and prompt id and hash", () => {
  test("session_from_prompt_records_both: records role and prompt id and hash on Session and in control.db", async () => {
    const cutter = roleDef("cutter");
    const packPrompt = promptDef("cut", { role: "cutter", template: "Cut the {{scope}}" });
    const ownerPrompt = promptDef("custom", { template: "Owner custom {{scope}}" });
    const packs = mutablePacks([{ pack: PACK, source: "registry", roles: [cutter], prompts: [packPrompt] }]);
    const { local, projectId } = await boot(packs.content, { savedPrompts: [ownerPrompt] });

    // 1. Pack saved prompt targeting pack role
    const fromPack = ok<{ sessionInfo: Session }>(
      await local.call("agent.savedPrompt.run", { projectId, name: `${PACK}:cut`, harness: "fake", params: { scope: "outro" } }),
    ).sessionInfo;
    const cutterHash = canonicalSha256(JSON.stringify(cutter));
    const packPromptHash = canonicalSha256(JSON.stringify(packPrompt));
    expect(fromPack.role).toBe("cutter");
    expect(fromPack.roleId).toBe(`${PACK}:cutter`);
    expect(fromPack.roleSha256).toBe(cutterHash);
    expect(fromPack.promptId).toBe(`${PACK}:cut`);
    expect(fromPack.promptSha256).toBe(packPromptHash);
    expect(dbRow(fromPack.id)).toMatchObject({
      role: "cutter",
      roleId: `${PACK}:cutter`,
      roleSha256: cutterHash,
      promptId: `${PACK}:cut`,
      promptSha256: packPromptHash,
    });

    // 2. Bundled host saved prompt (`make-shorts`, whose role is `clip-finder`)
    const makeShortsRaw = readFileSync(new URL("make-shorts.json", BUNDLED_PROMPTS_DIR), "utf8");
    const makeShortsHash = canonicalSha256(makeShortsRaw);
    const fromBundle = ok<{ sessionInfo: Session }>(
      await local.call("agent.savedPrompt.run", { projectId, name: "make-shorts", harness: "fake" }),
    ).sessionInfo;
    expect(fromBundle.role).toBe("clip-finder");
    expect(fromBundle.roleId).toBe("@finisher/agents:clip-finder");
    expect(fromBundle.roleSha256).toBe(BUNDLED_ROLES.get("clip-finder")!.sha256);
    expect(fromBundle.promptId).toBe("@finisher/agents:make-shorts");
    expect(fromBundle.promptSha256).toBe(makeShortsHash);

    // 3. Owner settings saved prompt (bare id, canonical hash)
    const fromSettings = ok<{ sessionInfo: Session }>(
      await local.call("agent.savedPrompt.run", { projectId, name: "custom", harness: "fake" }),
    ).sessionInfo;
    expect(fromSettings.promptId).toBe("custom");
    expect(fromSettings.promptSha256).toBe(canonicalSha256(JSON.stringify(ownerPrompt)));

    // 4. Direct session start (no saved prompt): role recorded, prompt fields absent
    const direct = ok<{ sessionInfo: Session }>(
      await local.call("agent.session.start", { projectId, harness: "fake", role: `${PACK}:cutter`, mode: "draft" }),
    ).sessionInfo;
    expect(direct.role).toBe("cutter");
    expect(direct.roleId).toBe(`${PACK}:cutter`);
    expect(direct.roleSha256).toBe(cutterHash);
    expect(direct.promptId).toBeUndefined();
    expect(direct.promptSha256).toBeUndefined();

    // `agent.session.get` and `agent.session.list` surface the recorded ids and hashes.
    const got = ok<{ sessionInfo: Session }>(await local.call("agent.session.get", { sessionId: fromPack.id })).sessionInfo;
    expect(got).toMatchObject({ role: "cutter", roleId: `${PACK}:cutter`, roleSha256: cutterHash, promptId: `${PACK}:cut`, promptSha256: packPromptHash });
    const listed = ok<{ sessions: Session[] }>(await local.call("agent.session.list", { projectId })).sessions;
    const found = listed.find((s) => s.id === fromPack.id);
    expect(found).toMatchObject({ role: "cutter", roleId: `${PACK}:cutter`, roleSha256: cutterHash, promptId: `${PACK}:cut`, promptSha256: packPromptHash });
    expect(sessionLine(found as never)).toContain(`${PACK}:cutter`);
  });

  test("resume_uses_recorded_role_hash_and_reports_change: keeps stored tools and rules and emits roleChanged notice, never refuses", async () => {
    const deny = { id: "pack.checkpoint", effect: "deny", command: "checkpoint" };
    const v1 = roleDef("cutter", { tools: { allow: ["fin", "Read"] }, rules: [deny] });
    const v2 = roleDef("cutter", { tools: { allow: ["fin", "Read", "Write"] }, rules: [] });
    const h1 = canonicalSha256(JSON.stringify(v1));
    const h2 = canonicalSha256(JSON.stringify(v2));
    expect(h1).not.toBe(h2);

    const packs = mutablePacks([{ pack: PACK, source: "registry", roles: [v1] }]);
    const { local, projectId } = await boot(packs.content);

    const started = ok<{ sessionInfo: Session }>(
      await local.call("agent.session.start", { projectId, harness: "fake", role: `${PACK}:cutter`, mode: "draft", prompt: "go" }),
    ).sessionInfo;
    await expect.poll(() => server!.core.store.get(started.id)?.status, { timeout: 8000 }).toBe("running");

    // Interrupt so we can resume.
    ok(await local.call("agent.session.interrupt", { sessionId: started.id }));
    await expect.poll(() => server!.core.store.get(started.id)?.status, { timeout: 8000 }).toBe("interrupted");

    // Update the pack's role definition to v2 (widened tools, dropped deny rule).
    packs.set([{ pack: PACK, source: "registry", roles: [v2] }]);

    // Resume with a prompt: must succeed (never refuse), report `roleChanged`, and keep h1.
    const resumed = ok<{ sessionInfo: Session; notice?: string }>(
      await local.call("agent.session.resume", { sessionId: started.id, prompt: "continue" }),
    );
    expect(resumed.notice).toBe("roleChanged");
    expect(resumed.sessionInfo.role).toBe("cutter");
    expect(resumed.sessionInfo.roleId).toBe(`${PACK}:cutter`);
    expect(resumed.sessionInfo.roleSha256).toBe(h1);
    await expect.poll(() => server!.core.store.get(started.id)?.status, { timeout: 8000 }).toBe("running");

    // The resumed run has a `roleChanged` notice node naming the role id, recorded hash and current hash.
    const notices = server!.core.store.nodes(started.id, 1, 100).filter((n) => n.kind === "notice");
    const roleNotice = notices.find((n) => typeof (n.payload as { roleChanged?: unknown } | undefined)?.roleChanged === "object");
    expect(roleNotice?.payload).toEqual({
      roleChanged: { roleId: `${PACK}:cutter`, recordedSha256: h1, currentSha256: h2, pinned: true },
    });

    // Stored tool allow-set stays v1's (agent 0010 precedent).
    expect(server!.core.store.tools(started.id)).toEqual(["fin", "Read"]);

    // Stored role rules stay v1's: checkpoint is still denied even though v2 dropped the rule.
    const client = await server!.agent(credentialPath(server!.core.store.root, started.id));
    const denied = errOf(
      await client.call("history.checkpoint", {
        projectId,
        branch: started.rootBranch!,
        name: "c1",
        txId: "01T00000000000000000000001",
        author: "someone",
      }),
    );
    expect(denied).toMatchObject({ code: "RULE_DENIED", details: { rule: "pack.checkpoint", layer: "role" } });

    // Resuming an unchanged role reports no notice and appends no `roleChanged` node.
    const unchanged = ok<{ sessionInfo: Session }>(
      await local.call("agent.session.start", { projectId, harness: "fake", role: `${PACK}:cutter`, mode: "draft", prompt: "go" }),
    ).sessionInfo;
    await expect.poll(() => server!.core.store.get(unchanged.id)?.status, { timeout: 8000 }).toBe("running");
    ok(await local.call("agent.session.interrupt", { sessionId: unchanged.id }));
    const unchangedResumed = ok<{ sessionInfo: Session; notice?: string }>(
      await local.call("agent.session.resume", { sessionId: unchanged.id, prompt: "again" }),
    );
    expect(unchangedResumed.notice).toBeUndefined();
    await expect.poll(() => server!.core.store.get(unchanged.id)?.status, { timeout: 8000 }).toBe("running");
    const unchangedNotices = server!.core.store
      .nodes(unchanged.id, 1, 100)
      .filter((n) => n.kind === "notice" && (n.payload as { roleChanged?: unknown } | undefined)?.roleChanged !== undefined);
    expect(unchangedNotices).toEqual([]);
  });

  test("journal_unchanged: no new free text and ids stay out of agent.session journal events", async () => {
    const secretText = "UNIQUE_PROMPT_BODY_SHOULD_NOT_APPEAR_IN_JOURNAL";
    const cutter = roleDef("cutter");
    const packPrompt = promptDef("cut", { role: "cutter", template: `${secretText} {{scope}}` });
    const packs = mutablePacks([{ pack: PACK, source: "registry", roles: [cutter], prompts: [packPrompt] }]);
    const { local, projectId } = await boot(packs.content, { diagnostics: true });

    await local.call("agent.savedPrompt.run", { projectId, name: `${PACK}:cut`, harness: "fake" });
    await local.call("agent.savedPrompt.run", { projectId, name: "make-shorts", harness: "fake" });
    ok(await local.call("diagnostics.status", {}));

    const events = agentEntries(serverData, "events").filter((e) => e.kind === "agent.session");
    expect(events.length).toBeGreaterThanOrEqual(2);
    expect(events.map((e) => e.payload.role)).toEqual(expect.arrayContaining(["other", "clip-finder"]));
    for (const ev of events) {
      expect(ev.payload.trigger).toBe("savedPrompt");
      expect(ev.payload).not.toHaveProperty("promptId");
      expect(ev.payload).not.toHaveProperty("promptSha256");
      expect(ev.payload).not.toHaveProperty("roleId");
      expect(ev.payload).not.toHaveProperty("roleSha256");
    }
    const raw = JSON.stringify(events);
    expect(raw).not.toContain(secretText);
    expect(raw).not.toContain(`${PACK}:cut`);
    expect(raw).not.toContain(`${PACK}:cutter`);
  });

  test("old_sessions_null_ids_read: legacy sessions with NULL role/prompt ids migrate and read cleanly", () => {
    expect(CONTROL_CHAINS.get("agent")).toMatchObject({ formatVersion: 25, minReaderVersion: 25 });
    expect(AGENT_MIGRATIONS.at(-1)?.n).toBe(25);

    const dbPath = join(tmp, "legacy.sqlite");
    const db = new DatabaseSync(dbPath);
    try {
      // Apply migrations 1..21 (before roleId/roleSha256 and before promptId/promptSha256/roleSnapshot).
      for (const m of AGENT_MIGRATIONS.filter((x) => x.n <= 21)) m.up(db);
      db.prepare(
        "INSERT INTO sessions (id, projectId, harness, provider, model, weights, role, mode, rootBranch, baseBranch, baseSeq, parent, status, statusReason, runId, approvals, credentialId, providerRef, budget, usage, createdBy, createdAt, endedAt, title, rootSession, depth, trigger, tools, baseHash, eval) " +
          "VALUES ('01LEGACY000000000000000001', '01P', 'fake', 'local', 'fake', 'unknown', 'editor', 'draft', 'br1', 'main', 0, NULL, 'interrupted', 'serverRestart', NULL, '[]', '01LEGACY000000000000000001', NULL, '{}', '{\"input\":0,\"output\":0,\"cacheRead\":0,\"cacheWrite\":0,\"reasoning\":0,\"moneyMicros\":0}', '{\"principal\":{\"kind\":\"local\",\"id\":\"local\"}}', 1000, NULL, NULL, NULL, 0, NULL, NULL, NULL, NULL)",
      ).run();
      // Now apply migrations 22..25.
      for (const m of AGENT_MIGRATIONS.filter((x) => x.n > 21)) m.up(db);
      const row = db
        .prepare("SELECT role, roleId, roleSha256, promptId, promptSha256, roleSnapshot FROM sessions WHERE id = ?")
        .get("01LEGACY000000000000000001") as Record<string, unknown>;
      expect(row).toEqual({ role: "editor", roleId: null, roleSha256: null, promptId: null, promptSha256: null, roleSnapshot: null });
    } finally {
      db.close();
    }

    // Open via AgentStore on a real migrated control.db and insert a legacy NULL row to read through `toSession` and Schema decode.
    const controlDir = join(tmp, "control");
    mkdirSync(controlDir, { mode: 0o700 });
    const control = openControlStore(controlDir, { serverId: "sid-legacy", checkpoint: false });
    try {
      const store = new AgentStore(control, serverData, { now: () => 2000 }, { ulid: () => "01ID0000000000000000000001" });
      control.db
        .prepare(
          "INSERT INTO sessions (id, projectId, harness, provider, model, weights, role, mode, rootBranch, baseBranch, baseSeq, parent, status, statusReason, runId, approvals, credentialId, providerRef, budget, usage, createdBy, createdAt, endedAt, title, rootSession, depth, trigger, tools, baseHash, eval, roleId, roleSha256, roleCritic, promptId, promptSha256, roleSnapshot) " +
            "VALUES ('01LEGACY000000000000000002', '01P', 'fake', 'local', 'fake', 'unknown', 'editor', 'draft', 'br1', 'main', 0, NULL, 'idle', NULL, NULL, '[]', '01LEGACY000000000000000002', NULL, '{}', '{\"input\":0,\"output\":0,\"cacheRead\":0,\"cacheWrite\":0,\"reasoning\":0,\"moneyMicros\":0}', '{\"principal\":{\"kind\":\"local\",\"id\":\"local\"}}', 1000, NULL, NULL, NULL, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
        )
        .run();
      const s = store.get("01LEGACY000000000000000002")!;
      expect(s.role).toBe("editor");
      expect(s.roleId).toBeUndefined();
      expect(s.roleSha256).toBeUndefined();
      expect(s.promptId).toBeUndefined();
      expect(s.promptSha256).toBeUndefined();
      // Round-trips cleanly through the contracts' Session schema.
      const wire = Schema.encodeSync(Session)(s);
      expect(Schema.decodeUnknownSync(Session)(wire)).toEqual(s);
      expect(store.roleRecords.of(s.id)).toBeUndefined();
      expect(store.roleRecords.snapshotOf(s.id)).toBeUndefined();
    } finally {
      control.close();
    }
  });
});
