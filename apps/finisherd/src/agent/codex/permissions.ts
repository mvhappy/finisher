// Codex's server requests through the runtime (plan 7E Task 10 as re-planned by the auto-modes
// plan §3.2 and §3.6; Gitea #294; Task 11 adds the runtime's cases on top): the one
// `CodexRequestPort` a Codex instance serves its requests through once its check passed
// (Decision 3's single `ServerRequestPort`).
//
// - **Approvals go to the runtime.** `item/commandExecution/requestApproval` (kinds `command` →
//   tool `shell`, `writeStdin` → `write_stdin`) and `item/fileChange/requestApproval` (tool
//   `apply_patch`) become `request {id, kind: approval, tool, input, providerId: itemId}`; the
//   runtime decides through 7B with `finalAsk` and `nativeShell` (`provider-requests.ts`
//   `HARNESS_POLICY`, derived from the session's harness), and nothing is answered here before
//   it has. In manual mode (`approvalsReviewer: "user"`) every command and patch asks; in auto
//   mode one arrives only where the guardian falls back to the client (unverified on the pin),
//   and meets the same policy.
//   - A command's input is `{command: string, cwd?, network?: {host, protocol}}` (#175: a string
//     command, as `permissions.ts`'s rule names and attribution read it); a request without a
//     command takes its item's (`item/started`), else it is declined.
//   - A patch's input is `{changes: [{path, kind: {type, move_path?}, diff}]}`: every change its
//     item named so far (`item/started` and each `item/fileChange/patchUpdated`, a path's latest
//     change; the request names only the item), so the path rules, the CLI-home check and the
//     lifts see every path (#175). A patch with a change kind this pin does not know is declined
//     (fail closed). A patch Finisher never saw start is declined; so is one
//     asking for a `grantRoot` (a write root for the rest of the session: no `accept` of
//     Finisher's ever widens what the sandbox gives; unverified on the pin, fail closed); so is
//     one for a role whose allow-set writes no file (`CodexTools.patches`: no 0.167.0 key
//     removes `apply_patch`), with `notice {toolNotAllowed}` and no card.
//   - A patch whose item changes while its card is open (`patchUpdated` names a change the card
//     did not show: a new path, or another kind or diff for a shown one) is declined though the
//     runtime allowed it, with `notice {providerRequestRefused, reason: "patchChangedWhileAsked"}`
//     (fail closed: the user allowed what the card showed, not what Codex would now write).
//     **S1, best effort**: it reads the changes the session has handled, and the session handles
//     notifications asynchronously (`session.ts` `#forwarded`), so a `patchUpdated` read but not
//     yet handled when the runtime answers passes it. **S2 is the guard**: the backstop's
//     `patchChanged` (`backstop.ts`) judges the item's completion against what the allowed card
//     showed and stops the instance, after Codex wrote the change.
//   - Codex's `reason` on a request is its `escalation {type: "codexReason", reason}`, on the
//     card's subject (as the Claude port's).
//   - `humanCommand` (it needs the `requiredHumanApproval` capability Finisher does not declare),
//     a kind this pin does not know, and a request for a call an earlier process of the session
//     announced (no re-run, Review Focus 5) are declined with a notice.
// - **Answers are `accept` or `decline` only.** Never `acceptForSession` or `cancel`, and never
//   `acceptWithExecpolicyAmendment` or `applyNetworkPolicyAmendment` (an exec-policy answer
//   writes `~/.codex/rules`, #294, #290): a remembered allow is a Finisher rule (7B Decision 12).
//   A deny's message is the runtime's and is not sent (Codex's answer has no message).
// - **Withdrawn.** Codex settling a request itself (`serverRequest/resolved`: the rpc interrupts
//   the handler) is `requestCancelled {id}`: the runtime expires its card, nothing is answered.
// - **Interrupt** (Decision 16): `interrupting` declines every open request first, so Codex is not
//   left waiting on Finisher; the run's close expires their cards. `closed`: nothing more is asked.
// - **Refused at once**, each with a notice: the legacy `execCommandApproval` /
//   `applyPatchApproval` (denied), `item/tool/call` (no dynamic tool is declared since D2b:
//   `success: false`), `item/permissions/requestApproval` (an empty grant),
//   `mcpServer/elicitation/request` (declined), `item/tool/requestUserInput` (no answers: no
//   user-input path for CLIs in v1); `account/chatgptAuthTokens/refresh`, `attestation/generate`
//   and any request this pin does not know are a JSON-RPC `-32601` (Finisher holds no tokens).
// - **What the backstop reads** (`backstop.ts`): `callbacks(itemId)`, every request that named the
//   item (one declined here included), each with its own decision (an item can have several: a
//   start, then each stdin write with `write_stdin_approval` on, keyed by `approvalId`) and, for a
//   patch, the paths and the changes (`changeDigest`) its card showed.
import type { FinError, ProviderEvent } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../../errors.ts";
import type { RuntimeAnswer } from "../adapter.ts";
import * as P from "./generated/protocol.ts";
import type { CodexTools } from "./launch.ts";
import type { KnownNotification, KnownServerRequest, ServerReply, ServerRequest, ServerRequestPort } from "./rpc.ts";

