// The middleware chain (plan 5A Task 5) in-process: fake handlers that record what reaches
// them, a fake project registry, principals bound by hand.
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { defaultScopes, type FinError, HUMAN_ONLY, type Principal, type Probe, type Scope, SCOPES, TARGET_RPCS, WRITE_RPCS } from "@finisher/contracts";
import { probe } from "@finisher/fin-node";
import { type FinRpcTag, mayCall, PrincipalKind, RPC_SCOPES, type RuleFacts, ruleOf } from "@finisher/contracts";
import { Effect, Exit, Fiber, Stream } from "effect";
import { Rpc } from "effect/rpc";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { unauthenticated } from "../src/auth/handshake.ts";
import { authorize, checkScopes, ticketRefused } from "../src/chain/authorize.ts";
import { type ChainDeps, chainOf, DETACHED_RPCS, type PolicyRule, withChain, writeGuardOf } from "../src/chain/chain.ts";
import { confirmationRequired, issueChallenge } from "../src/auth/challenges.ts";
import { approvalRequired, branchNotAllowed, consentUiOnly, humanOnlyFixes, pathNotAllowed, scopeDenied } from "../src/chain/fixes.ts";
import { canonicalPath, type ChainProjects, PROJECT_FILE_MAX, projectIdIn } from "../src/chain/resolve.ts";
import { ConnectionRegistry, Connections, type Transport } from "../src/connections.ts";
import { probeFor } from "../src/probe.ts";
import type { Audit, AuditInput } from "../src/control/audit.ts";
import { ANONYMOUS, CONSOLE, LOCAL } from "../src/principal.ts";
import { SAMPLE_PAYLOADS } from "./support/payloads.ts";

const A = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const B = "01bbbbbbbbbbbbbbbbbbbbbbbb";
const MINT: Scope[] = ["server.read", "project.read", "project.write", "review.write", "jobs.read", "jobs.submit", "library.read", "library.scan", "diagnostics.read", "diagnostics.record"];
const agent = (more: Partial<Principal> = {}): Principal => ({ kind: "agent", id: "01agent000000000000000000a", scopes: MINT, projects: [A], branches: "*", human: false, ...more });
const mcp = (): Principal => ({ ...agent(), kind: "mcp", id: "01mcp00000000000000000000a" });

let tmp: string;
let dirA: string;
/** Whether file symlinks can be made here (not on non-elevated Windows without Developer Mode). */
let fileLinks = true;
let dirB: string;
let open: Set<string> = new Set();
const BRANCHES: Record<string, string> = { main: "main", feature: "br3", "feature#br3": "br3", br3: "br3", mine: "br5", br5: "br5" };

const projects: ChainProjects = {
  isOpen: (id) => open.has(id),
  dirOf: (id) => (id === A ? dirA : id === B ? dirB : undefined),
  resolveBranch: (_p, ref) => {
    const id = BRANCHES[ref];
    return id === undefined ? Effect.fail({ code: "BRANCH_NOT_FOUND", message: ref, details: {} } as unknown as FinError) : Effect.succeed(id);
  },
  branches: () =>
    Effect.succeed([
      { id: "main", author: "user" },
      { id: "br3", author: "agent:someone-else" },
      { id: "br5", author: "agent:01agent000000000000000000a" },
    ]),
};

interface Seen {
  tag: string;
  payload: unknown;
  options: Record<string, unknown>;
}

/** Every review item is project A's, from `other` into the agent's own branch `mine` (5E); `main` is protected. */
const reviews = { item: () => ({ projectId: A, source: "other", target: "mine" }), protectedBranches: () => ["main"] };

/** A chain over recording handlers; `principal` is bound to client 1. */
function harness(principal: Principal, more: Partial<ChainDeps> = {}, real: Record<string, unknown> = {}, transport: Transport = "socket") {
  const seen: Seen[] = [];
  const audited: AuditInput[] = [];
  const connections = new Connections(transport, () => "/sd/run/fin.sock");
  connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
  connections.get(1)!.principal = principal;
  const unary = (tag: string, answer: (p: Record<string, unknown>) => unknown = () => ({ ok: true })) => (payload: unknown, options: Record<string, unknown>) =>
    Effect.sync(() => {
      seen.push({ tag, payload, options });
      return answer(payload as Record<string, unknown>);
    });
  const handlers: Record<string, unknown> = {
    "project.create": unary("project.create"),
    "project.open": unary("project.open", (p) => ({ projectId: String(p.dir).endsWith("b") ? B : A, rev: 0 })),
    "project.takeover": unary("project.takeover"),
    "asset.probe": unary("asset.probe"),
    "media.look": unary("media.look"),
    "media.render": unary("media.render"),
    "tx.commit": unary("tx.commit"),
    "branch.create": unary("branch.create"),
    "fonts.status": unary("fonts.status"),
    "server.hello": unary("server.hello"),
    "ops.subscribe": (payload: unknown, options: Record<string, unknown>) => {
      seen.push({ tag: "ops.subscribe", payload, options });
      return Stream.make(1, 2);
    },
  };
  // Every writing RPC, and a read by id, record what reaches them too.
  for (const t of [...WRITE_RPCS, ...TARGET_RPCS, "snapshot.get", "diagnostics.consent", "diagnostics.purge", "diagnostics.project", "diagnostics.export", "agent.approval.answer", "agent.session.delete", "agent.session.start", "agent.session.prompt", "agent.session.resume", "agent.session.list", "agent.self", "agent.self.try"]) handlers[t] ??= unary(t);
  Object.assign(handlers, real);
  const audit = { append: (e: AuditInput) => audited.push(e) } as unknown as Audit;
  const chained = withChain(handlers, { connections, projects, audit, reviews, ...more }) as unknown as Record<string, (p: unknown, o: unknown) => unknown>;
  const call = (tag: string, payload: unknown) =>
    Effect.runPromiseExit(chained[tag]!(payload, { client: { id: 1 }, headers: {} }) as Effect.Effect<unknown, FinError>);
  const stream = (tag: string, payload: unknown) =>
    Effect.runPromiseExit(Stream.runCollect(chained[tag]!(payload, { client: { id: 1 }, headers: {} }) as Stream.Stream<unknown, FinError>));
  /** A fresh `console.challenge` code of client 1. */
  const challenge = () => issueChallenge(connections.get(1)!).code;
  return { seen, audited, call, stream, challenge, connections };
}

const code = (exit: Exit.Exit<unknown, FinError>): string | undefined =>
  Exit.isSuccess(exit) ? undefined : (Exit.findErrorOption(exit) as { value?: FinError }).value?.code;
const error = (exit: Exit.Exit<unknown, FinError>): FinError => (Exit.findErrorOption(exit) as { value: FinError }).value;
const commit = (branch: string) => ({ projectId: A, tx: { txId: "t1", branch, author: "a", ops: [] } });

beforeAll(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-chain-")));
  dirA = join(tmp, "a");
  dirB = join(tmp, "b");
  for (const [d, id] of [[dirA, A], [dirB, B]] as const) {
    mkdirSync(join(d, "workspace"), { recursive: true });
    writeFileSync(join(d, "finisher.project.json"), JSON.stringify({ id, name: "n", schemaVersion: 1 }));
  }
  writeFileSync(join(dirA, "clip.png"), "x");
  writeFileSync(join(tmp, "outside.png"), "x");
  try {
    symlinkSync(join(tmp, "outside.png"), join(dirA, "workspace", "sneaky.png"));
  } catch (e) {
    // A file symlink on Windows needs SeCreateSymbolicLinkPrivilege (elevation or Developer
    // Mode); a non-elevated run skips the cases that need one.
    if (!WIN || (e as NodeJS.ErrnoException).code !== "EPERM") throw e;
    fileLinks = false;
    console.warn("chain.test: cannot create file symlinks here (non-elevated Windows); skipping the symlinked-file cases");
  }
});

afterAll(() => rmSync(tmp, { recursive: true, force: true }));

