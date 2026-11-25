// A CLI harness's request that no rule decides asks a person (plan 7D/7E auto modes, AM-0:
// AM-2, AM-7; owner, 2026-11-18, Q2(a)): the synthetic rule `harness.ask`, which only a proven
// remembered allow of exactly the request's name, applying to the session's project, lifts.
// Wiring `layered.lifts` also lets a remembered allow lift a matching `ask tool:*` rule (R9).
// A native shell's request while the CLI process is unconfined asks under the managed
// `sandbox.notEnforced` rule, which nothing lifts; Codex's `shell` shares `Bash`'s rules.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { cliHomeRule, encodeProjectPath, resolveCliHome } from "../src/agent/cli-home.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { providerPermissions, type ProviderRequest } from "../src/agent/permissions.ts";
import { useProbeClock } from "../src/agent/path-probe.ts";
import { manualProbeClock } from "./support/probe-clock.ts";
import type { Role } from "../src/agent/roles.ts";
import { remember } from "../src/agent/remember.ts";
import { scopesOf } from "../src/agent/remember-scopes.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { AgentStore } from "../src/agent/store.ts";
import { harnessLift, LayeredRules, type RuleSource } from "../src/agent/rules.ts";
import { hashOf } from "../src/agent/trust.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { cardPath } from "./support/card-path.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";
import { DIR_LINK } from "./support/link-or-skip.ts";

const HOST = process.platform;
const WIN = HOST === "win32";

let dir: string;
let serverData: string;
let control: ControlStore;
let ruleStore: RuleStore;
let roleRules: Rule[];
let n = 0;
const dirs = new Map<string, string>();

// The request probes' clock stands still (`useProbeClock`): their 100 ms wait never passes under
// load, so a card here always names the resolved path (a macOS run under load once saw the
// fail-closed text card instead, the late probe's established fallback, pinned in agent-path-probe).
let restoreClock: () => void;
beforeEach(() => {
  restoreClock = useProbeClock(manualProbeClock().clock);
  dir = mkdtempSync(join(tmpdir(), "harness-ask-"));
  serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  control = openControlStore(serverData, { serverId: "sid", checkpoint: false });
  // The agent store runs the agent migrations (the rule tables among them).
  const clock = manualClock(1_794_571_200_000);
  new AgentStore(control, serverData, clock, systemIds(clock));
  ruleStore = new RuleStore(control.db);
  roleRules = [];
  dirs.clear();
  for (const p of ["P1", "P2"]) {
    const d = join(dir, p);
    mkdirSync(join(d, "workspace", "S1"), { recursive: true });
    dirs.set(p, d);
  }
});

