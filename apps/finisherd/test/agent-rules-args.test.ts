// The rules see the real arguments (plan 7G Task 13, Decisions 18–19; OD2, OD10): `where.minutesOver`
// reads a render's output duration from its payload (`renderOutputMs`: the range, or the whole
// timeline), so the bundled `default.render-long-draft` asks before a long render in `draft`;
// `jobs.submit {kind: media.render}` is named `render`; and the removed `where.unlicensedDownload`
// leaves no rule behind, nor widens one: a project file, a settings file, a stored row and
// `agent.rules.add` naming it are refused, never read as an unconditional rule.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Principal, type Rule, ruleOf, type Session } from "@finisher/contracts";
import { serverIdentity } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { commandsOf } from "../src/agent/command-of.ts";
import { renderMinutes, renderOutputMs } from "../src/agent/render-minutes.ts";
import { DEFAULT_RULES } from "../src/agent/default-rules.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { commandRules } from "../src/agent/command-rules.ts";
import { NOTHING_RESOLVED, type Resolved, type RuleSource, RuleSet } from "../src/agent/rules.ts";
import "../src/agent/store.ts";
import { hashOf, projectRules, RULES_FILE, settingsRules, trustProject } from "../src/agent/trust.ts";
import { chainOf } from "../src/chain/chain.ts";
import { type HeadRead, type PolicyInput, type PolicyRule, runPolicies } from "../src/chain/policy.ts";
import { finError } from "../src/errors.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { chainHarness } from "./support/chain-harness.ts";
import { confirmed, ok } from "./support/ndjson-client.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

const SESSION = { id: "01S0000000000000000000000S", projectId: "01P", role: "editor", mode: "draft", provider: "openrouter", rootBranch: "br1" } as unknown as Session;
const AUTO = { ...SESSION, mode: "auto" } as Session;
const AGENT: Principal = { kind: "agent", id: SESSION.id, scopes: ["project.read", "jobs.submit"], projects: ["01P"], branches: ["br1"], human: false };
const EDITOR = BUNDLED_ROLES.get("editor")!;

/** A project whose `tl1` ends at `endS` seconds and whose `tl2` ends at 60 s, as a snapshot reads. */
function snapshots(endS: number) {
  const asked: Array<{ projectId: string; branch: string }> = [];
  const timeline = (id: string, end: number) => ({ id, tracks: [{ items: [{ start: "0", duration: "1" }, { start: "1", duration: String(end - 1) }] }] });
  return {
    asked,
    deps: {
      resolveBranch: (_p: string, ref: string) => Effect.succeed(ref === "main" ? "br0" : ref),
      snapshot: (projectId: string, branch: string) =>
        Effect.sync(() => {
          asked.push({ projectId, branch });
          return { rev: 1, project: { timelines: [timeline("tl1", endS), timeline("tl2", 60)] } };
        }),
    },
  };
}

const PROJECTS: ChainProjects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_, ref) => Effect.succeed(ref), branches: () => Effect.succeed([]) };
const source = (rules: readonly Rule[]): RuleSource => ({ layers: () => ({ rules, projects: new Map() }) });
const input = (tag: string, payload: Record<string, unknown>): PolicyInput => ({ tag: tag as PolicyInput["tag"], rule: ruleOf(tag as PolicyInput["tag"]), principal: AGENT, payload, projects: PROJECTS, projectIds: ["01P"] });

/** The bundled editor's rules over `tag`'s call by `session`, minutes from `renderMinutes` over `snapshots(endS)`. */
async function asks(tag: string, payload: Record<string, unknown>, o: { session?: Session; endS?: number } = {}) {
  const s = o.session ?? SESSION;
  const policy = commandRules(source([...EDITOR.rules, ...DEFAULT_RULES]), { get: (id) => (id === s.id ? s : undefined) }, { minutes: renderMinutes(snapshots(o.endS ?? 60).deps) });
  const out = await Effect.runPromise(policy(input(tag, payload)));
  return (out as { ask?: { rule: string } } | undefined)?.ask?.rule;
}

const render = (more: Record<string, unknown> = {}) => ({ projectId: "01P", template: "av1-web", wait: false, ...more });
/** A `media.render` job's params as the RPC builds them (`media/render.ts`), by hand. */
const params = (from: string, to: string) => ({ projectId: "01P", branch: "br1", rev: 1, factsDigest: "x", timeline: "tl1", resolution: { width: 16, height: 9 }, rate: "30", from, to, template: {}, purpose: "export", outName: "export.mp4" });

