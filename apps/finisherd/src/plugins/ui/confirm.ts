// The one gate of surface writes (plan 8K Task 10; first-class spec §5.4, §5.14, §5.15):
// `plugin.ui.act {actionRef, inputs?}` and the shell's `plugin.ui.confirm {actionRef | instance,
// token}`, and Task 17's panel calls through an instance's reference (`actInstance`). In order:
// 1. **The reference check, first.** The reference is looked up in the server's record
//    (`action-ref.ts`): an empty one is `UI_ACTION_REF_INVALID {reason: missing}` (the schema
//    refuses a request without one), one never minted or forgotten `{reason: unknown}`; one minted for another
//    connection or principal `{reason: mismatch, field: connection}`; one ended `{reason: ended}`.
//    Then lazily: the plugin still installed, enabled and active at the version, tree and grants
//    it was rendered with, the project still offering it, the branch still on the history
//    generation it was rendered at; otherwise the reference ends here and is `ended`. Nothing
//    of the request but the reference is read for this: origin, plugin, command, arguments,
//    project, branch, revision and generation are the record's;
// 2. **the inputs**: each a name the action declares (`UI_INPUT_INVALID {name}` otherwise), ids
//    resolving on the record's branch, set at its pointer in the bound arguments, and the whole
//    checked against the command's schema: a problem under an input is that input's
//    `UI_INPUT_INVALID`, any other the command's `PLUGIN_COMMAND_ARGS`;
// 3. **the confirmation**: a `writes` command from an agent-originated reference (a reveal's, a
//    card's on an agent's result, an instance an agent revealed), or from a person's surface of
//    a plugin without the project's surfaces-edit record, is refused with
//    `UI_CONFIRMATION_REQUIRED {plugin, command, title, args, token, origin, via}`: a new
//    one-use 128-bit token, `CONFIRM_TOKEN_TTL_MS`, bound to the reference (or instance), the
//    plugin, command and the resolved arguments (the run uses the token's), the record's revision and
//    generation, the principal and the connection. A second `act` is challenged again, and its
//    token ends every earlier unconfirmed one of the same reference (through the same panel
//    instance, if any), whatever its arguments: one open token per write;
// 4. **the run**: `plugin.command.run`'s own (`command-run.ts`), as the principal on its
//    connection, at the record's revision (`seenRev`) and generation, held to the plugin version
//    and grants the record names (`pinned`: another is `ended`), with the record's
//    `clientContext`. A store `HISTORY_REWOUND` (a rewind between the check and the commit) is
//    answered `UI_ACTION_REF_INVALID {reason: ended}`; a stale `seenRev` is the store's own
//    `outcome: "conflict"` (arch D41).
// A confirm: the token unknown is `UI_CONFIRMATION_INVALID {reason: unknown}`; another
// connection's, principal's, reference's or instance's `mismatch`; one past its life `expired`;
// one already confirmed joins that run (its answer kept for the token's life: a confirmed write
// commits once). Otherwise the token is reserved synchronously, before anything is awaited, and
// its run (the reference check again, then step 4) is the one every later confirm of it joins.
// A connection's close drops its tokens and interrupts their runs. Tokens are bounded:
// `TOKENS_PER_CONNECTION`, the oldest unconfirmed going first for a new one; a confirmed token
// whose run is going, or whose answer a retry still joins (its life), never goes: with no other
// to drop, the challenge is refused `UI_RATE_LIMITED {retryAfterMs}` (at least a second), nothing reserved. An
// expired one is forgotten `EXPIRED_KEPT_MS` after its life, once its run has ended. An input's
// ids are looked up in the snapshot's own objects (`missingIds`), nothing serialized.
import { randomBytes } from "node:crypto";
import { type FinError, type Principal, samePrincipal } from "@finisher/contracts";
import type { PluginCommandRunRequest, PluginCommandRunResult } from "@finisher/core-types";
import { Effect, Exit, Fiber } from "effect";
import type { PluginAuthorization } from "../../agent/egress-authorization.ts";
import { finError } from "../../errors.ts";
import type { CommandEntry } from "../host/commands.ts";
import type { InstalledFull } from "../tables.ts";
import { missingIds, withPointer } from "./action-bind.ts";
import type { ActionRecord, ActionRefs } from "./action-ref.ts";
import type { UiEdits } from "./edit-record.ts";

