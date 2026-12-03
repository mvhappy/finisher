// Claude Code's account-change detection and the CLI-home spy (plan 7D Task 11, Decision 19,
// reworked by Task 19; spec §8.6): the account the CLI reports is kept as a keyed hash only; a
// different account, unconfirmed, stops new sessions with `PROVIDER_ACCOUNT_CHANGED` (exit 5)
// until a person at the console confirms it (y/N, audited); `provider signin --confirm` lets the
// next change through; and finisherd never opens, reads, writes, lists or chmods anything in the
// CLI's own home (`test/support/cli-home-spy.ts`). Everything runs `fake-claude` (its `account`
// sidecar knob is the label), never the real CLI, on a temporary home the test's finisherd names
// (`CLAUDE_CONFIG_DIR`), never the user's.
//
// On 2.1.321 (7D Task 0) `auth status` names the account only from a home holding the sign-in's
// profile; detection runs on the CLI's own home, where the user's `auth login` writes it
// (`setAccount` models that), and hashes its e-mail (else the organization); a home naming
// neither is `PROVIDER_AUTH` (`no_label_subscription_*`).
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import { type CredentialFile, type Principal, type ProviderInfo, ruleOf, type Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { type AuthStatus, accountCheck, accountFile, accountIdentified, accountKey, accountProblem, CliAccounts, EXPECT_TTL_MS, instanceAccount, instanceAccountHash, registerAccountAudit } from "../src/agent/cli/account.ts";
import { labelOf, labelOfOutput } from "../src/agent/claude/account.ts";
import { CLAUDE_CAPABILITIES, claudeProviderInfo, type ClaudeDetectDeps, invalidateClaudeDetection } from "../src/agent/claude/detect.ts";
import { probe } from "../src/agent/claude/probe.ts";
import { BUNDLED_CATALOGUE, Catalogue } from "../src/agent/catalogue/catalogue.ts";
import { sessionPlanner } from "../src/agent/planner.ts";
import type { SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { claudeWiring } from "../src/agent/wiring.ts";
import { exitCodeOf } from "@finisher/contracts/errors";
import { runConsole } from "../src/console/main.ts";
import type { Prompt } from "../src/console/prompt.ts";
import { type SandboxStatus, setSandboxStatusSource } from "../src/sandbox/status.ts";
import { AgentServer, open } from "./support/agent-server.ts";
import { chainHarness, codeOf, errorOf } from "./support/chain-harness.ts";
import { addAsset, commit, confirmed, ok, tx } from "./support/ndjson-client.ts";
import { person } from "./support/person.ts";
import { cliHomeSpy, forbiddenTouches } from "./support/cli-home-spy.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";
import { gitBashEnv } from "./support/git-bash-stub.ts";
import { debugBin } from "./support/debug-bin.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

// Every path finisherd's own code hands `node:fs` (first two arguments) and every `cwd` it
// spawns in, for the CLI-home spy (`finisherd_never_opens_credential_files`).
const spy = await vi.hoisted(async () => (await import("./support/cli-home-spy.ts")).cliHomeSpy());
vi.mock("node:fs", async (orig) => spy.mockFs(await orig<typeof import("node:fs")>()));
vi.mock("node:fs/promises", async (orig) => spy.mockFs(await orig<typeof import("node:fs/promises")>()));
vi.mock("node:child_process", async (orig) => spy.mockSpawns(await orig<typeof import("node:child_process")>()));

const WIN = process.platform === "win32";
const FAKE = debugBin("fake-claude");
/** CI (`FIN_REQUIRE_SERVER=1`): a missing fake fails instead of skipping. */
const REQUIRE_FAKE = process.env.FIN_REQUIRE_SERVER === "1";
const withFake = test.skipIf(!existsSync(FAKE) && !REQUIRE_FAKE);

const LABEL_A = "person-a.label-7d11@example.invalid";
const LABEL_B = "person-b.label-7d11@example.invalid";
const LABEL_C = "person-c.label-7d11@example.invalid";

const hooks = process.env.FIN_TEST_HOOKS;
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});

let tmp: string;
const savedHome = process.env.CLAUDE_CONFIG_DIR;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-claude-account-")));
  // The CLI's own home of every finisherd here (the in-process servers read this environment).
  process.env.CLAUDE_CONFIG_DIR = cliHome();
});
afterEach(() => {
  invalidateClaudeDetection();
  if (savedHome === undefined) delete process.env.CLAUDE_CONFIG_DIR;
  else process.env.CLAUDE_CONFIG_DIR = savedHome;
  rmSync(tmp, { recursive: true, force: true });
});

/** The CLI's own home these tests' finisherd names (plan 7D Task 19): under the test's temp root. */
const cliHome = () => join(tmp, "claude-home");

/**
 * `fake-claude` installed in the native layout `<name>/claude/versions/2.1.321` (Task 14: only
 * that layout's directory is granted, so the sidecars beside it stay readable under the
 * launcher), signed in to `account` (its sidecar knob).
 */
function installFake(name: string, o: { account?: string; script?: unknown } = {}): { dir: string; bin: string } {
  const dir = join(tmp, name, "claude", "versions");
  mkdirSync(dir, { recursive: true });
  const bin = join(dir, WIN ? "2.1.321.exe" : "2.1.321");
  copyFileSync(FAKE, bin);
  chmodSync(bin, 0o755);
  writeFileSync(join(dir, "script.json"), JSON.stringify(o.script ?? {}));
  setAccount(dir, o.account);
  return { dir, bin };
}

/**
 * The person signs the CLI in to another account (the plain CLI's `claude auth login`): its home's
 * `.claude.json` holds that account's profile (`oauthAccount`, which the CLI's `auth status`
 * reads there, Decision 19), and the sidecar's label is what `initialize.account.email` names.
 * `undefined` leaves the home as it is. These writes are the test's, not finisherd's: the spy
 * forgets them. Detection asks again.
 */
function setAccount(dir: string, account: string | undefined): void {
  writeFileSync(join(dir, "fake-claude.json"), JSON.stringify({ script: "script.json", ...(account === undefined ? {} : { account }) }));
  if (account !== undefined) signInHome({ emailAddress: account, organizationUuid: `org-of-${account}` });
  invalidateClaudeDetection();
}

/** The CLI home's sign-in and profile (`undefined`: a home whose `.claude.json` names no account). */
function signInHome(profile: Record<string, unknown> | undefined): void {
  const mark = spy.touched.length;
  mkdirSync(cliHome(), { recursive: true, mode: 0o700 });
  writeFileSync(join(cliHome(), ".credentials.json"), CREDENTIAL);
  writeFileSync(join(cliHome(), ".claude.json"), JSON.stringify(profile === undefined ? { numStartups: 1 } : { oauthAccount: profile }));
  spy.touched.splice(mark);
  invalidateClaudeDetection();
}

/** What the user's sign-in left in the home: only the CLI ever reads it. */
const CREDENTIAL = '{"claudeAiOauth":"not for finisherd"}';

const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });
const parent = () =>
  WIN
    ? { Path: process.env.Path ?? process.env.PATH ?? "", SystemRoot: process.env.SystemRoot ?? "C:\\Windows", CLAUDE_CONFIG_DIR: cliHome() }
    : { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: join(tmp, "home"), LANG: "C.UTF-8", CLAUDE_CONFIG_DIR: cliHome() };

function sandboxDeps(data: string): SessionSandboxDeps {
  mkdirSync(data, { recursive: true, mode: 0o700 });
  mkdirSync(join(tmp, "hosts"), { recursive: true });
  return { serverData: data, projectDirOf: () => undefined, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent: parent(), hostRoot: join(tmp, "hosts") };
}

