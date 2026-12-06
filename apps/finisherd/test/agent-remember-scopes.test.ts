// The scopes a card offers to remember at (owner decision 2026-11-24, #672; #592): a card naming a
// host-absolute path offers `session` and `projectLocal` (`session` alone inside the session's
// workspace), a shell text card `session` and `projectLocal`, any other card every scope; an answer
// or a `remember` at another scope is refused `INVALID_REQUEST {field: remember, reason}` before
// anything is written. Judged from the card's command, so a card stored before is served the same.
import { execFileSync } from "node:child_process";
import { closeSync, constants, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Approval, RememberScope, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { AgentApprovals, scopesOf, subjectOf } from "../src/agent/approvals/index.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { hostPathOf, hostPathRule, hostPathsIn, inSessionWorkspace } from "../src/agent/host-paths.ts";
import { PathWorker } from "../src/agent/path-worker.ts";
import { LayeredRules } from "../src/agent/rule-layers.ts";
import { portableNowOf, remember, rememberNow } from "../src/agent/remember.ts";
import { limitOf, REMEMBER_SCOPES, withScopes } from "../src/agent/remember-scopes.ts";
import { exactlyRememberable } from "../src/agent/remembered-file.ts";
import { rulePath } from "../src/agent/rule-path.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { AgentStore, type NewSession } from "../src/agent/store.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";

const ALL: readonly RememberScope[] = ["session", "projectLocal", "project"];
const LOCAL: readonly RememberScope[] = ["session", "projectLocal"];
const SESSION: readonly RememberScope[] = ["session"];

describe("host-paths", () => {
  test("a posix, Windows drive (both slashes) or UNC path of a file tool is host-absolute", () => {
    expect(hostPathOf("tool:Read(/data/notes.md)")).toBe("/data/notes.md");
    expect(hostPathOf("tool:Write(C:/Users/me/a.txt)")).toBe("C:/Users/me/a.txt");
    expect(hostPathOf("tool:Edit(c:\\Users\\me\\a.txt)")).toBe("c:\\Users\\me\\a.txt");
    expect(hostPathOf("tool:Read(//host/share/a.txt)")).toBe("//host/share/a.txt");
    expect(hostPathOf("tool:Read(\\\\host\\share\\a.txt)")).toBe("\\\\host\\share\\a.txt");
    expect(hostPathOf("tool:apply_patch(/p/x.rs)")).toBe("/p/x.rs");
  });
  test("a relative path, a glob, a bare tool, a fin command, a shell command or a drive-relative path is not", () => {
    for (const c of ["tool:Read(a.txt)", "tool:Read(./a/b)", "tool:Read(sub/a.key)", "tool:Read(/data/*.md)", "tool:Read(**/a)", "tool:Read", "checkpoint", "rpc:history.checkpoint", "tool:Bash(/usr/bin/ls)", "tool:shell(/bin/rm x)", "tool:Read(C:a.txt)", "tool:Read(~/a)", "tool:WebFetch(https://x.y/a)"]) {
      expect(hostPathOf(c), c).toBeUndefined();
    }
  });
  test("hostPathRule also takes a host-absolute pattern (the stored-rule flags); hostPathOf does not", () => {
    expect(hostPathRule("tool:Read(/home/u/*.key)")).toBe("/home/u/*.key");
    expect(hostPathRule("tool:Write(C:/Users/*/a.txt)")).toBe("C:/Users/*/a.txt");
    expect(hostPathRule("tool:Read(//host/share/**)")).toBe("//host/share/**");
    expect(hostPathRule("tool:Read(/data/notes.md)")).toBe("/data/notes.md");
    expect(hostPathOf("tool:Read(/home/u/*.key)")).toBeUndefined();
    for (const c of ["tool:Read(*/a.key)", "tool:Read(**/a.key)", "tool:Read(C*/a)", "tool:Read(sub/*.key)", "tool:Bash(/bin/*)", "tool:Read"]) expect(hostPathRule(c), c).toBeUndefined();
  });
  test("hostPathsIn: every slash-bearing token outside a non-file URL counts (#672 re-check B1)", () => {
    expect(hostPathsIn("cat /home/u/.ssh/id")).toEqual(["/home/u/.ssh/id"]);
    expect(hostPathsIn("file:///home/u/notes")).toEqual(["file:///home/u/notes"]);
    expect(hostPathsIn("FILE:///etc")).toEqual(["FILE:///etc"]);
    expect(hostPathsIn("read /home/u/proj/a.md and C:/x/y.txt")).toEqual(["/home/u/proj/a.md", "C:/x/y.txt"]);
    expect(hostPathsIn("open D:\\data\\a.txt")).toEqual(["D:\\data\\a.txt"]);
    // After any separator, and relative-looking ones too: a slash in a text card may be a host path.
    for (const t of ["path:/etc/x", "[/etc/x]", "{/etc}", "a;/etc/x", "a|/etc", "a&/etc", "a>/etc/x", "</etc/x", "*/home/u*", "@/etc/x", "-f/etc/x", "a:C:/x", "a/b/c"]) expect(hostPathsIn(t).length, t).toBeGreaterThan(0);
    // A non-file URL is no host path; neither is text without a slash.
    for (const t of ["rust atomics", "https://x.y/a/b", "see http://localhost/home/u now", "profile: x"]) expect(hostPathsIn(t), t).toEqual([]);
  });
  test("a path in a session's workspace holds `/workspace/<session>/` (or ends there), on either slash", () => {
    expect(inSessionWorkspace("/p/workspace/S1/a.txt", "S1")).toBe(true);
    expect(inSessionWorkspace("/p/workspace/S1", "S1")).toBe(true);
    expect(inSessionWorkspace("C:\\p\\workspace\\S1\\a.txt", "S1")).toBe(true);
    expect(inSessionWorkspace("/p/workspace/S12/a.txt", "S1")).toBe(false);
    expect(inSessionWorkspace("/p/workspace/S2/a.txt", "S1")).toBe(false);
    expect(inSessionWorkspace("/p/myworkspace/S1/a.txt", "S1")).toBe(false);
    expect(inSessionWorkspace("/p/workspace/S1/a.txt", "")).toBe(false);
  });
});

describe("scopesOf", () => {
  const offered = (command: string, more: Record<string, unknown> = {}, sessionId = "S1") => scopesOf({ subject: { command, ...more }, sessionId });
  test("a host-absolute path card offers session and projectLocal; in the session's workspace session alone", () => {
    for (const c of ["tool:Read(/data/notes.md)", "tool:Write(C:/Users/me/a.txt)", "tool:Read(//host/share/a.txt)"]) expect(offered(c), c).toEqual(LOCAL);
    expect(offered("tool:Read(/p/workspace/S1/a.txt)")).toEqual(SESSION);
    expect(offered("tool:Write(C:/p/workspace/S1/a.txt)")).toEqual(SESSION);
    // Another session's workspace is just a host path.
    expect(offered("tool:Read(/p/workspace/S2/a.txt)")).toEqual(LOCAL);
  });
  test("a shell text card offers session and projectLocal, whatever its text", () => {
    for (const c of ["tool:Bash(ls)", "tool:Bash(cat /p/workspace/S1/a.txt)", "tool:shell(ls -la)"]) expect(offered(c), c).toEqual(LOCAL);
  });
  test("a relative or fin-command card offers every scope; a glob or bare tool name none; a workspace card session; remember: false none", () => {
    for (const c of ["tool:Read(a.txt)", "checkpoint"]) expect(offered(c), c).toEqual(ALL);
    // A command no rule can hold exactly offers nothing (#756: what a card offers, remember accepts):
    // a bare tool name (every call of the tool), a glob, relative or host-absolute.
    for (const c of ["tool:WebFetch", "tool:Read(sub/*.md)", "tool:Read(/data/*.md)"]) expect(offered(c), c).toEqual([]);
    expect(offered("tool:workspace_read(./a.txt)", { workspace: "real" })).toEqual(SESSION);
    expect(offered("tool:Read(/data/a.txt)", { remember: false })).toEqual([]);
    expect(offered("tool:Bash(ls)", { remember: false })).toEqual([]);
  });
  test("a text card holding a host path offers session and projectLocal; in the session's workspace session alone", () => {
    for (const c of ["tool:mcp__x__run(cat /home/u/.ssh/id)", "tool:WebFetch(file:///home/u/notes)", "tool:Task(read /home/u/proj/a.md)", "tool:mcp__x__run(open C:/Users/me/a.txt)"]) expect(offered(c), c).toEqual(LOCAL);
    expect(offered("tool:Task(read /p/workspace/S1/a.md)")).toEqual(SESSION);
    // One token outside the workspace is enough.
    expect(offered("tool:Task(diff /p/workspace/S1/a.md /home/u/b.md)")).toEqual(LOCAL);
    for (const c of ["tool:WebSearch(rust atomics)", "tool:WebFetch(https://x.y/a/b)"]) expect(offered(c), c).toEqual(ALL);
    for (const c of ["tool:Task(summarise a/b.md)", "tool:mcp__x__run(path:/etc/x)", "tool:WebFetch(FILE:///etc)"]) expect(offered(c), c).toEqual(["session", "projectLocal"]);
    // A `;` is outside the rule charset: no rule can hold the command (#756).
    expect(offered("tool:mcp__x__run(a;/etc/x)")).toEqual([]);
  });
  test("a ${workspace} name (#687 P4): a CLI or built-in workspace card offers session and project, or project alone (portableOnly); never projectLocal", () => {
    const W = "tool:Read(${workspace}/a.txt)";
    expect(offered("tool:Read(/p/workspace/S1/a.txt)", { portable: W })).toEqual(["session", "project"]);
    // Linked elsewhere: still the session's workspace by its name.
    expect(offered("tool:Read(/elsewhere/S1/a.txt)", { portable: W })).toEqual(["session", "project"]);
    // A host path no rule can hold.
    expect(offered("tool:Read(/p~x/workspace/S1/a.txt)", { portable: W })).toEqual(["project"]);
    // A built-in card relative to the real workspace; the given spelling stays session-only.
    const B = "tool:workspace_read(${workspace}/a.txt)";
    expect(offered("tool:workspace_read(./a.txt)", { workspace: "real", portable: B })).toEqual(["session", "project"]);
    expect(offered("tool:workspace_read(./a.txt)", { workspace: "given", portable: B })).toEqual(SESSION);
    expect(offered("tool:workspace_read(./b.txt)", { workspace: "real", portable: B })).toEqual(SESSION);
    // A built-in card whose decided host path no rule can hold is marked so (#763): project alone, session refused portableOnly.
    expect(offered("tool:workspace_read(./a.txt)", { workspace: "real", portable: B, portableOnly: true })).toEqual(["project"]);
    expect(limitOf({ subject: { command: "tool:workspace_read(./a.txt)", workspace: "real", portable: B, portableOnly: true } })).toEqual({ scopes: ["project"], reason: "portableOnly" });
    // The marker narrows only a card that carries a portable name.
    expect(offered("tool:workspace_read(./a.txt)", { workspace: "real", portableOnly: true })).toEqual(SESSION);
    // Without its name, as before.
    expect(offered("tool:Read(/p/workspace/S1/a.txt)")).toEqual(SESSION);
  });
  test("a card written with its session lists what it offers (`subjectOf`)", () => {
    const base = { tag: "provider.request", payload: { file_path: "/p/workspace/S1/a.txt" }, rule: "harness.ask", layer: "local" as const };
    expect(subjectOf({ ...base, command: "tool:Read(/p/workspace/S1/a.txt)", sessionId: "S1" }).rememberScopes).toEqual(SESSION);
    expect(subjectOf({ ...base, command: "tool:Read(/p/workspace/S1/a.txt)" }).rememberScopes).toEqual(LOCAL);
    expect(subjectOf({ ...base, command: "tool:Read(a.txt)", sessionId: "S1" }).rememberScopes).toEqual(ALL);
  });
  test("a served card is given its scopes, or narrowed to them (`withScopes`); others are left alone", () => {
    expect(withScopes("provider", { command: "tool:Read(/d/a)" }, "S1")).toMatchObject({ rememberScopes: LOCAL });
    expect(withScopes("provider", { command: "tool:Read(/p/workspace/S1/a)", rememberScopes: ALL }, "S1")).toMatchObject({ rememberScopes: SESSION });
    const kept = { command: "tool:Read(a.txt)", rememberScopes: SESSION };
    expect(withScopes("provider", kept, "S1")).toBe(kept);
    expect(withScopes("budget", { kind: "money" }, "S1")).toEqual({ kind: "money" });
  });
});

describe("answers and remember over a real control.db", () => {
  let dir: string;
  let proj: string;
  let control: ControlStore;
  let store: AgentStore;
  let ruleStore: RuleStore;
  let approvals: AgentApprovals;
  const clock = manualClock(1_794_571_200_000);

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "remember-scopes-"));
    proj = join(dir, "proj");
    mkdirSync(proj);
    control = openControlStore(dir, { serverId: "sid", checkpoint: false });
    store = new AgentStore(control, dir, clock, systemIds(clock));
    ruleStore = new RuleStore(control.db);
    approvals = new AgentApprovals({ control, store, clock });
  });
  afterEach(async () => {
    await control.close();
    rmSync(dir, { recursive: true, force: true });
  });

  const newSession = (): NewSession => ({
    id: systemIds(clock).ulid(), projectId: "P1", harness: "codex", provider: "openai", model: "m", weights: "closed", role: "editor", mode: "draft",
    rootBranch: "agent/editor-1", base: { branch: "main", seq: 3 }, budget: {}, createdBy: { principal: { kind: "local", id: "local" } },
  });
  async function card(command: (s: Session) => string, stored?: Record<string, unknown>) {
    const s = await store.createSession(newSession());
    store.apply(s.id, { kind: "ready" });
    store.startRun(s.id, { trigger: "prompt", headAtStart: 3 });
    const subject = stored ?? subjectOf({ command: command(s), tag: "provider.request", payload: {}, rule: "harness.ask", layer: "local", sessionId: s.id });
    const id = store.openApproval({ sessionId: s.id, kind: "provider", subject: stored === undefined ? subject : { command: command(s), ...stored }, argsHash: "h", expiresAt: clock.now() + 60_000 }).approval.id;
    return store.approval(id)!;
  }
  const deps = () => ({ ruleStore, sessions: store, dirOf: () => proj, audit: { append: () => {} } as never, clock });
  const refusedAnswer = (a: Approval, scope: RememberScope) => Effect.runPromise(Effect.flip(approvals.answer(a.id, "allow", PEOPLE, scope)));

  test("a host-absolute path card refuses project (hostPath) before anything is written; session and projectLocal are written", async () => {
    const a = await card(() => "tool:Read(/data/notes.md)");
    expect(a.subject).toMatchObject({ rememberScopes: LOCAL });
    expect(await refusedAnswer(a, "project")).toMatchObject({ code: "INVALID_REQUEST", details: { field: "remember", reason: "hostPath", scope: "project" } });
    expect(store.approval(a.id)!.status).toBe("open");
    expect(() => remember(deps(), a, "allow", "project", PEOPLE)).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "hostPath" }) }));
    expect(existsSync(join(proj, "finisher.rules.json"))).toBe(false);
    expect(existsSync(join(proj, "finisher.remembered.json"))).toBe(false);
    for (const scope of LOCAL) expect(remember(deps(), a, "allow", scope, PEOPLE).rule).toMatchObject({ command: "tool:Read(/data/notes.md)", layer: "local" });
  });
  test("a Windows drive or UNC card refuses project too", async () => {
    for (const c of ["tool:Write(C:/Users/me/a.txt)", "tool:Read(//host/share/a.txt)"]) {
      const a = await card(() => c);
      expect(await refusedAnswer(a, "project"), c).toMatchObject({ details: { reason: "hostPath" } });
    }
  });
  test("a CLI card in the session's workspace offers session alone: projectLocal and project are refused hostPath", async () => {
    // Spelled as production spells a target (`rule-path.ts`: `/` on Windows, #756).
    const a = await card((s) => `tool:Read(${rulePath(join(proj, "workspace", s.id, "a.txt"), process.platform)})`);
    expect(a.subject).toMatchObject({ rememberScopes: SESSION });
    for (const scope of ["projectLocal", "project"] as const) {
      expect(await refusedAnswer(a, scope), scope).toMatchObject({ details: { field: "remember", reason: "hostPath", scope } });
      expect(() => remember(deps(), a, "allow", scope, PEOPLE), scope).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "hostPath" }) }));
    }
    expect(remember(deps(), a, "allow", "session", PEOPLE).rule).toMatchObject({ sessionId: a.sessionId });
  });
  test("remember accepts what a card offers and refuses the rest before writing anything (#756)", async () => {
    for (const command of ["tool:Read(/data/*.md)", "tool:WebFetch", "tool:Bash(type C:\\x\\a.txt)", "tool:mcp__x__run(a;/etc/x)", "tool:Read(/data/notes.md)"]) {
      const a = await card(() => command);
      const offered = (a.subject as { rememberScopes: RememberScope[] }).rememberScopes;
      for (const scope of ["session", "projectLocal", "project"] as const) {
        const before = ruleStore.all().length;
        if (offered.includes(scope)) {
          expect(remember(deps(), a, "allow", scope, PEOPLE).rule, `${command} ${scope}`).toMatchObject({ command });
          continue;
        }
        expect(() => remember(deps(), a, "allow", scope, PEOPLE), `${command} ${scope}`).toThrow(expect.objectContaining({ code: "INVALID_REQUEST" }));
        expect(ruleStore.all().length, `${command} ${scope}`).toBe(before);
        expect(existsSync(join(proj, "finisher.remembered.json")), `${command} ${scope}`).toBe(false);
      }
    }
  });
  test("a text card naming a host path refuses project (hostPath); projectLocal is written", async () => {
    const a = await card(() => "tool:mcp__x__run(cat /home/u/notes.md)");
    expect(a.subject).toMatchObject({ rememberScopes: LOCAL });
    expect(await refusedAnswer(a, "project")).toMatchObject({ details: { field: "remember", reason: "hostPath", scope: "project" } });
    expect(remember(deps(), a, "allow", "projectLocal", PEOPLE).rule).toMatchObject({ command: "tool:mcp__x__run(cat /home/u/notes.md)" });
  });
  test("a shell text card refuses project (shellCard); projectLocal is written", async () => {
    const a = await card(() => "tool:Bash(ls -la)");
    expect(a.subject).toMatchObject({ rememberScopes: LOCAL });
    expect(await refusedAnswer(a, "project")).toMatchObject({ details: { field: "remember", reason: "shellCard", scope: "project" } });
    expect(() => remember(deps(), a, "allow", "project", PEOPLE)).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "shellCard" }) }));
    expect(remember(deps(), a, "allow", "projectLocal", PEOPLE).rule).toMatchObject({ command: "tool:Bash(ls -la)" });
  });
  test.skipIf(process.platform === "win32")("a project remember whose remembered file does not answer saves nothing and refuses rememberedLate; the loop keeps turning (#530 re-check)", async () => {
    const a = await card(() => "tool:Read(a.txt)");
    // The project folder on a mount that does not answer (`support/path-worker-dead.ts`: any call under it blocks on a FIFO).
    const nas = mkdtempSync(join(tmpdir(), "remember-nas-"));
    const at = join(nas, "P");
    mkdirSync(at);
    const fifo = join(nas, "mount.fifo");
    execFileSync("mkfifo", [fifo]);
    const w = new PathWorker({ entry: new URL("./support/path-worker-dead.ts", import.meta.url), workerData: { dead: [at], fifo }, mounts: () => [at], startMs: 20_000 });
    let ticks = 0;
    const tick = setInterval(() => ticks++, 10);
    try {
      await expect(rememberNow({ ...deps(), dirOf: () => at, paths: w, fileMs: 400 }, a, "allow", "project", PEOPLE)).rejects.toMatchObject({ code: "INVALID_REQUEST", details: { field: "remember", reason: "rememberedLate" } });
      expect(ticks).toBeGreaterThan(400 / 10 / 4);
      // Nothing recorded, nothing written.
      expect(ruleStore.all()).toEqual([]);
      expect(existsSync(join(at, "finisher.remembered.json"))).toBe(false);
    } finally {
      clearInterval(tick);
      const end = Date.now() + 10_000;
      while (w.stuck > 0 && Date.now() < end) {
        try {
          closeSync(openSync(fifo, constants.O_WRONLY | constants.O_NONBLOCK));
        } catch {
          // No reader waits.
        }
        await new Promise((r) => setTimeout(r, 20));
      }
      w.close();
      rmSync(nas, { recursive: true, force: true });
    }
  });

  test("a remembered file changed between the answer's read and its write is not written over: nothing saved, the record taken back (#530 re-check)", async () => {
    const a = await card(() => "tool:Read(a.txt)");
    const looked = await portableNowOf(deps(), a, "project");
    writeFileSync(join(proj, "finisher.remembered.json"), JSON.stringify({ version: 1, rules: [] }));
    const r = remember(deps(), a, "allow", "project", PEOPLE, looked);
    await expect(r.write!()).rejects.toMatchObject({ details: { field: "remember", reason: "changed" } });
    expect(readFileSync(join(proj, "finisher.remembered.json"), "utf8")).toBe(JSON.stringify({ version: 1, rules: [] }));
    // The allow's record was stored before the write and is taken back with it.
    expect(ruleStore.fileOfRecord(store.get(a.sessionId)!.projectId, r.rule.id)).toBeUndefined();
  });

  test("a record whose write is in flight, or newer than a decision's read, is never pruned by that read (#530 re-check)", async () => {
    const a = await card(() => "tool:Read(a.txt)");
    const projectId = store.get(a.sessionId)!.projectId;
    const layered = new LayeredRules({ serverData: proj, store: ruleStore, roles: new Map(), dirOf: () => proj });
    ruleStore.trust(projectId, "none", "local:local", clock.now());
    // A decision's read taken before the remember.
    const before = await layered.prefetch({ projectIds: [projectId] });
    const r = remember(deps(), a, "allow", "project", PEOPLE, await portableNowOf(deps(), a, "project"));
    const pending = r.write!();
    // A read now, while the write job runs (a decision, `agent.session.get`), keeps the record.
    layered.project(projectId);
    await pending;
    expect(readFileSync(join(proj, "finisher.remembered.json"), "utf8")).toContain(r.rule.id);
    expect(ruleStore.fileOfRecord(projectId, r.rule.id)).toBe("remembered");
    // So does the older decision's read whose layers run after the write.
    layered.project(projectId, before);
    expect(ruleStore.fileOfRecord(projectId, r.rule.id)).toBe("remembered");
    // A read after the write judges it, and holds it.
    layered.project(projectId, await layered.prefetch({ projectIds: [projectId] }));
    expect(ruleStore.fileOfRecord(projectId, r.rule.id)).toBe("remembered");
  });

  test("two answers remembering into one file at once: the second never writes over the first's line (#530 re-check)", async () => {
    const [a, b] = [await card(() => "tool:Read(a.txt)"), await card(() => "tool:Read(b.txt)")];
    const ra = remember(deps(), a, "allow", "project", PEOPLE, await portableNowOf(deps(), a, "project"));
    const rb = remember(deps(), b, "allow", "project", PEOPLE, await portableNowOf(deps(), b, "project"));
    const [wa, wb] = await Promise.allSettled([ra.write!(), rb.write!()]);
    expect(wa.status).toBe("fulfilled");
    expect(wb).toMatchObject({ status: "rejected", reason: { details: { reason: "changed" } } });
    expect(readFileSync(join(proj, "finisher.remembered.json"), "utf8")).toContain(ra.rule.id);
  });

  test("a relative card still offers and writes project", async () => {
    const a = await card(() => "tool:Read(a.txt)");
    expect(a.subject).toMatchObject({ rememberScopes: ALL });
    expect((await rememberNow(deps(), a, "allow", "project", PEOPLE)).rule).toMatchObject({ command: "tool:Read(a.txt)", layer: "project" });
    // In the project's remembered file (#678), never the shared rules file.
    expect(existsSync(join(proj, "finisher.remembered.json"))).toBe(true);
    expect(existsSync(join(proj, "finisher.rules.json"))).toBe(false);
  });
  test("a card stored before (no rememberScopes, or every scope) is served and refused by its command", async () => {
    const none = await card(() => "tool:Read(/data/a.txt)", {});
    expect(none.subject).toMatchObject({ rememberScopes: LOCAL });
    expect(store.approvals(none.sessionId).map((x) => (x.subject as { rememberScopes?: unknown }).rememberScopes)).toEqual([LOCAL]);
    expect(await refusedAnswer(none, "project")).toMatchObject({ details: { reason: "hostPath" } });
    const old = await card((s) => `tool:Read(/p/workspace/${s.id}/a.txt)`, { rememberScopes: ALL });
    expect(old.subject).toMatchObject({ rememberScopes: SESSION });
    expect(await refusedAnswer(old, "projectLocal")).toMatchObject({ details: { reason: "hostPath" } });
  });
  test("a workspace.gc card offers no remember scope, written now or stored before (#668): a remembered allow would lift the grant of one list", async () => {
    const gc = subjectOf({ command: "workspace.gc", tag: "workspace.gc", payload: { projectId: "P1", list: { hash: "sha256:x", count: 1, bytes: 1, paths: ["a"] } }, rule: "default.workspace-gc", layer: "role" });
    expect(gc).toMatchObject({ remember: false, rememberScopes: [] });
    for (const stored of [gc, { rpc: "workspace.gc", rule: "default.workspace-gc", rememberScopes: ALL }]) {
      const a = await card(() => "workspace.gc", stored as Record<string, unknown>);
      expect(scopesOf(a)).toEqual([]);
      expect(a.subject).toMatchObject({ rememberScopes: [] });
      for (const scope of ALL) {
        expect(await refusedAnswer(a, scope), scope).toMatchObject({ code: "INVALID_REQUEST", message: expect.stringContaining("the one list it shows"), details: { field: "remember", reason: "notRememberable" } });
        expect(() => remember(deps(), a, "allow", scope, PEOPLE), scope).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "notRememberable" }) }));
      }
    }
    expect(existsSync(join(proj, "finisher.remembered.json"))).toBe(false);
    expect(ruleStore.all()).toEqual([]);
  });
});