describe("the long-render rule (Decision 19)", () => {
  test("renderOutputMs: the range, or what the timeline's end leaves of it", () => {
    expect(renderOutputMs({ from: "0", to: "720" })).toBe(720_000);
    expect(renderOutputMs({ from: "1/2", to: "3/2" })).toBe(1000);
    expect(renderOutputMs({ from: "60" }, { n: 720n, d: 1n })).toBe(660_000);
    expect(renderOutputMs({}, { n: 1001n, d: 30n })).toBeCloseTo(33_366.67, 1);
    // No end to measure, or a time that is not one: not known.
    expect(renderOutputMs({ from: "0" })).toBeUndefined();
    expect(renderOutputMs({ from: "x", to: "1" })).toBeUndefined();
    expect(renderOutputMs({ to: 12 as unknown as string })).toBeUndefined();
  });

  test("minutes_over_asks_long_render: 12 minutes of output in draft ask, 9 do not, a whole 12-minute timeline asks, auto does not", async () => {
    expect(await asks("media.render", render({ from: "0", to: "720" }))).toBe("default.render-long-draft");
    expect(await asks("media.render", render({ from: "100", to: "820" }))).toBe("default.render-long-draft");
    expect(await asks("media.render", render({ from: "0", to: "540" }))).toBeUndefined();
    // Exactly 10 minutes is not over 10.
    expect(await asks("media.render", render({ from: "0", to: "600" }))).toBeUndefined();
    // The whole timeline: its end, read from the branch's head (the first timeline, or the named one).
    expect(await asks("media.render", render(), { endS: 720 })).toBe("default.render-long-draft");
    expect(await asks("media.render", render({ from: "180" }), { endS: 720 })).toBeUndefined();
    expect(await asks("media.render", render({ timeline: "tl2" }), { endS: 720 })).toBeUndefined();
    expect(await asks("media.render", render(), { endS: 540 })).toBeUndefined();
    // `auto`: the rule's `mode: draft` does not hold.
    expect(await asks("media.render", render({ from: "0", to: "720" }), { session: AUTO })).toBeUndefined();
    expect(await asks("media.render", render(), { session: AUTO, endS: 7200 })).toBeUndefined();
  });

  test("minutes_read_from_payload_not_flags: a hand-built media.render payload or job, no fin involved, still asks", async () => {
    // Nothing but the payload: no `fin`-side flag says how long it is.
    expect(await asks("media.render", { projectId: "01P", from: "0", to: "1440" })).toBe("default.render-long-draft");
    expect(await asks("jobs.submit", { kind: "media.render", project: "01P", params: params("0", "720") })).toBe("default.render-long-draft");
    expect(await asks("jobs.submit", { kind: "media.render", project: "01P", params: params("0", "540") })).toBeUndefined();
    // Another kind's params are not a render's.
    expect(await asks("jobs.submit", { kind: "media.look", project: "01P", params: params("0", "720") })).toBeUndefined();
    // The minutes are the output's: a branch named in the payload is read for its end.
    const s = snapshots(720);
    const minutes = renderMinutes(s.deps);
    // And that read is the one the render then renders (#20).
    expect(await Effect.runPromise(minutes(input("media.render", { projectId: "01P", branch: "br7" })))).toMatchObject({ minutes: 12, read: { projectId: "01P", ref: "br7", branch: "br7", snapshot: { rev: 1 } } });
    expect(s.asked).toEqual([{ projectId: "01P", branch: "br7" }]);
    // A range needs no read.
    expect(await Effect.runPromise(minutes(input("media.render", { projectId: "01P", from: "0", to: "90" })))).toEqual({ minutes: 1.5 });
    expect(s.asked).toHaveLength(1);
    // Other calls have no minutes.
    expect(await Effect.runPromise(minutes(input("media.look", { projectId: "01P", at: ["0"] })))).toEqual({});
  });

  test("render_pins_the_measured_head (#20): a commit after the policy's read does not reach the render, which gets that read", async () => {
    // A branch whose head moves on each read: rev 1 (the timeline 9 minutes long), then rev 2 (12 minutes).
    let rev = 0;
    const timeline = (end: number) => ({ id: "tl1", tracks: [{ items: [{ start: "0", duration: String(end) }] }] });
    const moving = {
      resolveBranch: (_p: string, ref: string) => Effect.succeed(ref === "main" ? "br0" : ref),
      snapshot: () => Effect.sync(() => ((rev += 1), { rev, project: { timelines: [timeline(rev === 1 ? 540 : 720)] } })),
    };
    const policy = commandRules(source([...EDITOR.rules, ...DEFAULT_RULES]), { get: (id) => (id === SESSION.id ? SESSION : undefined) }, { minutes: renderMinutes(moving) });
    const reached: Array<{ read: unknown; chain: unknown }> = [];
    const h = chainHarness({ 1: AGENT }, { projects: PROJECTS, policies: [policy] }, () => ({
      "media.render": (_payload: unknown, options: Record<string, unknown>) =>
        Effect.sync(() => {
          reached.push({ read: options.read, chain: chainOf(options)?.read });
          return { job: "j1" };
        }),
    }));
    // The policy measured 9 minutes at rev 1: let through, carrying that read to the handler.
    expect(Exit.isSuccess(await h.call(1, "media.render", render()))).toBe(true);
    const pinned = { projectId: "01P", ref: "main", branch: "br0", snapshot: { rev: 1, project: { timelines: [timeline(540)] } } };
    expect(reached).toEqual([{ read: pinned, chain: pinned }]);
    // The head has moved on (rev 2, 12 minutes): a render reading it again would be over the
    // limit. The next call is measured there and asks; the call let through never saw it.
    const asked = await h.call(1, "media.render", render());
    expect(Exit.isFailure(asked) && JSON.stringify(asked.cause)).toContain("APPROVAL_");
    expect(reached).toHaveLength(1);
    // A range needs no read: nothing is carried, the handler reads the head itself.
    expect(Exit.isSuccess(await h.call(1, "media.render", render({ from: "0", to: "60" })))).toBe(true);
    expect(reached[1]).toEqual({ read: undefined, chain: undefined });
  });

  test("render_read_carried_through_ask_paths (#20): a one-time grant and a dry run's ask carry the read; a plain ask carries none", async () => {
    const s = snapshots(720);
    const rules = (o: Parameters<typeof commandRules>[2] = {}) => commandRules(source([...EDITOR.rules, ...DEFAULT_RULES]), { get: (id) => (id === SESSION.id ? SESSION : undefined) }, { minutes: renderMinutes(s.deps), ...o });
    const read = { projectId: "01P", ref: "main", branch: "br0", snapshot: { rev: 1 } };
    // 12 minutes: the rule asks, and an ask carries nothing to a handler.
    expect(await Effect.runPromise(rules()(input("media.render", render())))).toEqual({ ask: expect.objectContaining({ rule: "default.render-long-draft" }) });
    // A dry run's ask lets it through (no card): with the read.
    expect(await Effect.runPromise(rules()(input("media.render", render({ dryRun: true }))))).toMatchObject({ allow: true, read });
    // A one-time grant a person gave for this call: with the read, and the grant's undo.
    const granted = await Effect.runPromise(rules({ grants: () => Effect.succeed({ undo: Effect.void }) })(input("media.render", render())));
    expect(granted).toMatchObject({ allow: true, read });
    expect(granted).toHaveProperty("undo");
  });

  test("run_policies_reads (#20): a later deny or ask drops the read, disagreeing reads leave none, agreeing ones stay", async () => {
    const at = (rev: number, ref = "main"): HeadRead => ({ projectId: "01P", ref, branch: "br0", snapshot: { rev, project: null } });
    const allow = (read?: HeadRead): PolicyRule => () => Effect.succeed({ allow: true, guard: { denyBranches: [] }, ...(read === undefined ? {} : { read }) });
    const run = (...rules: PolicyRule[]) => Effect.runPromise(runPolicies(rules, input("media.render", render())));
    expect(await run(allow(at(1)), allow())).toMatchObject({ allow: true, read: at(1) });
    expect(await run(allow(at(1)), allow(at(1)))).toMatchObject({ read: at(1) });
    // A later deny or ask ends the call: no read to carry.
    expect(await run(allow(at(1)), () => Effect.succeed({ deny: finError("RULE_DENIED", "no") }))).not.toHaveProperty("read");
    expect(await run(allow(at(1)), () => Effect.succeed({ ask: { reason: "a person first" } }))).toEqual({ ask: { reason: "a person first" } });
    // Two reads that disagree (another rev, another reference): none, whatever comes after.
    expect(await run(allow(at(1)), allow(at(2)))).not.toHaveProperty("read");
    expect(await run(allow(at(1)), allow(at(1, "br0")), allow(at(1)))).not.toHaveProperty("read");
  });

  test("render_named_from_media_render: the stale kind: render row is gone, a rule on render matches media.render", () => {
    expect(commandsOf("jobs.submit", { kind: "media.render", project: "01P", params: {} })).toEqual(["render", "rpc:jobs.submit"]);
    expect(commandsOf("jobs.submit", { kind: "render", project: "01P", params: {} })).toEqual(["rpc:jobs.submit"]);
    expect(commandsOf("media.render", { projectId: "01P" })).toEqual(["render", "rpc:media.render"]);
    const deny = new RuleSet([{ id: "x", effect: "deny", command: "render", layer: "local", source: "local", createdAt: 0 }]);
    expect(deny.decide(commandsOf("jobs.submit", { kind: "media.render" }), SESSION, NOTHING_RESOLVED).effect).toBe("deny");
    expect(deny.decide(commandsOf("jobs.submit", { kind: "media.look" }), SESSION, NOTHING_RESOLVED).effect).toBe("allow");
  });
});

