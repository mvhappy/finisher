// The critic by its declared role and the person's record (8J Task 5; plugins-first-class §3.2,
// §4.1; plan Decision 7). Being a critic is what a role declares (`critic: true`), never its
// name: it brings the critic's branch rule (a root under the reviewed branch, the reviewed head's
// hash) and the `by: critic` attribution, which carries the role's qualified id. The `auto` merge
// gate needs both the flag and the person's record (`autoMerge.critics: [{id, sha256}]`), and it
// compares the record with the hash the session recorded when it started, never with the role
// as loaded now. Against a real server and `control.db`, sessions on the scripted `fake` harness.
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import type { ReviewItem, Session, Snapshot } from "@finisher/contracts";
import { canonicalSha256 } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import type { AutoMergeOutcome } from "../src/agent/auto-merge.ts";
import { credentialPath } from "../src/agent/credentials.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { sessionAuthor } from "../src/agent/reach.ts";
import type { BranchReady } from "../src/agent/review-link.ts";
import { loadRoles, type Role } from "../src/agent/roles.ts";
import { settingsPath } from "../src/config.ts";
import { controlDbPath, openControlStore } from "../src/control/db.ts";
import { ChainRegistry, CONTROL_CHAINS } from "../src/control/migrations.ts";
import type { JudgedVerdict, VerdictSource } from "../src/reviews/auto-merge.ts";
import { agentEntries } from "./support/agent-journal.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, commitAtHead, insert, minted, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { BUNDLED_ROLES, ROLES_DIR as BUNDLED_DIR } from "./support/agents-pack.ts";

// The triggers the server built (one per server start): a test calls one with an event directly.
const built = vi.hoisted(() => [] as Array<(ev: BranchReady) => Effect.Effect<AutoMergeOutcome, unknown>>);
vi.mock("../src/agent/auto-merge.ts", async (importOriginal) => {
  const real = await importOriginal<typeof import("../src/agent/auto-merge.ts")>();
  return {
    ...real,
    autoMergeTrigger: (deps: Parameters<typeof real.autoMergeTrigger>[0]) => {
      const trigger = real.autoMergeTrigger(deps);
      built.push(trigger);
      return trigger;
    },
  };
});

const PACK = "@test/agents";

let tmp: string;
let serverData: string;
let server: AgentServer;
const hooks = process.env.FIN_TEST_HOOKS;

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
const WORKING: FakeScript = { name: "working", turns: [[{ emit: [msg("working")] }, { awaitAnswer: "never" }]] };

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-critic-identity-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  built.length = 0;
});

