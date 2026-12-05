// The action references' mint and gate in isolation (plan 8K Task 10; first-class spec §5.4,
// §5.15): where `actions.ts` mints a surface's and a card's references (the revision their state
// was made at), the card's refusals, the render's one shared copy of its state (`action-bind.ts`),
// the direct lookup of an input's ids, and the gate's confirmation tokens under an injected clock
// (`confirm.ts`: one open token per write, the bound that never drops a confirmed run). Every
// dependency is a fake; `plugin-ui-confirm.test.ts` runs the same paths end to end.
import type { FinError, JobView, Principal } from "@finisher/contracts";
import type { PluginCommandRunResult, PluginUiCard, UiContributions } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { describe, expect, expectTypeOf, test } from "vitest";
import { finError } from "../src/errors.ts";
import type { commandHandlers } from "../src/plugins/host/command-rpc.ts";
import type { CommandEntry } from "../src/plugins/host/commands.ts";
import type { InstalledFull } from "../src/plugins/tables.ts";
import type { actHandlers } from "../src/plugins/ui/act-rpc.ts";
import { missingIds, treeActions, withPointer } from "../src/plugins/ui/action-bind.ts";
import { type ActionRecord, makeActionRefs } from "../src/plugins/ui/action-ref.ts";
import { makeActionMint, seenOf } from "../src/plugins/ui/actions.ts";
import { type Caller, CONFIRM_TOKEN_TTL_MS, makeUiGate, RETRY_FLOOR_MS, TOKENS_PER_CONNECTION } from "../src/plugins/ui/confirm.ts";
import { makeUiDocuments, uiWorkerResult } from "../src/plugins/ui/documents.ts";
import { servable } from "../src/plugins/ui/render.ts";
import { until } from "./support/jobs.ts";

const ID = "@test/probe";
const ROW = { id: ID, version: "1.0.0", treeHash: "t1", enabled: true, state: "active", kind: "code" } as unknown as InstalledFull;
const GEN = { incarnation: "i1", n: 0 };
const PERSON: Principal = { kind: "device", id: "01D0000000000000000000000D", scopes: ["project.read", "project.write"], projects: "*", branches: "*", human: true };
const READER: Principal = { ...PERSON, id: "01D0000000000000000000000E", scopes: ["project.read", "jobs.read"] };
const CARD_STATE = { type: "object", required: ["out"] };
const UI = {
  surfaces: {
    panes: [{ id: "takes", tree: [{ type: "button", command: { name: "write", args: { out: { state: "/out" } } } }], state: {} }],
    cards: [{ for: "look", state: CARD_STATE, tree: [{ type: "button", command: { name: "write", args: { out: { state: "/out" } } } }] }],
  },
} as unknown as UiContributions;

const errorOf = (e: Exit.Exit<unknown, FinError>): FinError | undefined => (Exit.isSuccess(e) ? undefined : (Exit.findErrorOption(e) as { value?: FinError }).value);
const runExit = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromiseExit(e);
const okOf = <A>(e: Exit.Exit<A, FinError>): A => {
  if (Exit.isSuccess(e)) return e.value;
  throw new Error(`expected success, got ${JSON.stringify(errorOf(e))}`);
};

/** A `look` run of `owner` that succeeded with `value`, on branch `br-main` at rev 5 in `GEN`. */
const lookJob = (over: Partial<JobView> & { readonly params?: object } = {}): JobView =>
  ({
    id: "01J0000000000000000000000J",
    kind: "plugin.command",
    state: "succeeded",
    project: "p1",
    owner: { kind: "device", id: PERSON.id },
    via: { plugin: `${ID}@1.0.0` },
    params: { command: "look", args: {}, project: "p1", branch: "br-main", rev: 5, generation: GEN },
    result: { kind: "data", value: { out: "w" } },
    ...over,
  }) as unknown as JobView;

