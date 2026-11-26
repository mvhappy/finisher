// A request's own paths are resolved in the path worker (#530; `path-spell.ts`, `path-worker.ts`):
// one walk, off the event loop, so a mount that does not answer costs a worker its deadline (the
// decision denies, late), never a blocked loop, whichever component of the walk reaches it (the
// three cases a probe of whole paths missed). One dead mount neither holds the jobs behind it nor
// denies decisions on other mounts (a per-place stuck set). A dead mount is a FIFO here
// (`support/path-worker-dead.ts`: any call under a dead place opens it and blocks).
import { execFileSync } from "node:child_process";
import { closeSync, constants, existsSync, mkdirSync, mkdtempSync, openSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type Explained, providerPermissions, type ProviderRequest } from "../src/agent/permissions.ts";
import { PathWorker } from "../src/agent/path-worker.ts";
import { portableNowAt } from "../src/agent/portable-names.ts";
import { placeAgent } from "../src/agent/codex/agent-places.ts";
import { LayeredRules } from "../src/agent/rule-layers.ts";
import type { RuleStore } from "../src/agent/rule-store.ts";
import { checkAgentRoots, isPlaces } from "../src/agent/codex/probe-check.ts";
import { portableNowOf, remember, type RememberDeps } from "../src/agent/remember.ts";
import type { Approval } from "@finisher/contracts";
import type { RuleSource } from "../src/agent/rules.ts";
import { cardPath } from "./support/card-path.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";

const HOST = process.platform;
const DEAD_ENTRY = new URL("./support/path-worker-dead.ts", import.meta.url);
const DEADLINE_MS = 400;
const session = { id: "S1", projectId: "P1", mode: "auto", role: "editor", provider: "claudeCode" } as unknown as Session;
const deny = (path: string): Rule => ({ id: "d", effect: "deny", command: `tool:Read(${path})`, layer: "user", source: "test", createdAt: 0 });
/** Rules, the allows among `remembered` proven remembered in P1. */
const source = (rules: Rule[], remembered: readonly string[] = []): RuleSource => {
  const allows = remembered.map((command, i): Rule => ({ id: `rem${i}`, effect: "allow", command, layer: "local", source: "approval:A", createdAt: 0 }));
  return { layers: () => ({ rules: [...rules, ...allows], projects: new Map(), lifts: { remembered: new Map(allows.map((a) => [a, { projectId: "P1" }])), projectIds: ["P1"] } }) };
};

let tmp: string;
let proj: string;
let ws: string;
let outside: string;
let fifo: string;
let clients: PathWorker[];
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-path-spell-")));
  proj = join(tmp, "P");
  ws = join(proj, "workspace", "S1");
  outside = join(tmp, "outside");
  mkdirSync(ws, { recursive: true });
  mkdirSync(join(outside, "sub"), { recursive: true });
  mkdirSync(join(outside, "offline"));
  mkdirSync(join(tmp, "live"));
  writeFileSync(join(outside, "offline", "f.txt"), "x");
  writeFileSync(join(tmp, "live", "a.txt"), "a");
  writeFileSync(join(ws, "a.txt"), "a");
  fifo = join(tmp, "mount.fifo");
  if (HOST !== "win32") execFileSync("mkfifo", [fifo]);
  clients = [];
});
afterEach(async () => {
  // Every stuck thread is let go (the FIFO gets writers until none waits) and waited for.
  const end = Date.now() + 10_000;
  while (clients.some((c) => c.stuck > 0) && Date.now() < end) {
    release();
    await new Promise((r) => setTimeout(r, 20));
  }
  expect(clients.map((c) => c.stuck)).toEqual(clients.map(() => 0));
  for (const c of clients) c.close();
  rmSync(tmp, { recursive: true, force: true });
});

function release(): void {
  try {
    closeSync(openSync(fifo, constants.O_WRONLY | constants.O_NONBLOCK));
  } catch {
    // No reader waits.
  }
}
/**
 * A worker whose `dead` places never answer (none: the real entry); `mounts`: the mount table a
 * stuck place is taken under (default: each dead place is a mount, whatever the host's table).
 */
