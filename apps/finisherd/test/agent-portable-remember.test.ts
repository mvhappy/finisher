// Portable remembered paths, `${project}` (#687 P1): a CLI file-tool card naming a file of the
// session's project carries its portable name (`tool:<Tool>(${project}/<relative>)`) and offers
// `project` again; remembered there, the entry goes to `finisher.remembered.json`'s `portable`
// list (the file stays `version: 1`, so a #678 server, which reads only `rules` and keeps unknown
// keys, ignores it and loses nothing), with this server's record of the portable spelling. It
// lifts the matching ask as an absolute remembered allow does: per target, never a search, never
// a deny or a managed ask. A remembered portable deny applies with any trust row, expanded to this
// server's project folder as an exact path rule. Malformed entries are skipped and listed.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Approval, ListedRule, Rule, Session } from "@finisher/contracts";
import { Effect, Fiber } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { AgentApprovals, subjectOf } from "../src/agent/approvals.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { hostEnv, type PathEnv } from "../src/agent/cli-kernel.ts";
import { PROBE_WAIT_MS, useProbeClock } from "../src/agent/path-probe.ts";
import { providerPermissions, type ProviderRequest } from "../src/agent/permissions.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { portableNowOf, remember, rememberAnswer, removeRemembered } from "../src/agent/remember.ts";
import { encodeRemembered } from "../src/agent/rules-file.ts";
import type { Role } from "../src/agent/roles.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules } from "../src/agent/rules.ts";
import { rulesHandlers } from "../src/agent/rules-rpc.ts";
import { AgentStore } from "../src/agent/store.ts";
import { hashOf, NO_FILE, RULES_FILE, RULES_FILE_MAX } from "../src/agent/trust.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { PROJECT_STATE } from "../src/project-state.ts";
import { cardPath } from "./support/card-path.ts";
import { symlinkOrSkip } from "./support/link-or-skip.ts";
import { flush, manualProbeClock } from "./support/probe-clock.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";

const ALL = ["session", "projectLocal", "project"];
const PORTABLE_A = "tool:Read(${project}/docs/a.md)";
const HARNESS_ASK = { decision: "ask", reason: "harness", rule: "harness.ask", layer: "local" } as const;

let dir: string;
let serverData: string;
let control: ControlStore;
let store: AgentStore;
let ruleStore: RuleStore;
let n = 0;
const dirs = new Map<string, string>();
let restoreClock: () => void;

beforeEach(() => {
  restoreClock = useProbeClock(manualProbeClock().clock);
  dir = mkdtempSync(join(tmpdir(), "portable-remember-"));
  serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  control = openControlStore(serverData, { serverId: "sid", checkpoint: false });
  const clock = manualClock(1_794_571_200_000);
  store = new AgentStore(control, serverData, clock, systemIds(clock));
  ruleStore = new RuleStore(control.db);
  dirs.clear();
  for (const [p, s] of [["P1", "S1"], ["P2", "S2"]] as const) {
    const d = join(dir, p);
    mkdirSync(join(d, "workspace", s), { recursive: true });
    mkdirSync(join(d, "docs"));
    for (const f of ["a.md", "b.md", "secret.md"]) writeFileSync(join(d, "docs", f), f);
    dirs.set(p, d);
  }
  mkdirSync(join(dir, "outside"));
  writeFileSync(join(dir, "outside", "o.md"), "o");
});

afterEach(async () => {
  restoreClock();
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

const S1 = { id: "S1", projectId: "P1", mode: "draft", role: "editor", harness: "codex" } as unknown as Session;
const S2 = { id: "S2", projectId: "P2", mode: "draft", role: "editor", harness: "codex" } as unknown as Session;
const S3 = { id: "S3", projectId: "P3", mode: "draft", role: "editor", harness: "codex" } as unknown as Session;
const sessions = new Map([["S1", S1], ["S2", S2], ["S3", S3]]);
/** Project P3 in a folder named `name` (its session S3), with `docs/a.md` and `docs/secret.md`; `as`: the name it is opened by (a link to it). */
function project3(name: string, as?: string): string {
  const d = join(dir, name);
  mkdirSync(join(d, "workspace", "S3"), { recursive: true });
  mkdirSync(join(d, "docs"));
  for (const f of ["a.md", "secret.md"]) writeFileSync(join(d, "docs", f), f);
  if (as !== undefined) symlinkOrSkip(d, join(dir, as), true);
  dirs.set("P3", join(dir, as ?? name));
  ruleStore.trust("P3", NO_FILE, "console:owner", 1);
  return d;
}
const NOT_WIN = process.platform !== "win32";
const dirOf = (id: string) => dirs.get(id);
const layered = () => new LayeredRules({ serverData, store: ruleStore, roles: new Map([["editor", { rules: [] } as unknown as Role]]), dirOf });
const explain = (req: ProviderRequest, s = S1, platform?: PathEnv) => Effect.runPromise(providerPermissions({ rules: layered(), dirOf, ...(platform === undefined ? {} : { platform }) }).explain(s, req));
const cli = (tool: string, input: unknown): ProviderRequest => ({ tool, input, finalAsk: true });
const read = (file_path: string) => cli("Read", { file_path });
const patch = (...paths: string[]): ProviderRequest => cli("apply_patch", { changes: paths.map((path) => ({ path, kind: { type: "add" }, diff: "" })) });
/** `<dir>/...` as a card names it (its real path; Windows spells `/`). */
const real = (...parts: string[]) => cardPath(join(realpathSync.native(dir), ...parts));
const remembered = () => join(dirs.get("P1")!, REMEMBERED_FILE);
const fileJson = () => JSON.parse(readFileSync(remembered(), "utf8")) as Record<string, unknown>;
const writeRemembered = (j: unknown) => writeFileSync(remembered(), `${JSON.stringify(j, null, 2)}\n`);
const trustP1 = () => ruleStore.trust("P1", NO_FILE, "console:owner", 1);
const settingsRules = (rules: unknown[]) => writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { rules } }));