describe("the chain", () => {
  test("streams_pass_the_chain", async () => {
    const anon = harness(ANONYMOUS);
    expect(code(await anon.stream("ops.subscribe", { projectId: A, branch: "main", fromRev: 0 }))).toBe("UNAUTHENTICATED");
    const reader = harness(agent({ scopes: ["server.read"] }));
    expect(code(await reader.stream("ops.subscribe", { projectId: A, branch: "main", fromRev: 0 }))).toBe("SCOPE_DENIED");
    expect([...anon.seen, ...reader.seen]).toEqual([]);
    const ok = harness(LOCAL);
    const items = await ok.stream("ops.subscribe", { projectId: A, branch: "main", fromRev: 0 });
    expect(Exit.isSuccess(items)).toBe(true);
    expect(chainOf(ok.seen[0]!.options)?.principal.kind).toBe("local");
  });

  test("human_only_matrix", async () => {
    const kinds: Principal[] = [ANONYMOUS, LOCAL, agent({ scopes: SCOPES.filter((s) => !HUMAN_ONLY.has(s)) }), mcp(), CONSOLE];
    // Every human-only scope: only a human principal passes, whatever else it holds.
    for (const scope of HUMAN_ONLY) {
      for (const p of kinds) {
        const refused = checkScopes("test.rpc", [scope], { ...p, scopes: [...SCOPES] });
        expect(refused?.code, `${scope} × ${p.kind}`).toBe(p.human ? undefined : "HUMAN_ONLY");
      }
    }
    // Every escalation, through the chain.
    open = new Set([A]);
    const escalations: Array<[string, Record<string, unknown>]> = [
      ["project.takeover", { projectId: A, confirm: true }],
      ["project.open", { dir: dirA, relocate: true }],
      // 5A Task 7: the diagnostics operations a person keeps.
      ["diagnostics.consent", { purpose: "diagnostics", value: "off" }],
      ["diagnostics.consent", { purpose: "training", value: "unset" }],
      ["diagnostics.purge", { selector: "all" }],
      ["diagnostics.project", { projectId: A, collect: "default" }],
      ["diagnostics.export", { content: true }],
      // 7A Task 2: answering an approval is a person's, deleting a session the owner's.
      ["agent.approval.answer", { id: "01dddddddddddddddddddddddd", decision: "allow" }],
      ["agent.session.delete", { sessionId: "01eeeeeeeeeeeeeeeeeeeeeeee" }],
    ];
    for (const [tag, payload] of escalations) {
      for (const p of kinds) {
        const h = harness(p);
        // The console types its connection's code back (Decision 30).
        const got = code(await h.call(tag, p.kind === "console" ? { ...payload, challenge: h.challenge() } : payload));
        // 7B Task 6: a delete is people's kinds only, so an agent or MCP client is refused by kind first.
        const byKind = tag === "agent.session.delete" && (p.kind === "agent" || p.kind === "mcp");
        const want = p.kind === "console" ? undefined : p.kind === "anonymous" ? "UNAUTHENTICATED" : byKind ? "SCOPE_DENIED" : "HUMAN_ONLY";
        expect(got, `${tag} × ${p.kind}`).toBe(want);
        expect(h.seen.length, `${tag} × ${p.kind}`).toBe(want === undefined ? 1 : 0);
      }
    }
    // Without the escalation, local may.
    expect(code(await harness(LOCAL).call("project.takeover", { projectId: A, confirm: false }))).toBeUndefined();
    expect(code(await harness(LOCAL).call("diagnostics.project", { projectId: A, collect: "never" }))).toBeUndefined();
    expect(code(await harness(LOCAL).call("diagnostics.export", {}))).toBeUndefined();
  });

  test("agent_self_is_for_agent_credentials_only (7A Task 2)", async () => {
    const SELF = [
      ["agent.self", {}],
      ["agent.self.try", { action: "record", branch: "mine" }],
    ] as const;
    const session = agent({ scopes: [...MINT] });
    for (const [tag, payload] of SELF) {
      // Every other kind is refused whatever it holds: `local` and the console hold both scopes.
      for (const p of [LOCAL, CONSOLE, mcp()]) {
        const h = harness(p);
        const refused = error(await h.call(tag, payload));
        expect(refused, `${tag} × ${p.kind}`).toMatchObject({ code: "SCOPE_DENIED", details: { reason: "principalKind", principal: p.kind } });
        expect(h.seen, `${tag} × ${p.kind}`).toEqual([]);
        expect(h.audited.at(-1), `${tag} × ${p.kind}`).toMatchObject({ kind: "auth.denied", code: "SCOPE_DENIED", details: { rpc: tag, rule: "scopes", reason: "principalKind" } });
      }
      const ok = harness(session);
      expect(code(await ok.call(tag, payload)), tag).toBeUndefined();
      expect(ok.seen.map((x) => x.tag)).toEqual([tag]);
      // The scope is still required of the agent.
      const bare = harness(agent({ scopes: ["server.read"] }));
      expect(error(await bare.call(tag, payload)), tag).toMatchObject({ code: "SCOPE_DENIED" });
      expect(code(await harness(ANONYMOUS).call(tag, payload)), tag).toBe("UNAUTHENTICATED");
    }
  });

  test("agent_sessions_are_driven_by_people_in_7A (7A Task 2), and by parent sessions in 7B (Task 6)", async () => {
    open = new Set([A]);
    const drive = { projectId: A };
    // An agent credential never deletes a session, even one minted with `agent.run`; 7B lets it
    // start and drive (the hooks keep it to a session's own children, `agent-subagents.test.ts`).
    // Resume passes the kind gate since the 7B Decision 16 amendment (2026-11-13): only a child
    // its own interrupt stopped (`agent-child-resume.test.ts` holds the rule).
    const parent = harness(agent({ scopes: [...MINT, "agent.run", "agent.read", "agent.admin"] }));
    expect(error(await parent.call("agent.session.delete", { sessionId: "s" }))).toMatchObject({ code: "SCOPE_DENIED", details: { reason: "principalKind" } });
    expect(parent.seen).toEqual([]);
    expect(error(await parent.call("agent.session.resume", { sessionId: "s" }))?.details).not.toMatchObject({ reason: "principalKind" });
    expect(error(await harness(mcp()).call("agent.session.start", drive))).toMatchObject({ code: "SCOPE_DENIED", details: { reason: "principalKind" } });
    // `fin` (local) and the console do; a mode other than plan also needs project.write.
    expect(code(await harness(LOCAL).call("agent.session.start", drive))).toBeUndefined();
    expect(code(await harness(CONSOLE).call("agent.session.start", { ...drive, mode: "plan" }))).toBeUndefined();
    const device: Principal = { kind: "device", id: "d1", scopes: ["agent.run", "project.read"], projects: "*", branches: "*", human: true };
    expect(error(await harness(device).call("agent.session.start", drive))).toMatchObject({ code: "SCOPE_DENIED", details: { scopes: ["project.write"] } });
    expect(code(await harness(device).call("agent.session.start", { ...drive, mode: "plan" }))).toBeUndefined();
    // Reading sessions is open to any kind that holds `agent.read`, within its projects' reach.
    const reader = agent({ scopes: ["agent.read"] });
    expect(code(await harness(reader).call("agent.session.list", {}))).toBeUndefined();
    expect(code(await harness(reader).call("agent.session.list", { projectId: A }))).toBeUndefined();
    expect(code(await harness(reader).call("agent.session.list", { projectId: B }))).toBe("PROJECT_NOT_FOUND");
    expect(code(await harness(agent({ scopes: MINT })).call("agent.session.list", {}))).toBe("SCOPE_DENIED");
  });

  test("a rule predicate's refusal keeps its body: one rule of each RuleWho (arch D53, #309)", async () => {
    open = new Set([A]);
    const device: Principal = { kind: "device", id: "d1", scopes: SCOPES, projects: "*", branches: "*", human: true };
    const driver = "Agent sessions are started and driven by a person, from the Finisher app or the console.";
    const own = "This call is for a running agent session's own credential only.";
    const CASES = [
      // sessionDrivers
      { tag: "agent.session.delete", payload: { sessionId: "s" }, p: agent({ scopes: [...MINT, "agent.admin"] }), allowed: ["local", "console", "device"], fix: driver },
      // childDrivers
      { tag: "agent.session.prompt", payload: { sessionId: "s", text: "go" }, p: mcp(), allowed: ["local", "console", "device", "agent"], fix: own },
      // sessionOwn
      { tag: "agent.self", payload: {}, p: LOCAL, allowed: ["agent"], fix: own },
      // people
      { tag: "agent.rules.remove", payload: { id: "01eeeeeeeeeeeeeeeeeeeeeeee" }, p: LOCAL, allowed: ["console", "device"], fix: driver },
      // consoleOnly
      { tag: "agent.account.confirm", payload: { harness: "claudeCode" }, p: device, allowed: ["console"], fix: driver },
    ] as const;
    for (const c of CASES) {
      let reached = false;
      const h = harness(c.p, {}, { [c.tag]: () => Effect.sync(() => (reached = true)) });
      const e = error(await h.call(c.tag, c.payload));
      expect({ code: e.code, message: e.message, details: e.details, fix: e.fix }, c.tag).toEqual({
        code: "SCOPE_DENIED",
        message: `${c.tag} is not available to a ${c.p.kind} principal`,
        details: { tag: c.tag, scopes: [], principal: c.p.kind, allowed: c.allowed, reason: "principalKind" },
        fix: c.fix,
      });
      expect(reached, c.tag).toBe(false);
    }
  });

  test("all_listed_scopes_are_required", async () => {
    open = new Set();
    // Loading a project needs project.read and project.write: holding one is not enough.
    const h = harness(agent({ scopes: ["project.write"] }));
    const refused = error(await h.call("project.open", { dir: dirA }));
    expect(refused).toMatchObject({ code: "SCOPE_DENIED", details: { scopes: ["project.read"] } });
  });

  test("open_needs_write_unless_attached", async () => {
    const reader = agent({ scopes: ["project.read"] });
    open = new Set([A]);
    expect(code(await harness(reader).call("project.open", { dir: dirA }))).toBeUndefined();
    open = new Set();
    expect(error(await harness(reader).call("project.open", { dir: dirA }))).toMatchObject({ code: "SCOPE_DENIED", details: { scopes: ["project.write"] } });
  });

  test("create_and_open_reach_by_directory", async () => {
    open = new Set([A, B]);
    const h = harness(agent({ scopes: [...MINT, "project.create"] }));
    // Another's project and no project at all answer the same, without an id (review of Task 6, 5).
    const theirs = error(await h.call("project.open", { dir: dirB }));
    const none = error(await h.call("project.open", { dir: join(tmp, "no-project-here") }));
    expect(theirs.code).toBe("PROJECT_NOT_FOUND");
    expect([theirs.message, theirs.details, theirs.fix]).toEqual([none.message, none.details, none.fix]);
    expect(JSON.stringify(theirs)).not.toContain(B);
    expect(code(await h.call("project.create", { dir: join(tmp, "new"), name: "N", rate: "30" }))).toBe("PATH_NOT_ALLOWED");
    expect(code(await h.call("project.create", { dir: join(dirA, "workspace", "new"), name: "N", rate: "30" }))).toBeUndefined();
    expect(h.seen.map((s) => s.tag)).toEqual(["project.create"]);
    // Unrestricted principals reach every folder.
    expect(code(await harness(LOCAL).call("project.open", { dir: dirB }))).toBeUndefined();
  });

  test("probe_outside_project_is_path_not_allowed", async () => {
    open = new Set([A]);
    const h = harness(agent());
    expect(code(await h.call("asset.probe", { path: join(dirA, "clip.png") }))).toBeUndefined();
    // A file that does not exist yet is its nearest existing folder's real path plus the rest.
    expect(code(await h.call("asset.probe", { path: join(dirA, "workspace", "later.png") }))).toBeUndefined();
    expect(code(await h.call("asset.probe", { path: join(tmp, "outside.png") }))).toBe("PATH_NOT_ALLOWED");
    // A symlink inside the project is followed: its target is outside.
    if (fileLinks) expect(code(await h.call("asset.probe", { path: join(dirA, "workspace", "sneaky.png") }))).toBe("PATH_NOT_ALLOWED");
    expect(code(await h.call("asset.probe", { path: "relative.png" }))).toBe("INVALID_PATH");
    // The handler gets the canonical path.
    expect(h.seen[0]!.payload).toMatchObject({ path: join(dirA, "clip.png") });
    expect(code(await harness(LOCAL).call("asset.probe", { path: join(tmp, "outside.png") }))).toBeUndefined();
  });

  // Readiness audit CTRL-9: a commit's `asset.add` paths are reached as a probe's path is, so a
  // principal with roots cannot record a file outside them (a plugin command commits through
  // this same `tx.commit`).
  test("commit_asset_add_outside_roots_is_path_not_allowed", async () => {
    open = new Set([A]);
    // Arch D40: a relative path below the project folder; an absolute one as schema 8's string (the chain resolves both).
    const add = (path: string) => ({ op: "asset.add", id: "$a", kind: "image", location: { root: { kind: isAbsolute(path) ? "legacy" : "project" }, path }, fingerprint: "fp1:x", image: { width: 1, height: 1 } });
    const tx = (...ops: object[]) => ({ projectId: A, tx: { txId: "t1", branch: "mine", author: "a", ops } });
    const h = harness(agent());
    expect(error(await h.call("tx.commit", tx(add(join(tmp, "outside.png")))))).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { path: join(tmp, "outside.png") } });
    // One op outside is enough, wherever it is in the tx; `..` and a link out are followed.
    expect(code(await h.call("tx.commit", tx({ op: "track.add", kind: "video" }, add(join(dirA, "clip.png")), add("/etc/passwd"))))).toBe("PATH_NOT_ALLOWED");
    expect(code(await h.call("tx.commit", tx(add("../outside.png"))))).toBe("PATH_NOT_ALLOWED");
    if (fileLinks) expect(code(await h.call("tx.commit", tx(add("workspace/sneaky.png"))))).toBe("PATH_NOT_ALLOWED");
    expect(h.seen).toEqual([]);
    // Inside the project, absolute or relative to its folder: committed, with the paths as sent.
    expect(code(await h.call("tx.commit", tx(add(join(dirA, "clip.png")), add("clip.png"), add("workspace/later.png"))))).toBeUndefined();
    expect((h.seen[0]!.payload as { tx: { ops: Array<{ location: { path: string } }> } }).tx.ops.map((o) => o.location.path)).toEqual([join(dirA, "clip.png"), "clip.png", "workspace/later.png"]);
    // Another project of the principal's is not this commit's folder.
    expect(code(await harness(agent({ projects: [A, B] })).call("tx.commit", tx(add(join(dirB, "workspace", "x.png")))))).toBe("PATH_NOT_ALLOWED");
    // Unrestricted principals add files from where they are.
    expect(code(await harness(LOCAL).call("tx.commit", tx(add(join(tmp, "outside.png")))))).toBeUndefined();
  });

  test("media_look_needs_jobs_submit_and_keeps_out_inside_the_project (6A Task 13)", async () => {
    open = new Set([A, B]);
    const look = (more: object = {}) => ({ projectId: A, at: ["0"], ...more });
    const h = harness(agent());
    expect(code(await h.call("media.look", look()))).toBeUndefined();
    expect(code(await h.call("media.look", look({ out: join(dirA, "shots") })))).toBeUndefined();
    // The handler gets the canonical folder, as a probe's path.
    expect(h.seen.at(-1)!.payload).toMatchObject({ out: join(dirA, "shots") });
    expect(code(await h.call("media.look", look({ out: join(tmp, "elsewhere-look") })))).toBe("PATH_NOT_ALLOWED");
    expect(code(await h.call("media.look", look({ out: "relative" })))).toBe("INVALID_PATH");
    // A project of the principal's, but another one's folder: only this project's folder counts.
    const both = harness(agent({ projects: [A, B] }));
    expect(code(await both.call("media.look", look({ out: join(dirB, "shots") })))).toBe("PATH_NOT_ALLOWED");
    expect(code(await both.call("media.look", look({ projectId: B, out: join(dirB, "shots") })))).toBeUndefined();
    // A symlink inside the project that leads out is followed.
    if (!WIN) {
      symlinkSync(tmp, join(dirA, "workspace", "looklink"));
      expect(code(await h.call("media.look", look({ out: join(dirA, "workspace", "looklink", "x") })))).toBe("PATH_NOT_ALLOWED");
    }
    // Review M1: naming a folder takes `project.write`; a read-only token gets the default place.
    const readOnly = harness(agent({ scopes: MINT.filter((s) => s !== "project.write") }));
    expect(code(await readOnly.call("media.look", look()))).toBeUndefined();
    expect(code(await readOnly.call("media.look", look({ out: join(dirA, "shots") })))).toBe("SCOPE_DENIED");
    // Scopes: both `project.read` and `jobs.submit`; a project outside the reach.
    expect(code(await harness(agent({ scopes: MINT.filter((s) => s !== "jobs.submit") })).call("media.look", look()))).toBe("SCOPE_DENIED");
    expect(code(await harness(agent({ scopes: MINT.filter((s) => s !== "project.read") })).call("media.look", look()))).toBe("SCOPE_DENIED");
    expect(code(await harness(agent()).call("media.look", look({ projectId: B })))).toBe("PROJECT_NOT_FOUND");
    expect(code(await harness(LOCAL).call("media.look", look({ out: join(tmp, "anywhere") })))).toBeUndefined();
  });

  test("media_render_out_is_a_file_inside_the_project_for_an_agent (6E Task 14)", async () => {
    open = new Set([A, B]);
    const render = (more: object = {}) => ({ projectId: A, dryRun: true, ...more });
    const h = harness(agent());
    expect(code(await h.call("media.render", render()))).toBeUndefined();
    // Relative to the project's folder, or absolute inside it; passed on as sent.
    expect(code(await h.call("media.render", render({ out: "cuts/final.mp4" })))).toBeUndefined();
    expect(h.seen.at(-1)!.payload).toMatchObject({ out: "cuts/final.mp4" });
    expect(code(await h.call("media.render", render({ out: join(dirA, "cuts", "final.mp4") })))).toBeUndefined();
    expect(code(await h.call("media.render", render({ out: "../escape.mp4" })))).toBe("PATH_NOT_ALLOWED");
    expect(code(await h.call("media.render", render({ out: join(tmp, "elsewhere.mp4") })))).toBe("PATH_NOT_ALLOWED");
    const both = harness(agent({ projects: [A, B] }));
    expect(code(await both.call("media.render", render({ out: join(dirB, "x.mp4") })))).toBe("PATH_NOT_ALLOWED");
    if (!WIN) {
      symlinkSync(tmp, join(dirA, "workspace", "renderlink"));
      expect(code(await h.call("media.render", render({ out: join(dirA, "workspace", "renderlink", "x.mp4") })))).toBe("PATH_NOT_ALLOWED");
      // A dangling link counts as its target (review addendum): the writer would follow it.
      symlinkSync(join(tmp, "outside", "missing"), join(dirA, "workspace", "dangling"));
      expect(code(await h.call("media.render", render({ out: "workspace/dangling/final.mp4" })))).toBe("PATH_NOT_ALLOWED");
      expect(code(await h.call("media.render", render({ out: join(dirA, "workspace", "dangling", "final.mp4") })))).toBe("PATH_NOT_ALLOWED");
      // One that dangles inside the project stays inside.
      symlinkSync(join(dirA, "workspace", "later"), join(dirA, "workspace", "soon"));
      expect(code(await h.call("media.render", render({ out: "workspace/soon/final.mp4" })))).toBeUndefined();
    }
    // Naming `out` takes `project.write`; a person may export anywhere.
    const readOnly = harness(agent({ scopes: MINT.filter((s) => s !== "project.write") }));
    expect(code(await readOnly.call("media.render", render()))).toBeUndefined();
    expect(code(await readOnly.call("media.render", render({ out: "cuts/final.mp4" })))).toBe("SCOPE_DENIED");
    expect(code(await harness(LOCAL).call("media.render", render({ out: join(tmp, "anywhere.mp4") })))).toBeUndefined();
  });

  test("name_and_id_resolve_the_same", async () => {
    for (const limit of [["br3"], ["feature"]]) {
      const h = harness(agent({ branches: limit }));
      for (const ref of ["feature", "feature#br3", "br3"]) {
        expect(code(await h.call("tx.commit", commit(ref))), `${limit} ${ref}`).toBeUndefined();
      }
      expect(code(await h.call("tx.commit", commit("main")))).toBe("BRANCH_NOT_ALLOWED");
      // The handler gets the ids the store must re-check inside its write transaction (and,
      // without `branch.protected`, the protected ones it may never change: 5E Decision 16).
      for (const s of h.seen) expect(chainOf(s.options)?.guard).toEqual({ denyBranches: ["main"], allowBranches: ["br3"], credential: "agent:01agent000000000000000000a" });
    }
  });

  test("agent_branch_limits", async () => {
    const h = harness(agent({ branches: ["own"] }));
    expect(error(await h.call("tx.commit", commit("main")))).toMatchObject({ code: "BRANCH_NOT_ALLOWED", details: { branch: "main" } });
    expect(code(await h.call("tx.commit", commit("feature")))).toBe("BRANCH_NOT_ALLOWED");
    expect(code(await h.call("tx.commit", commit("mine")))).toBeUndefined();
    // Acknowledging a rewind acts on the branch: limited the same way (review of Task 6, 7).
    const ack = (branch: string) => ({ projectId: A, branch, generation: 1 });
    expect(code(await h.call("project.acknowledgeRewind", ack("main")))).toBe("BRANCH_NOT_ALLOWED");
    expect(code(await h.call("project.acknowledgeRewind", ack("mine")))).toBeUndefined();
    // Making a branch is always the writer's own.
    expect(code(await h.call("branch.create", { projectId: A, txId: "t", author: "a", from: "main" }))).toBeUndefined();
    // No limits: an open guard.
    const local = harness(LOCAL);
    await local.call("tx.commit", commit("main"));
    expect(chainOf(local.seen[0]!.options)?.guard).toEqual({ denyBranches: [] });
  });

  test("review_request_into_main_is_not_limited (#533): its branch fields are for where.branch only", async () => {
    const real = { "review.request": (payload: unknown) => Effect.succeed({ ok: true, payload }) };
    const req = (into?: string) => ({ projectId: A, source: "mine", title: "t", ...(into === undefined ? {} : { into }) });
    // A branch-limited agent asks for review into `main`, explicit or by default.
    const limited = harness(agent({ branches: ["own"] }), {}, real);
    expect(code(await limited.call("review.request", req("main")))).toBeUndefined();
    expect(code(await limited.call("review.request", req()))).toBeUndefined();
    // An agent without `branch.protected` asks for review into a protected `main`.
    expect(MINT).not.toContain("branch.protected");
    const h = harness(agent(), {}, real);
    expect(code(await h.call("review.request", req("main")))).toBeUndefined();
    expect(code(await h.call("review.request", req()))).toBeUndefined();
  });

  test("history_drop_into_a_protected_branch_needs_review_decide (5E Task 5 review, S2)", async () => {
    open = new Set([A]);
    const drop = (into: string) => ({ projectId: A, txId: "d1", author: "a", from: "mine", into, drops: ["01cccccccccccccccccccccccc"] });
    // `project.write` without `review.decide`: refused at stage 4 for `main`, which is protected...
    const h = harness(agent());
    expect(error(await h.call("history.drop", drop("main")))).toMatchObject({ code: "SCOPE_DENIED" });
    expect(h.seen).toEqual([]);
    // ...and allowed into an unprotected branch.
    expect(code(await h.call("history.drop", drop("feature")))).toBeUndefined();
    expect(h.seen.map((s) => s.tag)).toEqual(["history.drop"]);
  });

  test("ask_answers_approval_required", async () => {
    const approvals = new Map();
    const ask: PolicyRule = () => Effect.succeed({ ask: { reason: "testRule" } });
    const h = harness(LOCAL, { policies: [ask], approvals });
    const refused = error(await h.call("fonts.status", {}));
    expect(refused.code).toBe("APPROVAL_REQUIRED");
    const id = (refused.details as { approvalId: string }).approvalId;
    expect(id).toMatch(/^[0-9a-z]{26}$/i);
    expect(approvals.get(id)).toMatchObject({ tag: "fonts.status", principal: "local:local" });
    expect(h.seen).toEqual([]);
  });

  test("check_order_is_fixed", async () => {
    // Unauthenticated before resolving: a malformed path from `anonymous` is UNAUTHENTICATED.
    expect(code(await harness(ANONYMOUS).call("asset.probe", { path: "relative" }))).toBe("UNAUTHENTICATED");
    // Resolving before authorising: INVALID_PATH, then the scopes.
    const noScopes = agent({ scopes: [] });
    expect(code(await harness(noScopes).call("asset.probe", { path: "relative" }))).toBe("INVALID_PATH");
    expect(code(await harness(noScopes).call("asset.probe", { path: join(dirA, "clip.png") }))).toBe("SCOPE_DENIED");
    // Human-only before the other scopes; scopes before reach; reach before policy.
    expect(code(await harness(agent({ scopes: [] })).call("project.takeover", { projectId: B, confirm: true }))).toBe("HUMAN_ONLY");
    expect(code(await harness(agent({ scopes: [] })).call("tx.commit", { ...commit("main"), projectId: B }))).toBe("SCOPE_DENIED");
    expect(code(await harness(agent({ branches: ["own"] })).call("tx.commit", { ...commit("main"), projectId: B }))).toBe("PROJECT_NOT_FOUND");
    // The public hello passes for anonymous.
    expect(code(await harness(ANONYMOUS).call("server.hello", {}))).toBeUndefined();
  });

  test("denials_are_audited", async () => {
    const h = harness(agent({ branches: ["own"] }));
    await h.call("project.takeover", { projectId: A, confirm: true });
    await h.call("tx.commit", commit("main"));
    await h.call("asset.probe", { path: join(tmp, "outside.png") });
    await h.call("asset.probe", { path: "relative" });
    expect(h.audited.map((e) => [e.kind, e.code, e.details?.rule, e.details?.rpc, e.principal.kind])).toEqual([
      ["auth.denied", "HUMAN_ONLY", "humanOnly", "project.takeover", "agent"],
      ["auth.denied", "BRANCH_NOT_ALLOWED", "agentBranchLimits", "tx.commit", "agent"],
      ["auth.denied", "PATH_NOT_ALLOWED", "reach", "asset.probe", "agent"],
    ]);
    expect(h.audited[0]!.details).toMatchObject({ scope: "project.confirm", transport: "socket" });
    // Never the payload.
    expect(JSON.stringify(h.audited)).not.toContain(tmp);
    expect(JSON.stringify(h.audited)).not.toContain("outside");
  });

  test("fix_texts_contain_no_command", () => {
    const p = agent();
    const all = [
      ...humanOnlyFixes(),
      scopeDenied("tx.commit", ["project.write"], p),
      pathNotAllowed("asset.probe", "/x"),
      branchNotAllowed("tx.commit", "main"),
      approvalRequired("tx.commit", "01approval0000000000000000", "testRule"),
      unauthenticated("unproved"),
      consentUiOnly("diagnostics.consent", p),
      confirmationRequired("diagnostics.purge", "missing"),
      confirmationRequired("server.stop", "wrong", "app"),
    ];
    for (const e of all) {
      expect(e.fix, e.code).toBeDefined();
      expect(e.fix, e.code).not.toMatch(/`|\bfinisherd [a-z-]+|\bfin [a-z-]+/);
    }
    for (const e of [...humanOnlyFixes(), consentUiOnly("diagnostics.consent", p)]) {
      expect(e.fix).toMatch(/^Only you, the owner of this Finisher server, can /);
      expect(["console", "app"]).toContain((e.details as { where?: unknown }).where);
    }
    expect(defaultScopes("local")).not.toContain("project.confirm");
  });
});

const WIN = process.platform === "win32";

describe("review of Task 5", () => {
  const limited = (more: Partial<Principal> = {}) => agent({ scopes: SCOPES.filter((x) => !HUMAN_ONLY.has(x)), branches: ["own"], ...more });
  /** A payload for `tag` whose write targets are the agent's own branch (`mine`, br5). */
  const ownWrite = (tag: string): Record<string, unknown> => {
    const p: Record<string, unknown> = { ...SAMPLE_PAYLOADS[tag as keyof typeof SAMPLE_PAYLOADS], projectId: A, author: "someone-else" };
    for (const f of ["branch", "into"]) if (f in p) p[f] = "mine";
    if (tag === "tx.commit") p.tx = { txId: "t", branch: "mine", author: "a", ops: [] };
    return p;
  };

  test("H1: a branch-limited principal's every write carries allowBranches", async () => {
    open = new Set([A]);
    for (const tag of WRITE_RPCS) {
      const h = harness(limited());
      expect(code(await h.call(tag, ownWrite(tag))), tag).toBeUndefined();
      expect(chainOf(h.seen[0]!.options)?.guard, tag).toEqual({ denyBranches: [], allowBranches: ["br5"], credential: "agent:01agent000000000000000000a" });
    }
    // Unlimited principals: no allow-list.
    const local = harness(LOCAL);
    await local.call("project.recover", ownWrite("project.recover"));
    expect(chainOf(local.seen[0]!.options)?.guard).toEqual({ denyBranches: [] });
  });

  test("H1/L3: a write outside the chain, or limited without an allow-list, is a defect", async () => {
    // A defect: a failure with no typed error (the handler's `defectsAsErrors` makes it INTERNAL).
    const die = async (options: object) => {
      const exit = await Effect.runPromiseExit(writeGuardOf(options));
      return Exit.isFailure(exit) && Exit.findErrorOption(exit)._tag === "None";
    };
    expect(await die({})).toBe(true);
    expect(await die({ guard: { denyBranches: [] }, principal: limited() })).toBe(true);
    const own = { denyBranches: [], allowBranches: [], credential: "agent:01agent000000000000000000a" };
    expect(await Effect.runPromise(writeGuardOf({ guard: own, principal: limited() }))).toEqual(own);
    // Task 9: a credential's write names that credential, or it is a defect too.
    expect(await die({ guard: { denyBranches: [], allowBranches: [] }, principal: limited() })).toBe(true);
    expect(await die({ guard: { ...own, credential: "agent:01someoneelse000000000000" }, principal: limited() })).toBe(true);
    expect(await die({ guard: { denyBranches: [], credential: "agent:x" }, principal: LOCAL })).toBe(true);
    expect(await Effect.runPromise(writeGuardOf({ guard: { denyBranches: [] }, principal: LOCAL }))).toEqual({ denyBranches: [] });
  });

  test("M4: a branch-limited principal's new branches carry its own author", async () => {
    open = new Set([A]);
    for (const tag of ["branch.create", "project.recover"]) {
      const h = harness(limited());
      await h.call(tag, ownWrite(tag));
      expect(h.seen[0]!.payload, tag).toMatchObject({ author: "agent:01agent000000000000000000a" });
      const local = harness(LOCAL);
      await local.call(tag, ownWrite(tag));
      expect(local.seen[0]!.payload, tag).toMatchObject({ author: "someone-else" });
    }
  });

  test("8B Task 3: a client's via never reaches the hooks, the policies, the stamped payload or the handler", async () => {
    open = new Set([A]);
    const via = { plugin: "@acme/tools@1.2.0", command: "trim-silence" };
    for (const principal of [limited(), LOCAL]) {
      const inputs: unknown[] = [];
      const spy: PolicyRule = (input) => Effect.sync(() => void inputs.push(input.payload));
      const authorized: unknown[] = [];
      const h = harness(principal, { policies: [spy], hooks: { authorize: (_t, _p, resolved) => Effect.sync(() => void authorized.push(resolved.payload)) } });
      const body = commit("main");
      for (const v of [via, null]) {
        expect(Exit.isSuccess(await h.call("tx.commit", { ...body, tx: { ...body.tx, via: v } }))).toBe(true);
      }
      expect(inputs).toHaveLength(2);
      for (const seen of [...inputs, ...authorized, ...h.seen.map((s) => s.payload)]) {
        expect("via" in (seen as { tx: object }).tx, principal.kind).toBe(false);
      }
      const author = principal.kind === "agent" ? "agent:01agent000000000000000000a" : "a";
      expect(h.seen.map((s) => (s.payload as { tx: { author: string } }).tx.author)).toEqual([author, author]);
    }
  });

  test("review of Tasks 8–9, M1: an agent without branch limits cannot plant a branch for another", async () => {
    open = new Set([A]);
    const free = limited({ branches: "*" });
    for (const p of [free, { ...free, kind: "mcp" as const, id: "01mcp00000000000000000000a" }, { ...free, kind: "device" as const, id: "01dev00000000000000000000a" }]) {
      for (const tag of ["branch.create", "project.recover"]) {
        const h = harness(p);
        await h.call(tag, { ...ownWrite(tag), author: "agent:01victim0000000000000000a" });
        expect(h.seen[0]!.payload, `${p.kind} ${tag}`).toMatchObject({ author: `${p.kind}:${p.id}` });
      }
    }
  });

  test("H2: project.open and project.create get the canonical folder and what was checked", async () => {
    const link = join(tmp, "link-to-a");
    symlinkSync(dirA, link, WIN ? "junction" : "dir");
    open = new Set();
    const h = harness(LOCAL);
    await h.call("project.open", { dir: link });
    expect(h.seen[0]!.payload).toMatchObject({ dir: dirA });
    expect(chainOf(h.seen[0]!.options)).toMatchObject({ openedProject: A, facts: { attached: false } });
    open = new Set([A]);
    await h.call("project.open", { dir: link });
    expect(chainOf(h.seen[1]!.options)).toMatchObject({ openedProject: A, facts: { attached: true } });
    await h.call("project.create", { dir: join(link, "workspace", "fresh", "x"), name: "N", rate: "30" });
    expect(h.seen[2]!.payload).toMatchObject({ dir: join(dirA, "workspace", "fresh", "x") });
  });

  test("M1: serving a project that is not open (a reopen) needs project.write", async () => {
    const reader = agent({ scopes: ["project.read"] });
    open = new Set([A]);
    expect(code(await harness(reader).call("snapshot.get", { projectId: A, branch: "main" }))).toBeUndefined();
    open = new Set();
    expect(error(await harness(reader).call("snapshot.get", { projectId: A, branch: "main" }))).toMatchObject({ code: "SCOPE_DENIED", details: { scopes: ["project.write"] } });
    expect(code(await harness(agent()).call("snapshot.get", { projectId: A, branch: "main" }))).toBeUndefined();
  });

  test("L1: reach is checked before the open state, so it leaks nothing", async () => {
    const reader = agent({ scopes: ["project.read"] });
    for (const state of [new Set<string>(), new Set([B])]) {
      open = state;
      expect(code(await harness(reader).call("project.open", { dir: dirB })), `B open: ${state.has(B)}`).toBe("PROJECT_NOT_FOUND");
      expect(code(await harness(reader).call("snapshot.get", { projectId: B, branch: "main" })), `B open: ${state.has(B)}`).toBe("PROJECT_NOT_FOUND");
    }
  });

  test("M2: a symlinked folder above a missing file is followed", async () => {
    open = new Set([A]);
    const outside = join(tmp, "elsewhere");
    mkdirSync(outside, { recursive: true });
    symlinkSync(outside, join(dirA, "workspace", "out"), WIN ? "junction" : "dir");
    const h = harness(agent());
    expect(code(await h.call("asset.probe", { projectId: A, path: join(dirA, "workspace", "out", "later.png") }))).toBe("PATH_NOT_ALLOWED");
    expect(await canonicalPath(join(dirA, "workspace", "out", "a", "b.png"))).toBe(join(outside, "a", "b.png"));
    expect(await canonicalPath(join(dirA, "clip.png"))).toBe(join(dirA, "clip.png"));
    // Protocol 2: only the probe's own project's folder counts.
    open = new Set([A, B]);
    const both = harness(agent({ projects: [A, B] }));
    expect(code(await both.call("asset.probe", { projectId: B, path: join(dirA, "clip.png") }))).toBe("PATH_NOT_ALLOWED");
    expect(code(await both.call("asset.probe", { projectId: A, path: join(dirA, "clip.png") }))).toBeUndefined();
  });

  // The path check cannot see through a dangling symlink (it canonicalises to itself), and a
  // symlink may be swapped in after it: the real probe opens beneath the root, through none.
  test.skipIf(WIN)("a dangling or swapped symlink cannot redirect a probe", async () => {
    open = new Set([A]);
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="12" height="8"/>';
    const secret = join(tmp, "secret.svg");
    writeFileSync(secret, svg);
    writeFileSync(join(dirA, "workspace", "ok.svg"), svg);
    const link = join(dirA, "workspace", "flip.svg");
    symlinkSync("/nonexistent/secret.svg", link);
    // Run between the chain's check and the probe: the swap an attacker races for.
    let swap = () => {};
    const reached: string[] = [];
    const real = {
      "asset.probe": (p: { projectId?: string; path: string }, o: object) =>
        Effect.suspend(() => {
          reached.push(p.path);
          swap();
          return probeFor(chainOf(o)?.principal, projects, p.projectId, p.path);
        }),
    };
    const h = harness(agent(), {}, real);
    const probed = async (path: string) => h.call("asset.probe", { projectId: A, path });
    const ok = await probed(join(dirA, "workspace", "ok.svg"));
    expect(Exit.isSuccess(ok) && (ok.value as Probe).fingerprint).toMatch(/^fp2:/);
    // Dangling: the chain passes it (inside the project), the open refuses it.
    const dangling = await probed(link);
    expect(error(dangling)).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { path: link } });
    expect(reached).toEqual([join(dirA, "workspace", "ok.svg"), link]);
    // Swapped to a file outside after the check: refused, no fingerprint or size of it.
    swap = () => {
      rmSync(link);
      symlinkSync(secret, link);
    };
    const swapped = await probed(link);
    expect(error(swapped).code).toBe("PATH_NOT_ALLOWED");
    expect(JSON.stringify(error(swapped))).not.toContain("fp2:");
    expect(JSON.stringify(error(swapped))).not.toContain(secret);
    // What the swap would have read with a plain probe.
    const secretFp = (JSON.parse(await probe(link)) as Probe).fingerprint;
    expect(secretFp).toMatch(/^fp2:/);
    // Unrestricted principals keep the plain probe, which follows a symlink (to the secret's
    // bytes: its fingerprint; an SVG's size comes from `media.svgCheck`, not the probe, 6D Task 14).
    swap = () => {};
    const local = harness(LOCAL, {}, real);
    const followed = await local.call("asset.probe", { projectId: A, path: link });
    expect(Exit.isSuccess(followed) && (followed.value as Probe).fingerprint).toBe(secretFp);
  });

  test("M3: finisher.project.json is read only as a small regular file", async () => {
    const dir = join(tmp, "m3");
    mkdirSync(dir);
    const file = join(dir, "finisher.project.json");
    writeFileSync(file, JSON.stringify({ id: A }));
    expect(await projectIdIn(dir)).toBe(A);
    writeFileSync(file, JSON.stringify({ id: A, pad: "x".repeat(PROJECT_FILE_MAX) }));
    expect(await projectIdIn(dir)).toBeUndefined();
    rmSync(file);
    mkdirSync(file);
    expect(await projectIdIn(dir)).toBeUndefined();
    rmSync(file, { recursive: true });
    if (!WIN) {
      symlinkSync(join(dirA, "finisher.project.json"), file);
      expect(await projectIdIn(dir)).toBeUndefined();
      rmSync(file);
      if (spawnSync("mkfifo", [file]).status === 0) {
        const t0 = Date.now();
        expect(await projectIdIn(dir)).toBeUndefined();
        expect(Date.now() - t0).toBeLessThan(2_000);
      }
    }
  });

  test("M5: stream refusals are counted in rpc.stats", async () => {
    const counted: string[] = [];
    const timed = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.tapError(self, (e) => Effect.sync(() => counted.push(`${tag}:${e.code}`)));
    const h = harness(agent({ scopes: ["server.read"] }), { timed });
    await h.stream("ops.subscribe", { projectId: A, branch: "main", fromRev: 0 });
    await h.call("tx.commit", commit("main"));
    expect(counted).toEqual(["ops.subscribe:SCOPE_DENIED", "tx.commit:SCOPE_DENIED"]);
  });
});

describe("revocation (review of Task 7, M3)", () => {
  test("a request on a connection whose credential was revoked is CREDENTIAL_REVOKED", async () => {
    const registry = new ConnectionRegistry();
    const connections = registry.add(new Connections("socket", () => "/sd/run/fin.sock"));
    const me = agent({ scopes: ["server.read"] });
    connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} }, me);
    const audited: AuditInput[] = [];
    const reached: string[] = [];
    const chained = withChain(
      { "fonts.status": () => Effect.sync(() => void reached.push("fonts.status")) },
      { connections, projects, audit: { append: (e: AuditInput) => audited.push(e) } as unknown as Audit },
    ) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
    const call = () => Effect.runPromiseExit(chained["fonts.status"]!({}, { client: { id: 1 }, headers: {} }));
    expect(code(await call())).toBeUndefined();
    registry.revoke(me);
    expect(code(await call())).toBe("CREDENTIAL_REVOKED");
    expect(reached).toEqual(["fonts.status"]);
    expect(audited.at(-1)).toMatchObject({ kind: "auth.denied", code: "CREDENTIAL_REVOKED", details: { rule: "revoked" } });
  });
});

describe("review of Tasks 8–9", () => {
  test("L6: a principal's root from a stale index entry (the folder no longer names its project) is no root", async () => {
    const moved = join(tmp, "moved-away");
    mkdirSync(join(moved, "workspace"), { recursive: true });
    writeFileSync(join(moved, "finisher.project.json"), JSON.stringify({ id: "01someoneelse000000000000x", name: "n", schemaVersion: 1 }));
    open = new Set();
    const creator = agent({ scopes: ["project.create"], projects: [B] });
    const stale = harness(creator, { projects: { ...projects, isOpen: () => false, dirOf: () => undefined, indexedDirOf: () => moved } });
    expect(code(await stale.call("project.create", { dir: join(moved, "workspace", "new"), name: "N", rate: "30" }))).toBe("PATH_NOT_ALLOWED");
    // The index still right: the folder names the project, so it is a root.
    const fresh = harness(creator, { projects: { ...projects, isOpen: () => false, dirOf: () => undefined, indexedDirOf: () => dirB } });
    expect(code(await fresh.call("project.create", { dir: join(dirB, "workspace", "new"), name: "N", rate: "30" }))).toBeUndefined();
  });

  test("Task 8: server.stop needs no code from the console; a device with auth.admin confirms it (5B Task 4)", async () => {
    const stop = { "server.stop": (_: unknown) => Effect.succeed({ stopping: true }) };
    expect(code(await harness(CONSOLE, {}, stop).call("server.stop", {}))).toBeUndefined();
    const device: Principal = { kind: "device", id: "01device00000000000000000a", scopes: ["auth.admin", "server.read"], projects: "*", branches: "*", human: true };
    const h = harness(device, {}, stop);
    expect(code(await h.call("server.stop", {}))).toBe("CONFIRMATION_REQUIRED");
    expect(h.audited.map((e) => e.kind)).toEqual(["console.refused"]);
    // With its own connection's code, it stops.
    expect(code(await h.call("server.stop", { challenge: h.challenge() }))).toBeUndefined();
  });
});

// Plan 7D/7E auto modes, Task AM-Q6 (AM-16, owner 2026-11-18): a human principal whose
// connection's peer process descends from a live session's CLI process (`agent/cli-lineage.ts`)
// is refused every human-only scope, and a WebSocket ticket, whatever key it proved.
describe("agent processes", () => {
  /**
   * A lineage where `pid` 400 descends from session S1's CLI while `live.s1` holds, and 600's
   * process cannot be cleared (review B1: it has exited). `pinned`: the starts it was asked with.
   */
  function rig(principal: Principal, pid: number | undefined, transport: Transport = "socket") {
    const h = harness(principal, {}, {}, transport);
    const live = { s1: true };
    const pinned: Array<string | null | undefined> = [];
    let walks = 0;
    h.connections.useLineage({
      match: (p, start) => {
        walks++;
        pinned.push(start);
        if (p === 600) return { unverified: "peerGone" };
        return p === 400 && live.s1 ? { session: "S1", pid: 200, start: "t:20" } : undefined;
      },
      lives: (m) => m.session === "S1" && live.s1,
    });
    if (pid !== undefined) Object.assign(h.connections.get(1)!, { peer: { pid }, peerStart: `${pid}0` });
    return { ...h, live, pinned, walks: () => walks };
  }
  const answer = (h: { challenge(): string }) => ({ id: "01dddddddddddddddddddddddd", decision: "allow", challenge: h.challenge() });
  const details = (exit: Exit.Exit<unknown, FinError>) => error(exit).details as Record<string, unknown>;

  test("human_only_refused_for_agent_process", async () => {
    // `checkScopes` (the RPC's own scopes and the escalations): every human-only scope.
    for (const scope of HUMAN_ONLY) {
      const refused = checkScopes("test.rpc", [scope], { ...CONSOLE, scopes: [...SCOPES] }, () => ({ session: "S1" }));
      expect(refused?.code, scope).toBe("HUMAN_ONLY");
      expect(refused?.details, scope).toMatchObject({ tag: "test.rpc", scope, reason: "agentProcess", session: "S1", where: "console" });
      expect(refused?.fix).toMatch(/a program an agent session started/);
      expect(refused?.fix).not.toMatch(/`|\bfinisherd [a-z-]+|\bfin [a-z-]+/);
    }
    // `authorize`, through the chain: the approval answer and an escalation, with their codes.
    const h = rig(CONSOLE, 400);
    for (const [tag, payload] of [
      ["agent.approval.answer", answer(h)],
      ["project.takeover", { projectId: A, confirm: true, challenge: h.challenge() }],
      ["diagnostics.purge", { selector: "all", challenge: h.challenge() }],
    ] as const) {
      const exit = await h.call(tag, payload);
      expect(code(exit), tag).toBe("HUMAN_ONLY");
      expect(details(exit), tag).toMatchObject({ tag, reason: "agentProcess", session: "S1" });
    }
    expect(h.seen).toEqual([]);
    expect(h.audited[0]).toMatchObject({ kind: "auth.denied", code: "HUMAN_ONLY", details: { rpc: "agent.approval.answer", rule: "humanOnly", reason: "agentProcess", scope: "agent.approve" } });
  });

  test("human_only_allowed_for_other_process", async () => {
    const h = rig(CONSOLE, 500);
    expect(code(await h.call("agent.approval.answer", answer(h)))).toBeUndefined();
    expect(h.seen.length).toBe(1);
    // The walk is given the start pinned when the connection was accepted (review B1).
    expect(h.pinned).toEqual(["5000"]);
    // A WebSocket has no peer process: its ticket was checked at the mint.
    for (const transport of ["ws", "wss"] as const) {
      const w = rig(CONSOLE, undefined, transport);
      expect(code(await w.call("agent.approval.answer", answer(w))), transport).toBeUndefined();
    }
    expect(checkScopes("test.rpc", ["agent.approve"], { ...CONSOLE, scopes: [...SCOPES] }, () => undefined)).toBeUndefined();
  });

  test("unverified_peer_refused", async () => {
    // Review should-fix 2: a local connection (socket or pipe) with no peer process is never
    // cleared as a person's.
    for (const transport of ["socket", "pipe"] as const) {
      const h = rig(CONSOLE, undefined, transport);
      const exit = await h.call("agent.approval.answer", answer(h));
      expect(code(exit), transport).toBe("HUMAN_ONLY");
      expect(details(exit), transport).toMatchObject({ reason: "agentProcess", cause: "noPeer" });
      expect(details(exit).session).toBeUndefined();
      expect(h.seen).toEqual([]);
    }
    // Review B1, B2: a peer the lineage cannot clear (gone, walk too deep) is refused, naming why.
    const gone = rig(CONSOLE, 600);
    const exit = await gone.call("agent.approval.answer", answer(gone));
    expect(code(exit)).toBe("HUMAN_ONLY");
    expect(details(exit)).toMatchObject({ reason: "agentProcess", cause: "peerGone" });
    expect(ticketRefused(CONSOLE, () => ({ unverified: "walkTooDeep" }))?.details).toMatchObject({ tag: "auth.ticket", reason: "agentProcess", cause: "walkTooDeep" });
    // Nothing is kept for an unverified peer: the next request asks again.
    await gone.call("agent.approval.answer", answer(gone));
    expect(gone.walks()).toBe(2);
  });

  test("a peer in another PID namespace has its own reason and fix", async () => {
    // #252: SO_PEERCRED reports pid 0 for a Linux peer whose pid is invisible from finisherd's
    // PID namespace (`transport.ts`): refused, named apart from a local connection with no peer,
    // and its fix does not send the person back to the app they are already using.
    const h = rig(CONSOLE, undefined, "socket");
    Object.assign(h.connections.get(1)!, { peer: { otherNamespace: true }, peerStart: null });
    const exit = await h.call("agent.approval.answer", answer(h));
    expect(code(exit)).toBe("HUMAN_ONLY");
    expect(details(exit)).toMatchObject({ reason: "agentProcess", cause: "otherNamespace" });
    expect(details(exit).session).toBeUndefined();
    expect(error(exit).message).toMatch(/pid is invisible from the server's PID namespace/);
    expect(error(exit).fix).toBe(
      "This connection comes from a process whose pid the Finisher server cannot see (another PID namespace, such as a container), so Finisher cannot tell whether an agent started it; connect from a Finisher app or console in the server's own namespace.",
    );
    expect(h.seen).toEqual([]);
    expect(h.walks()).toBe(0);
    const ticket = ticketRefused(CONSOLE, () => ({ unverified: "otherNamespace" }));
    expect(ticket?.details).toMatchObject({ tag: "auth.ticket", cause: "otherNamespace" });
    expect(ticket?.fix).toMatch(/^This connection comes from a process whose pid the Finisher server cannot see/);
    // Every other origin keeps the agent-process fix.
    const noPeer = rig(CONSOLE, undefined, "socket");
    const other = await noPeer.call("agent.approval.answer", answer(noPeer));
    expect(details(other)).toMatchObject({ cause: "noPeer" });
    for (const fix of [error(other).fix, ticketRefused(CONSOLE, () => ({ unverified: "peerGone" }))?.fix, ticketRefused(CONSOLE, () => ({ session: "S1" }))?.fix]) {
      expect(fix).toBe("This request came from a program an agent session started; answer it from the Finisher app or the server's console.");
    }
  });

  test("non_human_only_unaffected", async () => {
    const h = rig(CONSOLE, 400);
    expect(code(await h.call("tx.commit", commit("main")))).toBeUndefined();
    expect(code(await h.call("fonts.status", {}))).toBeUndefined();
    // Nothing needed a person: no walk at all.
    expect(h.walks()).toBe(0);
  });

  test("agent_principal_unaffected", async () => {
    const h = rig(agent({ scopes: [...MINT, "agent.approve"] }), 400);
    const exit = await h.call("agent.approval.answer", { id: "01dddddddddddddddddddddddd", decision: "allow" });
    // The ordinary refusal of a non-human principal, not the agent-process one.
    expect(code(exit)).toBe("HUMAN_ONLY");
    expect(details(exit).reason).toBeUndefined();
    expect(code(await h.call("tx.commit", commit("feature")))).toBeUndefined();
    expect(h.walks()).toBe(0);
    // Its tickets carry its own principal: not refused.
    expect(ticketRefused(agent(), () => ({ session: "S1" }))).toBeUndefined();
  });

  test("checked_per_request", async () => {
    const h = rig(CONSOLE, 400);
    expect(code(await h.call("agent.approval.answer", answer(h)))).toBe("HUMAN_ONLY");
    expect(code(await h.call("agent.approval.answer", answer(h)))).toBe("HUMAN_ONLY");
    // The match is kept on the connection while its record lives: one walk.
    expect(h.walks()).toBe(1);
    // The session's CLI ended: the next request walks again and goes through.
    h.live.s1 = false;
    expect(code(await h.call("agent.approval.answer", answer(h)))).toBeUndefined();
    // A later match is found again (no answer is kept for a process that did not match).
    h.live.s1 = true;
    expect(code(await h.call("agent.approval.answer", answer(h)))).toBe("HUMAN_ONLY");
  });

  test("the ticket mint is refused to a human principal in an agent's process", () => {
    const refused = ticketRefused(CONSOLE, () => ({ session: "S1" }));
    expect(refused?.code).toBe("HUMAN_ONLY");
    expect(refused?.details).toMatchObject({ tag: "auth.ticket", reason: "agentProcess", session: "S1" });
    expect(ticketRefused(CONSOLE, () => undefined)).toBeUndefined();
    // An agent principal's ticket needs no walk.
    let asked = 0;
    ticketRefused(agent(), () => (asked++, { session: "S1" }));
    expect(asked).toBe(0);
  });
});