function mintRig(o: { job?: JobView; row?: Partial<InstalledFull>; head?: { rev: number; generation?: unknown }; later?: { rev: number }; problems?: boolean } = {}) {
  const refs = makeActionRefs();
  let reads = 0;
  const mint = makeActionMint({
    refs,
    installed: (id) => (id === ID ? ({ ...ROW, ...o.row } as InstalledFull) : undefined),
    uiOf: () => Effect.succeed(UI),
    grantsDigestOf: () => "g",
    resolveBranch: (_p, b) => (b === "main" ? Effect.succeed("br-main") : b === "side" ? Effect.succeed("br-side") : Effect.fail(finError("BRANCH_NOT_FOUND", "no", { branch: b }))),
    // `later`: the head every read after the first finds (a commit while the render ran).
    snapshot: () => Effect.sync(() => ({ rev: reads++ > 0 && o.later !== undefined ? o.later.rev : (o.head?.rev ?? 7), generation: o.head?.generation ?? GEN })),
    engine: { get: (id: string) => (o.job !== undefined && id === o.job.id ? Effect.succeed(o.job) : Effect.fail(finError("JOB_NOT_FOUND", "no", { job: id }))) } as never,
    stateProblems: () => (o.problems === true ? [{ path: "/out", reason: "required", message: "out is required" }] : []),
  });
  return { refs, mint };
}

const live = (refs: ReturnType<typeof makeActionRefs>, ref: string): ActionRecord => {
  const l = refs.get(ref);
  if (l === undefined || !("live" in l)) throw new Error("not live");
  return l.live;
};

describe("a card's references and refusals", () => {
  const ask = (m: ReturnType<typeof mintRig>, viewer: Principal = PERSON, more: object = {}) => runExit(m.mint.card({ conn: "socket:2", principal: viewer }, { projectId: "p1", job: "01J0000000000000000000000J", ...more }));

  test("minted at the run's revision, never the head read now", async () => {
    const m = mintRig({ job: lookJob(), head: { rev: 7 } });
    const card = await ask(m);
    if (!Exit.isSuccess(card)) throw new Error(JSON.stringify(errorOf(card)));
    const got: PluginUiCard = card.value;
    expect(got.actions).toHaveLength(1);
    expect(live(m.refs, got.actions[0]!.actionRef)).toMatchObject({ rev: 5, generation: GEN, branch: "br-main", args: { out: "w" }, origin: { kind: "person" } });
  });

  test("a run in a history the branch has left, or naming no generation: the card, with no references", async () => {
    const regrown = mintRig({ job: lookJob(), head: { rev: 9, generation: { incarnation: "i1", n: 1 } } });
    const params = { command: "look", args: {}, project: "p1", branch: "br-main", rev: 5 };
    for (const m of [regrown, mintRig({ job: lookJob({ params } as never), head: { rev: 9 } })]) {
      const card = await ask(m);
      expect(Exit.isSuccess(card) && card.value.actions).toEqual([]);
      expect(Exit.isSuccess(card) && JSON.parse(card.value.documentJson)).toEqual({ out: "w" });
      expect(m.refs.sizes().live).toBe(0);
    }
  });

  test("another person's job without jobs.read is NOT_FOUND, as an unknown one; with it, the card", async () => {
    const m = mintRig({ job: lookJob({ owner: { kind: "device", id: "01D0000000000000000000000X" } as JobView["owner"] }) });
    expect(errorOf(await ask(m))).toMatchObject({ code: "NOT_FOUND", details: { kind: "card" } });
    expect(errorOf(await ask(mintRig(), PERSON))).toMatchObject({ code: "NOT_FOUND", details: { kind: "card" } });
    expect(Exit.isSuccess(await ask(m, READER))).toBe(true);
  });

  test("another project, another branch, a run that did not succeed with data or is no command: NOT_FOUND", async () => {
    const refused: Array<[JobView, object]> = [
      [lookJob({ project: "p2" }), {}],
      [lookJob(), { branch: "side" }],
      [lookJob({ state: "failed" }), {}],
      [lookJob({ state: "running", result: undefined } as never), {}],
      [lookJob({ result: { kind: "tx", ops: [] } } as never), {}],
      [lookJob({ kind: "plugin.ui" }), {}],
    ];
    for (const [job, more] of refused) {
      const m = mintRig({ job });
      expect(errorOf(await ask(m, PERSON, more))).toMatchObject({ code: "NOT_FOUND", details: { kind: "card" } });
      expect(m.refs.sizes().live).toBe(0);
    }
  });

  test("the plugin updated, disabled or gone since the run: NOT_FOUND", async () => {
    for (const row of [{ version: "1.1.0" }, { enabled: false }, { state: "disabled" }] as Array<Partial<InstalledFull>>) {
      expect(errorOf(await ask(mintRig({ job: lookJob(), row })))).toMatchObject({ code: "NOT_FOUND", details: { kind: "card" } });
    }
  });

  test("a result that does not fit the card's state is UI_STATE_INVALID; a command with no card UI_SURFACE_UNKNOWN", async () => {
    expect(errorOf(await ask(mintRig({ job: lookJob(), problems: true })))).toMatchObject({ code: "UI_STATE_INVALID", details: { plugin: ID, surface: "card:look", problems: [{ path: "/out", reason: "required" }] } });
    const other = lookJob({ params: { command: "write", args: {}, project: "p1", branch: "br-main", rev: 5, generation: GEN } } as never);
    expect(errorOf(await ask(mintRig({ job: other })))).toMatchObject({ code: "UI_SURFACE_UNKNOWN", details: { surface: "card:write" } });
  });
});