// On Windows a stand-in Git Bash, which an empty `pathEnv` would leave missing (#486).
const detectDeps = (data: string, bin: string): ClaudeDetectDeps => ({ sandbox: sandboxDeps(data), settings: () => ({ enabled: true, path: bin }), pathEnv: "", env: { ...process.env, ...gitBashEnv() } });
const line = (d: ClaudeDetectDeps): Promise<ProviderInfo> => Effect.runPromise(claudeProviderInfo(d));
/** A provider line as `agent.providers` sends it (#571: `problem` is `error` on the wire). */
type WireProvider = (typeof ProviderInfo)["Encoded"];

const NOT_A_TERMINAL: Prompt = { isInteractive: () => false, show: () => undefined, ask: async () => "" };

/** Every file under `root` (not `skip`), recursively. */
function filesUnder(root: string, skip: string): string[] {
  const out: string[] = [];
  const walk = (d: string) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name);
      if (p === skip) continue;
      if (e.isDirectory()) walk(p);
      else if (e.isFile()) out.push(p);
    }
  };
  walk(root);
  return out;
}

const SIGNED_IN = (label?: string): AuthStatus => ({ signedIn: true, authMethod: "claude.ai", ...(label === undefined ? {} : { label }) });

// ---- the hash (unit) ----

describe("the account hash", () => {
  test("account_hash_keyed_and_stored_only_as_hash: keyed, short, never the label", () => {
    const k1 = Buffer.alloc(32, 1);
    const k2 = Buffer.alloc(32, 2);
    const a = accountCheck(SIGNED_IN(LABEL_A), k1, null);
    expect(a.hash).toMatch(/^[0-9a-f]{8}$/);
    expect(a.changed).toBe(false);
    // The same account under the same key is the same hash; another key gives another.
    expect(accountCheck(SIGNED_IN(LABEL_A), k1, a.hash)).toEqual({ hash: a.hash, changed: false });
    expect(accountCheck(SIGNED_IN(LABEL_A), k2, null).hash).not.toBe(a.hash);
    // Another account is a change against the last recorded one.
    const b = accountCheck(SIGNED_IN(LABEL_B), k1, a.hash);
    expect(b.changed).toBe(true);
    expect(b.hash).not.toBe(a.hash);
    // Signed out: no account to hash.
    expect(() => accountCheck({ signedIn: false }, k1, null)).toThrow(expect.objectContaining({ code: "PROVIDER_AUTH" }));
    expect(labelOf({ loggedIn: true, email: LABEL_A })).toBe(LABEL_A);
    expect(labelOf({ loggedIn: true })).toBeUndefined();
    expect(labelOfOutput("not json")).toBeUndefined();
  });

  test("account_hash_keyed_and_stored_only_as_hash: the key is made once, 0600, beside the approval key", () => {
    const data = join(tmp, "data");
    mkdirSync(data, { recursive: true, mode: 0o700 });
    const k = accountKey(data);
    expect(k.length).toBe(32);
    expect(accountKey(data).equals(k)).toBe(true);
    const path = join(data, "auth", "account.key");
    if (!WIN) expect(statSync(path).mode & 0o777).toBe(0o600);
    // Linked into place from a full temp file, which is gone; a second creator reads the first's key.
    expect(readdirSync(join(data, "auth")).filter((f) => f.startsWith("account.key"))).toEqual(["account.key"]);
    // The state file holds hashes and one-word methods only.
    const accounts = new CliAccounts(data, { harness: "claudeCode" });
    accounts.observe(SIGNED_IN(LABEL_A), k);
    accounts.observe(SIGNED_IN(LABEL_B), k);
    const raw = readFileSync(join(data, "agents", accountFile("claudeCode")), "utf8");
    expect(raw).not.toContain("label-7d11");
    expect(Object.keys(JSON.parse(raw)).sort()).toEqual(["current", "pending", "v"]);
    if (!WIN) expect(statSync(join(data, "agents", accountFile("claudeCode"))).mode & 0o777).toBe(0o600);
  });

  withFake("account_hash_keyed_and_stored_only_as_hash: agent.providers reports the hash; no file of the server's, nor its log, holds the label", async () => {
    const { bin } = installFake("cli", { account: LABEL_A });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: bin } } }));
    const logged: string[] = [];
    const write = process.stderr.write.bind(process.stderr);
    const capture = vi.spyOn(process.stderr, "write").mockImplementation(((chunk: unknown, ...rest: unknown[]) => {
      logged.push(String(chunk));
      return (write as (...a: unknown[]) => boolean)(chunk, ...rest);
    }) as typeof process.stderr.write);
    const server = new AgentServer(serverData);
    await server.start();
    try {
      const local = await server.local();
      const answer = ok<{ providers: WireProvider[] }>(await local.call("agent.providers", {}));
      const claude = answer.providers.find((p) => p.harness === "claudeCode")!;
      expect(claude).toMatchObject({ detected: true, signedIn: true, authMethod: "claude.ai" });
      expect(claude.accountHash).toMatch(/^[0-9a-f]{8}$/);
      expect(claude.account).toBeUndefined();
      expect(JSON.stringify(answer)).not.toContain("label-7d11");
      // The hash is the keyed one of the fake's label.
      expect(claude.accountHash).toBe(accountCheck(SIGNED_IN(LABEL_A), accountKey(serverData), null).hash);
      // Another account: the line says so, the label still nowhere.
      setAccount(join(tmp, "cli"), LABEL_B);
      const changed = ok<{ providers: WireProvider[] }>(await local.call("agent.providers", {})).providers.find((p) => p.harness === "claudeCode")!;
      expect(changed.error?.code).toBe("PROVIDER_ACCOUNT_CHANGED");
      expect(changed.accountHash).not.toBe(claude.accountHash);
      expect(JSON.stringify(changed)).not.toContain("label-7d11");
    } finally {
      await server.stop();
      capture.mockRestore();
    }
    // control.db (and its WAL), the journal, the audit, the account state, every other file.
    const files = filesUnder(serverData, join(serverData, "none"));
    expect(files.some((f) => f.endsWith("control.db"))).toBe(true);
    expect(files.some((f) => f.endsWith(accountFile("claudeCode")))).toBe(true);
    // Windows: fin-node holds the ACL broker's lock file (empty, locked) for this process's life,
    // one broker per server data, so it cannot be read here after the stop (#499).
    const held = (f: string) => WIN && f === join(serverData, "run", "acl-broker.lock");
    for (const f of files) {
      if (held(f)) expect(statSync(f).size, f).toBe(0);
      else expect(readFileSync(f).includes(Buffer.from("label-7d11")), f).toBe(false);
    }
    expect(logged.join("")).not.toContain("label-7d11");
  });

  withFake("providers_fresh_reads_auth_status_again (#474): {fresh: true} asks the CLI again within AUTH_TTL_MS; {} reads the cache", async () => {
    const { dir, bin } = installFake("cli", { account: LABEL_A });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: bin } } }));
    const server = new AgentServer(serverData);
    await server.start();
    try {
      // A present person's (the console's key): `fin`'s `local` key is not one (review of e1c555581).
      const person = await server.console();
      const line = async (payload: object) => ok<{ providers: WireProvider[] }>(await person.call("agent.providers", payload)).providers.find((p) => p.harness === "claudeCode")!;
      expect(await line({})).toMatchObject({ signedIn: true, authMethod: "claude.ai" });
      // The person signs the same account in with a Console key in their own terminal: nothing in this process hears it.
      writeFileSync(join(dir, "script.json"), JSON.stringify({ auth: { authMethod: "console" } }));
      expect((await line({})).authMethod).toBe("claude.ai");
      const fresh = await line({ fresh: true });
      expect(fresh).toMatchObject({ signedIn: true, authMethod: "console" });
      // The fresh answer is what the cache keeps now (a start right after it reads the same).
      expect((await line({})).authMethod).toBe("console");
    } finally {
      await server.stop();
    }
  });

  withFake("providers_fresh_is_a_persons (#474 review, review of e1c555581): an agent's, an MCP client's or a local non-human key's {fresh: true} reads the cache and gets no binary path", async () => {
    const { dir, bin } = installFake("cli", { account: LABEL_A });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: bin } } }));
    const server = new AgentServer(serverData);
    await server.start();
    try {
      const local = await server.local();
      const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
      const agent = await server.agent((await open(server.core, local, projectId)).credentialPath);
      const line = async (c: typeof local, payload: object) => ok<{ providers: WireProvider[] }>(await c.call("agent.providers", payload)).providers.find((p) => p.harness === "claudeCode")!;
      expect(await line(local, {})).toMatchObject({ signedIn: true, authMethod: "claude.ai" });
      writeFileSync(join(dir, "script.json"), JSON.stringify({ auth: { authMethod: "console" } }));
      // The agent's `fresh` is ignored: it reads detection's cache, as `{}` does. An MCP client's too.
      expect((await line(agent, { fresh: true })).authMethod).toBe("claude.ai");
      const minted = ok<{ file: CredentialFile }>(await confirmed(await server.console(), "auth.credential.mint", { kind: "mcp", label: "m" })).file;
      const mcp = await server.proveAs(minted);
      ok(mcp.exit);
      expect((await line(mcp.client, { fresh: true })).authMethod).toBe("claude.ai");
      // `fin`'s `local` key is the owner's but no person (`human: false`): the cache too.
      expect((await line(local, { fresh: true })).authMethod).toBe("claude.ai");
      // The binary's path is a present person's alone.
      for (const c of [agent, mcp.client, local]) expect((await line(c, {})).path).toBeUndefined();
      // A person's still asks again, and is told the binary.
      const person = await server.console();
      expect(await line(person, { fresh: true })).toMatchObject({ authMethod: "console", path: realpathSync(bin) });
    } finally {
      await server.stop();
    }
  });
});