afterEach(async () => {
  await server?.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const id = () => `01T${String(++n).padStart(23, "0")}`;

/** The bundled role files copied to `<tmp>/roles`, `edit` applied to each parsed file; `add` more. */
function rolesDir(edit: (name: string, role: Record<string, unknown>) => Record<string, unknown> | undefined = (_n, r) => r, add: Record<string, Record<string, unknown>> = {}): URL {
  const dir = join(tmp, "roles");
  mkdirSync(dir, { recursive: true });
  for (const f of readdirSync(BUNDLED_DIR).filter((x) => x.endsWith(".json"))) {
    const role = edit(f.slice(0, -5), JSON.parse(readFileSync(new URL(f, BUNDLED_DIR), "utf8")) as Record<string, unknown>);
    if (role !== undefined) writeFileSync(join(dir, f), JSON.stringify(role, null, 2));
  }
  for (const [name, role] of Object.entries(add)) writeFileSync(join(dir, `${name}.json`), JSON.stringify(role, null, 2));
  return pathToFileURL(`${dir}/`);
}

const bundledCritic = () => JSON.parse(readFileSync(new URL("critic.json", BUNDLED_DIR), "utf8")) as Record<string, unknown>;
/** The critic role without its flag (a role that is only *called* `critic`). */
const unflagged = (r: Record<string, unknown>) => Object.fromEntries(Object.entries(r).filter(([k]) => k !== "critic"));
/** A flagged role named `reviewer`: the critic's file under another name. */
const reviewer = () => ({ ...bundledCritic(), name: "reviewer", title: "Reviewer", critic: true });

interface Booted {
  readonly local: NdjsonClient;
  readonly projectId: string;
  readonly outcomes: AutoMergeOutcome[];
  readonly source: { list: JudgedVerdict[] } & VerdictSource;
  readonly roles: ReadonlyMap<string, Role>;
}

let asset = "";

async function boot(roles: ReadonlyMap<string, Role>, o: { diagnostics?: boolean } = {}): Promise<Booted> {
  writeFileSync(settingsPath(serverData), JSON.stringify({ privacy: { diagnostics: o.diagnostics === true ? "on" : "off" } }));
  const source = { list: [] as JudgedVerdict[], verdicts: (_itemId: string) => source.list };
  const outcomes: AutoMergeOutcome[] = [];
  server = new AgentServer(serverData, { timers: false, fakeScripts: [WORKING], roles, autoMerge: { available: true, verdicts: source, observe: (_ev, out) => void outcomes.push(out) } });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  asset = minted(await commit(local, projectId, tx(id(), 0, [addAsset()])));
  return { local, projectId, outcomes, source, roles };
}

/** The policy as the owner writes it once sub-project 10 allows it (`review.policy` refuses `enabled` today). */
function policy(projectId: string, critics: ReadonlyArray<{ id: string; sha256: string }>, roles?: string[]): void {
  const db = new DatabaseSync(controlDbPath(serverData));
  try {
    const autoMerge = { enabled: true, enabledBy: "console:console", critics, ...(roles === undefined ? {} : { roles }) };
    db.prepare(
      "INSERT INTO branch_policy (projectId, protected, requireReview, autoMerge) VALUES (?, ?, 0, ?) " +
        "ON CONFLICT (projectId) DO UPDATE SET protected = excluded.protected, autoMerge = excluded.autoMerge",
    ).run(projectId, JSON.stringify(["main"]), JSON.stringify(autoMerge));
  } finally {
    db.close();
  }
}

function sql(statement: string, ...args: Array<string | number | null>): void {
  const db = new DatabaseSync(controlDbPath(serverData));
  try {
    db.prepare(statement).run(...args);
  } finally {
    db.close();
  }
}

const row = (sessionId: string) => {
  const db = new DatabaseSync(controlDbPath(serverData));
  try {
    return db.prepare("SELECT role, roleId, roleSha256, roleCritic FROM sessions WHERE id = ?").get(sessionId) as { role: string; roleId: string | null; roleSha256: string | null; roleCritic: number | null };
  } finally {
    db.close();
  }
};

const get = (sessionId: string) => server.core.store.get(sessionId)!;

async function until<A>(f: () => A | undefined | false, what: string, ms = 8000): Promise<A> {
  const t0 = Date.now();
  for (;;) {
    const v = f();
    if (v !== undefined && v !== false) return v;
    if (Date.now() - t0 > ms) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 10));
  }
}

async function start(by: NdjsonClient, projectId: string, more: Record<string, unknown> = {}) {
  const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await by.call("agent.session.start", { projectId, harness: "fake", prompt: "go", ...more }));
  await until(() => get(session.id).status === "running", `${session.id} running`);
  return { session, client: await server.agent(credentialPath(server.core.store.root, session.id)) };
}

async function edit(c: NdjsonClient, projectId: string, on: string, at = 0): Promise<string> {
  const txId = id();
  ok(await commitAtHead(c, projectId, { ...tx(txId, 1, [insert(at, 1, asset)]), branch: on }));
  return txId;
}

async function request(c: NdjsonClient, projectId: string, source: string): Promise<ReviewItem> {
  const { review: item } = ok<{ review: ReviewItem }>(await c.call("review.request", { projectId, source, title: "Ready" }));
  await server.core.reviewLink.settled();
  return item;
}

const passing = (snapshot: Snapshot, critic: string, at = 1): JudgedVerdict[] => [
  { kind: "qa", pass: true, verdictId: `qa${at}`, snapshot, at },
  { kind: "critic", pass: true, verdictId: `cr${at}`, snapshot, at: at + 1, session: critic },
];

/** An `auto` editor with one commit under review, and a session of `role` started on the reviewed branch. */
async function reviewed(b: Booted, role: string) {
  const author = await start(b.local, b.projectId, { mode: "auto" });
  const root = author.session.rootBranch!;
  await edit(author.client, b.projectId, root);
  const item = await request(author.client, b.projectId, root);
  const judge = await start(b.local, b.projectId, { role, mode: "draft", base: root });
  return { author, root, item, judge };
}

