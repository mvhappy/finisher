// The stray-call backstop for Codex, in both modes (plan 7E Task 10; auto-modes plan AM-3, AM-4,
// AM-17, Q4(a); owner D2b). The session (`session.ts`) hands it each item Codex completes,
// before the item is mapped; it answers whether the call was stray, or which decision of the
// CLI's own to record for it.
//
// - **A completion** is an item Codex reports `completed` or `failed` (it ran: a command that
//   exited non-zero, a patch that failed to apply part-way), or with a status this pin does not
//   know (fail closed). `declined` and `inProgress` are not: the call did not run.
// - **Stray** (AM-4; the session stops the instance: `notice {unapprovedTool}`, the turn failed
//   `PROVIDER_PROTOCOL {reason: "unapprovedTool"}`, the group killed), the first that holds:
//   1. `outsideLaunch`: its tool is outside what the instance was launched with: a command for
//      a role that runs none (`CodexTools.commands`), a patch for a role that writes none
//      (`patches`: no 0.167.0 key removes `apply_patch`, so in auto mode one could run unasked),
//      a web search with it off. Stray even when allowed.
//   2. `notAllowed`: Finisher was asked about the item (any approval request naming it) and
//      allowed none (denied, still waiting, withdrawn or expired).
//   3. `guardianDenied`: the guardian's last review of the item did not approve it and Finisher
//      allowed none. *Not in AM-4's list* (Task 10's call, fail closed): Codex ran past its
//      own reviewer's denial, as a CLI that runs past Finisher's deny does.
//   4. `unapproved`, manual mode only: a command or patch with no request Finisher allowed,
//      unless it is a command on Codex's known-safe list (`known-safe.ts`, AM-17: empty on
//      0.167.0, so every such command is stray there). Every patch asks under `untrusted`.
// - **Recorded, not stray** (AM-3): in manual mode a known-safe command is `harnessDecision
//   {decision: "allow", by: "harness"}` (Q4(a), owner, 2026-11-18). In auto mode a command or
//   patch Finisher was never asked about and the guardian did not review ran because Codex's
//   sandbox permitted it: `harnessDecision {decision: "allow", by: "harness"}` (the stream does
//   not say more). A call the guardian reviewed already has the guardian's decision, so nothing
//   more is recorded. Each is emitted before the item's `toolCompleted`.
// - **Not routed:** the user's own MCP tools (`mcpToolCall`, owner 2026-11-14) and a web search
//   with it on: no request ever names them, so only rule 1 applies.
import type { ProviderEvent } from "@finisher/contracts";
import * as P from "./generated/protocol.ts";
import { isKnownSafe } from "./known-safe.ts";
import type { CodexMode, CodexTools } from "./launch.ts";
import type { KnownNotification } from "./rpc.ts";

type Item = Extract<KnownNotification, { method: "item/completed" }>["params"]["item"];

/** What Finisher's own approval requests say of an item (`permissions.ts`'s port). */
export interface Asked {
  /** Finisher was asked about this item (an approval request named it). */
  asked(itemId: string): boolean;
  /** Finisher allowed a request for this item. */
  allowed(itemId: string): boolean;
}

/** A stray call (module docs). */
export interface Stray {
  readonly tool: string;
  readonly itemId: string;
  readonly why: "outsideLaunch" | "notAllowed" | "guardianDenied" | "unapproved";
}

export type Verdict = { readonly stray: Stray } | { readonly events: ProviderEvent[] };

const nameOf = (v: unknown): string => (v instanceof P.UnknownMember ? v.name : typeof v === "string" ? v : "unknown");
const NOT_RUN: ReadonlySet<string> = new Set(["declined", "inProgress"]);

/**
 * A command line as words, or null when it is not plain: unquoted words, `'…'`, and `"…"` without
 * `$`, a backquote or a backslash. Anything else (an operator, an expansion) is not split: such a
 * line is never known-safe (AM-17 fails closed).
 */
export function argvOf(line: string): string[] | null {
  const out: string[] = [];
  let word: string | null = null;
  for (let i = 0; i < line.length; i++) {
    const c = line[i]!;
    if (c === " " || c === "\t") {
      if (word !== null) out.push(word);
      word = null;
      continue;
    }
    if (c === "'" || c === '"') {
      const end = line.indexOf(c, i + 1);
      if (end === -1) return null;
      const text = line.slice(i + 1, end);
      if (c === '"' && /[$`\\]/.test(text)) return null;
      word = (word ?? "") + text;
      i = end;
      continue;
    }
    if (!/[A-Za-z0-9_./=:,@%+-]/.test(c)) return null;
    word = (word ?? "") + c;
  }
  if (word !== null) out.push(word);
  return out;
}

/** One instance's backstop (module docs). */
export class CodexBackstop {
  readonly #mode: CodexMode;
  readonly #tools: Pick<CodexTools, "commands" | "patches" | "webSearch">;
  readonly #asked: Asked;
  readonly #knownSafe: (argv: readonly string[]) => boolean;
  /** The guardian's last verdict on each item it reviewed. */
  readonly #reviews = new Map<string, boolean>();

  constructor(o: { readonly mode: CodexMode; readonly tools: Pick<CodexTools, "commands" | "patches" | "webSearch">; readonly asked: Asked; readonly knownSafe?: (argv: readonly string[]) => boolean }) {
    this.#mode = o.mode;
    this.#tools = o.tools;
    this.#asked = o.asked;
    this.#knownSafe = o.knownSafe ?? isKnownSafe;
  }

  /** A guardian review completed (its `harnessDecision`): the item's last verdict. */
  reviewed(e: ProviderEvent): void {
    if (e.type === "harnessDecision" && e.by === "guardian") this.#reviews.set(e.providerId, e.decision === "allow");
  }

  /** The verdict on `item`, completed (module docs). */
  completed(item: Item): Verdict {
    if (item instanceof P.UnknownMember) return { events: [] };
    const routed = item.type === "commandExecution" || item.type === "fileChange";
    if (!routed && item.type !== "webSearch") return { events: [] };
    if (routed && NOT_RUN.has(nameOf(item.status))) return { events: [] };
    const tool = item.type === "commandExecution" ? "shell" : item.type === "fileChange" ? "apply_patch" : "WebSearch";
    const stray = (why: Stray["why"]): Verdict => ({ stray: { tool, itemId: item.id, why } });
    const launched = item.type === "commandExecution" ? this.#tools.commands : item.type === "fileChange" ? this.#tools.patches : this.#tools.webSearch;
    if (!launched) return stray("outsideLaunch");
    if (!routed) return { events: [] };
    const id = item.id;
    if (this.#asked.allowed(id)) return { events: [] };
    if (this.#asked.asked(id)) return stray("notAllowed");
    const review = this.#reviews.get(id);
    if (review === false) return stray("guardianDenied");
    if (review === true) return { events: [] };
    const harness: ProviderEvent = { type: "harnessDecision", providerId: id, decision: "allow", by: "harness" };
    if (this.#mode === "auto") return { events: [harness] };
    if (item.type === "commandExecution") {
      const argv = argvOf(item.command);
      if (argv !== null && this.#knownSafe(argv)) return { events: [harness] };
    }
    return stray("unapproved");
  }
}