// ---- a change stops new sessions ----

const startReq = { projectId: "01JP0000000000000000000001", harness: "claudeCode" as const, model: "default" };

describe("an account change", () => {
  withFake("stale_cache_never_clears_pending_change: detection's cached answer leaves a change an instance saw waiting", async () => {
    const { bin } = installFake("cli", { account: LABEL_A });
    const data = join(tmp, "data");
    let now = 1_000_000;
    const d: ClaudeDetectDeps = { ...detectDeps(data, bin), now: () => now };
    const first = await line(d);
    expect(first.problem).toBeUndefined();
    const accounts = new CliAccounts(data, { harness: "claudeCode" });
    // An instance's own `initialize` named another account: the change waits.
    const b = accounts.observe(SIGNED_IN(LABEL_B), accountKey(data));
    expect(b.changed).toBe(true);
    // Detection's cached `auth status` (the earlier account, within its TTL) leaves it waiting.
    const cached = await line(d);
    expect(cached.problem?.code).toBe("PROVIDER_ACCOUNT_CHANGED");
    expect(cached.accountHash).toBe(b.hash);
    expect(accounts.pending()).toBe(b.hash);
    // The persisted record keeps 7D's shape.
    expect(Object.keys(accounts.state()).sort()).toEqual(["current", "pending", "v"]);
    // A fresh read begun after the change was seen, naming the recorded account: nothing waits.
    await new Promise((r) => setTimeout(r, 5));
    now += 60_000;
    expect((await line(d)).problem).toBeUndefined();
    expect(accounts.pending()).toBeUndefined();
  });

  withFake("account_change_stops_new_sessions: PROVIDER_ACCOUNT_CHANGED, exit 5, until a person confirms", async () => {
    const { dir, bin } = installFake("cli", { account: LABEL_A });
    const data = join(tmp, "data");
    const d = detectDeps(data, bin);
    const w = claudeWiring(() => line(d), data);
    const planner = sessionPlanner({
      roles: BUNDLED_ROLES,
      catalogue: Catalogue.load(BUNDLED_CATALOGUE),
      harnesses: () => new Set(["builtin", "claudeCode"] as never[]),
      hasKey: () => false,
      local: () => undefined,
      localModels: async () => [],
      claude: w.planning,
    });
    // The first account seen is the account: sessions plan.
    expect(await planner.plan(startReq, PEOPLE)).toMatchObject({ harness: "claudeCode", provider: "anthropic" });
    const first = (await line(d)).accountHash!;
    // The same account again (a fresh `auth status`): still fine.
    invalidateClaudeDetection();
    expect(await planner.plan(startReq, PEOPLE)).toMatchObject({ harness: "claudeCode" });
    // Signed in to another account: new sessions are refused.
    setAccount(dir, LABEL_B);
    const refused = await planner.plan(startReq, PEOPLE).then(
      () => undefined,
      (e: unknown) => e as { code: string; details: Record<string, unknown>; fix?: string },
    );
    expect(refused).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED", details: { harness: "claudeCode" } });
    expect(refused!.fix).toContain("finisherd provider account confirm claudeCode");
    expect(exitCodeOf("PROVIDER_ACCOUNT_CHANGED")).toBe(5);
    const changed = await line(d);
    expect(changed.problem?.code).toBe("PROVIDER_ACCOUNT_CHANGED");
    expect(changed.accountHash).not.toBe(first);
    // Other harnesses are not affected.
    expect(await sessionPlanner({ roles: BUNDLED_ROLES, catalogue: Catalogue.load(BUNDLED_CATALOGUE), harnesses: () => new Set(["fake"] as never[]), hasKey: () => false, local: () => undefined, localModels: async () => [], claude: w.planning }).plan({ ...startReq, harness: "fake" as never }, PEOPLE)).toMatchObject({ harness: "fake" });
    // Back on the recorded account: nothing waits any more.
    setAccount(dir, LABEL_A);
    expect(await planner.plan(startReq, PEOPLE)).toMatchObject({ harness: "claudeCode" });
    expect(new CliAccounts(data, { harness: "claudeCode" }).pending()).toBeUndefined();
    // Away again, then a person confirms: sessions plan on the new account.
    setAccount(dir, LABEL_B);
    await expect(planner.plan(startReq, PEOPLE)).rejects.toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED" });
    expect(new CliAccounts(data, { harness: "claudeCode" }).confirm(changed.accountHash!)).toEqual({ confirmed: true, accountHash: changed.accountHash, previous: first });
    expect(await planner.plan(startReq, PEOPLE)).toMatchObject({ harness: "claudeCode" });
    expect((await line(d)).problem).toBeUndefined();
    // The model cache is keyed by the same hash (Decision 11).
    w.cache.recordInstanceModels(changed.version!, changed.accountHash!, [{ id: "opus", displayName: "Opus", isDefault: false }]);
    expect(await planner.plan({ ...startReq, model: "opus" }, PEOPLE)).toMatchObject({ model: "opus" });
  });

  test("account_change_stops_new_sessions: the instance seam refuses a new session only; a running one continues", () => {
    const data = join(tmp, "data");
    mkdirSync(data, { recursive: true, mode: 0o700 });
    const a = instanceAccount(data, SIGNED_IN(LABEL_A), { newSession: true });
    expect(a.refused).toBeNull();
    expect(a.hash).toMatch(/^[0-9a-f]{8}$/);
    // Another account at a running session's instance (a respawn, a resume): it keeps running,
    // and the change is recorded, so the next new session is refused.
    const running = instanceAccount(data, SIGNED_IN(LABEL_B), { newSession: false });
    expect(running.refused).toBeNull();
    expect(running.hash).not.toBe(a.hash);
    expect(new CliAccounts(data, { harness: "claudeCode" }).pending()).toBe(running.hash);
    expect(instanceAccount(data, SIGNED_IN(LABEL_B), { newSession: true }).refused).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED", details: { harness: "claudeCode", accountHash: running.hash } });
    // Signed out: no hash, no refusal (the CLI's own error is PROVIDER_AUTH).
    expect(instanceAccount(data, { signedIn: false }, { newSession: true })).toEqual({ refused: null });
    // A running session's process says so (owner question O12, review 7D-2 S-c): another
    // account, an account that names no one while one is recorded, a record it cannot read.
    expect(running.notice).toBe("accountChanged");
    expect(instanceAccount(data, { signedIn: true, authMethod: "claude.ai" }, { newSession: false })).toEqual({ refused: null, notice: "accountChanged" });
    const file = join(data, "agents", accountFile("claudeCode"));
    writeFileSync(file, "{not json");
    expect(instanceAccount(data, SIGNED_IN(LABEL_A), { newSession: false })).toEqual({ refused: null, notice: "recordUnreadable" });
    expect(instanceAccount(data, { signedIn: true, authMethod: "claude.ai" }, { newSession: false })).toEqual({ refused: null, notice: "recordUnreadable" });
    expect(instanceAccountHash(data, "0123abcd", undefined, { newSession: false })).toEqual({ refused: null, notice: "recordUnreadable" });
    // Nothing recorded yet: an account naming no one says nothing.
    const fresh = join(tmp, "fresh");
    mkdirSync(fresh, { recursive: true, mode: 0o700 });
    expect(instanceAccount(fresh, { signedIn: true, authMethod: "claude.ai" }, { newSession: false })).toEqual({ refused: null });
  });

  withFake("account_change_stops_new_sessions over agent.session.start, with a running Claude Code session continuing", async () => {
    const restore = setSandboxStatusSource(NOT_READY);
    const turn = { expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } };
    const cli = installFake("cli", { account: LABEL_A, script: { steps: [turn, turn] } });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: cli.bin } } }));
    const server = new AgentServer(serverData);
    await server.start();
    try {
      const local = await server.local();
      const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
      ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
      const status = async (id: string) => ok<{ sessionInfo: { status: string } }>(await local.call("agent.session.get", { sessionId: id })).sessionInfo.status;
      const idle = async (id: string) => {
        for (let i = 0; i < 1000 && (await status(id)) !== "idle"; i++) await new Promise((r) => setTimeout(r, 20));
        expect(await status(id)).toBe("idle");
      };
      const running = ok<{ sessionInfo: { id: string } }>(await local.call("agent.session.start", { projectId, harness: "claudeCode", prompt: "first" })).sessionInfo;
      await idle(running.id);
      // The person signs the CLI in to another account: new sessions are refused (exit 5) ...
      setAccount(cli.dir, LABEL_B);
      const refused = await local.call("agent.session.start", { projectId, harness: "claudeCode", prompt: "new" });
      expect(refused.ok ? undefined : refused.error.code).toBe("PROVIDER_ACCOUNT_CHANGED");
      expect(exitCodeOf("PROVIDER_ACCOUNT_CHANGED")).toBe(5);
      // ... while the running session keeps taking prompts on its instance.
      ok(await local.call("agent.session.prompt", { sessionId: running.id, text: "second" }));
      await idle(running.id);
      expect(server.core.store.nodes(running.id, 1, 1000).filter((n) => n.kind === "usage")).toHaveLength(2);
    } finally {
      await server.stop();
      setSandboxStatusSource(restore);
    }
  });

  withFake("account_switch_under_a_running_session_is_noticed: its next process (a resume) says so and runs on (owner question O12)", async () => {
    // The home is the user's (plan 7D Task 19): a `claude auth login` to another account in their
    // own terminal moves a running session to it at its next process. Review 7D-1 S5: a notice
    // at least; the default continues, as 7D does (TODO(owner O12)).
    const restore = setSandboxStatusSource(NOT_READY);
    const cli = installFake("cli", { account: LABEL_A, script: { steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] } });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: cli.bin } } }));
    const server = new AgentServer(serverData);
    await server.start();
    try {
      const local = await server.local();
      const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
      ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
      const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await local.call("agent.session.start", { projectId, harness: "claudeCode", prompt: "go" }));
      const settled = async (want: string) => {
        for (const end = Date.now() + 20_000; Date.now() < end; await new Promise((r) => setTimeout(r, 20))) {
          const s = server.core.store.get(session.id)!;
          if (s.status === want && server.core.store.runs(session.id).at(-1)?.status !== "running") return s;
        }
        throw new Error(`not ${want}`);
      };
      const switched = () => server.core.store.nodes(session.id).filter((n) => n.kind === "notice" && Object.hasOwn(n.payload as object, "accountChanged"));
      await settled("idle");
      expect(switched()).toEqual([]);
      setAccount(cli.dir, LABEL_B);
      ok(await local.call("agent.session.interrupt", { sessionId: session.id }));
      await settled("interrupted");
      ok(await local.call("agent.session.resume", { sessionId: session.id, prompt: "again" }));
      expect(await settled("idle")).toMatchObject({ status: "idle" });
      expect(switched().map((n) => (n.payload as { accountChanged: unknown }).accountChanged)).toEqual([{ harness: "claudeCode", question: "O12" }]);
      expect(server.core.store.nodes(session.id).filter((n) => n.kind === "error")).toEqual([]);
    } finally {
      await server.stop();
      setSandboxStatusSource(restore);
    }
  });

  withFake("account_change_stops_new_sessions on the first session: no process ever names the e-mail, the CLI's home does (Decision 19)", async () => {
    // Verified on 2.1.321 (7D Task 0, s1a): a first start's `initialize.account` has no e-mail.
    // Detection's `auth status` on the CLI's home names the account all the same, so a
    // switch is seen before any session's later process could name it.
    const restore = setSandboxStatusSource(NOT_READY);
    const turn = { expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } };
    const cli = installFake("cli", { account: LABEL_A, script: { initialize: { account: { email: "$remove" } }, steps: [turn] } });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: cli.bin } } }));
    const server = new AgentServer(serverData);
    await server.start();
    try {
      const local = await server.local();
      const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
      ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
      ok(await local.call("agent.session.start", { projectId, harness: "claudeCode", prompt: "first" }));
      // Recorded from the CLI's home, under the subject an instance's e-mail would have.
      expect(new CliAccounts(serverData, { harness: "claudeCode" }).state().current?.hash).toBe(accountCheck(SIGNED_IN(LABEL_A), accountKey(serverData), null).hash);
      setAccount(cli.dir, LABEL_B);
      const refused = await local.call("agent.session.start", { projectId, harness: "claudeCode", prompt: "new" });
      expect(refused.ok ? undefined : refused.error).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED", details: { accountHash: accountCheck(SIGNED_IN(LABEL_B), accountKey(serverData), null).hash } });
    } finally {
      await server.stop();
      setSandboxStatusSource(restore);
    }
  });
});