/** A draft editor's merge into its root, reverted by a session of `role` on a branch of that root: the edit's outcomes. */
async function revertedBy(b: Booted, role: string) {
  const author = await start(b.local, b.projectId, { mode: "draft" });
  const root = author.session.rootBranch!;
  const fork = ok<{ branchInfo: { id: string } }>(await author.client.call("branch.create", { txId: id(), author: "someone", projectId: b.projectId, from: root, name: "try-1" })).branchInfo.id;
  const edited = await edit(author.client, b.projectId, fork);
  const g = ok<{ mergeId: string }>(await author.client.call("history.merge", { txId: id(), author: "someone", projectId: b.projectId, from: fork, into: root }));
  const judge = await start(b.local, b.projectId, { role, mode: "draft", base: root });
  ok(await judge.client.call("history.revert", { txId: id(), author: "someone", projectId: b.projectId, mergeId: g.mergeId, branch: judge.session.rootBranch! }));
  return server.core.store.outcomes.of(edited).map((o) => ({ via: o.via, by: o.by, details: o.details }));
}

const recorded = (roles: ReadonlyMap<string, Role>, name: string) => ({ id: roles.get(name)!.id, sha256: roles.get(name)!.sha256 });

describe("the critic is what a role declares", () => {
  test("role_named_critic_without_flag_is_not_critic: no branch rule, no by: critic, and the gate gives criticNotCritic", async () => {
    const roles = loadRoles(rolesDir((name, r) => (name === "critic" ? unflagged(r) : r)), PACK);
    expect(roles.get("critic")?.critic).toBeUndefined();
    const b = await boot(roles);
    const { author, root, item, judge } = await reviewed(b, "critic");
    // No branch rule: its root is not made under the reviewed branch and records no reviewed hash.
    expect(get(judge.session.id).base.hash).toBeUndefined();
    expect(get(judge.session.id).rootBranch).not.toBe(root);
    const branches = ok<{ branches: Array<{ id: string; name: string }> }>(await b.local.call("branch.list", { projectId: b.projectId, all: true })).branches;
    const reviewedName = branches.find((x) => x.id === root)!.name;
    expect(branches.find((x) => x.id === get(judge.session.id).rootBranch)?.name).not.toMatch(new RegExp(`^${reviewedName.replace(/[.]/g, "\\.")}\\.`));
    // Recorded behind the server's back with its own id and hash: the gate still refuses it.
    policy(b.projectId, [recorded(roles, "critic")]);
    b.source.list = passing(item.snapshot!, judge.session.id);
    await request(author.client, b.projectId, root);
    expect(b.outcomes.at(-1)).toEqual({ merged: false, reason: "criticNotCritic" });
    // No `by: critic`: its revert of another session's work is an agent's.
    expect(await revertedBy(b, "critic")).toEqual([{ via: "revert", by: "agent", details: undefined }]);
  });

  test("flagged_role_of_other_name_is_critic: the branch rule, and the gate merges once it is recorded", async () => {
    const roles = loadRoles(rolesDir(undefined, { reviewer: reviewer() }), PACK);
    const b = await boot(roles);
    const { author, root, item, judge } = await reviewed(b, "reviewer");
    expect(get(judge.session.id).base).toEqual({ branch: root, seq: item.snapshot!.sourceSeq, hash: item.snapshot!.sourceHash });
    policy(b.projectId, [recorded(roles, "reviewer")]);
    b.source.list = passing(item.snapshot!, judge.session.id);
    await request(author.client, b.projectId, root);
    expect(b.outcomes.at(-1)).toMatchObject({ merged: true });
  });

  test("verdict_attribution_carries_role_id: a flagged role's fix is by critic, with its qualified id", async () => {
    const b = await boot(loadRoles(rolesDir(undefined, { reviewer: reviewer() }), PACK));
    expect(await revertedBy(b, "reviewer")).toEqual([{ via: "critic", by: "critic", details: { critic: { roleId: `${PACK}:reviewer` } } }]);
  });
});