afterEach(async () => {
  restoreClock();
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

const session = (o: Partial<Session> = {}) => ({ id: "S1", projectId: "P1", mode: "draft", role: "editor", harness: "codex", ...o }) as unknown as Session;
const layered = () => new LayeredRules({ serverData, store: ruleStore, roles: new Map([["editor", { rules: roleRules } as unknown as Role]]), dirOf: (id) => dirs.get(id) });
const explain = (req: ProviderRequest, s = session()) => Effect.runPromise(providerPermissions({ rules: layered(), dirOf: (id) => dirs.get(id) }).explain(s, req));
/** A codex request (a CLI harness: `finalAsk`, as `provider-requests.ts` derives it). */
const cli = (tool: string, input: unknown, more: Partial<ProviderRequest> = {}): ProviderRequest => ({ tool, input, finalAsk: true, ...more });
const READ = cli("Read", { file_path: "/data/notes.md" });
// Its card names the path as resolved (on Windows on the current drive, spelled with `/`, #485).
const NAME = `tool:Read(${cardPath(resolve("/data/notes.md"))})`;

/** A remembered allow, as `remember.ts` writes one: the local rule and its record. */
const remembered = (command: string, o: { projectId?: string; sessionId?: string } = {}) =>
  ruleStore.add({ id: `rem${++n}`, effect: "allow", command, projectId: o.projectId ?? "P1", ...(o.sessionId === undefined ? {} : { sessionId: o.sessionId }), source: `approval:A${n}`, createdAt: 1 }, `A${n}`);
/**
 * A person's `remember` of a card's command, as `agent.approval.answer` writes it: projectLocal,
 * or session for a host path in the session's workspace, which offers no more (#672).
 */
const rememberCard = (command: string, decision: "allow" | "deny" = "allow") =>
  remember(
    { ruleStore, sessions: { get: () => session() }, dirOf: (id) => dirs.get(id), audit: { append: () => undefined } as never, clock: manualClock(1) },
    { id: `A${++n}`, sessionId: "S1", kind: "provider", status: "open", subject: { command }, argsHash: "h", requestedAt: 0, expiresAt: 1 } as never,
    decision,
    scopesOf({ subject: { command }, sessionId: "S1" }).includes("projectLocal") ? "projectLocal" : "session",
    PEOPLE,
  ).rule;
const plain = (command: string, effect: Rule["effect"] = "allow") => ruleStore.add({ id: `loc${++n}`, effect, command, projectId: "P1", source: "test", createdAt: 1 });
const settingsRules = (file: string, rules: unknown[]) => writeFileSync(join(serverData, file), JSON.stringify({ agents: { rules } }));
const projectFile = (projectId: string, rules: unknown[]) => writeFileSync(join(dirs.get(projectId)!, "finisher.rules.json"), JSON.stringify({ rules }));
const trust = (projectId: string) => ruleStore.trust(projectId, hashOf(readFileSync(join(dirs.get(projectId)!, "finisher.rules.json"))), "console:owner", 1);

const HARNESS_ASK = { decision: "ask", reason: "harness", rule: "harness.ask", layer: "local" } as const;

describe("harness.ask (AM-2)", () => {
  test("harnessLift: only a proven remembered allow of exactly the name, for the session's project (and session), lifts", () => {
    const allow = (command: string, extra: Partial<Rule> = {}): Rule => ({ id: `a${++n}`, effect: "allow", command, layer: "local", source: "approval:A", createdAt: 0, ...extra });
    const exact = allow(NAME);
    const s1 = session();
    const lifts = (pairs: Array<[Rule, { projectId: string; sessionId?: string }]>) => ({ remembered: new Map(pairs), projectIds: ["P1", "P2"] });
    expect(harnessLift(NAME, s1, [exact], lifts([[exact, { projectId: "P1" }]]))).toBe(exact);
    // Not proven, another project, another session, a glob, a where: none lifts.
    expect(harnessLift(NAME, s1, [exact], lifts([]))).toBeUndefined();
    expect(harnessLift(NAME, s1, [exact], lifts([[exact, { projectId: "P2" }]]))).toBeUndefined();
    expect(harnessLift(NAME, s1, [exact], lifts([[exact, { projectId: "P1", sessionId: "S2" }]]))).toBeUndefined();
    expect(harnessLift(NAME, s1, [exact], lifts([[exact, { projectId: "P1", sessionId: "S1" }]]))).toBe(exact);
    const glob = allow("tool:Read(*)");
    expect(harnessLift(NAME, s1, [glob], lifts([[glob, { projectId: "P1" }]]))).toBeUndefined();
    const where = allow(NAME, { where: { mode: "draft" } });
    expect(harnessLift(NAME, s1, [where], lifts([[where, { projectId: "P1" }]]))).toBeUndefined();
    const deny = allow(NAME, { effect: "deny" });
    expect(harnessLift(NAME, s1, [deny], lifts([[deny, { projectId: "P1" }]]))).toBeUndefined();
    expect(harnessLift(NAME, s1, [exact], undefined)).toBeUndefined();
  });

  test("large_shell_request_decided_in_bounded_time (B-1): a 32 KB Codex command is decided in linear time, not quadratic", async () => {
    const big = `echo ${"x".repeat(32 * 1024)}`;
    // A user ask whose glob is matched against the whole command: the rule-glob path is bounded too.
    const glob: Rule = { id: "xs", effect: "ask", command: "tool:Bash(*x*)", layer: "user", source: "settings.json", createdAt: 0 };
    const rules: RuleSource = { layers: () => ({ rules: [glob], projects: new Map(), lifts: { remembered: new Map(), projectIds: ["P1"] } }) };
    const req = cli("shell", { command: big }, { nativeShell: true });
    const timed = async (source: RuleSource) => {
      const p = providerPermissions({ rules: source, dirOf: (id) => dirs.get(id) });
      await Effect.runPromise(p.explain(session(), cli("shell", { command: "warm" }, { nativeShell: true })));
      const t0 = performance.now();
      const x = await Effect.runPromise(p.explain(session(), req));
      return { x, ms: performance.now() - t0 };
    };
    // The harness.ask path alone (no rule at all): its exact lookup of the 32 KB name is bounded.
    const alone = await timed({ layers: () => ({ rules: [], projects: new Map(), lifts: { remembered: new Map(), projectIds: ["P1"] } }) });
    expect(alone.x).toMatchObject({ ...HARNESS_ASK, command: `tool:shell(${big})` });
    expect(alone.ms).toBeLessThan(250);
    // The rule-glob path: took 10.8 s here (review B-1); exact lookups take milliseconds.
    const globbed = await timed(rules);
    expect(globbed.x).toMatchObject({ decision: "ask", reason: "rule", rule: "xs", layer: "user", command: `tool:Bash(${big})` });
    expect(globbed.ms).toBeLessThan(250);
  });

  test("unrememberable_name_asks_at_once: a name no rule can hold asks, whatever allows exist", async () => {
    const name = "tool:shell(ls | grep x)";
    const allow: Rule = { id: "x", effect: "allow", command: name, layer: "local", source: "approval:A", createdAt: 0 };
    const rules: RuleSource = { layers: () => ({ rules: [allow], projects: new Map(), lifts: { remembered: new Map([[allow, { projectId: "P1" }]]), projectIds: ["P1"] } }) };
    const x = await Effect.runPromise(providerPermissions({ rules, dirOf: (id) => dirs.get(id) }).explain(session(), cli("shell", { command: "ls | grep x" }, { nativeShell: true })));
    expect(x).toMatchObject({ ...HARNESS_ASK, command: name });
  });

  test("cli_request_with_no_rule_asks: a codex request no rule names asks under harness.ask, on its most specific name", async () => {
    expect(await explain(READ)).toEqual({ ...HARNESS_ASK, command: NAME });
    expect(await explain(cli("WebFetch", null))).toMatchObject({ ...HARNESS_ASK, command: "tool:WebFetch" });
    // Every mode, the policy's allow included.
    for (const mode of ["plan", "draft", "auto"] as const) expect(await explain(READ, session({ mode })), mode).toMatchObject(HARNESS_ASK);
    const decide = await Effect.runPromise(providerPermissions({ rules: layered(), dirOf: (id) => dirs.get(id) }).decideProviderRequest(session(), READ));
    expect(decide).toEqual({ ask: "harness.ask" });
  });

  test("plain_allow_rule_does_not_lift_harness_ask: an exact allow in the user, project, local or role layer lifts nothing", async () => {
    const allow = { id: "a", effect: "allow", command: NAME };
    settingsRules("settings.json", [allow]);
    expect(await explain(READ)).toMatchObject(HARNESS_ASK);
    projectFile("P1", [allow]);
    trust("P1");
    expect(await explain(READ)).toMatchObject(HARNESS_ASK);
    plain(NAME);
    expect(await explain(READ)).toMatchObject(HARNESS_ASK);
    roleRules.push({ id: "r", effect: "allow", command: NAME, layer: "role", source: "role", createdAt: 0 });
    expect(await explain(READ)).toMatchObject(HARNESS_ASK);
  });

  test("remembered_allow_lifts_harness_ask: a proven projectLocal allow of exactly the name", async () => {
    const r = remembered(NAME);
    // N2: the audit names the remembered rule that lifted it, never the sandbox.
    expect(await explain(READ)).toEqual({ decision: "allow", reason: "remembered", rule: r.id, layer: "local", command: NAME });
  });

  test("harness_ask_bound_to_session_project: the session project's remembered allow lifts it, whatever projects the layering names", async () => {
    const allow: Rule = { id: "rem", effect: "allow", command: NAME, layer: "local", source: "approval:A", createdAt: 0 };
    const src = (projectId: string): RuleSource => ({ layers: () => ({ rules: [allow], projects: new Map(), lifts: { remembered: new Map([[allow, { projectId }]]), projectIds: ["P1", "P2"] } }) });
    const ex = (rules: RuleSource) => Effect.runPromise(providerPermissions({ rules, dirOf: (id) => dirs.get(id) }).explain(session(), READ));
    expect(await ex(src("P1"))).toMatchObject({ decision: "allow", reason: "remembered", rule: "rem" });
    expect(await ex(src("P2"))).toMatchObject(HARNESS_ASK);
  });

  test("remembered_allow_other_name_does_not_lift: another path, the plain tool name or a glob", async () => {
    remembered("tool:Read(/data/other.md)");
    remembered("tool:Read");
    remembered("tool:Read(*)");
    remembered("tool:WebFetch(/data/notes.md)");
    expect(await explain(READ)).toMatchObject(HARNESS_ASK);
  });

  test("remembered_allow_other_project_does_not_lift", async () => {
    remembered(NAME, { projectId: "P2" });
    expect(await explain(READ)).toMatchObject(HARNESS_ASK);
    expect(await explain(READ, session({ projectId: "P2" }))).toMatchObject({ decision: "allow", reason: "remembered" });
  });

  test("session_remembered_lifts_only_its_session", async () => {
    remembered(NAME, { sessionId: "S1" });
    expect(await explain(READ)).toMatchObject({ decision: "allow", reason: "remembered" });
    expect(await explain(READ, session({ id: "S2" }))).toMatchObject(HARNESS_ASK);
  });

  test("agent_written_project_rules_cannot_lift: an appended allow leaves the file untrusted; a reused remembered id is unproven", async () => {
    projectFile("P1", [{ id: "base", effect: "deny", command: "render" }]);
    trust("P1");
    // The agent appends an allow of the exact name: the file no longer matches its trust.
    projectFile("P1", [{ id: "base", effect: "deny", command: "render" }, { id: "mine", effect: "allow", command: NAME }]);
    expect(await explain(READ)).toMatchObject(HARNESS_ASK);
    // Even trusted, a file rule reusing a remembered local rule's id matches no record of its layer.
    const local = remembered(NAME, { projectId: "P2" });
    projectFile("P1", [{ id: local.id, effect: "allow", command: NAME }]);
    trust("P1");
    expect(await explain(READ)).toMatchObject(HARNESS_ASK);
  });

  test("remembered_allow_now_lifts_user_ask_tool_rule: a bare ask tool:X card carries the request's name, whose remember lifts it (R9, S-B)", async () => {
    settingsRules("settings.json", [{ id: "fetch", effect: "ask", command: "tool:WebFetch" }]);
    const fetch = { tool: "WebFetch", input: { url: "https://a.example" } };
    const card = await explain(fetch);
    // The card names the request, never the bare tool (a bare name is never remembered).
    expect(card).toEqual({ decision: "ask", reason: "rule", rule: "fetch", layer: "user", command: "tool:WebFetch(https://a.example)" });
    rememberCard(card.command);
    expect(await explain(fetch)).toMatchObject({ decision: "allow", reason: "sandbox" });
    // That request only: another URL still asks.
    expect(await explain({ tool: "WebFetch", input: { url: "https://b.example" } })).toMatchObject({ decision: "ask", rule: "fetch", command: "tool:WebFetch(https://b.example)" });
    // A CLI harness's request is lifted past both asks by the same remembered rule.
    expect(await explain(cli("WebFetch", { url: "https://a.example" }))).toMatchObject({ decision: "allow", reason: "remembered" });
  });

  test("bare_ask_lift_never_reaches_deny_or_managed (S-B): a remembered exact allow lifts neither", async () => {
    const fetch = { tool: "WebFetch", input: { url: "https://a.example" } };
    rememberCard("tool:WebFetch(https://a.example)");
    settingsRules("settings.json", [{ id: "fetch", effect: "deny", command: "tool:WebFetch" }]);
    expect(await explain(fetch)).toMatchObject({ decision: "deny", rule: "fetch", layer: "user" });
    settingsRules("settings.json", []);
    settingsRules("managed-settings.json", [{ id: "m", effect: "ask", command: "tool:WebFetch" }]);
    expect(await explain(fetch)).toMatchObject({ decision: "ask", reason: "rule", rule: "m", layer: "managed", command: "tool:WebFetch(https://a.example)" });
    // A bare name is still never remembered.
    expect(() => rememberCard("tool:WebFetch")).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "notExact" }) }));
  });

  test("managed_ask_still_not_lifted", async () => {
    settingsRules("managed-settings.json", [{ id: "m", effect: "ask", command: "tool:Read" }]);
    remembered("tool:Read");
    remembered(NAME);
    expect(await explain(READ)).toMatchObject({ decision: "ask", reason: "rule", rule: "m", layer: "managed" });
  });

  test("deny_rule_beats_harness_ask", async () => {
    plain(NAME, "deny");
    remembered(NAME);
    expect(await explain(READ)).toMatchObject({ decision: "deny", reason: "rule", layer: "local" });
  });

  test("cli_home_beats_harness_ask", async () => {
    const home = join(dir, "home", ".claude");
    const ws = join(dirs.get("P1")!, "workspace", "S1");
    mkdirSync(join(home, "projects", encodeProjectPath(ws)), { recursive: true });
    writeFileSync(join(home, ".credentials.json"), "{}");
    const h = (await resolveCliHome("claudeCode", HOST, WIN ? { USERPROFILE: join(dir, "home") } : { HOME: join(dir, "home") }))!;
    const req = cli("Read", { file_path: join(home, ".credentials.json") }, { cliHome: cliHomeRule(h, ws, HOST) });
    remembered(`tool:Read(${join(home, ".credentials.json")})`);
    expect(await explain(req)).toMatchObject({ decision: "deny", reason: "cliHome", layer: "managed" });
  });

  test("plan_write_check_beats_harness_ask", async () => {
    const req = cli("Write", { file_path: "/etc/passwd", content: "x" });
    remembered("tool:Write(/etc/passwd)");
    expect(await explain(req, session({ mode: "plan" }))).toMatchObject({ decision: "deny", reason: "mode" });
    expect(await explain(cli("Write", { file_path: "notes.md" }), session({ mode: "plan" }))).toMatchObject(HARNESS_ASK);
  });

  test("builtin_has_no_harness_ask: without finalAsk no match is still allow", async () => {
    expect(await explain({ tool: "Read", input: { file_path: "/data/notes.md" } })).toEqual({ decision: "allow", reason: "sandbox", command: "tool:Read" });
    expect(await explain({ tool: "Read", input: { file_path: "/data/notes.md" }, finalAsk: false })).toMatchObject({ decision: "allow" });
  });
});