// ---- failing closed ----

describe("the account record fails closed", () => {
  const setup = () => {
    const data = join(tmp, "data");
    mkdirSync(data, { recursive: true, mode: 0o700 });
    return { data, key: accountKey(data) };
  };

  test("state_unreadable_fails_closed: a corrupt or unreadable record never forgets a pending change", () => {
    const { data, key } = setup();
    const accounts = new CliAccounts(data, { harness: "claudeCode" });
    accounts.observe(SIGNED_IN(LABEL_A), key);
    accounts.observe(SIGNED_IN(LABEL_B), key);
    const file = join(data, "agents", accountFile("claudeCode"));
    const good = readFileSync(file, "utf8");
    for (const bad of ["{not json", JSON.stringify({ v: 2 }), JSON.stringify({ v: 1, pending: { hash: "label" } })]) {
      writeFileSync(file, bad);
      expect(() => accounts.state(), bad).toThrow(expect.objectContaining({ code: "PROVIDER_ACCOUNT_CHANGED", details: expect.objectContaining({ reason: "stateUnreadable" }) }));
      // Recording the old account again does not reset the record.
      expect(() => accounts.observe(SIGNED_IN(LABEL_A), key)).toThrow(expect.objectContaining({ code: "PROVIDER_ACCOUNT_CHANGED" }));
      expect(readFileSync(file, "utf8")).toBe(bad);
      expect(accountProblem(data)).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED", details: { reason: "stateUnreadable" } });
      expect(instanceAccount(data, SIGNED_IN(LABEL_A), { newSession: true }).refused).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED" });
    }
    if (!WIN && process.getuid?.() !== 0) {
      writeFileSync(file, good);
      chmodSync(file, 0o000);
      try {
        expect(() => accounts.pending()).toThrow(expect.objectContaining({ code: "PROVIDER_ACCOUNT_CHANGED", details: expect.objectContaining({ reason: "stateUnreadable", cause: "EACCES" }) }));
      } finally {
        chmodSync(file, 0o600);
      }
    }
    // Only a missing record is empty.
    rmSync(file);
    expect(accounts.state()).toEqual({ v: 1 });
  });

  test("expect_next_is_refused_while_a_change_waits_and_expires", () => {
    const { data, key } = setup();
    let now = Date.parse("2026-11-13T08:00:00Z");
    const accounts = new CliAccounts(data, { harness: "claudeCode", now: () => new Date(now) });
    const by = { kind: "console", id: "owner" };
    accounts.observe(SIGNED_IN(LABEL_A), key);
    accounts.observe(SIGNED_IN(LABEL_B), key);
    // B waits: an expectation now would let B through unseen.
    expect(() => accounts.expectNext(by)).toThrow(expect.objectContaining({ code: "PROVIDER_ACCOUNT_CHANGED", details: expect.objectContaining({ reason: "changeWaiting" }) }));
    expect(accounts.pending()).toBeDefined();
    accounts.observe(SIGNED_IN(LABEL_A), key);
    expect(accounts.pending()).toBeUndefined();
    // Expected, but the sign-in comes after the time limit: it waits for a person.
    expect(accounts.expectNext(by).expectUntil).toBe(new Date(now + EXPECT_TTL_MS).toISOString());
    now += EXPECT_TTL_MS + 1;
    expect(accounts.observe(SIGNED_IN(LABEL_B), key).changed).toBe(true);
    // Within the limit: taken, and audited with the hashes under the person.
    accounts.observe(SIGNED_IN(LABEL_A), key);
    const taken: unknown[] = [];
    registerAccountAudit(data, (who, d) => taken.push({ who, ...d }));
    const a = accounts.observe(SIGNED_IN(LABEL_A), key).hash;
    accounts.expectNext(by);
    now += EXPECT_TTL_MS - 1;
    const b = accounts.observe(SIGNED_IN(LABEL_B), key);
    expect(b.changed).toBe(false);
    expect(taken).toEqual([{ who: by, accountHash: b.hash, previousHash: a }]);
    expect(accounts.state()).toEqual({ v: 1, current: expect.objectContaining({ hash: b.hash }) });
  });

  test("confirm_takes_only_what_was_shown (unit)", () => {
    const { data, key } = setup();
    const accounts = new CliAccounts(data, { harness: "claudeCode" });
    const a = accounts.observe(SIGNED_IN(LABEL_A), key).hash;
    const b = accounts.observe(SIGNED_IN(LABEL_B), key).hash;
    const c = accounts.observe(SIGNED_IN(LABEL_C), key).hash;
    expect(() => accounts.confirm(b)).toThrow(expect.objectContaining({ code: "ACCOUNT_CONFIRM_STALE", details: { harness: "claudeCode", shown: b, accountHash: c } }));
    expect(accounts.pending()).toBe(c);
    expect(accounts.confirm(c)).toEqual({ confirmed: true, accountHash: c, previous: a });
    expect(accounts.confirm(c)).toEqual({ confirmed: false, accountHash: c });
  });

  test("no_label_subscription_is_not_identified: no sign-in is identified without a label", () => {
    const k = Buffer.alloc(32, 1);
    // Detection keeps only `claude.ai` and `console` by name (anything else is `other`), so a
    // method alone never tells two accounts apart (review of Decision 19, O4).
    for (const authMethod of ["claude.ai", "console", "other", "apiKey", undefined]) {
      const status = { signedIn: true, ...(authMethod === undefined ? {} : { authMethod }) };
      expect(accountIdentified(status), String(authMethod)).toBe(false);
      expect(() => accountCheck(status, k, null), String(authMethod)).toThrow(expect.objectContaining({ code: "INTERNAL" }));
    }
    // The instance seam: nothing recorded, no refusal unless a change already waits.
    const data = join(tmp, "data");
    mkdirSync(data, { recursive: true, mode: 0o700 });
    expect(instanceAccount(data, { signedIn: true, authMethod: "claude.ai" }, { newSession: true })).toEqual({ refused: null });
    expect(new CliAccounts(data, { harness: "claudeCode" }).state()).toEqual({ v: 1 });
    const accounts = new CliAccounts(data, { harness: "claudeCode" });
    accounts.observe(SIGNED_IN(LABEL_A), accountKey(data));
    const waiting = accounts.observe(SIGNED_IN(LABEL_B), accountKey(data)).hash;
    expect(instanceAccount(data, { signedIn: true, authMethod: "claude.ai" }, { newSession: true }).refused).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED", details: { accountHash: waiting } });
    // A running session's process is not refused, and says the account changed (O12, review 7D-2 S-c).
    expect(instanceAccount(data, { signedIn: true, authMethod: "claude.ai" }, { newSession: false })).toEqual({ refused: null, notice: "accountChanged" });
    // A record that cannot be read refuses a new session too.
    writeFileSync(join(data, "agents", accountFile("claudeCode")), "{");
    expect(instanceAccount(data, { signedIn: true, authMethod: "claude.ai" }, { newSession: true }).refused).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED", details: { reason: "stateUnreadable" } });
  });

  withFake("no_label_subscription_is_not_identified: a claude.ai sign-in whose CLI home names no account is PROVIDER_AUTH; a waiting change still stands", async () => {
    // Verified on 2.1.321 (7D Task 0, 04-auth-status B): a config dir without the profile names no
    // account (`email`/`orgId` null). Decision 19: on the CLI's home that is refused, never hashed, on every OS.
    const { dir, bin } = installFake("cli");
    signInHome(undefined);
    const data = join(tmp, "data");
    const d = detectDeps(data, bin);
    const l = await line(d);
    expect(l).toMatchObject({ signedIn: true, authMethod: "claude.ai", problem: { code: "PROVIDER_AUTH" } });
    expect(l.accountHash).toBeUndefined();
    expect(new CliAccounts(data, { harness: "claudeCode" }).state()).toEqual({ v: 1 });
    // A change seen elsewhere (an instance's `initialize.account`) waits: detection shows it.
    const accounts = new CliAccounts(data, { harness: "claudeCode" });
    accounts.observe(SIGNED_IN(LABEL_A), accountKey(data));
    const waiting = accounts.observe(SIGNED_IN(LABEL_B), accountKey(data)).hash;
    setAccount(dir, undefined);
    const after = await line(d);
    expect(after).toMatchObject({ signedIn: true, accountHash: waiting, problem: { code: "PROVIDER_ACCOUNT_CHANGED" } });
    const planner = sessionPlanner({ roles: BUNDLED_ROLES, catalogue: Catalogue.load(BUNDLED_CATALOGUE), harnesses: () => new Set(["claudeCode"] as never[]), hasKey: () => false, local: () => undefined, localModels: async () => [], claude: claudeWiring(() => line(d), data).planning });
    await expect(planner.plan(startReq, PEOPLE)).rejects.toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED" });
  });

  withFake("no_label_subscription_is_not_identified: a new session on a CLI home naming no account is refused PROVIDER_AUTH before the CLI starts", async () => {
    const restore = setSandboxStatusSource(NOT_READY);
    const cli = installFake("cli", { script: { initialize: { account: { email: "$remove" } }, steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] } });
    signInHome({ displayName: "no e-mail, no organization" });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: cli.bin } } }));
    const server = new AgentServer(serverData);
    await server.start();
    try {
      const local = await server.local();
      const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
      ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
      const r = await local.call("agent.session.start", { projectId, harness: "claudeCode", prompt: "go" });
      expect(r.ok ? undefined : r.error).toMatchObject({ code: "PROVIDER_AUTH", fix: expect.stringContaining("claude auth login") });
      expect(existsSync(join(serverData, "agents", "claude-account.json"))).toBe(false);
    } finally {
      await server.stop();
      setSandboxStatusSource(restore);
    }
  });

  withFake("no_label_subscription_is_not_identified: a running session's later process is not refused PROVIDER_AUTH (review of Decision 19, S4)", async () => {
    const restore = setSandboxStatusSource(NOT_READY);
    const cli = installFake("cli", { account: "a.7d2@example.invalid", script: { steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] } });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: cli.bin } } }));
    const server = new AgentServer(serverData);
    await server.start();
    try {
      const local = await server.local();
      const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
      ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
      const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await local.call("agent.session.start", { projectId, harness: "claudeCode", prompt: "go" }));
      const settled = async (want: string) => {
        for (const end = Date.now() + 20_000; Date.now() < end; await new Promise((r) => setTimeout(r, 20))) {
          const s = server.core.store.get(session.id)!;
          if (s.status === want && server.core.store.runs(session.id).at(-1)?.status !== "running") return s;
        }
        throw new Error(`not ${want}`);
      };
      await settled("idle");
      // The CLI's home now names no account: a new session would be refused ...
      signInHome({ displayName: "no e-mail, no organization" });
      ok(await local.call("agent.session.interrupt", { sessionId: session.id }));
      await settled("interrupted");
      // ... but this session's next process (its resume) starts and runs.
      ok(await local.call("agent.session.resume", { sessionId: session.id, prompt: "again" }));
      expect(await settled("idle")).toMatchObject({ status: "idle" });
      expect(server.core.store.runs(session.id).at(-1)?.status).toBe("completed");
      expect(server.core.store.nodes(session.id).filter((n) => n.kind === "error")).toEqual([]);
    } finally {
      await server.stop();
      setSandboxStatusSource(restore);
    }
  });

  withFake("pending_change_survives_a_failed_auth_status: a garbled, signed-out or missing answer lets nothing through", async () => {
    const { dir, bin } = installFake("cli", { account: LABEL_A });
    const data = join(tmp, "data");
    const d = detectDeps(data, bin);
    const planner = sessionPlanner({ roles: BUNDLED_ROLES, catalogue: Catalogue.load(BUNDLED_CATALOGUE), harnesses: () => new Set(["claudeCode"] as never[]), hasKey: () => false, local: () => undefined, localModels: async () => [], claude: claudeWiring(() => line(d), data).planning });
    await planner.plan(startReq, PEOPLE);
    setAccount(dir, LABEL_B);
    const waiting = (await line(d)).accountHash!;
    for (const auth of [{ loggedIn: "garbled" }, { loggedIn: false }]) {
      writeFileSync(join(dir, "script.json"), JSON.stringify({ auth }));
      invalidateClaudeDetection();
      const l = await line(d);
      expect(l.problem, JSON.stringify(auth)).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED" });
      expect(l.accountHash).toBe(waiting);
      await expect(planner.plan(startReq, PEOPLE), JSON.stringify(auth)).rejects.toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED" });
    }
    // A CLI whose version no longer answers (found, unusable) keeps the change on its line too.
    writeFileSync(join(dir, "fake-claude.json"), JSON.stringify({ script: "script.json", version: "garbled" }));
    invalidateClaudeDetection();
    expect((await line(d)).problem?.code).toBe("PROVIDER_ACCOUNT_CHANGED");
  });
});