/**
 * A payload per tag whose rule has `deviceOnly` that the rule names device-only. A new
 * `deviceOnly` rule fails the mayCall tests until it is given one here.
 */
const DEVICE_ONLY_PAYLOADS: Partial<Record<FinRpcTag, ReadonlyArray<Record<string, unknown>>>> = {
  "diagnostics.consent": [{ purpose: "training", value: "on" }],
};

describe("mayCall (arch D53, #309)", () => {
  // The real stage 2 (`authorize`) over every tag × kind × `human` × scope set, with nothing to
  // resolve but each resolved fact a rule reads (no paths, every project): `mayCall` answers
  // as the chain does, and cannot ignore what was resolved. One test per tag keeps each well
  // inside the test budget as RPCs are added (#998); the totals are asserted after them.
  const resolvedOf = (payload: unknown, facts: RuleFacts) => ({ payload, projects: [], paths: [], probePaths: [], facts });
  const FACTS: ReadonlyArray<RuleFacts> = [
    {},
    { attached: true },
    { reopens: true },
    { kindScopes: ["project.write"] },
    { job: "own" },
    { job: "other" },
    { protectedTarget: true },
    { protectedTarget: false },
    { commandWrites: true },
  ];
  const principals: Principal[] = PrincipalKind.literals.flatMap((kind) =>
    [true, false].flatMap((human) => [
      { kind, id: `${kind}-all`, scopes: [...SCOPES], projects: "*" as const, branches: "*" as const, human },
      { kind, id: `${kind}-default`, scopes: defaultScopes(kind), projects: "*" as const, branches: "*" as const, human },
    ]),
  );
  const tags = Object.keys(RPC_SCOPES) as FinRpcTag[];
  const counts = { tags: 0, accepted: 0, refused: 0, deviceOnlyRefused: 0 };

  test("every deviceOnly rule has a payload it names device-only", () => {
    const deviceOnly = tags.filter((t) => ruleOf(t).deviceOnly !== undefined);
    expect(deviceOnly.length).toBeGreaterThan(0);
    for (const tag of deviceOnly) {
      const named = DEVICE_ONLY_PAYLOADS[tag] ?? [];
      expect(named.length, `${tag} has a device-only payload`).toBeGreaterThan(0);
      for (const p of named) expect(ruleOf(tag).deviceOnly?.(p as never), `${tag} ${JSON.stringify(p)}`).toBe(true);
    }
  });

  test.each(tags)("mayCall_agrees_with_the_chain: %s", async (tag) => {
    const payloads = [{}, SAMPLE_PAYLOADS[tag], ...(DEVICE_ONLY_PAYLOADS[tag] ?? [])];
    for (const p of principals) {
      for (const payload of payloads) {
        for (const facts of FACTS) {
          const exit = await Effect.runPromiseExit(authorize(tag, p, payload, resolvedOf(payload, facts), projects));
          const chain = Exit.isSuccess(exit);
          const at = `${tag} × ${p.id} human=${p.human} ${JSON.stringify(payload)} ${JSON.stringify(facts)}`;
          // A refusal is a stage-2 answer, never a defect.
          if (!chain) expect(code(exit), at).toMatch(/^(SCOPE_DENIED|HUMAN_ONLY|CONSENT_UI_ONLY)$/);
          expect(mayCall(p, tag, payload, facts), at).toBe(chain);
          counts[chain ? "accepted" : "refused"] += 1;
          if (code(exit) === "CONSENT_UI_ONLY") counts.deviceOnlyRefused += 1;
        }
      }
    }
    counts.tags += 1;
  });

  // Once every tag's sweep has run (not under a name filter that picks some), the sweep as a
  // whole must have accepted, refused, and refused device-only.
  afterAll(() => {
    if (counts.tags < tags.length) return;
    expect(counts.accepted).toBeGreaterThan(0);
    expect(counts.refused).toBeGreaterThan(0);
    expect(counts.deviceOnlyRefused).toBeGreaterThan(0);
  });
});