/** The card a request opens, as `provider-requests.ts` writes it. */
async function card(req: ProviderRequest, s = S1) {
  const x = await explain(req, s);
  const subject = subjectOf({ command: x.command, tag: "provider.request", payload: req.input, rule: x.rule!, layer: x.layer!, sessionId: s.id, ...(x.portable === undefined ? {} : { portable: x.portable }) });
  const approval = { id: `A${++n}`, sessionId: s.id, kind: "provider", status: "open", subject, argsHash: "h", requestedAt: 0, expiresAt: 1 } as unknown as Approval;
  return { x, approval, scopes: (subject as { rememberScopes: readonly string[] }).rememberScopes };
}
const deps = () => ({ ruleStore, sessions: { get: (id: string) => sessions.get(id) }, dirOf, audit: { append: () => undefined } as never, clock: manualClock(1_794_571_200_000 + ++n) });
const rememberAt = (a: Approval, scope: "session" | "projectLocal" | "project" = "project", decision: "allow" | "deny" = "allow") => rememberAnswer(deps(), a, decision, scope, PEOPLE);

const handlers = () =>
  rulesHandlers({
    guard: (_tag: string, self: unknown) => self,
    store,
    rules: layered(),
    ruleStore,
    audit: { append: () => undefined } as never,
    clock: manualClock(1),
    roles: new Map(),
    dirOf,
    principalOf: () => ({ kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true }),
  } as never);
const list = () => Effect.runSync(handlers()["agent.rules.list"]({ projectId: "P1" }, {}) as Effect.Effect<unknown>) as { rules: ListedRule[]; rememberedSkipped?: Array<{ id?: string; reason: string }> };