// ---- confirming ----

describe("confirming a change", () => {
  let server: AgentServer;
  let cli: { dir: string; bin: string };

  async function boot(): Promise<void> {
    cli = installFake("cli", { account: LABEL_A });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: cli.bin } } }));
    server = new AgentServer(serverData);
    await server.start();
  }
  afterEach(async () => {
    await server?.stop();
  });

  async function run(argv: string[], prompt: Prompt = NOT_A_TERMINAL): Promise<{ code: number; out: string; err: string }> {
    let out = "";
    let err = "";
    const code = await runConsole([...argv, "--server-data", server.serverData], {
      prompt,
      output: { out: (t) => void (out += `${t}\n`), err: (t) => void (err += `${t}\n`) },
    });
    return { code, out, err };
  }

  const claudeLine = async () => {
    const local = await server.local();
    return ok<{ providers: WireProvider[] }>(await local.call("agent.providers", {})).providers.find((p) => p.harness === "claudeCode")!;
  };

  withFake("confirm_is_human_only_and_audited: y/N at a terminal, audited, nothing to confirm says so", async () => {
    await boot();
    const first = (await claudeLine()).accountHash!;
    // Nothing waits: said so, nothing asked.
    const idle = person();
    const none = await run(["provider", "account", "confirm", "claudeCode"], idle);
    expect(none.code, none.err).toBe(0);
    expect(none.out).toContain("No Claude Code account change waits");
    expect(idle.asked).toEqual([]);
    setAccount(cli.dir, LABEL_B);
    const changed = await claudeLine();
    expect(changed.error?.code).toBe("PROVIDER_ACCOUNT_CHANGED");
    // Not at a terminal: refused before anything connects.
    expect((await run(["provider", "account", "confirm", "claudeCode"])).code).toBe(7);
    expect((await run(["provider", "account", "confirm", "gemini"], person())).code).toBe(2);
    // Another harness's confirmation (7E Task 1, `confirm_takes_harness`) neither shows nor takes Claude Code's change.
    const other = person();
    const codex = await run(["provider", "account", "confirm", "codex"], other);
    expect(codex.code, codex.err).toBe(0);
    expect(codex.out).toContain("No Codex account change waits");
    expect(other.asked).toEqual([]);
    expect((await claudeLine()).error?.code).toBe("PROVIDER_ACCOUNT_CHANGED");
    // A person answers no: nothing changes.
    const no = person("n");
    const declined = await run(["provider", "account", "confirm", "claudeCode"], no);
    expect(declined.code).toBe(exitCodeOf("CONFIRMATION_REQUIRED"));
    expect(declined.code).toBe(7);
    expect(no.shown.join("\n")).toContain(changed.accountHash!);
    expect((await claudeLine()).error?.code).toBe("PROVIDER_ACCOUNT_CHANGED");
    // Yes: the new account is the account, audited.
    const yes = await run(["provider", "account", "confirm", "claudeCode"], person());
    expect(yes.code, yes.err).toBe(0);
    expect(yes.out).toContain(`now run on account ${changed.accountHash} (was ${first})`);
    expect((await claudeLine()).error).toBeUndefined();
    const audit = ok<{ entries: Array<{ kind: string; principalKind: string; outcome: string; details: Record<string, unknown> }> }>(await (await server.console()).call("auth.audit.list", { kind: "settings.write" }));
    const rows = audit.entries.filter((e) => e.details.rpc === "agent.account.confirm");
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({ principalKind: "console", outcome: "ok", details: { value: "claudeCode", accountHash: changed.accountHash, previousHash: first } });
    expect(JSON.stringify(audit)).not.toContain("label-7d11");
  });

  withFake("confirm_takes_only_what_was_shown: another account pending by the answer is ACCOUNT_CONFIRM_STALE", async () => {
    await boot();
    await claudeLine();
    setAccount(cli.dir, LABEL_B);
    const shown = (await claudeLine()).accountHash!;
    // While the person reads the question, the CLI is signed in to a third account.
    const p = person();
    const ask = p.ask;
    let third = "";
    p.ask = async (q) => {
      setAccount(cli.dir, LABEL_C);
      third = (await claudeLine()).accountHash!;
      return ask(q);
    };
    const r = await run(["provider", "account", "confirm", "claudeCode"], p);
    expect(r.code).toBe(4);
    expect(exitCodeOf("ACCOUNT_CONFIRM_STALE")).toBe(4);
    expect(r.err).toContain("ACCOUNT_CONFIRM_STALE");
    expect(third).not.toBe(shown);
    expect(p.shown.join("\n")).toContain(shown);
    // Nothing was taken: the third account still waits; it is confirmed only when shown.
    const still = await claudeLine();
    expect(still).toMatchObject({ accountHash: third, error: { code: "PROVIDER_ACCOUNT_CHANGED" } });
    // Over the wire, a confirmation names the account it takes.
    const owner = await server.console();
    const challenge = ok<{ code: string }>(await owner.call("console.challenge", {})).code;
    expect(codeOf2(await owner.call("agent.account.confirm", { harness: "claudeCode", challenge }))).toBe("INVALID_REQUEST");
    expect((await run(["provider", "account", "confirm", "claudeCode"], person())).code).toBe(0);
    expect((await claudeLine()).error).toBeUndefined();
  });

  withFake("confirm_is_human_only_and_audited: `fin`'s own principal is refused over RPC", async () => {
    await boot();
    const local = await server.local();
    expect(codeOf2(await local.call("agent.account.confirm", { harness: "claudeCode" }))).toBe("SCOPE_DENIED");
  });

  test("confirm_is_human_only_and_audited: an agent or a device is refused whatever it holds", async () => {
    const wide = ["agent.admin", "agent.run", "agent.read", "server.read", "project.read", "project.write"];
    const principals: Record<number, Principal> = {
      1: { kind: "console", id: "console", scopes: wide, projects: "*", branches: "*", human: true } as Principal,
      2: { kind: "device", id: "01device00000000000000000a", scopes: wide, projects: "*", branches: "*", human: true } as Principal,
      3: { kind: "agent", id: "01agent000000000000000000a", scopes: wide, projects: "*", branches: "*", human: false } as Principal,
    };
    const reached: unknown[] = [];
    const h = chainHarness(principals, { projects: { isOpen: () => true, dirOf: () => "/p", resolveBranch: () => undefined } as never }, () => ({
      "agent.account.confirm": (p: unknown) => Effect.sync(() => (reached.push(p), { confirmed: true })),
    }));
    expect(ruleOf("agent.account.confirm")).toMatchObject({ scopes: ["agent.admin"], only: "consoleOnly" });
    for (const client of [2, 3]) {
      const e = errorOf(await h.call(client, "agent.account.confirm", { harness: "claudeCode", challenge: h.challenge(client) }));
      expect(e, String(client)).toMatchObject({ code: "SCOPE_DENIED", details: { reason: "principalKind", allowed: ["console"] } });
    }
    expect(h.audited.filter((a) => a.kind === "auth.denied")).toHaveLength(2);
    // The console without the typed code is refused; with it, the call goes through.
    expect(codeOf(await h.call(1, "agent.account.confirm", { harness: "claudeCode" }))).toBe("CONFIRMATION_REQUIRED");
    expect(Exit.isSuccess(await h.call(1, "agent.account.confirm", { harness: "claudeCode", challenge: h.challenge(1) }))).toBe(true);
    expect(reached).toHaveLength(1);
  });

  withFake("signin_then_change_needs_no_confirm: `provider signin --confirm` lets the next change through, once", async () => {
    await boot();
    const first = (await claudeLine()).accountHash!;
    // Not at a terminal: refused before anything is printed or sent.
    const notty = await run(["provider", "signin", "claudeCode", "--confirm"]);
    expect(notty.code).toBe(7);
    expect(notty.out).toBe("");
    const p = person();
    const signin = await run(["provider", "signin", "claudeCode", "--confirm"], p);
    expect(signin.code, signin.err).toBe(0);
    expect(signin.out).toContain("auth login");
    expect(signin.out).toContain("The next Claude Code account is taken as expected.");
    expect(p.asked).toEqual(["Proceed? [y/N] "]);
    // The person signs in to another account: no confirmation needed.
    setAccount(cli.dir, LABEL_B);
    const next = await claudeLine();
    expect(next.error).toBeUndefined();
    expect(next.accountHash).not.toBe(first);
    // The expectation is spent: a later change waits for a person again.
    setAccount(cli.dir, LABEL_C);
    expect((await claudeLine()).error?.code).toBe("PROVIDER_ACCOUNT_CHANGED");
    // Taking the expected change is audited under the person, hashes only.
    const audit = ok<{ entries: Array<{ principalKind: string; details: Record<string, unknown> }> }>(await (await server.console()).call("auth.audit.list", { kind: "settings.write" }));
    const rows = audit.entries.filter((e) => e.details.rpc === "agent.account.confirm");
    expect(rows.map((e) => e.details.value).sort()).toEqual(["claudeCode.next", "claudeCode.taken"]);
    expect(rows.find((e) => e.details.value === "claudeCode.taken")).toMatchObject({ principalKind: "console", details: { accountHash: next.accountHash, previousHash: first } });
    // With a change waiting, `--confirm` is refused: it would let that one through unseen.
    const refused = await run(["provider", "signin", "claudeCode", "--confirm"], person());
    expect(refused.code).toBe(5);
    expect(refused.err).toContain("PROVIDER_ACCOUNT_CHANGED");
    expect((await claudeLine()).error?.code).toBe("PROVIDER_ACCOUNT_CHANGED");
  });
});