describe("detached RPCs (#297)", () => {
  test("detached_rpc_outlives_its_connection: diagnostics.record runs to its end when interrupted at once", async () => {
    expect([...DETACHED_RPCS]).toEqual(["diagnostics.record"]);
    const connections = new Connections("socket", () => "/sd/run/fin.sock");
    connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
    connections.get(1)!.principal = LOCAL;
    const recorded: unknown[] = [];
    // The chain or the handler may yield before the record is queued (#297 injected 20 ms here).
    const slow = (tag: string) => (payload: unknown) => Effect.andThen(Effect.sleep("20 millis"), Effect.sync(() => void recorded.push([tag, payload])));
    const chained = withChain({ "diagnostics.record": slow("diagnostics.record"), "diagnostics.status": slow("diagnostics.status") }, { connections, projects, reviews }) as unknown as Record<
      string,
      (p: unknown, o: unknown) => unknown
    >;
    const options = { client: { id: 1 }, headers: {} };
    const record = chained["diagnostics.record"]!({ kind: "cli.command", kv: 1, payload: {} }, options);
    expect(Rpc.isWrapper(record as object) && (record as Rpc.Wrapper<unknown>).uninterruptible).toBe(true);
    const status = chained["diagnostics.status"]!({}, options);
    expect(Rpc.isWrapper(status as object)).toBe(false);
    // As the RPC server runs them: a wrapped call's fiber starts uninterruptible; a client that
    // disconnects interrupts its calls at once.
    const run = (r: unknown) => {
      const fiber = Effect.runFork(Rpc.unwrap(r as object) as Effect.Effect<unknown, FinError>, { uninterruptible: Rpc.isWrapper(r as object) && (r as Rpc.Wrapper<unknown>).uninterruptible });
      return Effect.runPromise(Fiber.interrupt(fiber));
    };
    await Promise.all([run(record), run(status)]);
    expect(recorded.map((r) => (r as [string])[0])).toEqual(["diagnostics.record"]);
  });
});