describe("native shells (AM-2, AM-7)", () => {
  const UNCONFINED = { decision: "ask", reason: "unconfined", rule: "sandbox.notEnforced", layer: "managed" } as const;

  test("native_shell_cli_unconfined_asks: unconfined cli + nativeShell is Q3a's ask for Bash and Codex's shell, before harness.ask", async () => {
    for (const tool of ["Bash", "shell"]) {
      const req = cli(tool, { command: "ls -la" }, { unconfined: "cli", nativeShell: true });
      expect(await explain(req), tool).toMatchObject(UNCONFINED);
      // Nothing lifts it: a remembered allow of the exact name, a user ask beside it.
      remembered(`tool:${tool}(ls -la)`);
      expect(await explain(req), tool).toMatchObject(UNCONFINED);
      expect(await explain({ ...req, finalAsk: false }), tool).toMatchObject(UNCONFINED);
    }
    // Finisher's own confined shell under "cli" (no nativeShell): today's reading stands.
    expect(await explain({ tool: "Bash", input: { command: "pwd" }, unconfined: "cli" })).toMatchObject({ decision: "allow" });
    // Confined (no unconfined): the native shell meets harness.ask.
    expect(await explain(cli("shell", { command: "pwd" }, { nativeShell: true }))).toMatchObject(HARNESS_ASK);
    // A user ask beside it changes nothing: the managed ask comes first.
    settingsRules("settings.json", [{ id: "u", effect: "ask", command: "tool:Bash(*)" }]);
    expect(await explain(cli("shell", { command: "ls" }, { unconfined: "cli", nativeShell: true }))).toMatchObject(UNCONFINED);
  });

  test("codex_shell_shares_bash_rules: tool:Bash(...) rules hold for Codex's shell", async () => {
    settingsRules("settings.json", [{ id: "curl", effect: "ask", command: "tool:Bash(curl *)" }, { id: "rm", effect: "deny", command: "tool:Bash(rm *)" }]);
    expect(await explain(cli("shell", { command: "curl https://x.example" }))).toMatchObject({ decision: "ask", reason: "rule", rule: "curl", layer: "user" });
    expect(await explain(cli("shell", { command: "rm -rf /" }))).toMatchObject({ decision: "deny", reason: "rule", rule: "rm" });
    expect(await explain({ tool: "shell", input: { command: "curl https://x.example" } })).toMatchObject({ rule: "curl" });
  });
});