const codeOf2 = (e: { ok: boolean; error?: { code: string } }) => (e.ok ? undefined : e.error?.code);

// ---- the CLI-home spy ----

describe("the CLI's own home", () => {
  /** What finisherd may not have done in the CLI's home (both spellings of it), and its sign-in untouched. */
  const expectUntouched = () => {
    const roots = [...new Set([cliHome(), realpathSync(cliHome())])];
    // The configured home's top level is listed for its state file's `.claude.json.tmp.*` staging
    // siblings (review 7D codexo-3 S1), as HOME is: that folder itself, never below it.
    const topLevel = (t: { fn: string; path: string }) => /^(readdir|opendir)(Sync)?$/.test(t.fn) && roots.includes(t.path);
    expect(forbiddenTouches(roots, spy.touched.filter((t) => !topLevel(t)))).toEqual([]);
    expect(readFileSync(join(cliHome(), ".credentials.json"), "utf8")).toBe(CREDENTIAL);
    // The test's own home, never the user's (plan 7D Task 19).
    expect(cliHome().startsWith(tmp)).toBe(true);
  };

  withFake("finisherd_never_opens_credential_files: detection, a probe, agent.providers, sign-in and confirm commands", async () => {
    const { dir, bin } = installFake("cli", { account: LABEL_A });
    const unsigned = installFake("cli-unsigned", {
      script: { auth: { loggedIn: false }, initialize: { account: { tokenSource: "none", apiProvider: "firstParty" } }, steps: [{ expect: "user", notLoggedIn: true }] },
    });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: bin } } }));
    spy.touched.length = 0;

    // Detection (in this process, as the server's would) and the capability probe.
    const d = detectDeps(serverData, bin);
    expect((await line(d)).accountHash).toMatch(/^[0-9a-f]{8}$/);
    const probed = await Effect.runPromiseExit(
      probe({ installed: true, version: "2.1.321", supported: null, signedIn: false, capabilities: CLAUDE_CAPABILITIES }, "spy", { sandbox: d.sandbox, binary: unsigned.bin, timeoutMs: 10_000 }),
    );
    expect(Exit.isSuccess(probed), JSON.stringify(probed)).toBe(true);

    // The server: agent.providers, the console's sign-in and confirm commands.
    const server = new AgentServer(serverData);
    await server.start();
    try {
      const run = (argv: string[], prompt: Prompt = NOT_A_TERMINAL) => runConsole([...argv, "--server-data", serverData], { prompt, output: { out: () => undefined, err: () => undefined } });
      const local = await server.local();
      ok(await local.call("agent.providers", {}));
      expect(await run(["provider", "signin", "claudeCode"])).toBe(0);
      expect(await run(["provider", "signout", "claudeCode"])).toBe(0);
      expect(await run(["provider", "signin", "claudeCode", "--confirm"], person())).toBe(0);
      setAccount(dir, LABEL_B);
      setAccount(dir, LABEL_C);
      ok(await local.call("agent.providers", {}));
      expect(await run(["provider", "account", "confirm", "claudeCode"], person())).toBe(0);
      expect(await run(["agent", "providers", "--json"])).toBe(0);
    } finally {
      await server.stop();
    }
    expect(spy.touched.length, "the spy records finisherd's calls").toBeGreaterThan(100);
    expect(spy.touched.some((t) => t.path.startsWith(join(serverData, "agents")))).toBe(true);
    expectUntouched();
    expect(existsSync(join(serverData, "providers"))).toBe(false);
  });

  withFake("finisherd_never_opens_credential_files: a scripted session with a permission prompt, an interrupt, a resume and the end", async () => {
    const turn = { expect: "user", ask: { tool: "Read", input: { file_path: "notes.txt" } }, onAllow: [], cumulativeUsage: { inputTokens: 1, outputTokens: 1 } };
    // A real `get_sandbox_dialog` answer (#296): the session's own sandbox check runs, and reads nothing under the home.
    const restrictions = { fs_allow_write: [], unix_sockets: [], allow_all_unix_sockets: false, network_allowed_domains: [] };
    const sandboxDialog = { enabled: true, mode: "regular", unsandboxed_fallback: false, excluded_commands: ["docker"], policy_origins: [], restrictions };
    const { bin } = installFake("cli", { account: LABEL_A, script: { sandboxDialog, steps: [turn, { expect: "user", sleep: 60_000 }] } });
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    // Manual mode: the Read is a permission prompt the runtime decides (7D Task 20 kept it so).
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: bin, autoMode: false } } }));
    const previous = setSandboxStatusSource(NOT_READY);
    const server = new AgentServer(serverData);
    let firstTurn = "";
    try {
      await server.start();
      const local = await server.local();
      const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
      ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
      spy.touched.length = 0;
      const status = async (id: string) => ok<{ sessionInfo: { status: string } }>(await local.call("agent.session.get", { sessionId: id })).sessionInfo.status;
      const owner = await server.console();
      // Manual mode (7D Task 20, AM-2): every Read the fake makes is a person's card; allowed here.
      const until = async (id: string, want: string) => {
        for (const end = Date.now() + 25_000; (await status(id)) !== want; await new Promise((r) => setTimeout(r, 20))) {
          const card = server.core.store.approvals(id).find((a) => a.status === "open");
          if (card !== undefined && want !== "interrupted") ok(await confirmed(owner, "agent.approval.answer", { id: card.id, decision: "allow" }));
          if (Date.now() > end) throw new Error(`not ${want}`);
        }
      };
      // The first turn's permission prompt (`can_use_tool`) is decided by the runtime, with the
      // `cliHome` rule resolving the tool's target (`lstat`/`realpath` only).
      const id = ok<{ sessionInfo: { id: string } }>(await local.call("agent.session.start", { projectId, harness: "claudeCode", prompt: "read the notes" })).sessionInfo.id;
      await until(id, "idle");
      firstTurn = JSON.stringify(server.core.store.nodes(id, 1, 100));
      expect(server.core.store.nodes(id, 1, 100).some((n) => n.kind === "approval")).toBe(true);
      // A second turn interrupted mid-way, then resumed (`--resume=`), then the end.
      ok(await local.call("agent.session.prompt", { sessionId: id, text: "more" }));
      await until(id, "running");
      ok(await local.call("agent.session.interrupt", { sessionId: id }));
      await until(id, "interrupted");
      writeFileSync(join(tmp, "cli", "script.json"), JSON.stringify({ steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] }));
      ok(await local.call("agent.session.resume", { sessionId: id }));
      ok(await local.call("agent.session.prompt", { sessionId: id, text: "again" }));
      await until(id, "idle");
      ok(await local.call("agent.session.end", { sessionId: id }));
      await until(id, "ended");
    } finally {
      await server.stop();
      setSandboxStatusSource(previous);
    }
    expect(spy.touched.some((t) => t.path.startsWith(join(serverData, "agents")))).toBe(true);
    // The check ran: the session's notice names what the user's settings loosened. Windows has no
    // Bash sandbox to loosen (`instanceSandbox`: unavailable, `windows`): the notice names its Bash unconfined.
    // On Windows this proves less: that instance has no sandbox keys, so `settleSandbox` returns it
    // before looking at the settings' answer, and the unconfined residual comes from the platform
    // alone; it would be there had the user's settings never been checked. What still holds there
    // is the rest of the test: the session ran to its end and read nothing under the CLI's home.
    expect(firstTurn).toContain(process.platform === "win32" ? "am-qb-bash-unconfined" : "sandbox.excludedCommands");
    expectUntouched();
  });

  test("the spy flags what the rule forbids", () => {
    // The spy's own rule: an inspection of the home or a target is allowed, anything else not.
    const h = "/x/home";
    const t = (fn: string, path: string) => ({ fn, path });
    expect(forbiddenTouches([h], [t("realpath", h), t("lstatSync", `${h}/a`), t("statSync", h), t("native", h), t("readFileSync", "/x/other")])).toEqual([]);
    // A listing only inside a folder the guard lists for inodes (review 7D opus-r3 S4).
    expect(forbiddenTouches([h], [t("readdirSync", `${h}/credentials`), t("opendirSync", `${h}/credentials/federation`)], [`${h}/credentials`])).toEqual([]);
    expect(forbiddenTouches([h], [t("opendirSync", `${h}/projects`)], [`${h}/credentials`])).toHaveLength(1);
    for (const fn of ["readFileSync", "openSync", "readdirSync", "opendirSync", "chmodSync", "copyFileSync", "writeFile", "rm", "spawn.cwd", "existsSync"]) {
      expect(forbiddenTouches([h], [t(fn, `${h}/.credentials.json`)]), fn).toHaveLength(1);
    }
    expect(forbiddenTouches([h], [t("readFileSync", "/x/home2/a")])).toEqual([]);
    // What the spy records (review 7D-1 nit): a `Buffer` path, a relative one (resolved against
    // the cwd), and a spawned program's path and arguments, not only its `cwd`.
    const own = cliHomeSpy();
    const fs = own.mockFs({ readFileSync: (..._a: unknown[]) => "", promises: {} });
    const cp = own.mockSpawns({ spawn: (..._a: unknown[]) => undefined, execFile: (..._a: unknown[]) => undefined });
    fs.readFileSync(Buffer.from(`${h}/.credentials.json`));
    fs.readFileSync("rel/a.json");
    cp.spawn("/bin/cat", [`${h}/.credentials.json`], { cwd: "/tmp" });
    cp.execFile(`${h}/bin/tool`, ["--x"]);
    expect(own.touched).toEqual(
      expect.arrayContaining([
        t("readFileSync", `${h}/.credentials.json`),
        t("readFileSync", join(process.cwd(), "rel/a.json")),
        t("spawn.argv", `${h}/.credentials.json`),
        t("execFile.argv", `${h}/bin/tool`),
      ]),
    );
    expect(forbiddenTouches([h], own.touched).map((x) => x.fn).sort()).toEqual(["execFile.argv", "readFileSync", "spawn.argv"]);
  });
});