describe("what a card offers, `remember` accepts (#756)", () => {
  const P = "${project}";
  const commands = ["tool:Read(C:\\p\\a.txt)", "tool:Read(C:/p/a.txt)", "tool:Read(/p/a.txt)", "tool:Read(/data/é.txt)", "tool:Bash(type C:\\x)", "tool:mcp__x__run(a|b)", "tool:Read(/p/*.txt)"];
  const subjects = (command: string) => [{ command }, { command, portable: `tool:Read(${P}/a.txt)` }];
  test("invariant: every scope offered holds an exact rule, or `project` a portable name; a command no rule can hold offers nothing else", () => {
    for (const command of commands) {
      for (const subject of subjects(command)) {
        for (const sessionId of [undefined, "01SESSION000000000000000000"]) {
          const { scopes, reason } = limitOf({ subject, ...(sessionId === undefined ? {} : { sessionId }) });
          const what = JSON.stringify({ command, subject, sessionId });
          if (exactlyRememberable(command)) continue;
          // `project` only with a portable name of a host path; never `session` or `projectLocal`.
          expect(scopes.filter((s) => s !== "project"), what).toEqual([]);
          expect(reason, what).toBe(scopes.length === 0 ? "notExact" : "portableOnly");
        }
      }
    }
    expect(limitOf({ subject: { command: "tool:Read(C:/p/a.txt)" } }).scopes.length).toBeGreaterThan(0);
  });
  test("a shell command holding a backslash offers nothing, its text unchanged", () => {
    const subject = { command: "tool:Bash(type C:\\x\\a.txt)" };
    expect(limitOf({ subject })).toEqual({ scopes: [], reason: "notExact" });
    expect(subject.command).toBe("tool:Bash(type C:\\x\\a.txt)");
  });
  test("a stored card with a backslash command and every scope listed is served with none", () => {
    const served = withScopes("provider", { command: "tool:Read(C:\\p\\a.txt)", rememberScopes: [...REMEMBER_SCOPES] }, "01SESSION000000000000000000") as { rememberScopes: unknown };
    expect(served.rememberScopes).toEqual([]);
  });
  test("rulePath: `/` on Windows only; a POSIX name holding a backslash is never rewritten", () => {
    expect(rulePath("C:\\data\\x", "win32")).toBe("C:/data/x");
    expect(rulePath("/data/a\\b", "linux")).toBe("/data/a\\b");
    expect(rulePath("/data/a\\b", "darwin")).toBe("/data/a\\b");
  });
});