function worker(dead?: readonly string[], o: { mounts?: readonly string[]; deadlineMs?: number; deadOpen?: readonly string[] } = {}): PathWorker {
  const mounts = () => o.mounts ?? [...(dead ?? []), ...(o.deadOpen ?? [])];
  const c = dead === undefined ? new PathWorker({ startMs: 20_000 }) : new PathWorker({ entry: DEAD_ENTRY, workerData: { dead, fifo, ...(o.deadOpen === undefined ? {} : { deadOpen: o.deadOpen }) }, deadlineMs: o.deadlineMs ?? DEADLINE_MS, startMs: 20_000, mounts });
  clients.push(c);
  return c;
}
function decider(rules: Rule[], paths: PathWorker, workspace: "captured" | "configured" = "captured", remembered: readonly string[] = []) {
  const perms = providerPermissions({ rules: source(rules, remembered), dirOf: () => proj, platform: HOST, home: tmp, paths });
  return (req: Omit<ProviderRequest, "workspace">): Promise<Explained> => Effect.runPromise(perms.explain(session, workspace === "captured" ? { ...req, workspace: { real: ws, given: ws } } : req));
}
/** Runs `f` and counts the main thread's timer ticks meanwhile (the loop keeps turning). */
async function ticking<T>(f: () => Promise<T>): Promise<{ readonly value: T; readonly ticks: number; readonly ms: number }> {
  let ticks = 0;
  const tick = setInterval(() => ticks++, 10);
  const t0 = performance.now();
  try {
    const value = await f();
    return { value, ticks, ms: performance.now() - t0 };
  } finally {
    clearInterval(tick);
  }
}
const lateDeny = { decision: "deny", rule: "d", late: { what: "path" } };