describe("a surface's references are minted where its state was made", () => {
  const req = { projectId: "p1", plugin: ID, surface: "takes" };
  const rendered = (at: { rev: number; generation: unknown } | undefined) => () => Effect.succeed({ out: { documentJson: JSON.stringify({ out: "w" }) }, ...(at === undefined ? {} : { at }) });

  test("a state older than the head: its revision; the head given to the render is the one read before it", async () => {
    const m = mintRig({ head: { rev: 9 } });
    let given: unknown;
    const out = await Effect.runPromise(m.mint.surface({ conn: "socket:2", principal: PERSON }, req, { kind: "person" }, (at) => ((given = at), rendered({ rev: 6, generation: GEN })())));
    expect(given).toEqual({ rev: 9, generation: GEN });
    expect(live(m.refs, out.actions![0]!.actionRef)).toMatchObject({ rev: 6, generation: GEN });
  });

  test("unknown: no references (fail closed); another generation's: that generation, which the gate ends", async () => {
    const m = mintRig({ head: { rev: 9 } });
    const none = await Effect.runPromise(m.mint.surface({ conn: "socket:2", principal: PERSON }, req, { kind: "person" }, rendered(undefined)));
    expect(none.actions).toBeUndefined();
    const old = { incarnation: "i1", n: 3 };
    const other = await Effect.runPromise(m.mint.surface({ conn: "socket:2", principal: PERSON }, req, { kind: "person" }, rendered({ rev: 12, generation: old })));
    expect(live(m.refs, other.actions![0]!.actionRef)).toMatchObject({ rev: 12, generation: old });
    expect(seenOf({ rev: 9, generation: GEN }, { rev: 12, generation: { n: 0, incarnation: "i1" } })).toEqual({ rev: 9, generation: GEN });
  });

  test("a render whose job read after a commit: minted at its job's pin, bounded by the head read after the render", async () => {
    const m = mintRig({ head: { rev: 9 }, later: { rev: 11 } });
    let given: unknown;
    const out = await Effect.runPromise(m.mint.surface({ conn: "socket:2", principal: PERSON }, req, { kind: "person" }, (at) => ((given = at), rendered({ rev: 11, generation: GEN })())));
    expect(given).toEqual({ rev: 9, generation: GEN });
    expect(live(m.refs, out.actions![0]!.actionRef)).toMatchObject({ rev: 11, generation: GEN });
    // Never past the head read after it.
    const ahead = mintRig({ head: { rev: 9 }, later: { rev: 10 } });
    const bounded = await Effect.runPromise(ahead.mint.surface({ conn: "socket:2", principal: PERSON }, req, { kind: "person" }, rendered({ rev: 11, generation: GEN })));
    expect(live(ahead.refs, bounded.actions![0]!.actionRef)).toMatchObject({ rev: 10, generation: GEN });
  });

  test("a render job's state is taken with its job's pin when it read one; none when it read nothing", () => {
    const docs = makeUiDocuments();
    const check = uiWorkerResult(docs, (job) => (job === "j1" ? { rev: 11, generation: GEN } : undefined));
    const job = (id: string) => ({ id, kind: "plugin.ui", host: { ui: { plugin: ID, surface: "takes", schema: { type: "object", properties: { a: { type: "integer" } }, additionalProperties: false } } } }) as unknown as JobView;
    check({ state: { a: 1 } }, job("j1"));
    check({ state: { a: 2 } }, job("j2"));
    expect(docs.take("j1")).toEqual({ ok: true, state: { a: 1 }, at: { rev: 11, generation: GEN } });
    expect(docs.take("j2")).toEqual({ ok: true, state: { a: 2 } });
  });

  test("no connection: no references, but the render is given the head", async () => {
    const m = mintRig({ head: { rev: 9 } });
    let given: unknown;
    const out = await Effect.runPromise(m.mint.surface(undefined, req, { kind: "person" }, (at) => ((given = at), rendered({ rev: 9, generation: GEN })())));
    expect(given).toEqual({ rev: 9, generation: GEN });
    expect(out.actions).toBeUndefined();
    expect(m.refs.sizes().live).toBe(0);
  });
});

