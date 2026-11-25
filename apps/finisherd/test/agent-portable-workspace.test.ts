// Portable remembered paths, `${workspace}` (#687 P4, #671): a file of the requesting session's
// own workspace is named by its real path under the workspace's real path
// (`tool:<Tool>(${workspace}/<relative>)`), never by a `${project}` name and never with the session
// id. Remembered at `project`, one answer lifts that relative path in every session's own
// workspace of the project, on this server (the record, the exact name and the same project are
// still required). A remembered `${workspace}` deny is matched at decision time against the
// requesting session's workspace, in the same single folder wait; a workspace that does not
// resolve holds the deny's family, late. Cards offer `session` and `project`, never
// `projectLocal`.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Approval, ListedRule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { subjectOf } from "../src/agent/approvals.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { hostEnv, type PathEnv } from "../src/agent/cli-kernel.ts";
import { useProbeClock } from "../src/agent/path-probe.ts";
import { providerPermissions, type ProviderRequest } from "../src/agent/permissions.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { rememberAnswer, removeRemembered } from "../src/agent/remember.ts";
import type { Role } from "../src/agent/roles.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules } from "../src/agent/rules.ts";
import { rulesHandlers } from "../src/agent/rules-rpc.ts";
import { AgentStore } from "../src/agent/store.ts";
import { NO_FILE } from "../src/agent/trust.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { cardPath } from "./support/card-path.ts";
import { symlinkOrSkip } from "./support/link-or-skip.ts";
import { flush, manualProbeClock } from "./support/probe-clock.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";

const W_A = "tool:Read(${workspace}/notes/a.md)";
const HARNESS_ASK = { decision: "ask", reason: "harness", rule: "harness.ask", layer: "local" } as const;
const NOT_WIN = process.platform !== "win32";

let dir: string;
let serverData: string;
let control: ControlStore;
let store: AgentStore;
let ruleStore: RuleStore;
let n = 0;
const dirs = new Map<string, string>();
let restoreClock: () => void;

const session = (id: string, projectId: string) => ({ id, projectId, mode: "draft", role: "editor", harness: "codex" }) as unknown as Session;
const S1 = session("S1", "P1");
const S1b = session("S1b", "P1");
const S2 = session("S2", "P2");
const S9 = session("S9", "P1");
const sessions = new Map([S1, S1b, S2, S9].map((s) => [s.id, s]));