describe.skipIf(HOST === "win32")("a request's paths in the path worker (#530)", () => {
  test("a request path on a dead mount denies late at the worker's deadline; the loop keeps turning", async () => {
    const dead = join(tmp, "dead");
    const paths = worker([dead]);
    expect(await paths.prewarm()).toBe(true);
    const decide = decider([deny(`${outside}/*`)], paths);
    const r = await ticking(() => decide({ tool: "Read", input: { file_path: join(dead, "f.txt") } }));
    expect(r.value).toMatchObject(lateDeny);
    expect(r.ms).toBeGreaterThanOrEqual(DEADLINE_MS - 20);
    expect(r.ticks).toBeGreaterThan(DEADLINE_MS / 10 / 4);
    expect(paths.stuck).toBe(1);
    // The stuck thread names where it is stuck: the dead mount, as the walk reached it.
    expect(paths.places).toEqual([dead]);
  });

  test("a request on a stuck place is denied at once; other mounts keep deciding (per-place stuck set)", async () => {
    const dead = join(tmp, "dead");
    const paths = worker([dead]);
    expect(await paths.prewarm()).toBe(true);
    const decide = decider([deny(`${outside}/*`)], paths);
    expect(await decide({ tool: "Read", input: { file_path: join(dead, "f.txt") } })).toMatchObject(lateDeny);
    expect(paths.stuck).toBe(1);
    // The same mount again, by another file: no thread waits on it, denied well within the deadline.
    const again = await ticking(() => decide({ tool: "Read", input: { file_path: join(dead, "g.txt") } }));
    expect(again.value).toMatchObject(lateDeny);
    expect(again.ms).toBeLessThan(DEADLINE_MS);
    expect(paths.stuck).toBe(1);
    // Another mount: decided by its rule as ever, while the stuck thread stays stuck.
    expect(await decide({ tool: "Read", input: { file_path: join(outside, "offline", "f.txt") } })).toMatchObject({ decision: "deny", rule: "d" });
    expect((await decide({ tool: "Read", input: { file_path: join(outside, "offline", "f.txt") } })).late).toBeUndefined();
    expect(await decide({ tool: "Read", input: { file_path: join(tmp, "live", "a.txt") } })).toMatchObject({ decision: "allow" });
    // Past `STUCK_MAX` would deny everything; one dead mount never gets there.
    for (let i = 0; i < 5; i++) expect(await decide({ tool: "Read", input: { file_path: join(dead, `x${i}.txt`) } })).toMatchObject(lateDeny);
    expect(paths.stuck).toBe(1);
  });

  test("a stuck place is taken as its mount: another file on that mount is denied at once, one thread lost (#530 review)", async () => {
    const m = join(tmp, "m");
    mkdirSync(join(m, "sub"), { recursive: true });
    writeFileSync(join(m, "other.txt"), "x");
    // The call blocks deep in the mount (`m/sub`), the table names `m` its mount point.
    const paths = worker([join(m, "sub")], { mounts: ["/", m] });
    expect(await paths.prewarm()).toBe(true);
    const decide = decider([deny(`${outside}/*`)], paths);
    expect(await decide({ tool: "Read", input: { file_path: join(m, "sub", "f.txt") } })).toMatchObject(lateDeny);
    expect(paths.places).toEqual([m]);
    // A sibling on the same mount, never blocking in the seam: denied at once, no second thread.
    const again = await ticking(() => decide({ tool: "Read", input: { file_path: join(m, "other.txt") } }));
    expect(again.value).toMatchObject(lateDeny);
    expect(again.ms).toBeLessThan(DEADLINE_MS);
    expect(paths.stuck).toBe(1);
    expect(await decide({ tool: "Read", input: { file_path: join(tmp, "live", "a.txt") } })).toMatchObject({ decision: "allow" });
  });

  test("a job stuck on a dead mount does not hold the jobs behind it (no head-of-line blocking)", async () => {
    const dead = join(tmp, "dead");
    // A wide run bound: the order is what is tested, never the time a second thread takes to load.
    const paths = worker([dead], { deadlineMs: 3_000 });
    expect(await paths.prewarm()).toBe(true);
    const decide = decider([deny(`${outside}/*`)], paths);
    let settled = false;
    const stuck = decide({ tool: "Read", input: { file_path: join(dead, "f.txt") } }).finally(() => (settled = true));
    // Only once the first job is inside the dead mount's call.
    const end = Date.now() + 10_000;
    while (!existsSync(`${fifo}.entered`) && Date.now() < end) await new Promise((r) => setTimeout(r, 5));
    const live = await decide({ tool: "Read", input: { file_path: join(tmp, "live", "a.txt") } });
    expect(live).toMatchObject({ decision: "allow" });
    // Decided while the stuck job still waits on the dead mount.
    expect(settled).toBe(false);
    expect(await stuck).toMatchObject(lateDeny);
  });

  describe("the walk a probe missed (#530's three cases): decided by the one walk the worker does", () => {
    test("1. a relative link target with `..` (ws/alias -> link/../offline, link -> outside/sub)", async () => {
      symlinkSync(join(outside, "sub"), join(ws, "link"));
      symlinkSync("link/../offline", join(ws, "alias"));
      const req = { tool: "Read", input: { file_path: join(ws, "alias", "f.txt") } };
      const rules = [deny(`${outside}/offline/*`)];
      // Live: as before, the rule meets the file the link reaches, for certain.
      const live = await decider(rules, worker())(req);
      expect(live).toMatchObject({ decision: "deny", rule: "d" });
      expect(live.late).toBeUndefined();
      // Dead where the kernel goes, and where the old walk went (`ws/offline`): late, the loop free.
      for (const dead of [join(outside, "offline"), join(ws, "offline")]) {
        const r = await ticking(() => decider(rules, worker([dead]))(req));
        expect(r.value, dead).toMatchObject(lateDeny);
        expect(r.ticks).toBeGreaterThan(DEADLINE_MS / 10 / 4);
      }
    });

    test("2. a mid-path `..` past a file (link/../file/../offline/f.txt, outside/file a file: the raw path is ENOTDIR)", async () => {
      symlinkSync(join(outside, "sub"), join(ws, "link"));
      writeFileSync(join(outside, "file"), "x");
      const req = { tool: "Read", input: { file_path: "link/../file/../offline/f.txt" } };
      const rules = [deny(`${outside}/offline/*`)];
      const live = await decider(rules, worker())(req);
      expect(live).toMatchObject({ decision: "deny", rule: "d" });
      expect(live.late).toBeUndefined();
      const r = await ticking(() => decider(rules, worker([join(outside, "offline")]))(req));
      expect(r.value).toMatchObject(lateDeny);
      expect(r.ticks).toBeGreaterThan(DEADLINE_MS / 10 / 4);
    });

    test("3. the workspace's spelling vs its resolved cwd: a link to a folder whose name ends in a space", async () => {
      // No sandbox: the workspace is `<project>/workspace/S1` as configured, a link to `actual ` (trailing
      // space); the search with no path is rooted at the cwd, which `spell` trims to `actual`.
      rmSync(ws, { recursive: true });
      mkdirSync(join(tmp, "actual "));
      mkdirSync(join(tmp, "actual"));
      symlinkSync(join(tmp, "actual "), ws);
      const req = { tool: "Grep", input: { pattern: "x" } };
      const rules = [deny(`${join(tmp, "actual")}/*`)];
      const live = await decider(rules, worker(), "configured")(req);
      expect(live).toMatchObject({ decision: "deny", rule: "d" });
      expect(live.late).toBeUndefined();
      // Dead where the trimmed walk goes, and at the workspace itself (its resolution runs in the worker too).
      for (const dead of [join(tmp, "actual"), ws]) {
        const r = await ticking(() => decider(rules, worker([dead]), "configured")(req));
        expect(r.value, dead).toMatchObject(lateDeny);
        expect(r.ticks).toBeGreaterThan(DEADLINE_MS / 10 / 4);
      }
    });
  });
  describe("#374 review: a captured workspace on a mount that stops answering", () => {
    const folderless = [{ id: "f", effect: "deny", command: "tool:Read(password*)", layer: "user", source: "test", createdAt: 0 } satisfies Rule];

    test("a search rooted at the dead workspace denies, late", async () => {
      const paths = worker([ws]);
      const decide = decider(folderless, paths);
      for (const [tool, input] of [["Grep", { pattern: "x" }], ["Glob", { pattern: "**/*" }], ["LS", {}], ["Grep", { pattern: "x", path: "" }]] as const) {
        expect(await decide({ tool, input }), `${tool} ${JSON.stringify(input)}`).toMatchObject({ decision: "deny", rule: "f", late: { what: "path" } });
      }
      expect(paths.places).toEqual([ws]);
    });

    test("a relative path past the dead workspace starts its walk there: denies, late", async () => {
      mkdirSync(join(proj, "workspace", "other"));
      for (const [tool, input] of [["Grep", { pattern: "x", path: "../other" }], ["Read", { file_path: "../other/b.txt" }]] as const) {
        expect(await decider(folderless, worker([ws]))({ tool, input }), `${tool}`).toMatchObject({ decision: "deny", late: { what: "path" } });
      }
    });

    test("a Glob with a blank `path` and a dead mount under the workspace: denies, late", async () => {
      mkdirSync(join(ws, "remote"));
      const paths = worker([join(ws, "remote")]);
      for (const path of ["", "  "]) {
        expect(await decider(folderless, paths)({ tool: "Glob", input: { path, pattern: "remote/*.txt" } }), JSON.stringify(path)).toMatchObject({ decision: "deny", late: { what: "path" } });
      }
      // The workspace itself still answers: a search elsewhere in it is decided as ever.
      expect(await decider(folderless, paths)({ tool: "Glob", input: { pattern: "src/*.txt" } })).toMatchObject({ decision: "deny", rule: "f" });
      expect((await decider(folderless, paths)({ tool: "Read", input: { file_path: "a.txt" } })).decision).toBe("allow");
    });
  });

  test("a target on a dead mount is never lifted (N-3); asked again, it is not waited for again", async () => {
    const dead = join(tmp, "dead");
    const name = `tool:Read(${cardPath(join(dead, "x"))})`;
    const paths = worker([dead]);
    expect(await paths.prewarm()).toBe(true);
    const decide = decider([], paths, "captured", [name]);
    const req = { tool: "Read", input: { file_path: join(dead, "x") }, finalAsk: true };
    expect(await decide(req)).toMatchObject({ decision: "ask", reason: "harness", remember: false });
    const t1 = performance.now();
    expect(await decide(req)).toMatchObject({ decision: "ask", reason: "harness", remember: false });
    expect(performance.now() - t1).toBeLessThan(DEADLINE_MS / 2);
    // Live, the same remembered allow lifts it.
    expect(await decider([], worker(), "captured", [`tool:Read(${cardPath(join(tmp, "live", "a.txt"))})`])({ tool: "Read", input: { file_path: join(tmp, "live", "a.txt") }, finalAsk: true })).toMatchObject({ decision: "allow", reason: "remembered" });
  });

  test("answer time: a card's target on a dead mount names nothing (portableChanged), the loop free", async () => {
    mkdirSync(join(proj, "docs"));
    writeFileSync(join(proj, "docs", "a.md"), "x");
    const command = `tool:Read(${cardPath(join(proj, "docs", "a.md"))})`;
    expect(await portableNowAt(command, proj, HOST, ws, [], worker())).toEqual({ name: "tool:Read(${project}/docs/a.md)" });
    const r = await ticking(() => portableNowAt(command, proj, HOST, ws, [], worker([join(proj, "docs")])));
    expect(r.value).toBeUndefined();
    expect(r.ticks).toBeGreaterThan(DEADLINE_MS / 10 / 4);
    // A dead workspace names nothing either.
    expect(await portableNowAt(command, proj, HOST, ws, [], worker([ws]))).toBeUndefined();
  });
  describe("a built-in card's workspace is the one the decision resolved, never resolved on the loop (#530 review)", () => {
    const ask = { id: "a", effect: "ask", command: "tool:Read(*)", layer: "user", source: "test", createdAt: 0 } satisfies Rule;
    const call = { tool: "workspace_read", input: { path: "./a.txt" }, bind: true };

    test("the decision carries the workspace's real path; on a dead workspace it is an ask, late, with none", async () => {
      expect(await decider([ask], worker(), "configured")(call)).toMatchObject({ decision: "ask", rule: "a", workspace: ws });
      const r = await ticking(() => decider([ask], worker([ws]), "configured")(call));
      expect(r.value).toMatchObject({ decision: "ask", rule: "a", late: { what: "path" } });
      expect(r.value.workspace).toBeUndefined();
      expect(r.ticks).toBeGreaterThan(DEADLINE_MS / 10 / 4);
    });

    test("answer time: the real workspace is looked up in the path worker; a dead one remembers nothing", async () => {
      const a = { id: "A1", sessionId: "S1", subject: { command: "tool:workspace_read(./a.txt)", workspace: "real" } } as unknown as Approval;
      const deps = (paths: PathWorker) => ({ sessions: { get: () => session }, dirOf: () => proj, platform: HOST, paths }) as unknown as RememberDeps;
      expect(await portableNowOf(deps(worker()), a, "session")).toEqual({ workspace: ws });
      const r = await ticking(() => portableNowOf(deps(worker([ws])), a, "session"));
      expect(r.value).toEqual({ workspaceMissing: "late" });
      expect(r.ticks).toBeGreaterThan(DEADLINE_MS / 10 / 4);
      // Without the workspace the lookup resolved, `remember` refuses: it never resolves one on the loop.
      expect(() => remember(deps(worker()), a, "allow", "session", PEOPLE, r.value)).toThrow(expect.objectContaining({ message: expect.stringContaining("did not resolve in time"), details: expect.objectContaining({ reason: "workspaceUnresolved", why: "late" }) }));
    });
  });
  test("a Codex instance's skills and hooks are placed in the path worker: a dead one refuses isolationUnchecked, the loop free (#530 review)", async () => {
    const plan = { startParams: { cwd: ws } };
    const live = join(tmp, "live", "a.txt");
    const placed = await placeAgent(plan, [live, join(tmp, "gone.txt")], worker());
    expect(isPlaces(placed)).toBe(true);
    if (!isPlaces(placed)) return;
    expect(placed.real.get(live)).toBe(live);
    expect(placed.real.get(join(tmp, "gone.txt"))).toBeNull();
    expect(placed.roots).toEqual(expect.arrayContaining([ws, join(proj, "workspace", "shared")]));
    const dead = join(tmp, "dead");
    const r = await ticking(() => placeAgent(plan, [join(dead, "s", "SKILL.md")], worker([dead]), DEADLINE_MS));
    expect(r.value).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "isolationUnchecked" } });
    expect(r.ticks).toBeGreaterThan(DEADLINE_MS / 10 / 4);
    // A path the places do not hold was never resolved: the check counts it in the agent's folders.
    const skills = { data: [{ cwd: ws, errors: [], skills: [{ name: "s", description: "", enabled: true, scope: "user" as const, path: join(dead, "s", "SKILL.md") }] }] };
    expect(checkAgentRoots(skills as never, { data: [] }, placed)).toMatchObject({ details: { item: "agentLayer", kind: "skill" } });
  });
  // A rule store with nothing in it but (`trusted`) a trust row: the project's files are what is read.
  const storeOf = (trusted: boolean) => ({ trustOf: () => (trusted ? { projectId: "P1", rulesHash: "none", trustedAt: 0, by: "x" } : undefined), applicable: () => [], proves: () => false, bindingOf: () => undefined, keepRemembered: () => {}, keepDeclined: () => {} }) as unknown as RuleStore;
  const layered = (dir: string, paths: PathWorker, trusted = true) => new LayeredRules({ serverData: join(tmp, "data"), store: storeOf(trusted), roles: new Map(), dirOf: () => dir, worker: paths });
  const decideOn = (rules: LayeredRules) => Effect.runPromise(providerPermissions({ rules, dirOf: () => proj, platform: HOST, home: tmp, paths: worker() }).explain(session, { tool: "Read", input: { file_path: join(tmp, "live", "a.txt") }, workspace: { real: ws, given: ws } }));
  let nas: string;
  beforeEach(() => {
    nas = join(tmp, "nas");
    mkdirSync(join(nas, "P2"), { recursive: true });
  });

  test("a project's rule files on a dead mount: the decision denies `project.unreadable`, late, the loop free (#530 re-check)", async () => {
    expect(await decideOn(layered(proj, worker()))).toMatchObject({ decision: "allow" });
    const r = await ticking(() => decideOn(layered(join(nas, "P2"), worker([nas]))));
    expect(r.value).toMatchObject({ decision: "deny", rule: "project.unreadable", late: { what: "rulesFile" } });
    expect(r.ticks).toBeGreaterThan(DEADLINE_MS / 10 / 4);
    // With no trust row neither file applies: never read, so the dead mount denies nothing.
    expect(await decideOn(layered(join(nas, "P2"), worker([nas]), false))).toMatchObject({ decision: "allow" });
  });

  test("a project mount that answers lstat but blocks in open names its place: the next decision on it is denied at once, one thread lost (#530 re-check)", async () => {
    const paths = worker([], { deadOpen: [nas] });
    const rules = layered(join(nas, "P2"), paths);
    expect(await decideOn(rules)).toMatchObject({ decision: "deny", rule: "project.unreadable", late: { what: "rulesFile" } });
    expect(paths.places).toEqual([nas]);
    const again = await ticking(() => decideOn(rules));
    expect(again.value).toMatchObject({ decision: "deny", late: { what: "rulesFile" } });
    expect(again.ms).toBeLessThan(DEADLINE_MS);
    expect(paths.stuck).toBe(1);
  });
});