/** A confirmation token's life (`fin_plugin_api` `CONFIRM_TOKEN_TTL_MS`). */
export const CONFIRM_TOKEN_TTL_MS = 60_000;
/** The most open tokens of one connection (the oldest goes). */
export const TOKENS_PER_CONNECTION = 32;
/** How long an expired token still answers `expired` before it is forgotten (`unknown`). */
export const EXPIRED_KEPT_MS = 60_000;
/** The least `retryAfterMs` of a challenge refused for want of room. */
export const RETRY_FLOOR_MS = 1_000;

type Result = PluginCommandRunResult;
type Problem = { readonly path: string; readonly reason: string; readonly message: string };

/** Who writes: the connection, its principal, and the command run that commits as it there (`command-rpc.ts`). */
export interface Caller {
  readonly conn: string;
  readonly principal: Principal;
  readonly run: (req: PluginCommandRunRequest, pinned: PluginAuthorization) => Effect.Effect<Result, FinError>;
}

export interface GateDeps {
  readonly refs: ActionRefs;
  readonly edits: Pick<UiEdits, "allowed">;
  readonly installed: (id: string) => InstalledFull | undefined;
  /** `grantsDigest` of the plugin's grants now. */
  readonly grantsDigestOf: (id: string) => string;
  readonly offer?: (projectId: string, pluginId: string) => Effect.Effect<void, FinError>;
  readonly snapshot: (projectId: string, branch: string) => Effect.Effect<{ readonly rev: number; readonly project: unknown; readonly generation?: unknown }, FinError>;
  /** The registry's entry of a command name, as `principal` may run it. */
  readonly resolve: (principal: Principal, name: string) => Effect.Effect<CommandEntry, FinError>;
  readonly clock?: () => number;
  readonly mintToken?: () => string;
}

interface Token {
  readonly conn: string;
  readonly who: string;
  readonly ref: string;
  readonly instance?: string;
  readonly plugin: string;
  readonly command: string;
  readonly args: Readonly<Record<string, unknown>>;
  readonly rev: number;
  readonly generation: string;
  readonly expiresAt: number;
  /** Its run, once confirmed: every later confirm joins it. */
  answer?: Promise<Exit.Exit<Result, FinError>>;
  fiber?: Fiber.Fiber<Result, FinError>;
  /** Its run ended (`answer` settled). */
  settled?: boolean;
}

const refInvalid = (reason: "missing" | "unknown" | "ended" | "mismatch", field?: "connection" | "command" | "target"): FinError =>
  finError(
    "UI_ACTION_REF_INVALID",
    reason === "ended" ? "that surface changed since it was shown; nothing ran" : reason === "mismatch" ? "that action is not this connection's; nothing ran" : "that action is unknown; nothing ran",
    { reason, ...(field === undefined ? {} : { field }) },
    "Show the surface again and repeat the action.",
  );
const confirmInvalid = (reason: "expired" | "unknown" | "mismatch"): FinError =>
  finError("UI_CONFIRMATION_INVALID", reason === "expired" ? "that confirmation expired; nothing ran" : "that confirmation is not valid here; nothing ran", { reason }, "Repeat the action to be asked again.");
const inputInvalid = (name: string, problems: ReadonlyArray<Problem>): FinError =>
  finError("UI_INPUT_INVALID", `the input ${name} does not fit its action; nothing ran`, { name, problems: [...problems] });

const whoOf = (p: Pick<Principal, "kind" | "id">): string => `${p.kind}:${p.id}`;
/** JSON with sorted keys (a generation's identity). */
const stable = (v: unknown): string =>
  v === null || typeof v !== "object" ? JSON.stringify(v) ?? "null" : Array.isArray(v) ? `[${v.map(stable).join(",")}]` : `{${Object.keys(v).sort().map((k) => `${JSON.stringify(k)}:${stable((v as Record<string, unknown>)[k])}`).join(",")}}`;
