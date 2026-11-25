// Portable remembered paths, `${folder:<id>}` and `${library:<id>}` (#687 P5): a file under a
// linked folder or a library this server maps is named by its real path under that root's real
// path (`tool:<Tool>(${folder:<id>}/<relative>)`), the session's workspace and the project first,
// the deepest root after them (ties: a library, then the older folder). Remembered at `project`,
// the allow lifts only while its record's binding (a digest of the root's mapping here) matches the
// mapping now; a remap, a removal or another accepted volume voids it, putting the mapping back
// restores it. A root deny follows the mapping: unmapped it matches nothing, a root that does not
// answer holds the family late, one that fails to resolve is matched at its registered path.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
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
import { portableNameIn } from "../src/agent/portable-names.ts";
import { folderRoot, libraryRoot, type MappedRoot, namingCandidates, rootBinding } from "../src/agent/portable-roots.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { rememberAnswer } from "../src/agent/remember.ts";
import type { Role } from "../src/agent/roles.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules } from "../src/agent/rules.ts";
import { rulesHandlers } from "../src/agent/rules-rpc.ts";
import { AgentStore } from "../src/agent/store.ts";
import { rootReach } from "../src/agent/workspace-wording.ts";
import { NO_FILE } from "../src/agent/trust.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { folderKeyOf } from "../src/media/linked-folders.ts";
import { cardPath } from "./support/card-path.ts";
import { symlinkOrSkip } from "./support/link-or-skip.ts";
import { manualProbeClock } from "./support/probe-clock.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";

const F1 = "01hzx8k3q9v7m2n4p6r8s0t1w3";
const F2 = "01hzx8k3q9v7m2n4p6r8s0t1w4";
const L1 = "01hzx8k3q9v7m2n4p6r8s0t1w5";
const FA = `tool:Read(\${folder:${F1}}/a.mov)`;
const HARNESS_ASK = { decision: "ask", reason: "harness", rule: "harness.ask", layer: "local" } as const;
const NOT_WIN = process.platform !== "win32";

let dir: string;
let realDir: string;
let serverData: string;
let control: ControlStore;
let store: AgentStore;
let ruleStore: RuleStore;
let mapped: MappedRoot[];
let n = 0;
const dirs = new Map<string, string>();
let restoreClock: () => void;

const session = (id: string, projectId: string) => ({ id, projectId, mode: "draft", role: "editor", harness: "codex" }) as unknown as Session;
const S1 = session("S1", "P1");
const S2 = session("S2", "P2");
const sessions = new Map([S1, S2].map((s) => [s.id, s]));
const folder = (id: string, ...parts: string[]) => folderRoot({ id, root: join(realDir, ...parts), rootKey: folderKeyOf(join(realDir, ...parts)) });
const library = (id: string, state = "online", volume = "v1", ...parts: string[]) => libraryRoot({ id, root: join(realDir, ...parts), rootKey: folderKeyOf(join(realDir, ...parts)), volume: { key: volume }, state });

beforeEach(() => {
  restoreClock = useProbeClock(manualProbeClock().clock);
  dir = mkdtempSync(join(tmpdir(), "portable-roots-"));
  realDir = realpathSync.native(dir);
  serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  control = openControlStore(serverData, { serverId: "sid", checkpoint: false });
  const clock = manualClock(1_794_571_200_000);
  store = new AgentStore(control, serverData, clock, systemIds(clock));
  ruleStore = new RuleStore(control.db);
  dirs.clear();
  for (const p of ["P1", "P2"]) {
    const d = join(dir, p);
    mkdirSync(join(d, "workspace", p === "P1" ? "S1" : "S2"), { recursive: true });
    mkdirSync(join(d, "media"), { recursive: true });
    writeFileSync(join(d, "media", "m.mov"), "m");
    dirs.set(p, d);
  }
  for (const root of [join(dir, "nas", "clips"), join(dir, "nas", "clips", "deep"), join(dir, "nas2"), join(dir, "lib")]) mkdirSync(root, { recursive: true });
  for (const f of [["nas", "clips", "a.mov"], ["nas", "clips", "secret.mov"], ["nas", "clips", "deep", "b.mov"], ["nas2", "a.mov"], ["nas2", "secret.mov"], ["lib", "x.mov"]]) writeFileSync(join(dir, ...f), f.join("/"));
  mapped = [folder(F1, "nas", "clips")];
});