type Item = Extract<KnownNotification, { method: "item/started" }>["params"]["item"];

/** The port a Codex instance serves its requests through (module docs). */
export interface CodexRequestPort extends ServerRequestPort {
  /** The runtime's answer to a `request` event this port emitted; an error when none waits. */
  respond(id: string, a: RuntimeAnswer): FinError | null;
  /** Before `turn/interrupt` (Decision 16): every open request is declined now. */
  interrupting(): Promise<void>;
  /** The instance is gone: nothing more is asked. */
  closed(): void;
  /** Every request that named this item, in order, each with its decision (the backstop's). */
  callbacks(itemId: string): readonly Callback[];
}

/** One approval request for an item and Finisher's decision on it (module docs). */
export interface Callback {
  readonly approvalId: string | null;
  /** `command` also for a command request of a kind declined here (fail closed: a start). */
  readonly kind: "command" | "writeStdin" | "patch";
  /** Finisher accepted it (false: declined, still waiting, withdrawn or expired). */
  readonly allowed: boolean;
  /** A patch's paths and move paths as its card showed them. */
  readonly paths?: readonly string[];
  /** A patch's changes as its card showed them, each a `changeDigest`. */
  readonly shown?: readonly string[];
}

/** What makes a port for one instance: `emit` puts an event on that instance. */
export type RequestPortFactory = (emit: (e: ProviderEvent) => void) => CodexRequestPort;

const nameOf = (v: unknown): string => (v instanceof P.UnknownMember ? v.name : typeof v === "string" ? v : "unknown");
const clip = (s: string, n = 64) => s.slice(0, n);

type Change = ReturnType<typeof plainChanges>[number];
/** The patch change kinds this pin knows (a change of another kind is declined). */
const CHANGE_KINDS: ReadonlySet<string> = new Set(["add", "delete", "update"]);

/** What the session saw of each item: a patch's changes, a command's line (module docs). */
export class CodexItems {
  /** Per item, every change named so far by its path and move path (the latest change of each). */
  readonly #changes = new Map<string, Map<string, Change>>();
  readonly #commands = new Map<string, { readonly command: string; readonly cwd: string }>();

  /** An item's `item/started` or `item/completed`: its changes join the ones already named. */
  see(item: Item): void {
    if (item instanceof P.UnknownMember) return;
    if (item.type === "fileChange") this.updated(item.id, item.changes);
    else if (item.type === "commandExecution") this.#commands.set(item.id, { command: item.command, cwd: item.cwd });
  }