describe("the removed unlicensedDownload (OD2)", () => {
  let dir: string;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "finisherd-rules-args-"));
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  const removed = { id: "p.asset", effect: "ask", command: "asset.add", where: { unlicensedDownload: true } };

  test("unlicensed_download_removed: no bundled role carries default.asset-add; an agent's asset add asks nothing by default", async () => {
    for (const [name, role] of BUNDLED_ROLES) {
      expect(role.rules.map((r) => r.id), name).not.toContain("default.asset-add");
      expect(role.rules.filter((r) => r.command === "asset.add" || r.command === "asset.*"), name).toEqual([]);
      for (const r of role.rules) expect(Object.keys(r.where ?? {}), `${name} ${r.id}`).not.toContain("unlicensedDownload");
      expect(new RuleSet([...role.rules, ...DEFAULT_RULES]).decide(commandsOf("tx.commit", { tx: { ops: [{ op: "asset.add" }] } }), SESSION, NOTHING_RESOLVED).effect, name).toBe("allow");
    }
    // Nothing resolves it any more: a `Resolved` that says so changes nothing.
    const said = { ...NOTHING_RESOLVED, unlicensedDownload: true } as Resolved;
    expect(new RuleSet(EDITOR.rules).decide(["asset.add"], SESSION, said).effect).toBe("allow");
    // The role files themselves, as shipped.
    for (const name of BUNDLED_ROLES.keys()) {
      const text = readFileSync(join(import.meta.dirname, "..", "src", "agent", "roles", `${name}.json`), "utf8");
      expect(text, name).not.toMatch(/unlicensedDownload|default\.asset-add/);
    }
  });

  test("project_rule_with_removed_key_refused_not_widened: the file is refused as unreadable, no rule on asset.add applies", () => {
    const body = JSON.stringify({ rules: [removed, { id: "p.ok", effect: "deny", command: "plugin.*" }] });
    writeFileSync(join(dir, RULES_FILE), body);
    // Untrusted: nothing applies, and the file is named as not rules.
    const untrusted = projectRules(dir, undefined);
    expect(untrusted).toMatchObject({ status: "untrusted", rules: [], reason: "invalidRules" });
    // Trusted as it was before the key was removed (same bytes): the unreadable stand-in (deny everything), never the ask widened to every asset.add.
    const trusted = projectRules(dir, { projectId: "01P", rulesHash: hashOf(Buffer.from(body)), trustedAt: 0, by: "console:owner" });
    expect(trusted.status).toBe("trusted");
    expect(trusted.reason).toBe("invalidRules");
    expect(trusted.rules).toEqual([expect.objectContaining({ id: "project.unreadable", effect: "deny", command: "**" })]);
    expect(trusted.rules.some((r) => r.command === "asset.add")).toBe(false);
    // A person cannot trust it as it is.
    mkdirSync(join(dir, "sd"));
    const control = openControlStore(join(dir, "sd"), { serverId: "sid", checkpoint: false });
    try {
      const store = new RuleStore(control.db);
      expect(() => trustProject(store, "01P", dir, hashOf(Buffer.from(body)), "console:owner", 0)).toThrow(expect.objectContaining({ code: "INVALID_REQUEST" }));
      expect(store.trustOf("01P")).toBeUndefined();
    } finally {
      void control.close();
    }
    // The settings layers decode it strictly too: the layer is unreadable, never an unconditional ask.
    const settings = join(dir, "settings.json");
    writeFileSync(settings, JSON.stringify({ agents: { rules: [removed] } }));
    expect(settingsRules(settings, "user", "settings.json")).toEqual([expect.objectContaining({ id: "user.unreadable", effect: "deny", command: "**" })]);
  });

  describe("stored rows", () => {
    let control: ControlStore;
    beforeEach(() => {
      mkdirSync(join(dir, "sd"));
      control = openControlStore(join(dir, "sd"), { serverId: "sid", checkpoint: false });
    });
    afterEach(async () => {
      await control.close();
    });

    test("stored_rule_with_removed_key_not_widened: a stored row naming it is refused at load", () => {
      const store = new RuleStore(control.db);
      // A row written before the key was removed (no RPC writes one now).
      control.db
        .prepare(`INSERT INTO agent_rules (id, projectId, sessionId, effect, command, "where", source, createdBy, createdAt) VALUES (?, ?, NULL, 'ask', 'asset.add', ?, 'agent.rules.add', 'console:owner', 1)`)
        .run("01OLD", "01P", JSON.stringify({ mode: "draft", unlicensedDownload: true }));
      store.add({ id: "01NEW", effect: "deny", command: "plugin.*", projectId: "01P", source: "agent.rules.add", createdAt: 2 });
      const rules = store.applicable("01P", undefined);
      const old = rules.find((r) => r.id === "01OLD");
      // Refused, not read as `ask asset.add {mode: draft}`: it stands as a deny of everything until a person removes it.
      expect(old).toMatchObject({ effect: "deny", command: "**", projectId: "01P", layer: "local", refused: "whereInvalid" });
      expect(rules.find((r) => r.id === "01NEW")?.refused).toBeUndefined();
      expect(old?.where).toBeUndefined();
      expect(rules.find((r) => r.id === "01NEW")).toMatchObject({ effect: "deny", command: "plugin.*" });
      expect(store.get("01OLD")).toMatchObject({ effect: "deny", command: "**" });
      // It can be removed like any other.
      expect(store.remove("01OLD")).toBe(true);
      expect(store.applicable("01P", undefined).map((r) => r.id)).toEqual(["01NEW"]);
    });
  });
});