afterEach(async () => {
  restoreClock();
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

const dirOf = (id: string) => dirs.get(id);
const registry = { roots: () => mapped };
const layered = () => new LayeredRules({ serverData, store: ruleStore, roles: new Map([["editor", { rules: [] } as unknown as Role]]), dirOf, roots: registry });
const explain = (req: ProviderRequest, s = S1, platform?: PathEnv) => Effect.runPromise(providerPermissions({ rules: layered(), dirOf, ...(platform === undefined ? {} : { platform }) }).explain(s, req));
const cli = (tool: string, input: unknown): ProviderRequest => ({ tool, input, finalAsk: true });
const read = (file_path: string) => cli("Read", { file_path });
const at = (...parts: string[]) => join(dir, ...parts);
const remembered = (p = "P1") => join(dirs.get(p)!, REMEMBERED_FILE);
const fileJson = () => JSON.parse(readFileSync(remembered(), "utf8")) as { portable: unknown[] };
const writeRemembered = (j: unknown, p = "P1") => writeFileSync(remembered(p), `${JSON.stringify(j, null, 2)}\n`);
const trust = (p = "P1") => ruleStore.trust(p, NO_FILE, "console:owner", 1);
const bindingRow = (id: string) => (control.db.prepare("SELECT rootBinding FROM agent_remembered WHERE ruleId = ?").get(id) as { rootBinding: string | null } | undefined)?.rootBinding;

async function card(req: ProviderRequest, s = S1) {
  const x = await explain(req, s);
  const subject = subjectOf({ command: x.command, tag: "provider.request", payload: req.input, rule: x.rule!, layer: x.layer!, sessionId: s.id, ...(x.portable === undefined ? {} : { portable: x.portable }) });
  const approval = { id: `A${++n}`, sessionId: s.id, kind: "provider", status: "open", subject, argsHash: "h", requestedAt: 0, expiresAt: 1 } as unknown as Approval;
  return { x, approval, scopes: (subject as { rememberScopes: readonly string[] }).rememberScopes };
}
const deps = () => ({ ruleStore, sessions: { get: (id: string) => sessions.get(id) }, dirOf, roots: registry, audit: { append: () => undefined } as never, clock: manualClock(1_794_571_200_000 + ++n) });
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
const list = () => Effect.runSync(handlers()["agent.rules.list"]({ projectId: "P1" }, {}) as Effect.Effect<unknown>) as { rules: ListedRule[] };
const listed = (id: string) => list().rules.find((l) => l.id === id);

describe("naming (portableNameIn with the mapped roots)", () => {
  const m = (kind: "folder" | "library", id: string, root: string, real: string | null | undefined = root) => ({ kind, id, root, real });
  const name = (real: string, mappedRoots: ReturnType<typeof m>[], o: { project?: string; workspace?: string } = {}, platform: NodeJS.Platform = "linux") =>
    portableNameIn("Read", real, { project: o.project ?? "/p", ...(o.workspace === undefined ? {} : { workspace: o.workspace }), mapped: mappedRoots }, platform);
  test("a file under a mapped root is named under its real path; the deepest root wins", () => {
    expect(name("/nas/clips/a.mov", [m("folder", F1, "/nas/clips")])).toBe(FA);
    expect(name("/nas/clips/deep/b.mov", [m("folder", F1, "/nas/clips"), m("folder", F2, "/nas/clips/deep")])).toBe(`tool:Read(\${folder:${F2}}/b.mov)`);
    expect(name("/nas/clips/deep/b.mov", [m("folder", F2, "/nas/clips/deep"), m("folder", F1, "/nas/clips")])).toBe(`tool:Read(\${folder:${F2}}/b.mov)`);
    expect(name("/nas/other/a.mov", [m("folder", F1, "/nas/clips")])).toBeUndefined();
    expect(name("/nas/clips", [m("folder", F1, "/nas/clips")])).toBeUndefined();
  });
  test("ties: a library before a folder, the older folder (listed first) before the newer", () => {
    expect(name("/nas/clips/a.mov", [m("folder", F1, "/nas/clips"), m("library", L1, "/nas/clips")])).toBe(`tool:Read(\${library:${L1}}/a.mov)`);
    expect(name("/nas/clips/a.mov", [m("folder", F1, "/nas/clips"), m("folder", F2, "/nas/clips")])).toBe(FA);
    expect(name("/nas/clips/a.mov", [m("folder", F2, "/nas/clips"), m("folder", F1, "/nas/clips")])).toBe(`tool:Read(\${folder:${F2}}/a.mov)`);
  });
  test("the project first: a folder mapped inside it never changes a P1 name; the workspace before both", () => {
    expect(name("/p/media/m.mov", [m("folder", F1, "/p/media")])).toBe("tool:Read(${project}/media/m.mov)");
    // A state name under the project names nothing, never the root's name.
    expect(name("/p/.finisher/x", [m("folder", F1, "/p/.finisher")])).toBeUndefined();
    expect(name("/nas/clips/ws/a.md", [m("folder", F1, "/nas/clips")], { workspace: "/nas/clips/ws" })).toBe("tool:Read(${workspace}/a.md)");
  });
  test("no name for an unresolved root, a real path other than the registered one (no shallower fallback), or a `*` in it", () => {
    expect(name("/nas/clips/a.mov", [m("folder", F1, "/nas/clips", null)])).toBeUndefined();
    expect(name("/nas/clips/a.mov", [{ ...m("folder", F1, "/nas/clips"), real: undefined } as never])).toBeUndefined();
    expect(name("/nas/clips/a.mov", [m("folder", F1, "/nas/clips", "/elsewhere")])).toBeUndefined();
    expect(name("/nas/clips/a.mov", [m("library", L1, "/nas"), m("folder", F1, "/nas/clips", "/elsewhere")])).toBeUndefined();
    expect(name("/nas/c*ps/a.mov", [m("folder", F1, "/nas/c*ps")])).toBeUndefined();
  });
  test("every segment check stays: state names, a workspace segment, a ':', a device name, a `*`", () => {
    const r = [m("folder", F1, "/nas/clips")];
    for (const f of ["/nas/clips/.finisher/a", "/nas/clips/finisher.rules.json", "/nas/clips/x/workspace/S1/a", "/nas/clips/a:b", "/nas/clips/NUL", "/nas/clips/a*.mov", "/nas/clips/a."]) expect(name(f, r), f).toBeUndefined();
  });
  test("Windows and macOS fold as the platform compares paths", () => {
    expect(name("C:/NAS/Clips/a.mov", [m("folder", F1, "c:\\nas\\clips")], { project: "c:\\p" }, "win32")).toBe(FA);
    expect(name("/System/Volumes/Data/nas/clips/a.mov", [m("folder", F1, "/nas/clips")], {}, "darwin")).toBe(FA);
    expect(name("/NAS/Clips/a.mov", [m("folder", F1, "/nas/clips")], {}, "darwin")).toBe(FA);
    expect(name("/NAS/Clips/a.mov", [m("folder", F1, "/nas/clips")], {}, "linux")).toBeUndefined();
  });
  test("candidates: registered folders and online libraries that may hold the file (`mayHold`)", () => {
    const roots: MappedRoot[] = [folderRoot({ id: F1, root: "/nas/clips", rootKey: "/nas/clips" }), libraryRoot({ id: L1, root: "/nas", rootKey: "/nas", volume: { key: "v" }, state: "offline" }), folderRoot({ id: F2, root: "/other", rootKey: "/other" })];
    expect(namingCandidates(roots, "/nas/clips/a.mov", "linux").map((r) => r.id)).toEqual([F1]);
    expect(namingCandidates(roots, "/NAS/clips/a.mov", "linux").map((r) => r.id)).toEqual([F1]);
  });
});

describe("cards and remember", () => {
  test("a CLI card names a folder's file by its root, with a ${project} card's scopes; a pending folder or an offline library names nothing", async () => {
    const { x, scopes } = await card(read(at("nas", "clips", "a.mov")));
    expect(x).toMatchObject({ ...HARNESS_ASK, command: `tool:Read(${cardPath(join(realDir, "nas", "clips", "a.mov"))})`, portable: FA });
    const p = await card(read(join(dirs.get("P1")!, "media", "m.mov")));
    expect(p.x.portable).toBe("tool:Read(${project}/media/m.mov)");
    expect(scopes).toEqual(p.scopes);
    mapped = [library(L1, "offline", "v1", "lib")];
    expect((await card(read(at("lib", "x.mov")))).x.portable).toBeUndefined();
    mapped = [library(L1, "online", "v1", "lib")];
    expect((await card(read(at("lib", "x.mov")))).x.portable).toBe(`tool:Read(\${library:${L1}}/x.mov)`);
    // A folder a probe chose and no commit registered is not in the registry: no name.
    mapped = [];
    expect((await card(read(at("nas", "clips", "a.mov")))).x.portable).toBeUndefined();
  });
  test("remember at project writes the root name and binds its record to the mapping", async () => {
    trust();
    const r = await rememberAt((await card(read(at("nas", "clips", "a.mov")))).approval);
    expect(r.rule).toMatchObject({ command: FA, layer: "project", source: REMEMBERED_FILE });
    expect(fileJson().portable).toEqual([{ id: r.rule.id, effect: "allow", command: FA }]);
    expect(readFileSync(remembered(), "utf8")).not.toContain(realDir);
    expect(bindingRow(r.rule.id)).toBe(rootBinding(mapped[0]!));
    expect(await explain(read(at("nas", "clips", "a.mov")))).toMatchObject({ decision: "allow", reason: "remembered", rule: r.rule.id });
  });
  test("a remap between the ask and the answer refuses project (portableChanged), writing nothing", async () => {
    const { approval } = await card(read(at("nas", "clips", "a.mov")));
    mapped = [folder(F1, "nas2")];
    await expect(rememberAt(approval)).rejects.toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ reason: "portableChanged", scope: "project" }) }));
    expect(() => readFileSync(remembered())).toThrow();
  });
  test("the answer's wording names the root, its folder here, and where the rule applies", () => {
    const root = join(realDir, "nas", "clips");
    expect(rootReach("allow", FA, `tool:Read(${join(root, "a.mov")})`)).toBe(
      `: this one file of linked folder ${F1} (${root} on this server), for this project, on every server that maps that folder and adopts the rule; it stops applying here if the folder is mapped elsewhere`,
    );
    expect(rootReach("allow", `tool:Read(\${library:${L1}}/x.mov)`, `tool:Read(${join(realDir, "lib", "x.mov")})`)).toContain(`this one file of library ${L1} (${join(realDir, "lib")} on this server)`);
    expect(rootReach("deny", FA, `tool:Read(${join(root, "a.mov")})`)).toContain(`linked folder ${F1}`);
    expect(rootReach("allow", "tool:Read(${project}/a.md)", "tool:Read(/p/a.md)")).toBe("");
  });
  test("a deny remembered at project carries no binding", async () => {
    trust();
    const r = await rememberAt((await card(read(at("nas", "clips", "secret.mov")))).approval, "project", "deny");
    expect(fileJson().portable).toEqual([{ id: r.rule.id, effect: "deny", command: `tool:Read(\${folder:${F1}}/secret.mov)` }]);
    expect(bindingRow(r.rule.id)).toBeUndefined();
  });
});