describe("a portable remember", () => {
  test("the card carries the portable name and offers project; remembered, it writes the portable list with its record and lifts the next identical call", async () => {
    trustP1();
    const a = join(dirs.get("P1")!, "docs", "a.md");
    const { x, approval, scopes } = await card(read(a));
    expect(x).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${real("P1", "docs", "a.md")})`, portable: PORTABLE_A });
    expect(scopes).toEqual(ALL);
    const r = await rememberAt(approval);
    expect(r.rule).toMatchObject({ command: PORTABLE_A, layer: "project", source: REMEMBERED_FILE, applies: true });
    expect(r.notice).toBeUndefined();
    expect(fileJson()).toEqual({ version: 1, rules: [], portable: [{ id: r.rule.id, effect: "allow", command: PORTABLE_A }] });
    expect(existsSync(join(dirs.get("P1")!, RULES_FILE))).toBe(false);
    expect(await explain(read(a))).toMatchObject({ decision: "allow", reason: "remembered", rule: r.rule.id });
    // Listed as written, a proven remembered allow.
    expect(list().rules.find((l) => l.id === r.rule.id)).toMatchObject({ command: PORTABLE_A, applies: true, remembered: true });
  });

  test("it lifts nothing else: another file, the same relative path in another project, a file linked in from outside", async () => {
    trustP1();
    ruleStore.trust("P2", NO_FILE, "console:owner", 1);
    const p1 = dirs.get("P1")!;
    await rememberAt((await card(read(join(p1, "docs", "a.md")))).approval);
    expect(await explain(read(join(p1, "docs", "b.md")))).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${real("P1", "docs", "b.md")})`, portable: "tool:Read(${project}/docs/b.md)" });
    expect(await explain(read(join(dirs.get("P2")!, "docs", "a.md")), S2)).toMatchObject({ ...HARNESS_ASK, portable: PORTABLE_A });
    // The same file through a link from the session's workspace is the same real path: lifted, as an absolute remembered allow is.
    symlinkOrSkip(join(p1, "docs", "a.md"), join(p1, "workspace", "S1", "l.md"), false);
    expect(await explain(read(join(p1, "workspace", "S1", "l.md")))).toMatchObject({ decision: "allow", reason: "remembered" });
    // The file replaced by a link to a file outside the project: its real path is outside, no portable name, no lift.
    unlinkSync(join(p1, "docs", "a.md"));
    symlinkOrSkip(join(dir, "outside", "o.md"), join(p1, "docs", "a.md"), false);
    const x = await explain(read(join(p1, "docs", "a.md")));
    expect(x).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${real("outside", "o.md")})` });
    expect(x.portable).toBeUndefined();
  });

  test("without a trust row it is written and lifts nothing (notice); a hand-written portable allow lifts nothing at all", async () => {
    const a = join(dirs.get("P1")!, "docs", "a.md");
    const r = await rememberAt((await card(read(a))).approval);
    expect(r.rule.applies).toBe(false);
    expect(r.notice).toContain("does not apply until");
    expect(await explain(read(a))).toMatchObject(HARNESS_ASK);
    trustP1();
    expect(await explain(read(a))).toMatchObject({ decision: "allow", reason: "remembered" });
    // Another id, the same command, written by hand (an agent, another machine): no record, no lift.
    writeRemembered({ version: 1, rules: [], portable: [{ id: "hand", effect: "allow", command: "tool:Read(${project}/docs/b.md)" }] });
    expect(await explain(read(join(dirs.get("P1")!, "docs", "b.md")))).toMatchObject(HARNESS_ASK);
  });

  test("a stale card (the file moved or linked out since it asked) refuses project; nothing is written; projectLocal still works", async () => {
    trustP1();
    const a = join(dirs.get("P1")!, "docs", "a.md");
    const { approval } = await card(read(a));
    unlinkSync(a);
    symlinkOrSkip(join(dir, "outside", "o.md"), a, false);
    await expect(rememberAt(approval)).rejects.toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ field: "remember", reason: "portableChanged", scope: "project" }) }));
    expect(existsSync(remembered())).toBe(false);
    expect((await rememberAt(approval, "projectLocal")).rule).toMatchObject({ layer: "local", command: `tool:Read(${real("P1", "docs", "a.md")})` });
  });

  test("a path rule's ask is lifted by a portable remembered allow; a deny never is", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    settingsRules([{ id: "docs", effect: "ask", command: `tool:Read(${cardPath(join(p1, "docs"))}/*)` }]);
    const req: ProviderRequest = { tool: "Read", input: { file_path: join(p1, "docs", "a.md") } };
    const { x, approval } = await card(req);
    expect(x).toMatchObject({ decision: "ask", reason: "rule", rule: "docs", portable: PORTABLE_A });
    await rememberAt(approval);
    expect(await explain(req)).toMatchObject({ decision: "allow", reason: "sandbox" });
    expect(await explain({ tool: "Read", input: { file_path: join(p1, "docs", "b.md") } })).toMatchObject({ decision: "ask", rule: "docs" });
    settingsRules([{ id: "docs", effect: "deny", command: `tool:Read(${cardPath(join(p1, "docs"))}/*)` }]);
    expect(await explain(req)).toMatchObject({ decision: "deny", rule: "docs" });
  });

  test("apply_patch is lifted per target: every target needs its own portable allow", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    const [q1, q2] = [join(p1, "docs", "q1.txt"), join(p1, "docs", "q2.txt")];
    const first = await card(patch(q1));
    expect(first.x).toMatchObject({ ...HARNESS_ASK, portable: "tool:apply_patch(${project}/docs/q1.txt)" });
    await rememberAt(first.approval);
    expect(await explain(patch(q1))).toMatchObject({ decision: "allow", reason: "remembered" });
    const both = await card(patch(q1, q2));
    expect(both.x).toMatchObject({ ...HARNESS_ASK, command: `tool:apply_patch(${real("P1", "docs", "q2.txt")})`, portable: "tool:apply_patch(${project}/docs/q2.txt)" });
    await rememberAt(both.approval);
    expect(await explain(patch(q2, q1))).toMatchObject({ decision: "allow", reason: "remembered" });
  });

  test("a search carries no portable name and is never lifted; a workspace file has none and offers session only", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    const grep = await card(cli("Grep", { pattern: "x", path: join(p1, "docs") }));
    expect(grep.x).toMatchObject({ ...HARNESS_ASK, remember: false });
    expect(grep.x.portable).toBeUndefined();
    writeFileSync(join(p1, "workspace", "S1", "w.txt"), "w");
    const ws = await card(read(join(p1, "workspace", "S1", "w.txt")));
    expect(ws.x.portable).toBeUndefined();
    expect(ws.scopes).toEqual(["session"]);
  });

  test("removing it takes it out of the portable list and forgets its record: the next call asks", async () => {
    trustP1();
    const a = join(dirs.get("P1")!, "docs", "a.md");
    const r = await rememberAt((await card(read(a))).approval);
    expect(removeRemembered(deps(), "P1", r.rule.id)).toEqual({ removed: true });
    expect(fileJson()).toEqual({ version: 1, rules: [], portable: [] });
    expect(ruleStore.fileOfRecord("P1", r.rule.id)).toBeUndefined();
    expect(await explain(read(a))).toMatchObject(HARNESS_ASK);
  });

  test("a refused answer's undo takes the portable entry back out", async () => {
    trustP1();
    writeRemembered({ version: 1, rules: [], portable: [{ id: "keep", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" }] });
    const before = readFileSync(remembered());
    const r = await rememberAt((await card(read(join(dirs.get("P1")!, "docs", "a.md")))).approval);
    r.undo();
    expect(readFileSync(remembered())).toEqual(before);
    expect(ruleStore.fileOfRecord("P1", r.rule.id)).toBeUndefined();
  });
});

describe("a remembered portable deny", () => {
  const deny = { id: "d1", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" };
  test("applies with a trust row, not without, as an exact path rule of this server's project folder; listed in its portable form", async () => {
    const p1 = dirs.get("P1")!;
    writeRemembered({ version: 1, rules: [], portable: [deny] });
    expect(await explain(read(join(p1, "docs", "secret.md")))).toMatchObject(HARNESS_ASK);
    trustP1();
    expect(await explain(read(join(p1, "docs", "secret.md")))).toMatchObject({ decision: "deny", reason: "rule", rule: "d1", layer: "project" });
    // By its real path, through a link from the workspace; never another file, never another project.
    symlinkOrSkip(join(p1, "docs"), join(p1, "workspace", "S1", "d"), true);
    expect(await explain(read(join(p1, "workspace", "S1", "d", "secret.md")))).toMatchObject({ decision: "deny", rule: "d1" });
    expect(await explain(read(join(p1, "docs", "a.md")))).toMatchObject(HARNESS_ASK);
    ruleStore.trust("P2", NO_FILE, "console:owner", 1);
    expect(await explain(read(join(dirs.get("P2")!, "docs", "secret.md")), S2)).toMatchObject(HARNESS_ASK);
    expect(list().rules.find((l) => l.id === "d1")).toMatchObject({ command: deny.command, effect: "deny", applies: true });
  });

  test("a remember of deny at project writes a portable deny (no record) that applies", async () => {
    trustP1();
    const secret = join(dirs.get("P1")!, "docs", "secret.md");
    const r = await rememberAt((await card(read(secret))).approval, "project", "deny");
    expect(fileJson().portable).toEqual([{ id: r.rule.id, effect: "deny", command: "tool:Read(${project}/docs/secret.md)" }]);
    expect(ruleStore.fileOfRecord("P1", r.rule.id)).toBeUndefined();
    expect(await explain(read(secret))).toMatchObject({ decision: "deny", rule: r.rule.id });
  });
});

describe("review of d866b2132", () => {
  test("entries of dots and spaces only, or ending in a dot or a space, are skipped (re-check of 4009ebf7d)", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    const bad = { dotsp: "tool:Read(${project}/. )", up: "tool:Read(${project}/.. )", dots: "tool:Read(${project}/...)", dot: "tool:Read(${project}/docs.)", sp: "tool:Read(${project}/docs )" };
    writeRemembered({ version: 1, rules: [], portable: Object.entries(bad).map(([id, command]) => ({ id, effect: "deny", command })) });
    expect(list().rememberedSkipped).toEqual(Object.keys(bad).map((id) => ({ id, reason: "invalid" })));
    expect(await explain(read(join(p1, "docs", "a.md")))).toMatchObject(HARNESS_ASK);
    expect(await explain(read(join(dir, "outside", "o.md")))).toMatchObject(HARNESS_ASK);
  });

  test("a project folder whose real path fails or never answers holds its portable denies' family, late; never fails open (re-check of 4009ebf7d)", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    writeRemembered({ version: 1, rules: [], portable: [{ id: "d1", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" }] });
    const base = hostEnv();
    const failing = (how: "fail" | "hang"): PathEnv => ({
      ...base,
      realpathAsync: (p: string) =>
        p.replace(/[\\/]+$/, "") === p1 ? (how === "fail" ? Promise.reject(Object.assign(new Error("EACCES"), { code: "EACCES" })) : new Promise<string>(() => {})) : Promise.resolve(base.realpath(p)),
    });
    for (const how of ["fail", "hang"] as const) {
      const env = failing(how);
      const x = await explain(read(join(p1, "docs", "a.md")), S1, env);
      expect(x, how).toMatchObject({ decision: "deny", reason: "rule", rule: "d1" });
      expect(x.late, how).toMatchObject({ what: "ruleFolder", rule: "d1" });
      // Another family (a write) is not held by a read deny.
      expect(await explain(cli("Write", { file_path: join(p1, "docs", "a.md"), content: "x" }), S1, env), how).toMatchObject(HARNESS_ASK);
    }
  });

  test("a stale portable-only card's refusal does not offer the scopes it refuses", async () => {
    const real = project3("stale~3");
    const a = join(real, "docs", "a.md");
    const { approval } = await card(read(a), S3);
    unlinkSync(a);
    symlinkOrSkip(join(dir, "outside", "o.md"), a, false);
    try {
      await rememberAt(approval);
      expect.unreachable();
    } catch (e) {
      const err = e as { details: { reason: string }; fix: string };
      expect(err.details.reason).toBe("portableChanged");
      expect(err.fix).not.toContain("projectLocal");
      expect(err.fix).toContain("without remember");
    }
  });

  test("a portable deny naming the project itself or above it is skipped, never a deny of the project", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    writeRemembered({ version: 1, rules: [], portable: [
      { id: "dot", effect: "deny", command: "tool:Read(${project}/.)" },
      { id: "up", effect: "deny", command: "tool:Read(${project}/..)" },
      { id: "upup", effect: "deny", command: "tool:Read(${project}/docs/../..)" },
      { id: "slash", effect: "deny", command: "tool:Read(${project}/docs/)" },
    ] });
    expect(list().rememberedSkipped).toEqual(["dot", "up", "upup", "slash"].map((id) => ({ id, reason: "invalid" })));
    expect(await explain(read(join(p1, "docs", "a.md")))).toMatchObject(HARNESS_ASK);
    expect(await explain(cli("Grep", { pattern: "x", path: join(p1, "docs") }))).toMatchObject(HARNESS_ASK);
  });

  test.runIf(NOT_WIN)("a project opened through a link whose name holds a `*` expands to its real path: the deny holds there, and nothing wider", async () => {
    const real = project3("p3real", "p*3");
    writeFileSync(join(dir, "p3realx"), "x");
    writeFileSync(join(dirs.get("P3")!, REMEMBERED_FILE), JSON.stringify({ version: 1, rules: [], portable: [{ id: "d3", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" }] }));
    expect(await explain(read(join(real, "docs", "secret.md")), S3)).toMatchObject({ decision: "deny", rule: "d3" });
    expect(await explain(read(join(real, "docs", "a.md")), S3)).toMatchObject(HARNESS_ASK);
  });

  test.runIf(NOT_WIN)("a project whose real folder holds a `*` is unmapped: its portable deny matches nothing, its cards carry no portable name", async () => {
    const real = project3("q*3");
    writeFileSync(join(real, REMEMBERED_FILE), JSON.stringify({ version: 1, rules: [], portable: [{ id: "d3", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" }] }));
    expect(await explain(read(join(real, "docs", "secret.md")), S3)).toMatchObject(HARNESS_ASK);
    const x = await explain(read(join(real, "docs", "a.md")), S3);
    expect(x).toMatchObject(HARNESS_ASK);
    expect(x.portable).toBeUndefined();
  });

  test("a project folder no rule can name (`~`, `'`) is remembered at project by its portable name only, and lifts", async () => {
    const real = project3("com~apple~Cloud's");
    const a = join(real, "docs", "a.md");
    const { x, approval, scopes } = await card(read(a), S3);
    expect(x).toMatchObject({ ...HARNESS_ASK, portable: PORTABLE_A });
    expect(scopes).toEqual(["project"]);
    for (const scope of ["session", "projectLocal"] as const) {
      await expect(rememberAt(approval, scope), scope).rejects.toThrow(expect.objectContaining({ details: expect.objectContaining({ field: "remember", reason: "portableOnly", scope }) }));
    }
    expect((await rememberAt(approval)).rule).toMatchObject({ command: PORTABLE_A, layer: "project" });
    expect(await explain(read(a), S3)).toMatchObject({ decision: "allow", reason: "remembered" });
  });

  test("an undo after another write (an #678-shaped file with a portable key) takes out only its own entry", async () => {
    trustP1();
    const portable = [{ id: "pt1", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" }];
    writeRemembered({ version: 1, rules: [], portable });
    const first = await rememberAt((await card(cli("WebSearch", { query: "q1" }))).approval);
    const second = await rememberAt((await card(cli("WebSearch", { query: "q2" }))).approval);
    first.undo();
    expect(fileJson()).toEqual({ version: 1, rules: [{ id: second.rule.id, effect: "allow", command: "tool:WebSearch(q2)" }], portable });
  });
});

describe("malformed portable entries", () => {
  test("are skipped and listed, never a deny of everything; the good ones apply", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    writeRemembered({
      version: 1,
      rules: [],
      portable: [
        { id: "glob", effect: "deny", command: "tool:Read(${project}/docs/*)" },
        { id: "ask", effect: "ask", command: "tool:Read(${project}/docs/a.md)" },
        { id: "where", effect: "deny", command: "tool:Read(${project}/docs/a.md)", where: { mode: "plan" } },
        { id: "abs", effect: "deny", command: "tool:Read(/etc/passwd)" },
        { id: "ws", effect: "deny", command: "tool:Read(${workspace}/a.md)" },
        { id: "d1", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" },
        { id: "d1", effect: "deny", command: "tool:Read(${project}/docs/b.md)" },
        "nope",
      ],
    });
    const skipped = list().rememberedSkipped;
    expect(skipped).toEqual(expect.arrayContaining([
      { id: "glob", reason: "notExact" },
      { id: "ask", reason: "notExact" },
      { id: "where", reason: "notExact" },
      { id: "abs", reason: "invalid" },
      { id: "ws", reason: "invalid" },
      { id: "d1", reason: "invalid" },
      { id: "portable#7", reason: "invalid" },
    ]));
    expect(await explain(read(join(p1, "docs", "a.md")))).toMatchObject(HARNESS_ASK);
    expect(await explain(read(join(p1, "docs", "b.md")))).toMatchObject(HARNESS_ASK);
    expect(await explain(read(join(p1, "docs", "secret.md")))).toMatchObject({ decision: "deny", rule: "d1" });
  });

  test("a portable key that is no list is skipped and listed; the file's rules still apply", async () => {
    trustP1();
    writeRemembered({ version: 1, rules: [{ id: "r1", effect: "deny", command: "tool:WebFetch(https://x.example)" }], portable: "nope" });
    expect(list().rememberedSkipped).toEqual([{ id: "portable", reason: "invalid" }]);
    expect(await explain(cli("WebFetch", { url: "https://x.example" }))).toMatchObject({ decision: "deny", rule: "r1" });
  });

  test("remembering into a file whose portable key is no list is refused, never overwriting it", async () => {
    trustP1();
    writeRemembered({ version: 1, rules: [], portable: "nope" });
    const before = readFileSync(remembered());
    const { approval } = await card(read(join(dirs.get("P1")!, "docs", "a.md")));
    await expect(rememberAt(approval)).rejects.toThrow(expect.objectContaining({ code: "INVALID_REQUEST" }));
    expect(readFileSync(remembered())).toEqual(before);
  });
});

describe("a #678 server's writes keep the portable list (the v1 reader and writer)", () => {
  const portable = [{ id: "pt1", effect: "allow", command: PORTABLE_A }];
  const future = { anything: ["kept", 1] };
  const relative = (id: string) => ({ id, effect: "allow", command: "tool:Read(a.txt)" });

  test("remember (a rules entry), its undo and remove keep every top-level key", async () => {
    trustP1();
    writeRemembered({ version: 1, rules: [relative("r0")], portable, future });
    const r = await rememberAt((await card(cli("WebSearch", { query: "q" }))).approval);
    expect(fileJson()).toMatchObject({ version: 1, portable, future });
    expect((fileJson().rules as Rule[]).map((x) => x.id).sort()).toEqual(["r0", r.rule.id].sort());
    r.undo();
    expect(fileJson()).toEqual({ version: 1, rules: [relative("r0")], portable, future });
    expect(removeRemembered(deps(), "P1", "r0")).toEqual({ removed: true });
    expect(fileJson()).toEqual({ version: 1, rules: [], portable, future });
  });

  test("localize, relocating a remembered allow into the file, keeps every top-level key", () => {
    const p1 = dirs.get("P1")!;
    writeRemembered({ version: 1, rules: [], portable, future });
    writeFileSync(join(p1, RULES_FILE), `${JSON.stringify({ rules: [relative("old")] }, null, 2)}\n`);
    ruleStore.remembered({ ruleId: "old", layer: "project", projectId: "P1", effect: "allow", command: "tool:Read(a.txt)", approvalId: "A-old", createdAt: 1 });
    ruleStore.trust("P1", hashOf(readFileSync(join(p1, RULES_FILE))), "console:owner", 1);
    const out = Effect.runSync(handlers()["agent.rules.localize"]({ projectId: "P1" }, {}) as Effect.Effect<unknown>) as { relocated: ListedRule[]; rememberedHash: string };
    expect(out.relocated.map((r) => r.id)).toEqual(["old"]);
    expect(fileJson()).toEqual({ version: 1, rules: [relative("old")], portable, future });
    // Written one entry per line (#687 Q9), and the hash it answers is of those bytes.
    const bytes = readFileSync(remembered());
    expect(bytes.equals(encodeRemembered({ version: 1, rules: [relative("old")], portable, future }))).toBe(true);
    expect(out.rememberedHash).toBe(hashOf(bytes));
  });

  test("a portable entry's id is a conflict for localize, never written twice", () => {
    const p1 = dirs.get("P1")!;
    writeRemembered({ version: 1, rules: [], portable: [{ id: "old", effect: "allow", command: PORTABLE_A }] });
    writeFileSync(join(p1, RULES_FILE), `${JSON.stringify({ rules: [relative("old")] }, null, 2)}\n`);
    ruleStore.remembered({ ruleId: "old", layer: "project", projectId: "P1", effect: "allow", command: "tool:Read(a.txt)", approvalId: "A-old", createdAt: 1 });
    ruleStore.trust("P1", hashOf(readFileSync(join(p1, RULES_FILE))), "console:owner", 1);
    const out = Effect.runSync(handlers()["agent.rules.localize"]({ projectId: "P1" }, {}) as Effect.Effect<unknown>) as { relocated: ListedRule[]; conflicted?: ListedRule[] };
    expect(out.conflicted?.map((r) => r.id)).toEqual(["old"]);
    expect(fileJson()).toEqual({ version: 1, rules: [], portable: [{ id: "old", effect: "allow", command: PORTABLE_A }] });
  });
});

describe("one entry per line (#687 Q9)", () => {
  const relative = (id: string) => ({ id, effect: "allow", command: "tool:Read(a.txt)" });
  const search = async () => (await card(cli("WebSearch", { query: "q" }))).approval;
  const CONFLICTED = ['{"version":1,"rules":[', "<<<<<<< ours", '{"id":"x1","effect":"deny","command":"fin:a"}', "=======", '{"id":"x2","effect":"deny","command":"fin:b"}', ">>>>>>> theirs", '],"portable":[', "]", "}", ""].join("\n");

  test("a remember rewrites a two-space file in the line layout, every key kept", async () => {
    trustP1();
    writeRemembered({ version: 1, rules: [relative("r0")], future: { k: 1 } });
    const r = await rememberAt(await search());
    const bytes = readFileSync(remembered());
    expect(bytes.equals(encodeRemembered({ version: 1, rules: [relative("r0"), { id: r.rule.id, effect: "allow", command: r.rule.command }], future: { k: 1 } }))).toBe(true);
    // Removing an entry writes the layout too.
    expect(removeRemembered(deps(), "P1", "r0")).toEqual({ removed: true });
    expect(readFileSync(remembered()).equals(encodeRemembered({ version: 1, rules: [{ id: r.rule.id, effect: "allow", command: r.rule.command }], future: { k: 1 } }))).toBe(true);
  });

  test("an undo restores the exact bytes it found; after a write in between, the file in the layout less its rule", async () => {
    trustP1();
    writeRemembered({ version: 1, rules: [relative("r0")] });
    const before = readFileSync(remembered());
    const r = await rememberAt(await search());
    r.undo();
    expect(readFileSync(remembered())).toEqual(before);
    const r2 = await rememberAt(await search());
    writeRemembered({ ...fileJson(), more: 1 });
    r2.undo();
    expect(readFileSync(remembered()).equals(encodeRemembered({ version: 1, rules: [relative("r0")], portable: [], more: 1 }))).toBe(true);
  });

  test("the size cap still holds: a remember that would pass it is refused, nothing written or recorded", async () => {
    trustP1();
    const j: Record<string, unknown> & { rules: unknown[] } = { version: 1, rules: [] };
    // Sized once, not re-encoded per entry (quadratic): fill to an estimate, then trim.
    const line = JSON.stringify(relative("r99999")).length + 2;
    for (let i = 0; i < Math.floor((RULES_FILE_MAX - 200) / line); i++) j.rules.push(relative(`r${i}`));
    while (encodeRemembered(j).length > RULES_FILE_MAX - 200) j.rules.pop();
    j.pad = "x".repeat(RULES_FILE_MAX - 20 - encodeRemembered(j).length);
    writeFileSync(remembered(), encodeRemembered(j));
    expect(readFileSync(remembered()).length).toBe(RULES_FILE_MAX - 10);
    const before = readFileSync(remembered());
    const oneMore = await search();
    await expect(rememberAt(oneMore)).rejects.toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ reason: "fileFull" }) }));
    expect(readFileSync(remembered())).toEqual(before);
  });

  test("a conflicted file is skipped whole and keeps this server's records; a remember is refused; rm forgets the record", async () => {
    trustP1();
    const r = await rememberAt(await search());
    writeFileSync(remembered(), CONFLICTED);
    expect(list().rememberedSkipped).toEqual([{ reason: "conflicted" }]);
    expect(await explain(cli("WebSearch", { query: "q" }))).toMatchObject({ decision: "ask" });
    expect(ruleStore.fileOfRecord("P1", r.rule.id)).toBe("remembered");
    const oneMore = await search();
    await expect(rememberAt(oneMore)).rejects.toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ field: "remember", reason: "conflicted" }), fix: expect.stringContaining("resolve the merge keeping both sides' lines") }));
    expect(readFileSync(remembered(), "utf8")).toBe(CONFLICTED);
    expect(removeRemembered(deps(), "P1", r.rule.id)).toEqual({ removed: false, forgotten: true });
    expect(ruleStore.fileOfRecord("P1", r.rule.id)).toBeUndefined();
    expect(readFileSync(remembered(), "utf8")).toBe(CONFLICTED);
  });
});

describe("P1 residuals (#717)", () => {
  const isDir = (p: string, d: string) => p.replace(/[\\/]+$/, "") === d;
  const asksFor = (asked: readonly string[], ...tail: string[]) => asked.some((p) => p.replace(/\\/g, "/").replace(/\/+$/, "").endsWith(`/${tail.join("/")}`));

  test("a decision asks the project folder and every rule folder at once: one wait on a cold cache, decisions unchanged", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    writeRemembered({ version: 1, rules: [], portable: [{ id: "d1", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" }] });
    settingsRules([{ id: "o1", effect: "deny", command: `tool:Read(${cardPath(join(dir, "outside"))}/*)` }]);
    const base = hostEnv();
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    const asked: string[] = [];
    const env: PathEnv = { ...base, realpathAsync: (p: string) => (asked.push(p), isDir(p, p1) ? held.then(() => base.realpath(p)) : Promise.resolve(base.realpath(p))) };
    const decision = explain(read(join(p1, "docs", "a.md")), S1, env);
    // The portable deny's folder (under the project folder as given) is asked while the project folder has not answered.
    for (let i = 0; i < 200 && !asksFor(asked, "docs", "secret.md"); i++) await flush();
    expect(asked.some((p) => isDir(p, p1))).toBe(true);
    expect(asksFor(asked, "docs", "secret.md")).toBe(true);
    expect(asksFor(asked, "outside")).toBe(true);
    release();
    const x = await decision;
    expect(x).toMatchObject(HARNESS_ASK);
    expect(x.late).toBeUndefined();
    expect(await explain(read(join(p1, "docs", "secret.md")), S1, env)).toMatchObject({ decision: "deny", rule: "d1" });
    expect(await explain(read(join(dir, "outside", "o.md")), S1, env)).toMatchObject({ decision: "deny", rule: "o1" });
  });

  test.runIf(NOT_WIN)("a file whose name holds a `:` gets no portable name: its card offers session and projectLocal, as a host path does", async () => {
    trustP1();
    const f = join(dirs.get("P1")!, "docs", "a:b.md");
    writeFileSync(f, "x");
    const { x, scopes } = await card(read(f));
    expect(x).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${real("P1", "docs", "a:b.md")})` });
    expect(x.portable).toBeUndefined();
    expect(scopes).toEqual(["session", "projectLocal"]);
  });

  test("a portable entry holding a `:` is skipped as refusedSegment (#751); the file's other entries still apply", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    writeRemembered({ version: 1, rules: [], portable: [
      { id: "stream", effect: "deny", command: "tool:Read(${project}/docs/a.md:zone)" },
      { id: "drive", effect: "deny", command: "tool:Read(${project}/C:)" },
      { id: "d1", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" },
    ] });
    expect(list().rememberedSkipped).toEqual([
      { id: "stream", reason: "refusedSegment", effect: "deny", command: "tool:Read(${project}/docs/a.md:zone)" },
      { id: "drive", reason: "refusedSegment", effect: "deny", command: "tool:Read(${project}/C:)" },
    ]);
    expect(await explain(read(join(p1, "docs", "secret.md")))).toMatchObject({ decision: "deny", rule: "d1" });
    expect(await explain(read(join(p1, "docs", "a.md")))).toMatchObject(HARNESS_ASK);
  });

  test("answer time resolves off the event loop: a project folder that never answers refuses project, writes nothing, and the loop runs meanwhile", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    const { approval } = await card(read(join(p1, "docs", "a.md")));
    const base = hostEnv();
    let walkedOnLoop = 0;
    const env: PathEnv = {
      ...base,
      realpath: (p: string) => (isDir(p, p1) && walkedOnLoop++, base.realpath(p)),
      realpathAsync: (p: string) => (isDir(p, p1) ? new Promise<string>(() => {}) : Promise.resolve(base.realpath(p))),
    };
    let fired = false;
    setTimeout(() => (fired = true), 0);
    const answer = rememberAnswer({ ...deps(), platform: env }, approval, "allow", "project", PEOPLE);
    await expect(answer).rejects.toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ field: "remember", reason: "portableChanged" }) }));
    expect(fired).toBe(true);
    expect(walkedOnLoop).toBe(0);
    expect(existsSync(remembered())).toBe(false);
    // The same card with a folder that answers is remembered.
    expect((await rememberAt(approval)).rule).toMatchObject({ command: PORTABLE_A, layer: "project" });
  });

  test("a target whose probe does not answer within its wait refuses project too, writing nothing", async () => {
    trustP1();
    const probe = manualProbeClock();
    const restore = useProbeClock(probe.clock);
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    try {
      const a = join(dirs.get("P1")!, "docs", "a.md");
      const { approval } = await card(read(a));
      const base = hostEnv();
      const env: PathEnv = { ...base, realpathAsync: (p: string) => (p === a ? held.then(() => base.realpath(p)) : Promise.resolve(base.realpath(p))) };
      const refused = expect(rememberAnswer({ ...deps(), platform: env }, approval, "allow", "project", PEOPLE)).rejects.toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "portableChanged" }) }));
      await probe.advance(PROBE_WAIT_MS);
      await refused;
      expect(existsSync(remembered())).toBe(false);
    } finally {
      release();
      restore();
    }
  });
});

describe("an interrupted answer (#717 review B1)", () => {
  test("an answer interrupted during the answer-time lookup writes no rule and records no answer", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    const { approval } = await card(read(join(p1, "docs", "a.md")));
    const base = hostEnv();
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    let started!: () => void;
    const reached = new Promise<void>((r) => (started = r));
    let looked: Promise<string> | undefined;
    const isDir = (p: string) => p.replace(/[\\/]+$/, "") === p1;
    const env: PathEnv = {
      ...base,
      realpathAsync: (p: string) => {
        if (!isDir(p)) return Promise.resolve(base.realpath(p));
        started();
        return (looked ??= held.then(() => base.realpath(p)));
      },
    };
    const audited: unknown[] = [];
    const d = { ...deps(), audit: { append: (e: unknown) => void audited.push(e) } as never, platform: env };
    let approved = 0;
    const approvals = new AgentApprovals({
      control,
      store: { approval: () => approval } as never,
      clock: manualClock(0),
      approve: () => Effect.sync(() => (approved++, { approval })),
      portableNow: (a, scope) => portableNowOf(d, a, scope),
      remember: (a, decision, scope, by, now) => remember(d, a, decision, scope, by, now),
    });
    const fiber = Effect.runFork(approvals.answer(approval.id, "allow", PEOPLE, "project"));
    // Interrupted once the lookup is under way, then the lookup lets go and settles.
    await reached;
    await Effect.runPromise(Fiber.interrupt(fiber));
    release();
    await looked;
    await new Promise((r) => setImmediate(r));
    expect(existsSync(remembered())).toBe(false);
    expect(approved).toBe(0);
    expect(audited).toEqual([]);
    expect(list().rules.filter((r) => r.source === REMEMBERED_FILE)).toEqual([]);
    // Not interrupted, the same answer writes the rule and records the answer.
    const r = await Effect.runPromise(approvals.answer(approval.id, "allow", PEOPLE, "project"));
    expect(r.rule).toMatchObject({ command: PORTABLE_A, layer: "project" });
    expect(approved).toBe(1);
  });
});

describe("refused segments and the undone remember's audit (#751)", () => {
  test.runIf(NOT_WIN)("the deny hint works: a local deny of the host path of a ':' file denies it on this server", async () => {
    trustP1();
    const file = join(dirs.get("P1")!, "docs", "a:b.md");
    writeFileSync(file, "x");
    ruleStore.add({ id: "hint", effect: "deny", command: `tool:Read(${cardPath(realpathSync.native(file))})`, projectId: "P1", source: "agent.rules.add", createdAt: 1 });
    expect(await explain(read(file))).toMatchObject({ decision: "deny", rule: "hint", layer: "local" });
  });

  const refused = (id: string, effect: string, command: string) => ({ id, reason: "refusedSegment", effect, command });

  test("':' and device-name entries, allow and deny, are skipped as refusedSegment with their effect and command; other bad entries stay invalid; good ones apply", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    writeRemembered({ version: 1, rules: [], portable: [
      { id: "colon", effect: "deny", command: "tool:Read(${project}/docs/a:b.md)" },
      { id: "nul", effect: "allow", command: "tool:Read(${project}/NUL)" },
      { id: "con", effect: "deny", command: "tool:Read(${project}/docs/con.txt)" },
      { id: "spaced", effect: "allow", command: "tool:Read(${project}/docs/NUL .txt)" },
      { id: "dots", effect: "deny", command: "tool:Read(${project}/../a:b)" },
      { id: "empty", effect: "deny", command: "tool:Read(${project}//a:b)" },
      { id: "badEffect", effect: "never", command: "tool:Read(${project}/a:b)" },
      { id: "askIt", effect: "ask", command: "tool:Read(${project}/a:b)" },
      { id: "d1", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" },
      { id: "d1", effect: "deny", command: "tool:Read(${project}/docs/x:y)" },
    ] });
    expect(list().rememberedSkipped).toEqual([
      refused("colon", "deny", "tool:Read(${project}/docs/a:b.md)"),
      refused("nul", "allow", "tool:Read(${project}/NUL)"),
      refused("con", "deny", "tool:Read(${project}/docs/con.txt)"),
      refused("spaced", "allow", "tool:Read(${project}/docs/NUL .txt)"),
      { id: "dots", reason: "invalid" },
      { id: "empty", reason: "invalid" },
      { id: "badEffect", reason: "invalid" },
      { id: "askIt", reason: "invalid" },
      { id: "d1", reason: "invalid" },
    ]);
    expect(list().rules.filter((r) => r.source === REMEMBERED_FILE).map((r) => r.id)).toEqual(["d1"]);
    expect(await explain(read(join(p1, "docs", "secret.md")))).toMatchObject({ decision: "deny", rule: "d1" });
  });

  test.runIf(NOT_WIN)("a refused deny denies nothing; a refused allow lifts nothing, is not adoptable, and this server's record of it is pruned", async () => {
    trustP1();
    const p1 = dirs.get("P1")!;
    for (const f of ["a:b.md", "con.txt"]) writeFileSync(join(p1, "docs", f), f);
    const allowCmd = "tool:Read(${project}/docs/con.txt)";
    writeRemembered({ version: 1, rules: [], portable: [{ id: "d", effect: "deny", command: "tool:Read(${project}/docs/a:b.md)" }, { id: "a", effect: "allow", command: allowCmd }] });
    ruleStore.remembered({ ruleId: "a", layer: "project", projectId: "P1", effect: "allow", command: allowCmd, approvalId: "A-old", createdAt: 1, file: "remembered" });
    expect(await explain(read(join(p1, "docs", "a:b.md")))).toMatchObject(HARNESS_ASK);
    const x = await explain(read(join(p1, "docs", "con.txt")));
    expect(x).toMatchObject(HARNESS_ASK);
    expect(x.portable).toBeUndefined();
    const l = list();
    expect(l.rules.some((r) => r.id === "a" || r.id === "d")).toBe(false);
    expect(ruleStore.fileOfRecord("P1", "a")).toBeUndefined();
  });

  test("a remember into a file holding a refused entry keeps it verbatim", async () => {
    trustP1();
    const held = { id: "colon", effect: "deny", command: "tool:Read(${project}/docs/a:b.md)", note: "hand" };
    writeRemembered({ version: 1, rules: [], portable: [held] });
    const r = await rememberAt((await card(read(join(dirs.get("P1")!, "docs", "a.md")))).approval);
    expect(fileJson().portable).toEqual([held, { id: r.rule.id, effect: "allow", command: PORTABLE_A }]);
    expect(removeRemembered(deps(), "P1", "colon")).toEqual({ removed: true });
    expect(fileJson().portable).toEqual([{ id: r.rule.id, effect: "allow", command: PORTABLE_A }]);
  });

  test.runIf(NOT_WIN)("the hint's local deny of the host path works on Linux and macOS: `agent rules add deny 'tool:Read(<abs>/a:b)' --project`", async () => {
    trustP1();
    const f = join(dirs.get("P1")!, "docs", "a:b.md");
    writeFileSync(f, "x");
    const command = `tool:Read(${real("P1", "docs", "a:b.md")})`;
    const added = Effect.runSync(handlers()["agent.rules.add"]({ effect: "deny", command, projectId: "P1" }, {}) as Effect.Effect<{ rule: ListedRule }>);
    expect(added.rule).toMatchObject({ layer: "local", effect: "deny", command });
    expect(await explain(read(f))).toMatchObject({ decision: "deny", reason: "rule", rule: added.rule.id, layer: "local" });
    expect(await explain(read(join(dirs.get("P1")!, "docs", "a.md")))).toMatchObject(HARNESS_ASK);
  });

  /** AgentApprovals whose `approve` fails (the card answered or expired meanwhile) or succeeds. */
  const answering = (fails: boolean) => {
    const audited: Array<{ kind: string; details: Record<string, unknown> }> = [];
    const d = { ...deps(), audit: { append: (e: { kind: string; details: Record<string, unknown> }) => void audited.push(e) } as never };
    const approvals = (approval: Approval) =>
      new AgentApprovals({
        control,
        store: { approval: () => approval } as never,
        clock: manualClock(0),
        approve: () => (fails ? Effect.fail({ _tag: "FinError", code: "APPROVAL_NOT_FOUND", message: "answered meanwhile" } as never) : Effect.sync(() => ({ approval }))),
        portableNow: (a, scope) => portableNowOf(d, a, scope),
        remember: (a, decision, scope, by, now) => remember(d, a, decision, scope, by, now),
      });
    return { audited, approvals };
  };

  for (const scope of ["project", "projectLocal"] as const) {
    test(`an undone remember (${scope}) leaves no agent.rule.add row; a recorded one leaves exactly one`, async () => {
      trustP1();
      const a = join(dirs.get("P1")!, "docs", "a.md");
      const failing = answering(true);
      const first = (await card(read(a))).approval;
      await expect(Effect.runPromise(failing.approvals(first).answer(first.id, "allow", PEOPLE, scope))).rejects.toBeDefined();
      expect(failing.audited.filter((e) => e.kind === "agent.rule.add")).toEqual([]);
      expect(list().rules.filter((r) => r.source === REMEMBERED_FILE || r.layer === "local")).toEqual([]);
      const ok = answering(false);
      const second = (await card(read(a))).approval;
      const r = await Effect.runPromise(ok.approvals(second).answer(second.id, "allow", PEOPLE, scope));
      const rows = ok.audited.filter((e) => e.kind === "agent.rule.add");
      expect(rows).toHaveLength(1);
      expect(rows[0]!.details).toMatchObject({ rpc: "agent.approval.answer", ruleId: r.rule!.id, layer: scope === "project" ? "project" : "local", value: "allow", projectId: "P1", from: second.id });
    });
  }
});

describe("agents cannot write the file", () => {
  test("it is project state the sandbox and the ACL broker protect, and never has a portable name", () => {
    expect(PROJECT_STATE).toContain(REMEMBERED_FILE);
    const root = fileURLToPath(new URL("../../../", import.meta.url));
    expect(readFileSync(join(root, "crates", "fin-sandbox", "src", "profile", "agent.rs"), "utf8")).toContain(`"${REMEMBERED_FILE}"`);
  });

  test("an agent's read of it gets no portable card", async () => {
    trustP1();
    writeRemembered({ version: 1, rules: [] });
    const x = await explain(read(remembered()));
    expect(x.portable).toBeUndefined();
    expect(realpathSync(remembered())).toBe(join(realpathSync(dir), "P1", REMEMBERED_FILE));
  });
});
