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
//   2. `notAllowed`: Finisher was asked to run the item (a command's start or a patch: each
//      approval callback is judged on its own, a stdin write's callback is not a start) and
//      allowed none (denied, still waiting, withdrawn or expired).
//   2a. `patchChanged`: Finisher allowed a patch, but its item named a change (`item/started`,
//      `item/fileChange/patchUpdated`, `item/completed`) no allowed card showed: a new path, or
//      another kind or diff for a shown path (`changeDigest`; fail closed). **S2, the guard** for a
//      change the answer's check (S1, `permissions.ts` `patchChangedWhileAsked`) missed: S1 reads
//      only the changes the session has handled, which lag what Codex sent (`#forwarded` is
//      async), so S1 is best effort; S2 runs after the write and stops the instance.
//   3. `guardianDenied`, auto mode only (the guardian is off in manual mode, so a review there
//      is ignored): the guardian's last review of the item did not approve it and Finisher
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
// - **A stdin write** (`item/commandExecution/terminalInteraction`, non-empty: `wrote`) is judged
//   when it arrives: once Finisher was asked about a write to the item, each write takes one
//   allowed `writeStdin` callback; a write with none left while one was declined (or is still
//   waiting) is stray `notAllowed` (tool `write_stdin`). Any other write with none left is stray
//   `unapproved` in manual mode (`launch.ts` forces `write_stdin_approval` on with `-c` for every
//   command role there, over the user's `config.toml`, and the probe reads it back on, so Codex
//   skipped the ask; S3: that 0.167.0 asks before every non-empty write is unverified signed in);
//   in auto mode it is not judged (the guardian's).
// - **Not routed:** the user's own MCP tools (`mcpToolCall`, owner 2026-11-14) and a web search
//   with it on: no request ever names them, so only rule 1 applies.
import type { ProviderEvent } from "@finisher/contracts";
import * as P from "./generated/protocol.ts";
import { isKnownSafe } from "./known-safe.ts";
import type { CodexMode, CodexTools } from "./launch.ts";
import { type Callback, changeDigest, type CodexItems, plainChanges } from "./permissions.ts";
import type { KnownNotification } from "./rpc.ts";

type Item = Extract<KnownNotification, { method: "item/completed" }>["params"]["item"];

/** What Finisher's own approval requests say of an item (`permissions.ts`'s port). */
export interface Asked {
  /** Every approval request that named this item, each with Finisher's decision. */
  callbacks(itemId: string): readonly Callback[];
}

/** A stray call (module docs). */
export interface Stray {
  readonly tool: string;
  readonly itemId: string;
  readonly why: "outsideLaunch" | "notAllowed" | "patchChanged" | "guardianDenied" | "unapproved";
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
  readonly #items: Pick<CodexItems, "changes"> | undefined;
  /** The guardian's last verdict on each item it reviewed (auto mode). */
  readonly #reviews = new Map<string, boolean>();
  /** Per command item, the allowed `writeStdin` callbacks its writes used up. */
  readonly #writes = new Map<string, number>();

  constructor(o: {
    readonly mode: CodexMode;
    readonly tools: Pick<CodexTools, "commands" | "patches" | "webSearch">;
    readonly asked: Asked;
    readonly knownSafe?: (argv: readonly string[]) => boolean;
    /** What the session saw of each item (every change a patch named). */
    readonly items?: Pick<CodexItems, "changes">;
  }) {
    this.#mode = o.mode;
    this.#tools = o.tools;
    this.#asked = o.asked;
    this.#knownSafe = o.knownSafe ?? isKnownSafe;
    this.#items = o.items;
  }

  /** A guardian review completed (its `harnessDecision`): the item's last verdict. */
  reviewed(e: ProviderEvent): void {
    if (this.#mode === "manual") return;
    if (e.type === "harnessDecision" && e.by === "guardian") this.#reviews.set(e.providerId, e.decision === "allow");
  }

  /** A non-empty write to command `itemId`'s stdin (module docs): stray, or null. */
  wrote(itemId: string): Verdict | null {
    const asked = this.#asked.callbacks(itemId).filter((c) => c.kind === "writeStdin");
    const used = this.#writes.get(itemId) ?? 0;
    if (used < asked.filter((c) => c.allowed).length) {
      this.#writes.set(itemId, used + 1);
      return null;
    }
    if (asked.some((c) => !c.allowed)) return { stray: { tool: "write_stdin", itemId, why: "notAllowed" } };
    return this.#mode === "manual" ? { stray: { tool: "write_stdin", itemId, why: "unapproved" } } : null;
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
    const starts = this.#asked.callbacks(id).filter((c) => c.kind !== "writeStdin");
    const allowed = starts.filter((c) => c.allowed);
    if (allowed.length > 0) {
      if (item.type !== "fileChange") return { events: [] };
      const shown = new Set(allowed.flatMap((c) => c.shown ?? []));
      const named = [...(this.#items?.changes(id) ?? []), ...plainChanges(item.changes)];
      return named.every((c) => shown.has(changeDigest(c))) ? { events: [] } : stray("patchChanged");
    }
    if (starts.length > 0) return stray("notAllowed");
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