beforeEach(() => {
  restoreClock = useProbeClock(manualProbeClock().clock);
  dir = mkdtempSync(join(tmpdir(), "portable-ws-"));
  serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  control = openControlStore(serverData, { serverId: "sid", checkpoint: false });
  const clock = manualClock(1_794_571_200_000);
  store = new AgentStore(control, serverData, clock, systemIds(clock));
  ruleStore = new RuleStore(control.db);
  dirs.clear();
  // P1 with sessions S1 and S1b (S9 has no workspace folder), P2 with S2: each workspace has notes/a.md and notes/secret.md.
  for (const [p, ss] of [["P1", ["S1", "S1b"]], ["P2", ["S2"]]] as const) {
    const d = join(dir, p);
    for (const s of ss) {
      mkdirSync(join(d, "workspace", s, "notes"), { recursive: true });
      for (const f of ["a.md", "secret.md"]) writeFileSync(join(d, "workspace", s, "notes", f), f);
    }
    mkdirSync(join(d, "docs"));
    writeFileSync(join(d, "docs", "a.md"), "a");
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

const dirOf = (id: string) => dirs.get(id);
const layered = () => new LayeredRules({ serverData, store: ruleStore, roles: new Map([["editor", { rules: [] } as unknown as Role]]), dirOf });
const explain = (req: ProviderRequest, s = S1, platform?: PathEnv) => Effect.runPromise(providerPermissions({ rules: layered(), dirOf, ...(platform === undefined ? {} : { platform }) }).explain(s, req));
const cli = (tool: string, input: unknown): ProviderRequest => ({ tool, input, finalAsk: true });
const read = (file_path: string) => cli("Read", { file_path });
/** A file of session `sid`'s workspace in project `p`. */
const ws = (p: string, sid: string, ...rest: string[]) => join(dirs.get(p)!, "workspace", sid, ...rest);
const real = (...parts: string[]) => cardPath(join(realpathSync.native(dir), ...parts));
const remembered = (p = "P1") => join(dirs.get(p)!, REMEMBERED_FILE);
const fileJson = () => JSON.parse(readFileSync(remembered(), "utf8")) as Record<string, unknown>;
const writeRemembered = (j: unknown) => writeFileSync(remembered(), `${JSON.stringify(j, null, 2)}\n`);
const trust = (p = "P1") => ruleStore.trust(p, NO_FILE, "console:owner", 1);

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

describe("naming a file of the session's own workspace", () => {
  test("a CLI card names it ${workspace}/<relative>, never with the session id, and offers session and project", async () => {
    const { x, scopes } = await card(read(ws("P1", "S1", "notes", "a.md")));
    expect(x).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${real("P1", "workspace", "S1", "notes", "a.md")})`, portable: W_A });
    expect(scopes).toEqual(["session", "project"]);
  });
  test("another session's folder and the shared folder get no name; a project file keeps its ${project} name", async () => {
    const other = await card(read(ws("P1", "S1b", "notes", "a.md")));
    expect(other.x.portable).toBeUndefined();
    mkdirSync(join(dirs.get("P1")!, "workspace", "shared"));
    writeFileSync(join(dirs.get("P1")!, "workspace", "shared", "s.md"), "s");
    expect((await card(read(join(dirs.get("P1")!, "workspace", "shared", "s.md")))).x.portable).toBeUndefined();
    expect((await card(read(join(dirs.get("P1")!, "docs", "a.md")))).x.portable).toBe("tool:Read(${project}/docs/a.md)");
  });
  test("a workspace whose folder is linked inside the project gets the ${workspace} name, never ${project}/<link target>/<session> (the P1 gap)", async () => {
    const d = join(dir, "P3");
    mkdirSync(join(d, "scratch", "S3", "notes"), { recursive: true });
    writeFileSync(join(d, "scratch", "S3", "notes", "a.md"), "a");
    mkdirSync(join(d, "scratch", "S4"), { recursive: true });
    writeFileSync(join(d, "scratch", "S4", "b.md"), "b");
    symlinkOrSkip(join(d, "scratch"), join(d, "workspace"), true);
    dirs.set("P3", d);
    const S3 = session("S3", "P3");
    const { x, scopes } = await card(read(join(d, "workspace", "S3", "notes", "a.md")), S3);
    expect(x).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${real("P3", "scratch", "S3", "notes", "a.md")})`, portable: W_A });
    expect(scopes).toEqual(["session", "project"]);
    // Another session's folder through the link: no name.
    expect((await card(read(join(d, "scratch", "S4", "b.md")), S3)).x.portable).toBeUndefined();
  });
  test("a file of the workspace linked out of it is named by its real path: in the project ${project}, elsewhere none", async () => {
    symlinkOrSkip(join(dirs.get("P1")!, "docs", "a.md"), ws("P1", "S1", "p.md"), false);
    expect((await card(read(ws("P1", "S1", "p.md")))).x.portable).toBe("tool:Read(${project}/docs/a.md)");
    symlinkOrSkip(join(dir, "outside", "o.md"), ws("P1", "S1", "o.md"), false);
    expect((await card(read(ws("P1", "S1", "o.md")))).x.portable).toBeUndefined();
  });
  test("a workspace that does not resolve names nothing: its card offers what a host-path card does", async () => {
    const { x } = await card(read(join(dirs.get("P1")!, "docs", "a.md")), S9);
    expect(x.portable).toBeUndefined();
  });
});

