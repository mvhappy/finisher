// `${workspace}` residuals after #687 P4 (#763): a workspace that holds the sessions folder names
// no other session's file (O1); a `${workspace}` deny also matches the workspace's given spelling,
// as a relative deny does (O2); a `*` in the workspace's real path holds the deny's family late
// rather than matching nothing (O3); a `${project}` card is still named, and remembered, once its
// session's workspace is gone (deviation 2); and the tests the P4 review listed as missing: a deny
// through the built-in harness, a link inside the workspace to the project's state, Windows and
// macOS folding of a deny.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Approval, Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { subjectOf } from "../src/agent/approvals.ts";
import { portableNameIn } from "../src/agent/portable-names.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import type { PathEnv } from "../src/agent/cli-kernel.ts";
import { useProbeClock } from "../src/agent/path-probe.ts";
import { providerPermissions, type ProviderRequest } from "../src/agent/permissions.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { rememberAnswer } from "../src/agent/remember.ts";
import type { Role } from "../src/agent/roles.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules, type RuleSource } from "../src/agent/rules.ts";
import { AgentStore } from "../src/agent/store.ts";
import { NO_FILE } from "../src/agent/trust.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { symlinkOrSkip } from "./support/link-or-skip.ts";
import { manualProbeClock } from "./support/probe-clock.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";
import { virtualFs } from "./support/virtual-fs.ts";

const HARNESS_ASK = { decision: "ask", reason: "harness", rule: "harness.ask", layer: "local" } as const;
const NOT_WIN = process.platform !== "win32";
const DENY = { id: "d1", effect: "deny", command: "tool:Read(${workspace}/notes/secret.md)" } as const;

let dir: string;
let control: ControlStore;
let ruleStore: RuleStore;
let n = 0;
const dirs = new Map<string, string>();
let restoreClock: () => void;

const session = (id: string, projectId: string) => ({ id, projectId, mode: "draft", role: "editor", harness: "codex" }) as unknown as Session;
const S1 = session("S1", "P1");
const sessions = new Map([S1].map((s) => [s.id, s]));

beforeEach(() => {
  restoreClock = useProbeClock(manualProbeClock().clock);
  dir = mkdtempSync(join(tmpdir(), "portable-ws-res-"));
  const serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  control = openControlStore(serverData, { serverId: "sid", checkpoint: false });
  // The agent tables (its migrations run here).
  const clock = manualClock(1_794_571_200_000);
  new AgentStore(control, serverData, clock, systemIds(clock));
  ruleStore = new RuleStore(control.db);
  dirs.clear();
  const d = join(dir, "P1");
  mkdirSync(join(d, "workspace", "S1", "notes"), { recursive: true });
  for (const f of ["a.md", "secret.md"]) writeFileSync(join(d, "workspace", "S1", "notes", f), f);
  mkdirSync(join(d, "docs"));
  writeFileSync(join(d, "docs", "a.md"), "a");
  dirs.set("P1", d);
});