  /** `item/fileChange/patchUpdated`: a change drops no path an earlier one named (fail closed). */
  updated(itemId: string, changes: readonly P.FileUpdateChange[]): void {
    const known = this.#changes.get(itemId) ?? new Map<string, Change>();
    for (const c of plainChanges(changes)) known.set(JSON.stringify([c.path, c.kind.move_path ?? null]), c);
    this.#changes.set(itemId, known);
  }

  changes(itemId: string): Change[] | undefined {
    const known = this.#changes.get(itemId);
    return known === undefined ? undefined : [...known.values()];
  }

  /** Every path and move path the item's changes named, once each. */
  paths(itemId: string): string[] {
    return pathsOf(this.changes(itemId) ?? []);
  }

  command(itemId: string): { readonly command: string; readonly cwd: string } | undefined {
    return this.#commands.get(itemId);
  }
}

/** One change as a card shows it: its path, move path, kind and diff (what an allow covers). */
export const changeDigest = (c: Change): string => JSON.stringify([c.path, c.kind.move_path ?? null, c.kind.type, c.diff]);

/** Every path and move path of plain changes, once each. */
export function pathsOf(changes: readonly Change[]): string[] {
  const out = new Set<string>();
  for (const c of changes) {
    out.add(c.path);
    if (typeof c.kind.move_path === "string") out.add(c.kind.move_path);
  }
  return [...out];
}

/** A patch's changes as plain JSON (`{path, kind: {type, move_path?}, diff}`, #175). */
export function plainChanges(changes: readonly P.FileUpdateChange[]): { path: string; kind: { type: string; move_path?: string | null }; diff: string }[] {
  return changes.map((c) => {
    const k = c.kind as unknown;
    const type = k instanceof P.UnknownMember ? k.name : nameOf((k as { type?: unknown } | null)?.type);
    const move = (k as { move_path?: unknown } | null)?.move_path;
    const kind = { type, ...(move === undefined ? {} : { move_path: typeof move === "string" ? move : null }) };
    return { path: c.path, kind, diff: c.diff };
  });
}

export interface CodexPortOptions {
  readonly items: CodexItems;
  /** The role's tools (`codexTools`): a role that writes no file gets no patch card. */
  readonly tools: Pick<CodexTools, "patches">;
  /** Whether an item is a call an earlier process of the session announced. */
  readonly rerun?: (itemId: string) => boolean;
}

type Approval = Extract<KnownServerRequest, { method: "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" }>;

type Recorded = { -readonly [K in keyof Callback]: Callback[K] };

interface Waiting {
  readonly callback: Recorded;
  readonly itemId: string;
  answer: ((allow: boolean) => void) | null;
}

// Narrowed per method: each branch is one member of `ServerReply` (a union-typed `method` would
// make the checker relate the literal to every member).
const decision = (method: Approval["method"], allow: boolean): ServerReply => {
  const result = { decision: allow ? "accept" : "decline" } as const;
  return method === "item/fileChange/requestApproval" ? { method, result } : { method, result };
};
/** The longest reason of Codex's kept on a card (the contracts' cap is 4 KiB). */
const REASON_MAX = 1024;