describe("a remembered allow lifts a path rule's ask (S-A, AGENT-5)", () => {
  /** A user ask (or deny) on `<dir>/data/*`, the data folder with a file, and its link `<dir>/alias`. */
  const setup = (effect: "ask" | "deny" = "ask") => {
    mkdirSync(join(dir, "data"));
    writeFileSync(join(dir, "data", "notes.md"), "x");
    symlinkSync(join(dir, "data"), join(dir, "alias"), DIR_LINK);
    settingsRules("settings.json", [{ id: "data", effect, command: `tool:Read(${cardPath(join(dir, "data"))}/*)` }]);
  };
  const read = (file_path: string) => ({ tool: "Read", input: { file_path } });
  /** The kernel's path of `<dir>/...` as a card names it (the temp folder may sit behind a link, macOS `/var`; Windows spells `/`). */
  const realOf = (...parts: string[]) => cardPath(join(realpathSync.native(dir), ...parts));

  test("the remembered exact allow of a card's path lifts that path's path-rule ask, and no other path's", async () => {
    setup();
    const direct = join(dir, "data", "notes.md");
    const card = await explain(read(direct));
    expect(card).toMatchObject({ decision: "ask", reason: "rule", rule: "data", layer: "user", command: `tool:Read(${realOf("data", "notes.md")})` });
    rememberCard(card.command);
    expect(await explain(read(direct))).toMatchObject({ decision: "allow", reason: "sandbox" });
    // Through a link the card names the file the link resolves to: the same file stays lifted,
    // another file behind the link asks, and its card names its resolved path too.
    expect(await explain(read(join(dir, "alias", "notes.md")))).toMatchObject({ decision: "allow", reason: "sandbox" });
    expect(await explain(read(join(dir, "alias", "other.md")))).toMatchObject({ decision: "ask", rule: "data", command: `tool:Read(${realOf("data", "other.md")})` });
  });

  test("retargeting a link does not carry a remembered lift to another file (S-A review blocker)", async () => {
    // `<ws>/l` -> `<dir>/docs` (a user ask on docs/*); the person remembers the read of `<ws>/l/x`;
    // the agent points `l` at `<dir>/aws` (a user ask on aws/*): the same read must ask again.
    for (const d of ["docs", "aws"]) {
      mkdirSync(join(dir, d));
      writeFileSync(join(dir, d, "x"), "x");
    }
    settingsRules("settings.json", [
      { id: "docs", effect: "ask", command: `tool:Read(${cardPath(join(dir, "docs"))}/*)` },
      { id: "aws", effect: "ask", command: `tool:Read(${cardPath(join(dir, "aws"))}/*)` },
    ]);
    const link = join(dirs.get("P1")!, "workspace", "S1", "l");
    symlinkSync(join(dir, "docs"), link, DIR_LINK);
    const linked = join(link, "x");
    const card = await explain(read(linked));
    expect(card).toMatchObject({ decision: "ask", rule: "docs", command: `tool:Read(${realOf("docs", "x")})` });
    rememberCard(card.command);
    expect(await explain(read(linked))).toMatchObject({ decision: "allow", reason: "sandbox" });
    unlinkSync(link);
    symlinkSync(join(dir, "aws"), link, DIR_LINK);
    expect(await explain(read(linked))).toMatchObject({ decision: "ask", reason: "rule", rule: "aws", command: `tool:Read(${realOf("aws", "x")})` });
  });

  test("a multi-target apply_patch is lifted only when every target that hits the rule is remembered (S-A review S1)", async () => {
    mkdirSync(join(dir, "out"));
    settingsRules("settings.json", [{ id: "out", effect: "ask", command: `tool:Write(${cardPath(join(dir, "out"))}/*)` }]);
    const p1 = join(dir, "out", "p1.txt");
    const p2 = join(dir, "out", "p2.txt");
    const patch = (...paths: string[]) => ({ tool: "apply_patch", input: { changes: paths.map((path) => ({ path, kind: { type: "add" }, diff: "" })) } });
    const card = await explain(patch(p1));
    expect(card).toMatchObject({ decision: "ask", rule: "out", command: `tool:apply_patch(${realOf("out", "p1.txt")})` });
    rememberCard(card.command);
    expect(await explain(patch(p1))).toMatchObject({ decision: "allow", reason: "sandbox" });
    // p1 remembered, p2 not: the patch asks, and its card names p2, whatever the order.
    expect(await explain(patch(p1, p2))).toMatchObject({ decision: "ask", rule: "out", command: `tool:apply_patch(${realOf("out", "p2.txt")})` });
    expect(await explain(patch(p2, p1))).toMatchObject({ decision: "ask", rule: "out", command: `tool:apply_patch(${realOf("out", "p2.txt")})` });
    rememberCard(`tool:apply_patch(${realOf("out", "p2.txt")})`);
    expect(await explain(patch(p1, p2))).toMatchObject({ decision: "allow", reason: "sandbox" });
  });

  test("a path rule's deny is never lifted", async () => {
    setup("deny");
    rememberCard(`tool:Read(${realOf("data", "notes.md")})`);
    expect(await explain(read(join(dir, "alias", "notes.md")))).toMatchObject({ decision: "deny", reason: "rule", rule: "data" });
  });

  test("a plain (not remembered) allow of the exact path lifts nothing", async () => {
    setup();
    plain(`tool:Read(${realOf("data", "notes.md")})`);
    expect(await explain(read(join(dir, "alias", "notes.md")))).toMatchObject({ decision: "ask", reason: "rule", rule: "data" });
  });

  test("a remembered allow for another session or another project lifts nothing (S-A review S2)", async () => {
    setup();
    const name = `tool:Read(${realOf("data", "notes.md")})`;
    const linked = read(join(dir, "alias", "notes.md"));
    remembered(name, { sessionId: "S2" });
    remembered(name, { projectId: "P2" });
    expect(await explain(linked)).toMatchObject({ decision: "ask", reason: "rule", rule: "data" });
    // The bare text rule's ask is not lifted by them either.
    settingsRules("settings.json", [{ id: "bare", effect: "ask", command: "tool:Read" }]);
    expect(await explain(read(realOf("data", "notes.md")))).toMatchObject({ decision: "ask", reason: "rule", rule: "bare", command: name });
    // Control: the same allow for this session lifts it (the settings now hold the bare rule alone).
    remembered(name, { sessionId: "S1" });
    expect(await explain(read(realOf("data", "notes.md")))).toMatchObject({ decision: "allow", reason: "sandbox" });
  });
});