describe("one answer lifts the relative path in every session's own workspace (Q7)", () => {
  test("remembered at project by session S1, it lifts in S1 and in S1b of the same project", async () => {
    trust();
    const r = await rememberAt((await card(read(ws("P1", "S1", "notes", "a.md")))).approval);
    expect(r.rule).toMatchObject({ command: W_A, layer: "project", source: REMEMBERED_FILE, applies: true });
    expect(fileJson()).toEqual({ version: 1, rules: [], portable: [{ id: r.rule.id, effect: "allow", command: W_A }] });
    // The session id never enters the file.
    expect(readFileSync(remembered(), "utf8")).not.toContain("S1");
    expect(await explain(read(ws("P1", "S1", "notes", "a.md")))).toMatchObject({ decision: "allow", reason: "remembered", rule: r.rule.id });
    expect(await explain(read(ws("P1", "S1b", "notes", "a.md")), S1b)).toMatchObject({ decision: "allow", reason: "remembered", rule: r.rule.id });
    expect(list().rules.find((l) => l.id === r.rule.id)).toMatchObject({ command: W_A, applies: true, remembered: true });
  });
  test("it lifts nothing in another project, without the record, for another tool, another file, or another session's folder", async () => {
    trust();
    trust("P2");
    await rememberAt((await card(read(ws("P1", "S1", "notes", "a.md")))).approval);
    expect(await explain(read(ws("P2", "S2", "notes", "a.md")), S2)).toMatchObject({ ...HARNESS_ASK, portable: W_A });
    expect(await explain(cli("Write", { file_path: ws("P1", "S1b", "notes", "a.md"), content: "x" }), S1b)).toMatchObject(HARNESS_ASK);
    expect(await explain(read(ws("P1", "S1b", "notes", "secret.md")), S1b)).toMatchObject(HARNESS_ASK);
    // S1b reaching S1's file by its absolute path: another session's folder, no name, no lift.
    expect(await explain(read(ws("P1", "S1", "notes", "a.md")), S1b)).toMatchObject(HARNESS_ASK);
    // A hand-written entry (another id, no record) lifts nothing.
    writeRemembered({ version: 1, rules: [], portable: [{ id: "hand", effect: "allow", command: "tool:Read(${workspace}/notes/secret.md)" }] });
    expect(await explain(read(ws("P1", "S1", "notes", "secret.md")))).toMatchObject(HARNESS_ASK);
  });
  test("projectLocal is refused with the workspace wording; session writes the host path locally", async () => {
    const { approval } = await card(read(ws("P1", "S1", "notes", "a.md")));
    await expect(rememberAt(approval, "projectLocal")).rejects.toThrow(
      expect.objectContaining({ code: "INVALID_REQUEST", message: `approval ${approval.id} names a file of this session's workspace: it can be remembered for session or project only, not projectLocal`, details: expect.objectContaining({ reason: "workspaceCard" }) }),
    );
    expect((await rememberAt(approval, "session")).rule).toMatchObject({ layer: "local", command: `tool:Read(${real("P1", "workspace", "S1", "notes", "a.md")})` });
  });
  test("a card whose file moved since it asked is refused project (portableChanged), writing nothing", async () => {
    const f = ws("P1", "S1", "notes", "a.md");
    const { approval } = await card(read(f));
    unlinkSync(f);
    symlinkOrSkip(join(dir, "outside", "o.md"), f, false);
    await expect(rememberAt(approval)).rejects.toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ reason: "portableChanged", scope: "project" }) }));
    expect(existsSync(remembered())).toBe(false);
  });
  test("a file retargeted into the project refuses project too: the name differs (${project}), however close", async () => {
    const f = ws("P1", "S1", "notes", "a.md");
    const { approval } = await card(read(f));
    unlinkSync(f);
    symlinkOrSkip(join(dirs.get("P1")!, "docs", "a.md"), f, false);
    await expect(rememberAt(approval)).rejects.toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "portableChanged" }) }));
    expect(existsSync(remembered())).toBe(false);
  });
  test("a workspace that no longer resolves at answer time refuses project (its file is gone with it)", async () => {
    const { approval } = await card(read(ws("P1", "S1", "notes", "a.md")));
    rmSync(ws("P1", "S1"), { recursive: true, force: true });
    await expect(rememberAt(approval)).rejects.toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "portableChanged" }) }));
  });
  test("a refused answer's undo takes the ${workspace} entry back out; rm removes it with its record", async () => {
    trust();
    writeRemembered({ version: 1, rules: [], portable: [{ id: "keep", effect: "deny", command: "tool:Read(${workspace}/notes/secret.md)" }] });
    const before = readFileSync(remembered());
    const r = await rememberAt((await card(read(ws("P1", "S1", "notes", "a.md")))).approval);
    r.undo();
    expect(readFileSync(remembered())).toEqual(before);
    expect(ruleStore.fileOfRecord("P1", r.rule.id)).toBeUndefined();
    const again = await rememberAt((await card(read(ws("P1", "S1", "notes", "a.md")))).approval);
    expect(removeRemembered(deps(), "P1", again.rule.id)).toEqual({ removed: true });
    expect(removeRemembered(deps(), "P1", "keep")).toEqual({ removed: true });
    expect(fileJson().portable).toEqual([]);
    expect(await explain(read(ws("P1", "S1b", "notes", "a.md")), S1b)).toMatchObject(HARNESS_ASK);
  });
});