/** Where the write was started, for display (`via`). */
const viaOf = (r: ActionRecord): string =>
  r.site.kind === "menus" ? `menus:${r.pointer}` : r.site.kind === "card" ? `card:${r.site.job}` : r.site.kind === "instance" ? `panel:${r.command}` : `${r.site.kind}:${r.site.id}`;
const under = (path: string, pointer: string): boolean => path === pointer || path.startsWith(`${pointer}/`);

export function makeUiGate(d: GateDeps) {
  const clock = d.clock ?? Date.now;
  const mintToken = d.mintToken ?? (() => randomBytes(16).toString("hex"));
  const tokens = new Map<string, Token>();
  /** Connection → its tokens, oldest first. */
  const byConn = new Map<string, string[]>();

  const forget = (t: string): void => {
    const k = tokens.get(t);
    tokens.delete(t);
    if (k === undefined) return;
    const list = byConn.get(k.conn);
    const i = list?.indexOf(t) ?? -1;
    if (list !== undefined && i >= 0) list.splice(i, 1);
    if (list?.length === 0) byConn.delete(k.conn);
  };
  /** A confirmed token's run is going, or a retry still joins its answer. */
  const holding = (k: Token, now: number): boolean => k.answer !== undefined && (k.settled !== true || now < k.expiresAt);
  const prune = (): void => {
    const now = clock();
    for (const [t, k] of tokens) if (now >= k.expiresAt + EXPIRED_KEPT_MS && !holding(k, now)) forget(t);
  };
  /** Room for one more of `conn`'s tokens: the oldest unconfirmed goes, else the oldest not holding; how long until one may (none: there is room). */
  const room = (conn: string): number | undefined => {
    const list = byConn.get(conn) ?? [];
    if (list.length < TOKENS_PER_CONNECTION) return undefined;
    const now = clock();
    const drop = list.find((t) => tokens.get(t)?.answer === undefined) ?? list.find((t) => !holding(tokens.get(t)!, now));
    if (drop !== undefined) return (forget(drop), undefined);
    // A run past its token's life frees it when it ends, which no clock says: a second at least.
    return Math.max(RETRY_FLOOR_MS, Math.min(...list.map((t) => tokens.get(t)!.expiresAt - now)));
  };

  /** Step 1 (module docs): the live record `ref` names for `c`, still valid now, or why not. */
  const check = (c: Pick<Caller, "conn" | "principal">, ref: string): Effect.Effect<{ readonly r: ActionRecord; readonly entry: CommandEntry; readonly project: unknown }, FinError> =>
    Effect.gen(function* () {
      if (ref === "") return yield* Effect.fail(refInvalid("missing"));
      const found = d.refs.get(ref);
      if (found === undefined) return yield* Effect.fail(refInvalid("unknown"));
      if ("ended" in found) return yield* Effect.fail(found.ended.conn === c.conn ? refInvalid("ended") : refInvalid("mismatch", "connection"));
      const r = found.live;
      if (r.conn !== c.conn || !samePrincipal(r.principal, c.principal)) return yield* Effect.fail(refInvalid("mismatch", "connection"));
      const ended = (): Effect.Effect<never, FinError> => (d.refs.end(ref), Effect.fail(refInvalid("ended")));
      const row = d.installed(r.plugin.id);
      if (row === undefined || !row.enabled || row.state !== "active" || row.version !== r.plugin.version || row.treeHash !== r.plugin.treeHash || d.grantsDigestOf(r.plugin.id) !== r.plugin.grants) return yield* ended();
      if (d.offer !== undefined && (yield* Effect.result(d.offer(r.projectId, r.plugin.id)))._tag === "Failure") return yield* ended();
      const snap = yield* d.snapshot(r.projectId, r.branch);
      if (stable(snap.generation ?? null) !== stable(r.generation ?? null)) return yield* ended();
      const entry = yield* d.resolve(c.principal, `plugin:${r.plugin.id}/${r.command}`);
      if (entry.row.version !== r.plugin.version) return yield* ended();
      return { r, entry, project: snap.project };
    });

  /** Step 2: the bound arguments with the inputs set, checked, or why not. */
  const argsOf = (r: ActionRecord, entry: CommandEntry, inputs: Readonly<Record<string, unknown>>, project: unknown): Effect.Effect<Record<string, unknown>, FinError> =>
    Effect.gen(function* () {
      let args: Record<string, unknown> = structuredClone(r.args) as Record<string, unknown>;
      for (const [name, value] of Object.entries(inputs)) {
        const decl = r.inputs.find((i) => i.name === name);
        if (decl === undefined) return yield* Effect.fail(inputInvalid(name, [{ path: "", reason: "undeclared", message: `this action takes no input ${name}` }]));
        if (decl.ids) {
          const ids = typeof value === "string" ? [value] : Array.isArray(value) && value.every((v) => typeof v === "string") ? (value as string[]) : undefined;
          if (ids === undefined) return yield* Effect.fail(inputInvalid(name, [{ path: decl.pointer, reason: "type", message: "an id or a list of ids" }]));
          const missing = ids.length === 0 ? [] : missingIds(project, ids);
          if (missing.length > 0) return yield* Effect.fail(inputInvalid(name, [{ path: decl.pointer, reason: "notFound", message: `${missing.length} of its ids are not on the branch` }]));
        }
        const set = withPointer(args, decl.pointer, structuredClone(value));
        if (set === undefined) return yield* Effect.fail(inputInvalid(name, [{ path: decl.pointer, reason: "pointer", message: "its place in the arguments does not exist" }]));
        args = set;
      }
      const checked = entry.args.validate(args);
      if (checked.ok) return args;
      for (const i of r.inputs) {
        const mine = checked.problems.filter((p) => under(p.path, i.pointer));
        if (mine.length > 0) return yield* Effect.fail(inputInvalid(i.name, mine));
      }
      return yield* Effect.fail(finError("PLUGIN_COMMAND_ARGS", `the arguments of ${entry.info.name} do not match its schema`, { name: entry.info.name, problems: checked.problems }));
    });

  /** Step 4: the run as the record says; a rewind the store saw is the reference's end. */
  const runOf = (c: Caller, r: ActionRecord, args: Readonly<Record<string, unknown>>): Effect.Effect<Result, FinError> =>
    c
      .run(
        {
          name: `plugin:${r.plugin.id}/${r.command}`,
          projectId: r.projectId,
          branch: r.branch,
          args: args as PluginCommandRunRequest["args"],
          seenRev: r.rev,
          ...(r.generation == null ? {} : { seenGeneration: r.generation as NonNullable<PluginCommandRunRequest["seenGeneration"]> }),
          ...(r.clientContext == null ? {} : { clientContext: r.clientContext as NonNullable<PluginCommandRunRequest["clientContext"]> }),
        },
        { plugin: r.plugin.id, version: r.plugin.version, grants: r.plugin.grants, entry: r.command },
      )
      .pipe(
        Effect.catchIf(
          (e) => e.code === "HISTORY_REWOUND" || (e.code === "CONFLICT" && (e.details as { reason?: unknown } | undefined)?.reason === "pluginChanged"),
          () => (d.refs.end(r.ref), Effect.fail(refInvalid("ended"))),
        ),
      );

  /** Step 3: a new token for `r`'s write of `args` on `c` (every earlier unconfirmed one of the reference, through the same instance, ends), or why not. */
  const challenge = (c: Caller, r: ActionRecord, entry: CommandEntry, args: Record<string, unknown>, instance: string | undefined): FinError => {
    prune();
    const who = whoOf(c.principal);
    for (const t of [...(byConn.get(c.conn) ?? [])]) {
      const k = tokens.get(t)!;
      // The same write: its reference, through the same instance or none (a panel's other command is another write).
      if (k.answer === undefined && k.who === who && k.ref === r.ref && k.instance === instance) forget(t);
    }
    const wait = room(c.conn);
    if (wait !== undefined) return finError("UI_RATE_LIMITED", `this connection has ${TOKENS_PER_CONNECTION} confirmed writes still answering; try again in ${Math.ceil(wait / 1000)} s`, { plugin: r.plugin.id, method: "plugin.ui.act", retryAfterMs: wait });
    const token = mintToken();
    tokens.set(token, { conn: c.conn, who, ref: r.ref, ...(instance === undefined ? {} : { instance }), plugin: r.plugin.id, command: r.command, args, rev: r.rev, generation: stable(r.generation ?? null), expiresAt: clock() + CONFIRM_TOKEN_TTL_MS });
    const list = byConn.get(c.conn) ?? [];
    byConn.set(c.conn, list);
    list.push(token);
    const origin = r.origin.kind === "person" ? "person" : "agent";
    return finError(
      "UI_CONFIRMATION_REQUIRED",
      `${entry.info.name} changes the project; the person confirms it first`,
      { plugin: r.plugin.id, command: r.command, title: entry.info.title, args, token, origin, via: viaOf(r) },
      "Confirm the change to run it.",
    );
  };

  const act = (c: Caller, ref: string, inputs: Readonly<Record<string, unknown>> = {}, instance?: string): Effect.Effect<Result, FinError> =>
    Effect.gen(function* () {
      const { r, entry, project } = yield* check(c, ref);
      const args = yield* argsOf(r, entry, inputs, project);
      const needs = entry.info.writes && (r.origin.kind !== "person" || !d.edits.allowed(r.plugin.id, r.projectId));
      if (needs) return yield* Effect.fail(challenge(c, r, entry, args, instance));
      return yield* runOf(c, r, args);
    });

  /** The reserved run of a confirmed token: the reference checked again, then the write it binds. */
  const confirmed = (c: Caller, k: Token): Effect.Effect<Result, FinError> =>
    Effect.gen(function* () {
      const { r } = yield* check(c, k.ref);
      // The record a token was issued on is the one it runs (bound: its revision and generation).
      if (r.rev !== k.rev || stable(r.generation ?? null) !== k.generation || r.plugin.id !== k.plugin || r.command !== k.command) return yield* Effect.fail(confirmInvalid("mismatch"));
      return yield* runOf(c, r, k.args);
    });

  const confirm = (c: Caller, req: { readonly actionRef: string; readonly token: string } | { readonly instance: string; readonly token: string }): Effect.Effect<Result, FinError> =>
    Effect.suspend(() => {
      const k = tokens.get(req.token);
      if (k === undefined) return Effect.fail(confirmInvalid("unknown"));
      const named = "actionRef" in req ? k.instance === undefined && req.actionRef === k.ref : k.instance === req.instance;
      if (k.conn !== c.conn || k.who !== whoOf(c.principal) || !named) return Effect.fail(confirmInvalid("mismatch"));
      // Its answer is kept for its life, no longer.
      if (clock() >= k.expiresAt) return Effect.fail(confirmInvalid("expired"));
      if (k.answer === undefined) {
        // Reserved now, before anything is awaited: a confirm arriving meanwhile joins this run.
        const fiber = Effect.runFork(confirmed(c, k));
        k.fiber = fiber;
        k.answer = Effect.runPromise(Fiber.await(fiber));
        void k.answer.then(() => void (k.settled = true));
      }
      const answer = k.answer;
      return Effect.flatMap(Effect.promise(() => answer), (exit) => exit);
    });

  return {
    act,
    confirm,
    /** A panel's write through its instance (Task 17): the instance's reference for `want`, or `mismatch {field}`. */
    actInstance(c: Caller, instance: string, want: { readonly command: string } | { readonly target: string }, inputs: Readonly<Record<string, unknown>> = {}): Effect.Effect<Result, FinError> {
      const r = d.refs.ofInstance(c.conn, instance, want);
      return r === undefined ? Effect.fail(refInvalid("mismatch", "command" in want ? "command" : "target")) : act(c, r.ref, inputs, instance);
    },
    /** The connection closed: its references end, its tokens go and their runs are interrupted. */
    closeConnection(conn: string): void {
      d.refs.closeConnection(conn);
      for (const t of [...(byConn.get(conn) ?? [])]) {
        const k = tokens.get(t);
        if (k?.fiber !== undefined) Effect.runFork(Fiber.interrupt(k.fiber));
        forget(t);
      }
    },
    /** Counts, for the memory-bound tests. */
    sizes: () => ({ tokens: tokens.size, connections: byConn.size }),
  };
}

export type UiGate = ReturnType<typeof makeUiGate>;