afterEach(async () => {
  restoreClock();
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

const dirOf = (id: string) => dirs.get(id);
const layered = () => new LayeredRules({ serverData: join(dir, "server-data"), store: ruleStore, roles: new Map([["editor", { rules: [] } as unknown as Role]]), dirOf });
const explain = (req: ProviderRequest, s = S1) => Effect.runPromise(providerPermissions({ rules: layered(), dirOf }).explain(s, req));
const read = (file_path: string, more: Partial<ProviderRequest> = {}): ProviderRequest => ({ tool: "Read", input: { file_path }, finalAsk: true, ...more });
const p1 = (...rest: string[]) => join(dirs.get("P1")!, ...rest);
const ws = (...rest: string[]) => p1("workspace", "S1", ...rest);
const writeRemembered = (j: unknown, p = "P1") => writeFileSync(join(dirs.get(p)!, REMEMBERED_FILE), `${JSON.stringify(j, null, 2)}\n`);
const trust = (p = "P1") => ruleStore.trust(p, NO_FILE, "console:owner", 1);

async function card(req: ProviderRequest, s = S1) {
  const x = await explain(req, s);
  const subject = subjectOf({ command: x.command, tag: "provider.request", payload: req.input, rule: x.rule!, layer: x.layer!, sessionId: s.id, ...(x.portable === undefined ? {} : { portable: x.portable }) });
  const approval = { id: `A${++n}`, sessionId: s.id, kind: "provider", status: "open", subject, argsHash: "h", requestedAt: 0, expiresAt: 1 } as unknown as Approval;
  return { x, approval };
}
const deps = () => ({ ruleStore, sessions: { get: (id: string) => sessions.get(id) }, dirOf, audit: { append: () => undefined } as never, clock: manualClock(1_794_571_200_000 + ++n) });

describe("O1: a workspace that holds the sessions folder", () => {
  test.runIf(NOT_WIN)("<project>/workspace/S1 linked to an ancestor of the real sessions folder: another session's file gets no name in S1", async () => {
    // `<project>/workspace` → `<dir>/data/ws`, and `<project>/workspace/S3` → `<dir>/data`.
    const data = join(dir, "data");
    mkdirSync(join(data, "ws", "S4", "notes"), { recursive: true });
    writeFileSync(join(data, "ws", "S4", "notes", "x.md"), "x");
    writeFileSync(join(data, "own.md"), "o");
    const d = join(dir, "P3");
    mkdirSync(d);
    dirs.set("P3", d);
    symlinkOrSkip(join(data, "ws"), join(d, "workspace"), true);
    symlinkOrSkip(data, join(data, "ws", "S3"), true);
    const S3 = session("S3", "P3");
    // S4's file, reached inside S3's workspace by its real path and through S3's spelling.
    expect((await card(read(join(data, "ws", "S4", "notes", "x.md")), S3)).x.portable).toBeUndefined();
    expect((await card(read(join(d, "workspace", "S3", "ws", "S4", "notes", "x.md")), S3)).x.portable).toBeUndefined();
    // The sessions folder itself, too.
    expect((await card(read(join(data, "ws")), S3)).x.portable).toBeUndefined();
    // S3's own file outside the sessions folder keeps its name.
    expect((await card(read(join(data, "own.md")), S3)).x.portable).toBe("tool:Read(${workspace}/own.md)");
  });
});

describe("O2: a ${workspace} deny on the workspace's given spelling", () => {
  test.runIf(NOT_WIN)("after <project>/workspace is re-linked mid-session, a read through the given spelling is still denied", async () => {
    const d = join(dir, "P3");
    for (const w of ["wsA", "wsB"]) {
      mkdirSync(join(d, w, "S1", "notes"), { recursive: true });
      writeFileSync(join(d, w, "S1", "notes", "secret.md"), w);
    }
    dirs.set("P3", d);
    symlinkOrSkip(join(d, "wsA"), join(d, "workspace"), true);
    const S = session("S1", "P3");
    const given = join(d, "workspace", "S1");
    const workspace = { real: realpathSync.native(given), given };
    writeRemembered({ version: 1, rules: [], portable: [DENY] }, "P3");
    trust("P3");
    expect(await explain(read(join(given, "notes", "secret.md"), { workspace }), S)).toMatchObject({ decision: "deny", rule: "d1" });
    unlinkSync(join(d, "workspace"));
    symlinkOrSkip(join(d, "wsB"), join(d, "workspace"), true);
    const x = await explain(read(join(given, "notes", "secret.md"), { workspace }), S);
    expect(x).toMatchObject({ decision: "deny", reason: "rule", rule: "d1", layer: "project" });
    expect(x.late).toBeUndefined();
    // A relative path, spelled under the captured workspace: denied as before.
    expect(await explain(read("notes/secret.md", { workspace }), S)).toMatchObject({ decision: "deny", rule: "d1" });
    // Another file through the given spelling: not.
    writeFileSync(join(d, "wsB", "S1", "notes", "a.md"), "a");
    expect(await explain(read(join(given, "notes", "a.md"), { workspace }), S)).toMatchObject(HARNESS_ASK);
  });
  test("a given spelling that differs from the real path (a sandbox's capture) is matched too, with no link", async () => {
    // The captured real path is S1's folder; the given spelling another folder holding the same relative path.
    mkdirSync(p1("elsewhere", "S1", "notes"), { recursive: true });
    writeFileSync(p1("elsewhere", "S1", "notes", "secret.md"), "e");
    writeRemembered({ version: 1, rules: [], portable: [DENY] });
    trust();
    const workspace = { real: realpathSync.native(ws()), given: p1("elsewhere", "S1") };
    expect(await explain(read(p1("elsewhere", "S1", "notes", "secret.md"), { workspace }))).toMatchObject({ decision: "deny", rule: "d1" });
    expect(await explain(read(ws("notes", "secret.md"), { workspace }))).toMatchObject({ decision: "deny", rule: "d1" });
  });
});

describe("O3: a `*` in the workspace's real path", () => {
  test.runIf(NOT_WIN)("holds the deny's family late (fail closed), not matching nothing; another family is not held", async () => {
    const d = join(dir, "P*5");
    mkdirSync(join(d, "workspace", "S5", "notes"), { recursive: true });
    writeFileSync(join(d, "workspace", "S5", "notes", "a.md"), "a");
    dirs.set("P5", d);
    writeRemembered({ version: 1, rules: [], portable: [DENY] }, "P5");
    trust("P5");
    const S5 = session("S5", "P5");
    const x = await explain(read(join(d, "workspace", "S5", "notes", "a.md")), S5);
    expect(x).toMatchObject({ decision: "deny", reason: "rule", rule: "d1" });
    expect(x.late).toMatchObject({ what: "ruleFolder", rule: "d1" });
    expect(await explain({ tool: "Write", input: { file_path: join(d, "workspace", "S5", "notes", "a.md"), content: "x" }, finalAsk: true }, S5)).toMatchObject(HARNESS_ASK);
  });
});

describe("deviation 2: a ${project} card once its session's workspace is gone", () => {
  test("is named with the project root only, and remembered at project", async () => {
    trust();
    const { x, approval } = await card(read(p1("docs", "a.md")));
    expect(x.portable).toBe("tool:Read(${project}/docs/a.md)");
    rmSync(ws(), { recursive: true, force: true });
    const r = await rememberAnswer(deps(), approval, "allow", "project", PEOPLE);
    expect(r.rule).toMatchObject({ command: "tool:Read(${project}/docs/a.md)", layer: "project" });
    expect(JSON.parse(readFileSync(p1(REMEMBERED_FILE), "utf8"))).toMatchObject({ portable: [{ id: r.rule.id, effect: "allow", command: "tool:Read(${project}/docs/a.md)" }] });
  });
  test("another session's file still gets no name then (the sessions folder still excludes it)", async () => {
    mkdirSync(p1("workspace", "S2"), { recursive: true });
    writeFileSync(p1("workspace", "S2", "x.md"), "x");
    // Asked as a host-path card of S1 (S2's file has no name), then S1's workspace removed.
    const { x, approval } = await card(read(p1("workspace", "S2", "x.md")));
    expect(x.portable).toBeUndefined();
    rmSync(ws(), { recursive: true, force: true });
    const forged = { ...approval, subject: { ...(approval.subject as object), portable: "tool:Read(${project}/workspace/S2/x.md)", rememberScopes: ["session", "projectLocal", "project"] } } as Approval;
    await expect(rememberAnswer(deps(), forged, "allow", "project", PEOPLE)).rejects.toThrow(expect.objectContaining({ code: "INVALID_REQUEST" }));
  });
});

describe("tests the P4 review listed as missing", () => {
  test("a ${workspace} deny meets the built-in harness's reads (workspace_read, bound)", async () => {
    writeRemembered({ version: 1, rules: [], portable: [{ ...DENY, command: "tool:workspace_read(${workspace}/notes/secret.md)" }] });
    trust();
    expect(await explain({ tool: "workspace_read", input: { path: "notes/secret.md" }, finalAsk: true, bind: true })).toMatchObject({ decision: "deny", reason: "rule", rule: "d1" });
    // The read family: a CLI Read of the same file too.
    expect(await explain(read(ws("notes", "secret.md")))).toMatchObject({ decision: "deny", rule: "d1" });
    expect(await explain({ tool: "workspace_read", input: { path: "notes/a.md" }, finalAsk: true, bind: true })).toMatchObject({ decision: "ask" });
  });
  test.runIf(NOT_WIN)("a link inside the workspace to .finisher or finisher.rules.json gets no name", async () => {
    mkdirSync(p1(".finisher"));
    writeFileSync(p1(".finisher", "state.json"), "{}");
    writeFileSync(p1("finisher.rules.json"), '{"rules":[]}');
    symlinkOrSkip(p1(".finisher"), ws("fin"), true);
    symlinkOrSkip(p1("finisher.rules.json"), ws("rules.json"), false);
    expect((await card(read(ws("fin", "state.json")))).x.portable).toBeUndefined();
    expect((await card(read(ws("rules.json")))).x.portable).toBeUndefined();
  });
  describe("Windows and macOS fold a ${workspace} deny as they fold paths", () => {
    const rule: Rule = { ...DENY, layer: "project", source: "test", createdAt: 0 };
    const source: RuleSource = { layers: () => ({ rules: [rule], projects: new Map() }) };
    const explainOn = (env: PathEnv, proj: string, file_path: string) => Effect.runPromise(providerPermissions({ rules: source, dirOf: () => proj, platform: env }).explain(S1, read(file_path)));
    test("Windows: another case of the workspace and the file is denied", async () => {
      const env = virtualFs("win32", { "C:\\P\\workspace\\S1\\Notes\\Secret.md": "file", "C:\\P\\workspace\\S1\\Notes\\a.md": "file" });
      expect(await explainOn(env, "C:\\P", "c:\\p\\WORKSPACE\\s1\\NOTES\\SECRET.MD")).toMatchObject({ decision: "deny", rule: "d1" });
      expect(await explainOn(env, "C:\\P", "C:/P/workspace/S1/notes/secret.md")).toMatchObject({ decision: "deny", rule: "d1" });
      expect(await explainOn(env, "C:\\P", "C:\\P\\workspace\\S1\\Notes\\a.md")).toMatchObject({ decision: "ask" });
    });
    test("macOS: another case of the file is denied", async () => {
      const env = virtualFs("darwin", { "/Users/me/P/workspace/S1/Notes/Secret.md": "file", "/Users/me/P/workspace/S1/Notes/a.md": "file" });
      expect(await explainOn(env, "/Users/me/P", "/users/me/p/workspace/S1/NOTES/SECRET.md")).toMatchObject({ decision: "deny", rule: "d1" });
      expect(await explainOn(env, "/Users/me/P", "/Users/me/P/workspace/S1/Notes/a.md")).toMatchObject({ decision: "ask" });
    });
  });
});

describe("the sessions folder itself in the ordinary layout (#763 review)", () => {
  test("it gets no name, with the workspace in place or gone", () => {
    const roots = { project: "/p/proj", workspace: "/p/proj/workspace/S1", sessions: "/p/proj/workspace" };
    expect(portableNameIn("Read", "/p/proj/workspace", roots, "linux")).toBeUndefined();
    expect(portableNameIn("Read", "/p/proj/workspace", { project: "/p/proj", sessions: "/p/proj/workspace" }, "linux")).toBeUndefined();
    // Beside it, the project's own files keep their name.
    expect(portableNameIn("Read", "/p/proj/docs/a.md", roots, "linux")).toBe("tool:Read(${project}/docs/a.md)");
  });
});