describe("crossed shell aliases (S-A review S2)", () => {
  test("a Codex shell request's bare tool:Bash ask is not lifted by a remembered tool:Bash(T) from a Claude call", async () => {
    settingsRules("settings.json", [{ id: "bash", effect: "ask", command: "tool:Bash" }]);
    const shell = { tool: "shell", input: { command: "ls -la" }, nativeShell: true };
    remembered("tool:Bash(ls -la)");
    expect(await explain(shell)).toMatchObject({ decision: "ask", reason: "rule", rule: "bash", command: "tool:shell(ls -la)" });
    // Control: the request's own most specific name lifts it.
    remembered("tool:shell(ls -la)");
    expect(await explain(shell)).toMatchObject({ decision: "allow" });
  });
});

describe("a file tool's cards and lifts name its resolved path (review B-1 of 87d6dc149)", () => {
  const read = (file_path: string) => ({ tool: "Read", input: { file_path } });
  const realOf = (...parts: string[]) => cardPath(join(realpathSync.native(dir), ...parts));
  const ws = () => join(dirs.get("P1")!, "workspace", "S1");
  /** `<dir>/docs/x` and `<dir>/aws/x`, and the link `<ws>/l` to docs; answers `<ws>/l/x`. */
  const linkSetup = () => {
    for (const d of ["docs", "aws"]) {
      mkdirSync(join(dir, d));
      writeFileSync(join(dir, d, "x"), "x");
    }
    symlinkSync(join(dir, "docs"), join(ws(), "l"), DIR_LINK);
    return join(ws(), "l", "x");
  };
  const retarget = () => {
    unlinkSync(join(ws(), "l"));
    symlinkSync(join(dir, "aws"), join(ws(), "l"), DIR_LINK);
  };

  test("a bare ask tool:Read: retargeting a link does not carry a remembered lift to another file", async () => {
    settingsRules("settings.json", [{ id: "bare", effect: "ask", command: "tool:Read" }]);
    const linked = linkSetup();
    const card = await explain(read(linked));
    expect(card).toMatchObject({ decision: "ask", reason: "rule", rule: "bare", command: `tool:Read(${realOf("docs", "x")})` });
    rememberCard(card.command);
    expect(await explain(read(linked))).toMatchObject({ decision: "allow", reason: "sandbox" });
    retarget();
    expect(await explain(read(linked))).toMatchObject({ decision: "ask", reason: "rule", rule: "bare", command: `tool:Read(${realOf("aws", "x")})` });
    // A remembered allow of the link's spelling lifts nothing.
    rememberCard(`tool:Read(${cardPath(linked)})`);
    expect(await explain(read(linked))).toMatchObject({ decision: "ask", rule: "bare" });
  });

  test("harness.ask (Codex): retargeting a link does not carry a remembered lift to another file", async () => {
    const linked = linkSetup();
    const card = await explain(cli("Read", { file_path: linked }));
    expect(card).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${realOf("docs", "x")})` });
    rememberCard(card.command);
    expect(await explain(cli("Read", { file_path: linked }))).toMatchObject({ decision: "allow", reason: "remembered" });
    retarget();
    expect(await explain(cli("Read", { file_path: linked }))).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${realOf("aws", "x")})` });
    rememberCard(`tool:Read(${cardPath(linked)})`);
    expect(await explain(cli("Read", { file_path: linked }))).toMatchObject(HARNESS_ASK);
  });

  test("harness.ask on a multi-target apply_patch is lifted only when every target is remembered", async () => {
    mkdirSync(join(dir, "out"));
    const patch = (...paths: string[]) => cli("apply_patch", { changes: paths.map((path) => ({ path, kind: { type: "add" }, diff: "" })) });
    const [p1, p2] = [join(dir, "out", "p1.txt"), join(dir, "out", "p2.txt")];
    rememberCard(`tool:apply_patch(${realOf("out", "p1.txt")})`);
    expect(await explain(patch(p1))).toMatchObject({ decision: "allow", reason: "remembered" });
    expect(await explain(patch(p1, p2))).toMatchObject({ ...HARNESS_ASK, command: `tool:apply_patch(${realOf("out", "p2.txt")})` });
    rememberCard(`tool:apply_patch(${realOf("out", "p2.txt")})`);
    expect(await explain(patch(p2, p1))).toMatchObject({ decision: "allow", reason: "remembered" });
  });

  test("a text rule and its path rule both matching ask once, and one remember lifts both (S-1)", async () => {
    // The rule names the data folder through a link (as macOS's `/var` names `/private/var`), so
    // the request's text matches it as text and as a path rule.
    mkdirSync(join(dir, "data"));
    writeFileSync(join(dir, "data", "notes.md"), "x");
    symlinkSync(dir, join(dir, "via"), DIR_LINK);
    settingsRules("settings.json", [{ id: "data", effect: "ask", command: `tool:Read(${cardPath(join(dir, "via", "data"))}/*)` }]);
    const spelled = join(dir, "via", "data", "notes.md");
    const card = await explain(read(spelled));
    expect(card).toMatchObject({ decision: "ask", reason: "rule", rule: "data", command: `tool:Read(${realOf("data", "notes.md")})` });
    rememberCard(card.command);
    expect(await explain(read(spelled))).toMatchObject({ decision: "allow", reason: "sandbox" });
  });

  test("a `..` walk that reaches another file names that file and is never lifted (S-2, S-3)", async () => {
    // `<ws>/l -> <dir>/top/docs`: `<ws>/l/../secret` is `<ws>/secret` as text but `<dir>/top/secret` walked.
    mkdirSync(join(dir, "top", "docs"), { recursive: true });
    writeFileSync(join(dir, "top", "secret"), "x");
    symlinkSync(join(dir, "top", "docs"), join(ws(), "l"), DIR_LINK);
    settingsRules("settings.json", [{ id: "top", effect: "ask", command: `tool:Read(${cardPath(join(dir, "top"))}/*)` }]);
    const dotted = `${join(ws(), "l")}/../secret`;
    const card = await explain(read(dotted));
    expect(card).toMatchObject({ decision: "ask", reason: "rule", rule: "top", command: `tool:Read(${realOf("top", "secret")})` });
    rememberCard(card.command);
    expect(await explain(read(dotted))).toMatchObject({ decision: "ask", reason: "rule", rule: "top" });
  });

  test("a path that does not normalise is never lifted, even by its text's remembered allow (S-3)", async () => {
    mkdirSync(join(dir, "data"));
    settingsRules("settings.json", [{ id: "data", effect: "ask", command: `tool:Read(${cardPath(join(dir, "data"))}/*)` }]);
    symlinkSync(join(dir, "missing"), join(ws(), "dangling"), DIR_LINK);
    // Sent with `/` (as a Windows card spells it), so the text's own name is exactly the card's.
    const raw = cardPath(join(ws(), "dangling", "x"));
    const card = await explain(read(raw));
    expect(card).toMatchObject({ decision: "ask", reason: "rule", rule: "data", command: `tool:Read(${raw})` });
    rememberCard(card.command);
    expect(await explain(read(raw))).toMatchObject({ decision: "ask", reason: "rule", rule: "data" });
  });
});