describe("lifts follow the mapping", () => {
  async function rememberA() {
    trust();
    return (await rememberAt((await card(read(at("nas", "clips", "a.mov")))).approval)).rule.id;
  }
  test("not after a remap; restored when it is mapped back", async () => {
    const id = await rememberA();
    // The same id at a copy of the folder: the same name, another mapping.
    mapped = [folder(F1, "nas2")];
    const x = await explain(read(at("nas2", "a.mov")));
    expect(x).toMatchObject({ ...HARNESS_ASK, portable: FA });
    expect(listed(id)).toMatchObject({ command: FA, rootState: "changed" });
    expect(listed(id)?.remembered).toBeUndefined();
    mapped = [folder(F1, "nas", "clips")];
    expect(await explain(read(at("nas", "clips", "a.mov")))).toMatchObject({ decision: "allow", reason: "remembered", rule: id });
    expect(listed(id)).toMatchObject({ remembered: true });
    expect(listed(id)?.rootState).toBeUndefined();
  });
  test("not after a removal (listed unmapped) or a re-add elsewhere; a re-add at the same folder restores it", async () => {
    const id = await rememberA();
    mapped = [];
    expect(await explain(read(at("nas", "clips", "a.mov")))).toMatchObject(HARNESS_ASK);
    expect(listed(id)).toMatchObject({ rootState: "unmapped" });
    mapped = [folder(F1, "nas2")];
    expect(await explain(read(at("nas2", "a.mov")))).toMatchObject(HARNESS_ASK);
    mapped = [folder(F1, "nas", "clips")];
    expect(await explain(read(at("nas", "clips", "a.mov")))).toMatchObject({ decision: "allow", rule: id });
  });
  test("a library's accepted volume is part of its mapping", async () => {
    mapped = [library(L1, "online", "v1", "lib")];
    trust();
    const id = (await rememberAt((await card(read(at("lib", "x.mov")))).approval)).rule.id;
    expect(await explain(read(at("lib", "x.mov")))).toMatchObject({ decision: "allow", rule: id });
    mapped = [library(L1, "online", "v2", "lib")];
    expect(await explain(read(at("lib", "x.mov")))).toMatchObject(HARNESS_ASK);
    expect(listed(id)).toMatchObject({ rootState: "changed" });
    mapped = [library(L1, "online", "v1", "lib")];
    expect(await explain(read(at("lib", "x.mov")))).toMatchObject({ decision: "allow", rule: id });
  });
  test("a root whose real path is no longer its registered path names nothing, so lifts nothing", async () => {
    await rememberA();
    rmSync(at("nas", "clips"), { recursive: true, force: true });
    mkdirSync(at("nas", "real"), { recursive: true });
    writeFileSync(at("nas", "real", "a.mov"), "a");
    symlinkOrSkip(at("nas", "real"), at("nas", "clips"), true);
    const x = await explain(read(at("nas", "clips", "a.mov")));
    expect(x).toMatchObject(HARNESS_ASK);
    expect(x.portable).toBeUndefined();
  });
  test("another project's record never lifts", async () => {
    await rememberA();
    trust("P2");
    cpSync(remembered("P1"), remembered("P2"));
    expect(await explain(read(at("nas", "clips", "a.mov")), S2)).toMatchObject({ ...HARNESS_ASK, portable: FA });
  });
});