describe("the gate needs the flag and the person's record, by the session's hash", () => {
  test("gate_needs_record_and_flag: a flagged critic that is not recorded never passes", async () => {
    const b = await boot(BUNDLED_ROLES);
    const { author, root, item, judge } = await reviewed(b, "critic");
    b.source.list = passing(item.snapshot!, judge.session.id);
    for (const critics of [[], [recorded(BUNDLED_ROLES, "editor")]]) {
      policy(b.projectId, critics);
      await request(author.client, b.projectId, root);
      expect(b.outcomes.at(-1), JSON.stringify(critics)).toEqual({ merged: false, reason: "criticNotRecorded" });
    }
    policy(b.projectId, [recorded(BUNDLED_ROLES, "critic")]);
    await request(author.client, b.projectId, root);
    expect(b.outcomes.at(-1)).toMatchObject({ merged: true });
  });

  test("record_hash_mismatch_refused: criticChanged when the record pins another hash than the session's", async () => {
    const b = await boot(BUNDLED_ROLES);
    const { author, root, item, judge } = await reviewed(b, "critic");
    b.source.list = passing(item.snapshot!, judge.session.id);
    policy(b.projectId, [{ id: BUNDLED_ROLES.get("critic")!.id, sha256: "0".repeat(64) }]);
    await request(author.client, b.projectId, root);
    expect(b.outcomes.at(-1)).toEqual({ merged: false, reason: "criticChanged" });
  });

  test("role_edited_mid_session_not_critic: the record of the edited role does not stand for a session of the old one", async () => {
    const dir = rolesDir();
    const b = await boot(loadRoles(dir, PACK));
    const { author, root, item, judge } = await reviewed(b, "critic");
    const before = row(judge.session.id).roleSha256;
    // The role file changes; the server reads it again at its next start.
    const file = new URL("critic.json", dir);
    writeFileSync(file, JSON.stringify({ ...bundledCritic(), title: "Critic, edited" }, null, 2));
    await server.stop();
    const edited = loadRoles(dir, PACK);
    expect(edited.get("critic")!.sha256).not.toBe(before);
    server.agentOptions = { ...server.agentOptions, roles: edited };
    await server.start();
    // The person records the role as it is now; the session started with the old one.
    policy(b.projectId, [recorded(edited, "critic")]);
    b.source.list = passing(item.snapshot!, judge.session.id);
    // The author's credential ended with the old server: the restarted server's trigger is asked directly.
    const ev: BranchReady = { sessionId: author.session.id, projectId: b.projectId, branch: root, headSeq: item.snapshot!.sourceSeq, reviewId: item.id };
    expect(await Effect.runPromise(built.at(-1)!(ev) as Effect.Effect<AutoMergeOutcome>)).toEqual({ merged: false, reason: "criticChanged" });
  });

  test("legacy_session_without_hash_not_critic: a row from before the migration never passes", async () => {
    const b = await boot(BUNDLED_ROLES);
    const { author, root, item, judge } = await reviewed(b, "critic");
    policy(b.projectId, [recorded(BUNDLED_ROLES, "critic")]);
    b.source.list = passing(item.snapshot!, judge.session.id);
    // What agent 0022 leaves on an older row: the columns NULL.
    sql("UPDATE sessions SET roleId = NULL, roleSha256 = NULL, roleCritic = NULL WHERE id = ?", judge.session.id);
    await request(author.client, b.projectId, root);
    expect(b.outcomes.at(-1)).toEqual({ merged: false, reason: "criticNotCritic" });
  });
});

describe("what a session records", () => {
  test("session_records_role_id_and_hash: the qualified id, the definition's RFC 8785 hash and the flag", async () => {
    const b = await boot(BUNDLED_ROLES, { diagnostics: true });
    const editor = await start(b.local, b.projectId, { mode: "draft" });
    const critic = BUNDLED_ROLES.get("critic")!;
    expect(critic.id).toBe("@finisher/agents:critic");
    expect(critic.critic).toBe(true);
    expect(critic.sha256).toBe(canonicalSha256(readFileSync(new URL("critic.json", BUNDLED_DIR), "utf8")));
    expect(row(editor.session.id)).toEqual({ role: "editor", roleId: "@finisher/agents:editor", roleSha256: BUNDLED_ROLES.get("editor")!.sha256, roleCritic: 0 });
    // The journal names the role by its qualified id; fin-core keeps a bundled one's local name.
    ok(await b.local.call("diagnostics.status", {}));
    const sessions = agentEntries(serverData, "events").filter((e) => e.kind === "agent.session");
    expect(sessions[0]?.payload.role).toBe("editor");
  });

  test("a_plugin_role_is_other_in_diagnostics: a non-bundled qualified id is `other`, whatever its local name", async () => {
    const b = await boot(loadRoles(rolesDir(), PACK), { diagnostics: true });
    const editor = await start(b.local, b.projectId, { mode: "draft" });
    expect(row(editor.session.id)).toMatchObject({ role: "editor", roleId: `${PACK}:editor` });
    ok(await b.local.call("diagnostics.status", {}));
    const sessions = agentEntries(serverData, "events").filter((e) => e.kind === "agent.session");
    expect(sessions.map((e) => e.payload.role)).toEqual(["other"]);
  });

  test("an_older_agent_reader_refuses: minReaderVersion is 23, so a format-21 server refuses the database", async () => {
    const agent = CONTROL_CHAINS.get("agent")!;
    const core = CONTROL_CHAINS.get("core")!;
    expect(agent).toMatchObject({ formatVersion: 23, minReaderVersion: 23 });
    const dir = join(tmp, "older");
    mkdirSync(dir, { recursive: true, mode: 0o700 });
    await openControlStore(dir, { serverId: "sid-1", checkpoint: false }).close();
    // A format-21 reader's sessions carry no roleId, roleSha256 or roleCritic.
    const format21 = new ChainRegistry();
    format21.register("core", core.migrations, core);
    format21.register("agent", agent.migrations.slice(0, 21), { formatVersion: 21, minReaderVersion: 15 });
    let err: unknown;
    try {
      openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: format21 });
    } catch (e) {
      err = e;
    }
    expect(err).toMatchObject({ code: "CONTROL_DB_TOO_NEW", details: { chains: [{ chain: "agent", minReaderVersion: 23, readerVersion: 21 }] } });
  });

  test("branch_and_author_keep_local_name (regression guard)", async () => {
    const roles = loadRoles(rolesDir(undefined, { reviewer: reviewer() }), PACK);
    const b = await boot(roles);
    const { root, judge } = await reviewed(b, "reviewer");
    const s = get(judge.session.id);
    expect(s.role).toBe("reviewer");
    const branches = ok<{ branches: Array<{ id: string; name: string }> }>(await b.local.call("branch.list", { projectId: b.projectId, all: true })).branches;
    const reviewedName = branches.find((x) => x.id === root)!.name;
    expect(branches.find((x) => x.id === s.rootBranch)?.name).toBe(`${reviewedName}.reviewer-1`);
    await edit(judge.client, b.projectId, s.rootBranch!, 2);
    const own = await request(judge.client, b.projectId, s.rootBranch!);
    expect(own.author).toBe(sessionAuthor(s));
    expect(own.author).toBe(`agent:reviewer:${s.id}`);
  });
});