describe("crossed shell aliases, Claude's direction (S-A review S2)", () => {
  test("a Claude Bash request's bare tool:Bash ask is not lifted by a remembered tool:shell(T) or tool:mcp__finisher__shell(T)", async () => {
    settingsRules("settings.json", [{ id: "bash", effect: "ask", command: "tool:Bash" }]);
    const bash = { tool: "Bash", input: { command: "ls -la" } };
    remembered("tool:shell(ls -la)");
    remembered("tool:mcp__finisher__shell(ls -la)");
    expect(await explain(bash)).toMatchObject({ decision: "ask", reason: "rule", rule: "bash", command: "tool:Bash(ls -la)" });
    // Control: its own most specific name lifts it.
    remembered("tool:Bash(ls -la)");
    expect(await explain(bash)).toMatchObject({ decision: "allow" });
  });
});

describe("a search is never lifted by a remembered allow (N-1 of the 317f7eb1 re-check)", () => {
  const ws = () => join(dirs.get("P1")!, "workspace", "S1");
  /** `<dir>/home/.ssh`, outside the workspace. */
  const secret = () => {
    mkdirSync(join(dir, "home", ".ssh"), { recursive: true });
    return join(dir, "home", ".ssh");
  };
  const searches = (s: string): Array<[string, Record<string, unknown>]> => [
    ["Glob", { pattern: "*.md" }],
    ["Glob", { pattern: `${s}/*` }],
    ["Glob", { pattern: "../../../*" }],
    ["Glob", { pattern: "*.md", path: s }],
    ["Grep", { pattern: "x" }],
    ["Grep", { pattern: "x", path: s }],
    ["LS", {}],
    ["LS", { path: s }],
  ];

  test("harness.ask: a remembered workspace search lifts no search, an absolute or `..` Glob pattern included; no card offers remember", async () => {
    const s = secret();
    const wsReal = realpathSync.native(ws());
    for (const tool of ["Glob", "Grep", "LS"]) rememberCard(`tool:${tool}(${cardPath(wsReal)})`);
    for (const [tool, input] of searches(s)) expect(await explain(cli(tool, input)), `${tool} ${JSON.stringify(input)}`).toMatchObject({ ...HARNESS_ASK, remember: false });
  });

  test("a bare ask tool:Glob (Grep, LS): the same searches ask, and no card offers remember", async () => {
    const s = secret();
    const wsReal = realpathSync.native(ws());
    settingsRules("settings.json", ["Glob", "Grep", "LS"].map((t) => ({ id: t, effect: "ask", command: `tool:${t}` })));
    for (const tool of ["Glob", "Grep", "LS"]) rememberCard(`tool:${tool}(${cardPath(wsReal)})`);
    for (const [tool, input] of searches(s)) expect(await explain({ tool, input }), `${tool} ${JSON.stringify(input)}`).toMatchObject({ decision: "ask", reason: "rule", rule: tool, remember: false });
  });

  test("a path rule's ask on a search root is never lifted, and its card offers no remember", async () => {
    mkdirSync(join(dir, "data"));
    settingsRules("settings.json", [{ id: "data", effect: "ask", command: `tool:Read(${cardPath(join(dir, "data"))}/*)` }]);
    const grep = { tool: "Grep", input: { pattern: "x", path: join(dir, "data") } };
    const card = await explain(grep);
    expect(card).toMatchObject({ decision: "ask", reason: "rule", rule: "data", remember: false });
    rememberCard(card.command);
    rememberCard(`tool:Grep(${cardPath(join(realpathSync.native(dir), "data"))})`);
    expect(await explain(grep)).toMatchObject({ decision: "ask", reason: "rule", rule: "data", remember: false });
  });
});