describe("a kept state answers an ask given a head only when made there or later, in its generation", () => {
  test("servable", () => {
    const at = { rev: 7, generation: GEN };
    expect(servable({ state: 1, at }, at)).toBe(true);
    expect(servable({ state: 1, at: { rev: 8, generation: { n: 0, incarnation: "i1" } } }, at)).toBe(true);
    // Older (a commit since), made where nothing says (a put by a job that read no snapshot), before a rewind.
    expect(servable({ state: 1, at: { rev: 6, generation: GEN } }, at)).toBe(false);
    expect(servable({ state: 1 }, at)).toBe(false);
    expect(servable({ state: 1, at: { rev: 9, generation: { incarnation: "i1", n: 1 } } }, at)).toBe(false);
    // An ask given no head (no references to mint) takes any.
    expect(servable({ state: 1 }, undefined)).toBe(true);
  });
});

describe("binding", () => {
  test("a render's actions share one frozen copy of its state: 256 rows binding the whole state keep one", () => {
    const rows = Array.from({ length: 256 }, (_, n) => ({ n }));
    const doc = { big: "x".repeat(60_000), rows };
    const tree = [{ type: "list", items: { state: "/rows" }, item: { type: "button", command: { name: "write", args: { all: { state: "" }, row: { item: "" }, sel: { context: "selection.ids" } } } } }];
    const specs = treeActions(ID, "/surfaces/panes/0/tree", tree, doc, { projectId: "p1", branch: "br-main", client: { "selection.ids": ["a", "b"] } });
    expect(specs).toHaveLength(256);
    const first = specs[0]!.args;
    for (const s of specs) {
      expect(s.args["all"]).toBe(first["all"]);
      expect(s.args["sel"]).toBe(first["sel"]);
    }
    expect(specs[7]!.args["row"]).toBe((first["all"] as typeof doc).rows[7]);
    expect(Object.isFrozen(first["all"]) && Object.isFrozen((first["all"] as typeof doc).rows[3])).toBe(true);
    // The render's own document is not the copy (nothing of it is frozen).
    expect(first["all"]).not.toBe(doc);
    expect(Object.isFrozen(doc)).toBe(false);
  });

  test("withPointer follows and sets own properties only, never __proto__", () => {
    expect(withPointer({}, "/__proto__/polluted", 1)).toBeUndefined();
    expect(withPointer({ a: {} }, "/a/__proto__", 1)).toBeUndefined();
    expect(({} as Record<string, unknown>)["polluted"]).toBeUndefined();
    expect(withPointer({}, "/constructor/x", 1)).toEqual({ constructor: { x: 1 } });
    expect(withPointer({ a: [1] }, "/a/1", 2)).toEqual({ a: [1, 2] });
  });

  test("missingIds: every entity id fin-core's Project::entity_ids lists, in order", () => {
    const project = {
      timelines: [
        {
          id: "tl1",
          markers: [{ id: "m1" }],
          tracks: [{ id: "t1", transitions: [{ id: "x1" }], items: [{ id: "i1", effects: [{ id: "e1" }], masks: [{ id: "k1" }], link: "lk1", keyframes: { opacity: [{ id: "f1" }] } }] }],
        },
      ],
      bins: { b1: {} },
      assets: { a1: {} },
      styles: { s1: {} },
    };
    const all = ["tl1", "m1", "t1", "x1", "i1", "e1", "k1", "lk1", "f1", "b1", "a1", "s1"];
    expect(missingIds(project, all)).toEqual([]);
    expect(missingIds(project, ["gone", "i1", "toString", "gone", "__proto__"])).toEqual(["gone", "toString", "gone", "__proto__"]);
    expect(missingIds({}, ["t1"])).toEqual(["t1"]);
  });
});