describe("gate 3: no literal role or plugin id in host code", () => {
  test("no_literal_role_or_plugin_id_in_host_code: finisherd's source compares no role name and names no pack", () => {
    const src = new URL("../src/", import.meta.url);
    const files = (dir: string): string[] =>
      readdirSync(new URL(dir, src), { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(`${dir}${e.name}/`) : e.name.endsWith(".ts") ? [`${dir}${e.name}`] : []));
    // The files that may name bundled content, none of which authorises by it: the one home of
    // the bundled pack and default role, a frozen migration, and a test-hooks-only widening.
    const allowed = new Set(["plugins/bundled-packs.ts", "control/migrations/reviews/0005.ts", "analysis/test-hooks.ts"]);
    const names = [...BUNDLED_ROLES.keys()].join("|");
    const q = (x: string) => `["'\`](${x})["'\`]`;
    // A role compared with a literal name (either side), looked up, switched on or listed by one,
    // a role-name constant, any qualified id, or a pack prefix test.
    const bad = [
      new RegExp(`\\b(role|roleName|name)\\s*[!=]==?\\s*${q(names)}`),
      new RegExp(`${q(names)}\\s*[!=]==?\\s*[\\w.]*\\b(role|roleName|name)\\b`),
      new RegExp(`\\.get\\(\\s*${q(names)}\\s*\\)`),
      new RegExp(`\\bcase\\s+${q(names)}\\s*:`),
      new RegExp(`\\.includes\\(\\s*${q(names)}\\s*\\)`),
      /\b[A-Z_]*_ROLE\s*=\s*["'`]/,
      /["'`]@[a-z0-9-]+\/[a-z0-9-]+(:[a-z0-9-]*)?["'`]/,
      /startsWith\(\s*["'`]@[a-z0-9-]+\//,
    ];
    const hits: string[] = [];
    for (const f of files("").filter((x) => !allowed.has(x))) {
      const text = readFileSync(new URL(f, src), "utf8");
      text.split("\n").forEach((line, i) => {
        // Comments, and module specifiers (`from "@finisher/contracts"`), are not comparisons.
        if (/^\s*(\/\/|\*|\/\*)/.test(line) || /\b(from|import)\s*\(?\s*["'`]@/.test(line)) return;
        for (const re of bad) if (re.test(line)) hits.push(`${f}:${i + 1}: ${line.trim()}`);
      });
    }
    expect(hits).toEqual([]);
    // The canaries: the grep sees each pattern it is for.
    for (const line of [
      'if (req.role === "critic")',
      'if (r.name === "critic")',
      'roles.get("critic")',
      'case "critic":',
      'if (names.includes("critic"))',
      'const CRITIC_ROLE = "critic";',
      'const X = "@finisher/agents";',
      'if (id.startsWith("@finisher/"))',
    ])
      expect(bad.some((re) => re.test(line)), line).toBe(true);
  });
});