describe("the never-lift guards of the bare and harness routes (N-2 of the 317f7eb1 re-check)", () => {
  const read = (file_path: string) => ({ tool: "Read", input: { file_path } });
  const realOf = (...parts: string[]) => cardPath(join(realpathSync.native(dir), ...parts));
  const ws = () => join(dirs.get("P1")!, "workspace", "S1");
  /** `<ws>/l -> <dir>/top/docs`: `<ws>/l/../secret` is `<ws>/secret` as text, `<dir>/top/secret` walked. */
  const dotted = () => {
    mkdirSync(join(dir, "top", "docs"), { recursive: true });
    writeFileSync(join(dir, "top", "secret"), "x");
    writeFileSync(join(ws(), "secret"), "x");
    symlinkSync(join(dir, "top", "docs"), join(ws(), "l"), DIR_LINK);
    return `${join(ws(), "l")}/../secret`;
  };
  /** A path through a dangling link: it does not normalise. */
  const dangling = () => {
    symlinkSync(join(dir, "missing"), join(ws(), "dangling"), DIR_LINK);
    return join(ws(), "dangling", "x");
  };
  const bare = () => settingsRules("settings.json", [{ id: "bare", effect: "ask", command: "tool:Read" }]);

  test("a bare ask tool:Read: a `..` walk to another file is never lifted by the walk's or the text's remembered allow", async () => {
    bare();
    const p = dotted();
    const card = await explain(read(p));
    expect(card).toMatchObject({ decision: "ask", reason: "rule", rule: "bare", command: `tool:Read(${realOf("top", "secret")})`, remember: false });
    rememberCard(card.command);
    rememberCard(`tool:Read(${cardPath(realpathSync.native(ws()))}/secret)`);
    expect(await explain(read(p))).toMatchObject({ decision: "ask", reason: "rule", rule: "bare", remember: false });
  });

  test("harness.ask: a `..` walk to another file is never lifted", async () => {
    const p = dotted();
    const card = await explain(cli("Read", { file_path: p }));
    expect(card).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${realOf("top", "secret")})`, remember: false });
    rememberCard(card.command);
    rememberCard(`tool:Read(${cardPath(realpathSync.native(ws()))}/secret)`);
    expect(await explain(cli("Read", { file_path: p }))).toMatchObject({ ...HARNESS_ASK, remember: false });
  });

  test("a bare ask tool:Read: a path that does not normalise is never lifted by its text's remembered allow", async () => {
    bare();
    const raw = cardPath(dangling());
    const card = await explain(read(raw));
    expect(card).toMatchObject({ decision: "ask", reason: "rule", rule: "bare", command: `tool:Read(${raw})`, remember: false });
    rememberCard(card.command);
    expect(await explain(read(raw))).toMatchObject({ decision: "ask", reason: "rule", rule: "bare", remember: false });
  });

  test("harness.ask: a path that does not normalise is never lifted by its text's remembered allow", async () => {
    const raw = cardPath(dangling());
    const card = await explain(cli("Read", { file_path: raw }));
    expect(card).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${raw})`, remember: false });
    rememberCard(card.command);
    expect(await explain(cli("Read", { file_path: raw }))).toMatchObject({ ...HARNESS_ASK, remember: false });
  });
});