describe("a remembered root deny follows the mapping", () => {
  const deny = { id: "d1", effect: "deny", command: `tool:Read(\${folder:${F1}}/secret.mov)` };
  beforeEach(() => {
    writeRemembered({ version: 1, rules: [], portable: [deny] });
    trust();
  });
  test("mapped: expanded at the root's real path, through a link too; never another file", async () => {
    expect(await explain(read(at("nas", "clips", "secret.mov")))).toMatchObject({ decision: "deny", reason: "rule", rule: "d1", layer: "project" });
    symlinkOrSkip(at("nas", "clips"), join(dirs.get("P1")!, "workspace", "S1", "clips"), true);
    expect(await explain(read(join(dirs.get("P1")!, "workspace", "S1", "clips", "secret.mov")))).toMatchObject({ decision: "deny", rule: "d1" });
    expect(await explain(read(at("nas", "clips", "a.mov")))).toMatchObject(HARNESS_ASK);
    expect(listed("d1")).toMatchObject({ command: deny.command, effect: "deny", applies: true });
    expect(listed("d1")?.rootState).toBeUndefined();
  });
  test("the built-in harness's reads meet it too (workspace_read, bound)", async () => {
    symlinkOrSkip(at("nas", "clips"), join(dirs.get("P1")!, "workspace", "S1", "clips"), true);
    expect(await explain({ tool: "workspace_read", input: { path: "clips/secret.mov" }, finalAsk: true, bind: true })).toMatchObject({ decision: "deny", rule: "d1" });
  });
  test("follows a remap", async () => {
    mapped = [folder(F1, "nas2")];
    expect(await explain(read(at("nas2", "secret.mov")))).toMatchObject({ decision: "deny", rule: "d1" });
    expect(await explain(read(at("nas", "clips", "secret.mov")))).toMatchObject(HARNESS_ASK);
  });
  test("not mapped here: matches nothing and lists unmapped", async () => {
    mapped = [];
    expect(await explain(read(at("nas", "clips", "secret.mov")))).toMatchObject(HARNESS_ASK);
    expect(listed("d1")).toMatchObject({ command: deny.command, applies: true, rootState: "unmapped" });
  });
  test("a root that does not answer in time holds the family late; one that fails to resolve is matched at its registered path", async () => {
    const root = mapped[0]!.root;
    const base = hostEnv();
    const isRoot = (p: string) => p.replace(/[\\/]+$/, "") === root;
    const hang: PathEnv = { ...base, realpathAsync: (p: string) => (isRoot(p) ? new Promise<string>(() => {}) : Promise.resolve(base.realpath(p))) };
    const x = await explain(read(join(dirs.get("P1")!, "media", "m.mov")), S1, hang);
    expect(x).toMatchObject({ decision: "deny", reason: "rule", rule: "d1" });
    expect(x.late).toMatchObject({ what: "ruleFolder", rule: "d1" });
    expect(await explain(cli("Write", { file_path: join(dirs.get("P1")!, "media", "m.mov"), content: "x" }), S1, hang)).toMatchObject(HARNESS_ASK);
    const fail: PathEnv = { ...base, realpathAsync: (p: string) => (isRoot(p) ? Promise.reject(Object.assign(new Error("ENOENT"), { code: "ENOENT" })) : Promise.resolve(base.realpath(p))) };
    const y = await explain(read(at("nas", "clips", "secret.mov")), S1, fail);
    expect(y).toMatchObject({ decision: "deny", rule: "d1" });
    expect(y.late).toBeUndefined();
    expect(await explain(read(join(dirs.get("P1")!, "media", "m.mov")), S1, fail)).toMatchObject(HARNESS_ASK);
  });
  test.runIf(NOT_WIN)("a root whose real path holds a `*` names nothing; its deny holds the family late, never matching nothing (#770, as #763 O3)", async () => {
    mkdirSync(at("n*s"));
    writeFileSync(at("n*s", "secret.mov"), "s");
    writeFileSync(at("n*s", "a.mov"), "a");
    mapped = [folder(F1, "n*s")];
    const x = await explain(read(at("n*s", "a.mov")));
    expect(x).toMatchObject({ decision: "deny", reason: "rule", rule: "d1" });
    expect(x.late).toMatchObject({ what: "ruleFolder", rule: "d1" });
    expect(x.portable).toBeUndefined();
    expect(await explain(cli("Write", { file_path: at("n*s", "a.mov"), content: "x" }))).toMatchObject(HARNESS_ASK);
  });
});

describe("the binding names the mapping, not only its key (P5 review)", () => {
  test("two folders whose keys collide (NFC vs NFD, case-folded) bind differently; the same mapping binds the same", () => {
    const id = "01kaaaaaaaaaaaaaaaaaaaaaaa";
    const nfc = folderRoot({ id, root: "/srv/caf\u00e9", rootKey: "/srv/caf\u00e9" });
    const nfd = folderRoot({ id, root: "/srv/cafe\u0301", rootKey: "/srv/caf\u00e9" });
    expect(rootBinding(nfc)).not.toBe(rootBinding(nfd));
    expect(rootBinding(folderRoot({ id, root: "/srv/caf\u00e9", rootKey: "/srv/caf\u00e9" }))).toBe(rootBinding(nfc));
    const lib = (root: string) => libraryRoot({ id, root, rootKey: "/mnt/share/a", volume: { key: "v1" }, state: "online" });
    expect(rootBinding(lib("/mnt/share/a"))).not.toBe(rootBinding(lib("/mnt/share/A")));
  });
});