/** One instance's port (module docs). */
export function codexPermissions(emit: (e: ProviderEvent) => void, o: CodexPortOptions): CodexRequestPort {
  const waiting = new Map<string, Waiting>();
  const callbacks = new Map<string, Recorded[]>();
  /** Records a request for `itemId`, not allowed until the runtime allows it. */
  const record = (r: Approval, itemId: string, changes?: readonly Change[]): Recorded => {
    const p = r.params as { approvalId?: unknown; kind?: unknown };
    const kind = r.method === "item/fileChange/requestApproval" ? "patch" : nameOf(p.kind) === "writeStdin" ? "writeStdin" : "command";
    const cb: Recorded = { approvalId: typeof p.approvalId === "string" ? p.approvalId : null, kind, allowed: false, ...(changes === undefined ? {} : { paths: pathsOf(changes), shown: changes.map(changeDigest) }) };
    callbacks.set(itemId, [...(callbacks.get(itemId) ?? []), cb]);
    return cb;
  };
  let generation = 0;
  let open = true;
  const refused = (method: string, reason: string, extra: Record<string, unknown> = {}) => {
    if (open) emit({ type: "notice", name: "providerRequestRefused", details: { harness: "codex", method: clip(method), reason, ...extra } });
  };

  /** A request that waits for the runtime's decision. */
  const ask = (r: Approval, itemId: string, tool: string, input: Record<string, unknown>, changes?: readonly Change[]): Effect.Effect<ServerReply> => {
    const callback = record(r, itemId, changes);
    if (!open) return Effect.succeed(decision(r.method, false));
    const id = `${String(r.id)}#${++generation}`;
    const w: Waiting = { callback, itemId, answer: null };
    waiting.set(id, w);
    const reason = r.params.reason;
    const escalation = typeof reason === "string" && reason !== "" ? { escalation: { type: "codexReason", reason: reason.slice(0, REASON_MAX) } } : {};
    return Effect.callback<ServerReply>((resume) => {
      w.answer = (allow) => resume(Effect.succeed(decision(r.method, allow)));
      emit({ type: "request", id, kind: "approval", tool, input, providerId: itemId, ...escalation });
      // Interrupted: Codex settled it itself (`serverRequest/resolved`) or the client stopped.
      return Effect.sync(() => {
        if (waiting.delete(id) && open) emit({ type: "requestCancelled", id });
      });
    });
  };

  const declined = (r: Approval, itemId: string, notice: ProviderEvent | null): Effect.Effect<ServerReply> => {
    record(r, itemId);
    if (notice !== null && open) emit(notice);
    return Effect.succeed(decision(r.method, false));
  };

  const command = (r: Extract<KnownServerRequest, { method: "item/commandExecution/requestApproval" }>): Effect.Effect<ServerReply> => {
    const p = r.params;
    const kind = p.kind == null ? "command" : nameOf(p.kind);
    if (kind === "humanCommand") return Effect.andThen(Effect.sync(() => refused(r.method, "humanCommand")), declined(r, p.itemId, null));
    if (kind !== "command" && kind !== "writeStdin") return Effect.andThen(Effect.sync(() => refused(r.method, "unknownKind", { kind: clip(kind) })), declined(r, p.itemId, null));
    if (o.rerun?.(p.itemId) === true) return declined(r, p.itemId, { type: "notice", name: "rerunRefused", details: { harness: "codex", itemId: clip(p.itemId) } });
    const seen = o.items.command(p.itemId);
    const line = typeof p.command === "string" ? p.command : seen?.command;
    if (line === undefined) return Effect.andThen(Effect.sync(() => refused(r.method, "noCommand")), declined(r, p.itemId, null));
    const cwd = typeof p.cwd === "string" ? p.cwd : seen?.cwd;
    const net = p.networkApprovalContext;
    const input = { command: line, ...(cwd === undefined ? {} : { cwd }), ...(net == null ? {} : { network: { host: net.host, protocol: nameOf(net.protocol) } }) };
    return ask(r, p.itemId, kind === "writeStdin" ? "write_stdin" : "shell", input);
  };

  const patch = (r: Extract<KnownServerRequest, { method: "item/fileChange/requestApproval" }>): Effect.Effect<ServerReply> => {
    const p = r.params;
    if (o.rerun?.(p.itemId) === true) return declined(r, p.itemId, { type: "notice", name: "rerunRefused", details: { harness: "codex", itemId: clip(p.itemId) } });
    if (!o.tools.patches) return declined(r, p.itemId, { type: "notice", name: "toolNotAllowed", details: { harness: "codex", tool: "apply_patch" } });
    if (typeof p.grantRoot === "string") return Effect.andThen(Effect.sync(() => refused(r.method, "grantRoot")), declined(r, p.itemId, null));
    const changes = o.items.changes(p.itemId);
    if (changes === undefined || changes.length === 0) return Effect.andThen(Effect.sync(() => refused(r.method, "unannouncedItem")), declined(r, p.itemId, null));
    const odd = changes.find((c) => !CHANGE_KINDS.has(c.kind.type));
    if (odd !== undefined) return Effect.andThen(Effect.sync(() => refused(r.method, "unknownChangeKind", { kind: clip(odd.kind.type) })), declined(r, p.itemId, null));
    return ask(r, p.itemId, "apply_patch", { changes }, changes);
  };

  const at = <A>(method: string, reply: A, reason = "refused") =>
    Effect.sync(() => {
      refused(method, reason);
      return reply;
    });

  const serve = (r: ServerRequest): Effect.Effect<ServerReply> => {
    switch (r.method) {
      case "item/commandExecution/requestApproval":
        return command(r);
      case "item/fileChange/requestApproval":
        return patch(r);
      case "execCommandApproval":
        return at(r.method, { method: r.method, result: { decision: { denied: { rejection: "Finisher answers no legacy approval request" } } } } as const, "legacy");
      case "applyPatchApproval":
        return at(r.method, { method: r.method, result: { decision: { denied: { rejection: "Finisher answers no legacy approval request" } } } } as const, "legacy");
      case "item/tool/call":
        return at(r.method, { method: r.method, result: { contentItems: [{ type: "inputText", text: "Finisher declares no dynamic tool: this call did not run." }], success: false } } as const, "unexpected");
      case "item/permissions/requestApproval":
        return at(r.method, { method: r.method, result: { permissions: {} } } as const, "emptyGrant");
      case "mcpServer/elicitation/request":
        return at(r.method, { method: r.method, result: { action: "decline" } } as const, "declined");
      case "item/tool/requestUserInput":
        return at(r.method, { method: r.method, result: { answers: {} } } as const, "noUserInput");
      case "unknown":
        return at(r.name, { error: { code: -32601, message: "Finisher does not answer this request" } });
      default:
        return at(r.method, { error: { code: -32601, message: "Finisher does not answer this request" } });
    }
  };

  /** A patch's item named a change its card did not show while the card was open (module docs). */
  const changedWhileAsked = (w: Waiting): boolean => {
    const shown = w.callback.shown;
    if (shown === undefined) return false;
    const seen = new Set(shown);
    if ((o.items.changes(w.itemId) ?? []).every((c) => seen.has(changeDigest(c)))) return false;
    refused("item/fileChange/requestApproval", "patchChangedWhileAsked", { itemId: clip(w.itemId) });
    return true;
  };

  return {
    // Lazy: nothing is recorded or emitted before the effect runs (the session runs it once the
    // notifications before the request are handled).
    request: (r: ServerRequest): Effect.Effect<ServerReply> => Effect.suspend(() => serve(r)),

    respond(id: string, a: RuntimeAnswer): FinError | null {
      const w = waiting.get(id);
      if (w === undefined || w.answer === null) return finError("INVALID_REQUEST", "no Codex request is waiting for this answer", { harness: "codex", id: clip(id) });
      if (a.kind !== "approval") return finError("PROVIDER_PROTOCOL", "a Codex approval request takes an approval", { harness: "codex", id: clip(id), kind: a.kind });
      waiting.delete(id);
      const allow = a.allow && !changedWhileAsked(w);
      w.callback.allowed = allow;
      w.answer(allow);
      return null;
    },

    interrupting: async () => {
      for (const [id, w] of [...waiting]) {
        waiting.delete(id);
        w.answer?.(false);
      }
    },

    closed: () => {
      open = false;
    },

    callbacks: (itemId) => callbacks.get(itemId) ?? [],
  };
}