describe("on a server", () => {
  let tmp: string;
  let server: AgentServer;
  beforeEach(() => {
    tmp = mkdtempSync(join(tmpdir(), "fin-rargs-"));
    mkdirSync(join(tmp, "sd"), { recursive: true, mode: 0o700 });
    server = new AgentServer(join(tmp, "sd"));
  });
  afterEach(async () => {
    await server.stop();
    rmSync(tmp, { recursive: true, force: true });
  });

  test("agent.rules.add naming the removed key is refused, never stored widened", async () => {
    await server.start();
    const local = await server.local();
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
    const opened = await open(server.core, local, projectId);
    const owner = await server.console();
    const before = ok<{ rules: Rule[] }>(await owner.call("agent.rules.list", { projectId })).rules.length;
    const added = await confirmed(owner, "agent.rules.add", { effect: "ask", command: "asset.add", where: { unlicensedDownload: true }, projectId });
    expect(code(added)).toBe("INVALID_REQUEST");
    const mixed = await confirmed(owner, "agent.rules.add", { effect: "deny", command: "asset.add", where: { mode: "draft", unlicensedDownload: true }, projectId });
    expect(code(mixed)).toBe("INVALID_REQUEST");
    expect(ok<{ rules: Rule[] }>(await owner.call("agent.rules.list", { projectId })).rules).toHaveLength(before);
    // The known keys still go in.
    ok(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "render", where: { minutesOver: 30 }, sessionId: opened.session.id }));
    // A row stored before the key was removed is listed as what it now is, and why.
    const control = openControlStore(server.serverData, { serverId: serverIdentity(server.serverData).id, checkpoint: false });
    try {
      control.db
        .prepare(`INSERT INTO agent_rules (id, projectId, sessionId, effect, command, "where", source, createdBy, createdAt) VALUES ('01OLDROW', ?, NULL, 'ask', 'asset.add', ?, 'agent.rules.add', 'console:owner', 1)`)
        .run(projectId, JSON.stringify({ unlicensedDownload: true }));
    } finally {
      await control.close();
    }
    const listed = ok<{ rules: Array<Rule & { refused?: string }> }>(await owner.call("agent.rules.list", { projectId })).rules.find((r) => r.id === "01OLDROW");
    expect(listed).toMatchObject({ effect: "deny", command: "**", refused: "whereInvalid" });
  });
});