describe("the gate's tokens", () => {
  /** A gate over one live reference per write; `hold` keeps each run going until `release`. */
  function gateRig() {
    let now = 1_000_000;
    let tokenN = 0;
    const refs = makeActionRefs();
    const base = { conn: "socket:2", principal: { kind: PERSON.kind, id: PERSON.id }, origin: { kind: "person" } as const, plugin: { id: ID, version: "1.0.0", treeHash: "t1", grants: "g" }, projectId: "p1", branch: "br-main", rev: 5, generation: GEN };
    const ref = (i: number) => refs.mint({ ...base, site: { kind: "pane", id: `s${i}` } }, [{ pointer: "/x", items: [], command: "write", args: {}, inputs: [{ name: "/title", pointer: "/title", ids: false }] }])[0]!.actionRef;
    const entry = { info: { name: `plugin:${ID}/write`, title: "cmd.write", writes: true, plugin: ID, command: "write" }, row: ROW, grants: [], args: { validate: () => ({ ok: true }) } } as unknown as CommandEntry;
    const runs: Array<() => void> = [];
    const caller: Caller = {
      conn: "socket:2",
      principal: PERSON,
      run: () =>
        Effect.promise(
          () =>
            new Promise<PluginCommandRunResult>((resolve) => {
              runs.push(() => resolve({ outcome: "accepted", txId: `tx${runs.length}` } as PluginCommandRunResult));
            }),
        ),
    };
    const gate = makeUiGate({
      refs,
      edits: { allowed: () => false },
      installed: () => ROW,
      grantsDigestOf: () => "g",
      snapshot: () => Effect.succeed({ rev: 7, project: {}, generation: GEN }),
      resolve: () => Effect.succeed(entry),
      clock: () => now,
      mintToken: () => `tok${++tokenN}`,
    });
    const challenge = async (r: string, title?: string): Promise<string> => {
      const e = errorOf(await runExit(gate.act(caller, r, title === undefined ? {} : { "/title": title })));
      expect(e?.code).toBe("UI_CONFIRMATION_REQUIRED");
      return (e!.details as { token: string }).token;
    };
    const confirm = (r: string, token: string) => runExit(gate.confirm(caller, { actionRef: r, token }));
    /** Until `n` runs have reached the command (a confirmed run starts in its own fiber). */
    const ran = async (n: number): Promise<void> => void (await until(() => runs.length >= n));
    /** A panel instance's references, one per command (Task 17 mints these when it opens one). */
    const instance = (id: string, commands: ReadonlyArray<string>) =>
      void refs.mint({ ...base, site: { kind: "instance", instance: id } }, commands.map((command) => ({ pointer: "/surfaces/panels/0", items: [], command, args: {}, inputs: [] })));
    const challengeIn = async (id: string, command: string): Promise<string> => {
      const e = errorOf(await runExit(gate.actInstance(caller, id, { command })));
      expect(e?.code).toBe("UI_CONFIRMATION_REQUIRED");
      return (e!.details as { token: string }).token;
    };
    const confirmIn = (id: string, token: string) => runExit(gate.confirm(caller, { instance: id, token }));
    return { gate, ref, challenge, confirm, instance, challengeIn, confirmIn, runs, ran, caller, advance: (ms: number) => void (now += ms) };
  }

  test("a panel instance: a challenge ends the earlier unconfirmed token of the same command only, never another command's", async () => {
    const g = gateRig();
    g.instance("i-1", ["write", "other"]);
    const first = await g.challengeIn("i-1", "write");
    const other = await g.challengeIn("i-1", "other");
    const last = await g.challengeIn("i-1", "write");
    expect(g.gate.sizes().tokens).toBe(2);
    expect(errorOf(await g.confirmIn("i-1", first))).toMatchObject({ code: "UI_CONFIRMATION_INVALID", details: { reason: "unknown" } });
    // The other command's confirmation, which the person may be looking at, still runs.
    const done = g.confirmIn("i-1", other);
    await g.ran(1);
    g.runs[0]!();
    expect(Exit.isSuccess(await done)).toBe(true);
    const kept = g.confirmIn("i-1", last);
    await g.ran(2);
    g.runs[1]!();
    expect(Exit.isSuccess(await kept)).toBe(true);
  });

  test("a new challenge of a reference ends every earlier unconfirmed token of it, whatever its arguments; another reference's stands", async () => {
    const g = gateRig();
    const [a, b] = [g.ref(0), g.ref(1)];
    const other = await g.challenge(b);
    const first = await g.challenge(a);
    const titled = await g.challenge(a, "x");
    const last = await g.challenge(a, "y");
    expect(g.gate.sizes().tokens).toBe(2);
    for (const t of [first, titled]) expect(errorOf(await g.confirm(a, t))).toMatchObject({ code: "UI_CONFIRMATION_INVALID", details: { reason: "unknown" } });
    // A confirmed token is never ended by a challenge: a retry joins its run.
    const running = g.confirm(a, last);
    await g.ran(1);
    await g.challenge(a, "z");
    const again = g.confirm(a, last);
    g.runs[0]!();
    expect(Exit.isSuccess(await running)).toBe(true);
    expect(okOf(await again)).toEqual(okOf(await running));
    expect(g.runs).toHaveLength(1);
    // The other reference's token still runs.
    const done = g.confirm(b, other);
    await g.ran(2);
    g.runs[1]!();
    expect(Exit.isSuccess(await done)).toBe(true);
  });

  test("past the bound the oldest unconfirmed goes, never a running or answering one; with none to drop, UI_RATE_LIMITED", async () => {
    const g = gateRig();
    const held = [] as Array<{ ref: string; token: string; answer: Promise<Exit.Exit<PluginCommandRunResult, FinError>> }>;
    for (let i = 0; i < TOKENS_PER_CONNECTION - 1; i++) {
      const ref = g.ref(i);
      const token = await g.challenge(ref);
      held.push({ ref, token, answer: g.confirm(ref, token) });
    }
    const [b, c] = [g.ref(100), g.ref(104)];
    const open = await g.challenge(b);
    expect(g.gate.sizes().tokens).toBe(TOKENS_PER_CONNECTION);
    // A 33rd, of another reference: the one unconfirmed token goes.
    const next = await g.challenge(c);
    expect(errorOf(await g.confirm(b, open))).toMatchObject({ details: { reason: "unknown" } });
    // Confirm it too: now every token holds a run, and a challenge reserves nothing.
    held.push({ ref: c, token: next, answer: g.confirm(c, next) });
    await g.ran(TOKENS_PER_CONNECTION);
    const refused = errorOf(await runExit(g.gate.act(g.caller, g.ref(101))));
    expect(refused).toMatchObject({ code: "UI_RATE_LIMITED", details: { plugin: ID, method: "plugin.ui.act" } });
    expect((refused!.details as { retryAfterMs: number }).retryAfterMs).toBe(CONFIRM_TOKEN_TTL_MS);
    expect(g.gate.sizes().tokens).toBe(TOKENS_PER_CONNECTION);
    // Runs going past their tokens' life: when one ends no clock says, so a second at the least.
    g.advance(CONFIRM_TOKEN_TTL_MS + 5);
    expect(errorOf(await runExit(g.gate.act(g.caller, g.ref(105))))).toMatchObject({ code: "UI_RATE_LIMITED", details: { retryAfterMs: RETRY_FLOOR_MS } });
    g.advance(-(CONFIRM_TOKEN_TTL_MS + 5));
    // The runs end: their answers are joined for their life, then they may go.
    for (const r of g.runs) r();
    for (const h of held) expect(okOf(await g.confirm(h.ref, h.token))).toEqual(okOf(await h.answer));
    expect(errorOf(await runExit(g.gate.act(g.caller, g.ref(102))))?.code).toBe("UI_RATE_LIMITED");
    g.advance(CONFIRM_TOKEN_TTL_MS);
    expect(errorOf(await runExit(g.gate.act(g.caller, g.ref(103))))?.code).toBe("UI_CONFIRMATION_REQUIRED");
    expect(g.gate.sizes().tokens).toBe(TOKENS_PER_CONNECTION);
  });

  test("a running token past its life is kept until its run ends (the close still interrupts it)", async () => {
    const g = gateRig();
    const a = g.ref(0);
    const token = await g.challenge(a);
    const running = g.confirm(a, token);
    await g.ran(1);
    g.advance(CONFIRM_TOKEN_TTL_MS * 10);
    await g.challenge(g.ref(1));
    expect(g.gate.sizes().tokens).toBe(2);
    g.gate.closeConnection("socket:2");
    expect(Exit.isFailure(await running)).toBe(true);
    expect(g.gate.sizes()).toEqual({ tokens: 0, connections: 0 });
  });
});

describe("a surface write's answer", () => {
  /** What a handler's effect succeeds with. */
  type Answer<F> = F extends (...args: never[]) => Effect.Effect<infer A, unknown, unknown> ? A : never;
  type Act = ReturnType<typeof actHandlers>;

  test("is plugin.command.run's very result, the generated PluginCommandRunResult (ruling 2026-12-05, #919)", () => {
    expectTypeOf<Answer<Act["plugin.ui.act"]>>().toEqualTypeOf<PluginCommandRunResult>();
    expectTypeOf<Answer<Act["plugin.ui.confirm"]>>().toEqualTypeOf<PluginCommandRunResult>();
    expectTypeOf<Answer<ReturnType<typeof commandHandlers>["plugin.command.run"]>>().toEqualTypeOf<PluginCommandRunResult>();
  });
});