describe("a remembered ${workspace} deny", () => {
  const deny = { id: "d1", effect: "deny", command: "tool:Read(${workspace}/notes/secret.md)" };
  test("hits in each session's own workspace, with a trust row; listed in its portable form", async () => {
    writeRemembered({ version: 1, rules: [], portable: [deny] });
    expect(await explain(read(ws("P1", "S1", "notes", "secret.md")))).toMatchObject(HARNESS_ASK);
    trust();
    expect(await explain(read(ws("P1", "S1", "notes", "secret.md")))).toMatchObject({ decision: "deny", reason: "rule", rule: "d1", layer: "project" });
    expect(await explain(read(ws("P1", "S1b", "notes", "secret.md")), S1b)).toMatchObject({ decision: "deny", rule: "d1" });
    // Through a link inside the workspace, by its real path.
    symlinkOrSkip(ws("P1", "S1", "notes"), ws("P1", "S1", "n2"), true);
    expect(await explain(read(ws("P1", "S1", "n2", "secret.md")))).toMatchObject({ decision: "deny", rule: "d1" });
    // Never another file, never another project.
    expect(await explain(read(ws("P1", "S1", "notes", "a.md")))).toMatchObject(HARNESS_ASK);
    trust("P2");
    expect(await explain(read(ws("P2", "S2", "notes", "secret.md")), S2)).toMatchObject(HARNESS_ASK);
    expect(list().rules.find((l) => l.id === "d1")).toMatchObject({ command: deny.command, effect: "deny", applies: true });
  });
  test("the stated residual: not through another session's folder by its absolute path", async () => {
    writeRemembered({ version: 1, rules: [], portable: [deny] });
    trust();
    expect(await explain(read(ws("P1", "S1b", "notes", "secret.md")), S1)).toMatchObject(HARNESS_ASK);
  });
  test("a workspace that does not resolve holds the deny's family, late; another family is not held", async () => {
    writeRemembered({ version: 1, rules: [], portable: [deny] });
    trust();
    const x = await explain(read(join(dirs.get("P1")!, "docs", "a.md")), S9);
    expect(x).toMatchObject({ decision: "deny", reason: "rule", rule: "d1" });
    expect(x.late).toMatchObject({ what: "ruleFolder", rule: "d1" });
    expect(await explain(cli("Write", { file_path: join(dirs.get("P1")!, "docs", "a.md"), content: "x" }), S9)).toMatchObject(HARNESS_ASK);
  });
  test("its folder joins the one wait: asked with the project's other rule folders before any answers", async () => {
    writeRemembered({ version: 1, rules: [], portable: [deny, { id: "d2", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" }] });
    trust();
    const p1 = dirs.get("P1")!;
    const base = hostEnv();
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    const asked: string[] = [];
    const isP1 = (p: string) => p.replace(/[\\/]+$/, "") === p1;
    const env: PathEnv = { ...base, realpathAsync: (p: string) => (asked.push(p), isP1(p) ? held.then(() => base.realpath(p)) : Promise.resolve(base.realpath(p))) };
    const decision = explain(read(ws("P1", "S1", "notes", "a.md")), S1, env);
    const asksNotes = () => asked.some((p) => p.replace(/\\/g, "/").replace(/\/+$/, "").endsWith("/workspace/S1/notes/secret.md"));
    for (let i = 0; i < 200 && !asksNotes(); i++) await flush();
    expect(asksNotes()).toBe(true);
    expect(asked.some(isP1)).toBe(true);
    release();
    const x = await decision;
    expect(x).toMatchObject(HARNESS_ASK);
    expect(x.late).toBeUndefined();
  });
  test.runIf(NOT_WIN)("a workspace whose real path holds a `*` names nothing; its deny holds the family late (#763 O3)", async () => {
    const d = join(dir, "P*5");
    mkdirSync(join(d, "workspace", "S5", "notes"), { recursive: true });
    writeFileSync(join(d, "workspace", "S5", "notes", "secret.md"), "s");
    dirs.set("P5", d);
    writeFileSync(join(d, REMEMBERED_FILE), JSON.stringify({ version: 1, rules: [], portable: [deny] }));
    trust("P5");
    const S5 = session("S5", "P5");
    const x = await explain(read(join(d, "workspace", "S5", "notes", "secret.md")), S5);
    expect(x).toMatchObject({ decision: "deny", reason: "rule", rule: "d1" });
    expect(x.late).toMatchObject({ what: "ruleFolder", rule: "d1" });
    expect(x.portable).toBeUndefined();
  });
  test("a remember of deny at project writes a ${workspace} deny (no record) that applies in another session", async () => {
    trust();
    const r = await rememberAt((await card(read(ws("P1", "S1", "notes", "secret.md")))).approval, "project", "deny");
    expect(fileJson().portable).toEqual([{ id: r.rule.id, effect: "deny", command: "tool:Read(${workspace}/notes/secret.md)" }]);
    expect(ruleStore.fileOfRecord("P1", r.rule.id)).toBeUndefined();
    expect(await explain(read(ws("P1", "S1b", "notes", "secret.md")), S1b)).toMatchObject({ decision: "deny", rule: r.rule.id });
  });
});

describe("the reader", () => {
  test("a ${workspace} entry is read, kept when another remember rewrites the file, and removed by rm --project", async () => {
    trust();
    writeRemembered({ version: 1, rules: [], portable: [{ id: "w1", effect: "deny", command: "tool:Read(${workspace}/notes/secret.md)" }] });
    expect(list().rememberedSkipped ?? []).toEqual([]);
    const r = await rememberAt((await card(read(join(dirs.get("P1")!, "docs", "a.md")))).approval);
    expect(fileJson().portable).toEqual(expect.arrayContaining([{ id: "w1", effect: "deny", command: "tool:Read(${workspace}/notes/secret.md)" }, { id: r.rule.id, effect: "allow", command: "tool:Read(${project}/docs/a.md)" }]));
    expect(removeRemembered(deps(), "P1", "w1")).toEqual({ removed: true });
    expect(fileJson().portable).toEqual([{ id: r.rule.id, effect: "allow", command: "tool:Read(${project}/docs/a.md)" }]);
  });
  test("entries naming the workspace itself, above it, or two roots are skipped as invalid", async () => {
    trust();
    const bad = { root: "tool:Read(${workspace})", up: "tool:Read(${workspace}/..)", two: "tool:Read(${workspace}/a/${project}/b)", other: "tool:Read(${other}/a)" };
    writeRemembered({ version: 1, rules: [], portable: Object.entries(bad).map(([id, command]) => ({ id, effect: "deny", command })) });
    expect(list().rememberedSkipped).toEqual(Object.keys(bad).map((id) => ({ id, reason: "invalid" })));
    expect(await explain(read(ws("P1", "S1", "notes", "a.md")))).toMatchObject(HARNESS_ASK);
  });
});
