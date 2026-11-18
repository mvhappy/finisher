// Inferred attribution of a CLI agent's own shell calls (plan 7D Task 12, Decision 20; spec
// §12.3). Harness-neutral: Claude Code's `Bash` today, 7E's Codex shell through the same class
// (`shellToolsOf(harness)`, `permissions.ts`).
//
// A CLI's shell cannot be given `FIN_CALL` per tool call, so a commit its `fin` makes arrives
// with no call. The runtime ties it to a call by what it saw:
// - **The window** of a shell call opens when the adapter decodes the call's announcement (plan
//   7D/7E auto modes, AM-5: Claude Code's `Bash` `tool_use`, Codex's `item/started`), before the
//   line reaches the runtime: `announced`, keyed by `(sessionId, providerId)`, since a call a CLI
//   approves itself never reaches the runtime's allow and the CLI may run it before the runtime
//   has stored its node. The runtime binds it to its call when it stores the call node (`bind`,
//   through `journal`'s `toolCall`). It closes at its tool result (the live one, or the synthetic
//   one an interrupt or recovery writes: `journal`'s `toolResult`). A denied call (`denied`) runs
//   nothing, so its window matches no commit from then on; its result still ends it.
//   `allowed` (the runtime's allow, before its answer goes out: the 7D window) is a fallback that
//   opens a window only where none was announced for that call.
// - **The index is read once** (`ready`, which an adapter awaits at its open; `fin schema
//   commands` is cached per binary): a window announced before it is read is **pending**, treated
//   as opaque, and completed when the read resolves, so a commit meeting it is `ambiguous`, never
//   misattributed.
// - **The key** is the hash `fin` sends in its `fin-args-hash` header (`crates/fin/src/diag.rs`
//   `describe`: `{args, cmd, flags}` of the parse, BLAKE3 of its JSON). At the allow, each `fin`
//   run the command string shows statically (`shell-words.ts`) is read with `fin schema
//   commands` (`parsedArgs`) and hashed the same way.
// - **The match** (the chain's after stage, `reach.ts`, for a session's write with no `FIN_CALL`):
//   among the session's open windows, the candidates are those whose derived hashes hold the
//   request's and those that may run `fin` unseen (opaque: shell expansion, a script, an
//   interpreter). Exactly one candidate, matched by its hash: `inferred`, the commit carries
//   that call (a window not yet bound: `inferred` with no call on the commit, its txIds named on
//   the call's tool result). Several, or only opaque ones: `ambiguous`, no call on the commit, and the
//   txIds listed on every candidate's tool result. None (no window open, or none that could
//   run `fin`, e.g. a process an earlier call left in the background): `none`.
// - The header is the session's own word (only `agent` principals are matched): a session can
//   at worst misattribute its own commits among its own calls.
// - Windows live in memory: a restart closes every call (recovery writes their results), so
//   none is left open across one.
import type { Attribution } from "@finisher/core-types";
import { blake3Hex } from "@finisher/fin-node";
import type { FinCommand, FinFlag, FinIndex } from "../builtin/fin-tool.ts";
import { shellToolsOf } from "../permissions.ts";
import type { RuntimeJournal } from "../runtime-deps.ts";
import { finRuns } from "./shell-words.ts";

/** The header `fin` names its parse in (`ARGS_HASH_HEADER`). */
export const ARGS_HASH_HEADER = "fin-args-hash";
const HASH = /^blake3:[0-9a-f]{64}$/;

/** Shell tools whose commands are matched by default: Claude Code's (`shellToolsOf`, per harness). */
export const SHELL_TOOLS: ReadonlySet<string> = shellToolsOf("claudeCode");

/** What `fin`'s `describe` hashes: the command, the long flags given with their raw values, the positionals. */
export interface ParsedArgs {
  readonly args: readonly string[];
  readonly cmd: string;
  readonly flags: Readonly<Record<string, readonly string[]>>;
}

/** What is read of `fin schema commands`. */
export interface CommandIndex {
  readonly commands: ReadonlyArray<FinCommand>;
  readonly globals: ReadonlyArray<FinFlag>;
}

const findFlag = (flags: ReadonlyArray<FinFlag>, word: string): { flag: FinFlag; inline?: string } | undefined => {
  if (word.startsWith("--")) {
    const eq = word.indexOf("=");
    const flag = flags.find((f) => f.long === (eq < 0 ? word : word.slice(0, eq)));
    return flag && (eq < 0 ? { flag } : { flag, inline: word.slice(eq + 1) });
  }
  const flag = flags.find((f) => f.short === word);
  return flag && { flag };
};

/**
 * `argv` (the words after `fin`) as clap parses it, by the index: the command words with global
 * flags before or between them, then the command's flags by their value counts, `--` and the
 * positionals. Undefined where clap's reading cannot be known from the index (an unknown or
 * clustered flag, a word starting with `-` where a value goes, an open value count, a repeated
 * flag other than a list flag): no hash
 * is derived and the call is opaque.
 */
export function parsedArgs(argv: ReadonlyArray<string>, index: CommandIndex): ParsedArgs | undefined {
  const byName = new Map(index.commands.map((c) => [c.name, c]));
  const prefixes = new Set(index.commands.flatMap((c) => c.name.split(".").slice(0, -1).map((_, n, w) => w.slice(0, n + 1).join("."))));
  // The command words (their positions), skipping the global flags and their values.
  const wordAt = new Set<number>();
  const words: string[] = [];
  let command: FinCommand | undefined;
  let end = 0;
  for (let i = 0; i < argv.length; ) {
    const a = argv[i]!;
    if (a.startsWith("-") && a !== "-") {
      const g = a === "--" ? undefined : findFlag(index.globals, a);
      if (g === undefined) break;
      i += 1 + (g.inline !== undefined ? 0 : (g.flag.values ?? 0));
      continue;
    }
    const name = [...words, a].join(".");
    const known = byName.get(name);
    if (known === undefined && !prefixes.has(name)) break;
    words.push(a);
    wordAt.add(i);
    i++;
    if (known !== undefined) {
      command = known;
      end = i;
    }
    if (!prefixes.has(name)) break;
  }
  if (command === undefined) return undefined;
  for (const i of [...wordAt]) if (i >= end) wordAt.delete(i);
  const flags = new Map<string, string[]>();
  const positionals: string[] = [];
  for (let i = 0; i < argv.length; ) {
    if (wordAt.has(i)) {
      i++;
      continue;
    }
    const a = argv[i]!;
    if (a === "--") {
      if (i < end) return undefined;
      positionals.push(...argv.slice(i + 1));
      break;
    }
    if (!a.startsWith("-") || a === "-") {
      if (i < end) return undefined;
      positionals.push(a);
      i++;
      continue;
    }
    const hit = findFlag(i < end ? index.globals : (command.flags ?? index.globals), a);
    if (hit === undefined || hit.flag.long === undefined || hit.flag.values === null) return undefined;
    let values: string[];
    if (hit.flag.values === 0) {
      // A switch's raw value is clap's `default_missing_value` (`ArgAction::SetTrue`).
      if (hit.inline !== undefined) return undefined;
      values = ["true"];
      i++;
    } else if (hit.inline !== undefined) {
      if (hit.flag.values !== 1) return undefined;
      values = [hit.inline];
      i++;
    } else {
      values = argv.slice(i + 1, i + 1 + hit.flag.values);
      if (values.length < hit.flag.values || values.some((v) => v.startsWith("-") && v !== "-")) return undefined;
      i += 1 + hit.flag.values;
    }
    const d = hit.flag.delimiter;
    if (d !== undefined) values = values.flatMap((v) => v.split(d));
    const key = hit.flag.long.slice(2);
    // A repeated flag: a list flag's values append (as clap's); any other repeat (a global
    // given at two levels overrides, a single-value flag errors or overrides) derives nothing
    // (review of Task 12).
    if (flags.has(key) && d === undefined) return undefined;
    flags.set(key, [...(flags.get(key) ?? []), ...values]);
  }
  // A global flag the command lacks shares its id with one of its positionals (`timeline
  // remove <timeline>`): clap propagates the positional's value up as that global, and the
  // parse reads it as both. Given as a flag as well, the reading is unknown.
  const own = new Set((command.flags ?? []).map((f) => f.long));
  for (const g of index.globals) {
    if (g.long === undefined || own.has(g.long)) continue;
    const name = g.long.slice(2);
    const k = (command.positionals ?? []).indexOf(name);
    if (k < 0) continue;
    if (flags.has(name)) return undefined;
    const last = k === (command.positionals ?? []).length - 1;
    const values = last ? positionals.slice(k) : positionals.slice(k, k + 1);
    if (values.length > 0) flags.set(name, values);
  }
  // `fin schema param` is clap's `schema` with the positional `param` (`describe`'s special case).
  const args = command.name === "schema.param" ? ["param", ...positionals] : positionals;
  const sorted: Record<string, string[]> = {};
  for (const k of [...flags.keys()].sort()) sorted[k] = flags.get(k)!;
  return { args, cmd: command.name, flags: sorted };
}

/** The hash `fin` sends for `argv` (`fin-args-hash`), or undefined when it cannot be derived. */
export function argsHashOf(argv: ReadonlyArray<string>, index: CommandIndex): string | undefined {
  const p = parsedArgs(argv, index);
  if (p === undefined) return undefined;
  // `serde_json` writes the keys sorted and compact; the keys here are made in that order.
  const doc = JSON.stringify({ args: p.args, cmd: p.cmd, flags: p.flags });
  return `blake3:${blake3Hex(Buffer.from(doc, "utf8"))}`;
}

/** The `fin` hashes a shell command shows, and whether it may run `fin` unseen. */
export function derive(command: string, index: CommandIndex | undefined, finPath?: string): { hashes: ReadonlySet<string>; opaque: boolean } {
  const seen = finRuns(command, finPath);
  const hashes = new Set<string>();
  let opaque = seen.opaque;
  for (const argv of seen.runs) {
    const h = index === undefined ? undefined : argsHashOf(argv, index);
    if (h === undefined) opaque = true;
    else hashes.add(h);
  }
  return { hashes, opaque };
}

interface Window {
  /** Its call, once bound (an `allowed` window is bound from the start). */
  callId: string | undefined;
  readonly command: string;
  hashes: ReadonlySet<string>;
  opaque: boolean;
  /** Announced before the index was read: a candidate as opaque until it is (module docs). */
  pending: boolean;
  /** Its call was denied: it matches no commit. */
  denied: boolean;
  /** The txIds named on its result: matched ambiguously, or inferred before its bind. */
  readonly named: string[];
}

export interface ShellAttributionDeps {
  /** `fin schema commands` of the `fin` the sessions run (`finIndex`); undefined when it cannot be read. */
  readonly index: () => Promise<CommandIndex | undefined>;
  /** The configured `fin` (`agents.finPath`, resolved): a command naming it by this exact path is a `fin` run. */
  readonly finPath?: string;
  readonly shellTools?: ReadonlySet<string>;
  /** The clock of the index's back-off (ms; default `Date.now`). */
  readonly now?: () => number;
}

/** How long a failed index read is not retried (review N6): no `fin schema commands` per announcement. */
export const INDEX_RETRY_MS = 60_000;

/** The match of one commit: the call it carries and its attribution. */
export interface Matched {
  readonly callId: string | null;
  readonly attribution: Attribution;
}

export class ShellAttribution {
  readonly #d: ShellAttributionDeps;
  /** Open windows by session, then key: `p:<providerId>` (announced) or `c:<callId>` (`allowed`). */
  readonly #open = new Map<string, Map<string, Window>>();
  /** The index once read (module docs). */
  #index: CommandIndex | undefined;
  #loading: Promise<void> | undefined;
  /** When the last read failed: none is tried again before `INDEX_RETRY_MS` after it. */
  #failedAt: number | undefined;

  constructor(deps: ShellAttributionDeps) {
    this.#d = deps;
  }

  /** The command of a shell tool's input, else undefined (not a shell call). */
  commandOf(tool: string, input: unknown): string | undefined {
    if (!(this.#d.shellTools ?? SHELL_TOOLS).has(tool)) return undefined;
    // The Bash tool's input is `{command, description?, timeout?, run_in_background?}` (verified
    // 2.1.321, Task 0); `run_in_background` is refused before any prompt under the launch's
    // `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1`, so only a shell's own `&`/`nohup` outlives a call.
    const c = (input as { command?: unknown } | null)?.command;
    return typeof c === "string" ? c : undefined;
  }

  /**
   * Reads the index once and keeps it (module docs): an adapter awaits it at its open, so a call
   * it announces after that derives its hashes at once. Completes the windows announced while it
   * was unread. A failed read is not retried for `INDEX_RETRY_MS` (review N6); meanwhile windows
   * are derived without it (opaque where they may run `fin`), never left pending.
   */
  ready(): Promise<void> {
    if (this.#index !== undefined || this.#backingOff()) return this.#loading ?? Promise.resolve();
    this.#loading ??= this.#d.index().catch(() => undefined).then((ix) => {
      this.#loading = undefined;
      if (ix !== undefined) this.#index = ix;
      else this.#failedAt = this.#now();
      for (const calls of this.#open.values()) {
        for (const w of calls.values()) {
          if (!w.pending) continue;
          const { hashes, opaque } = derive(w.command, ix, this.#d.finPath);
          w.hashes = hashes;
          w.opaque = opaque;
          w.pending = false;
        }
      }
    });
    return this.#loading;
  }

  #now(): number {
    return (this.#d.now ?? Date.now)();
  }

  #backingOff(): boolean {
    return this.#loading === undefined && this.#failedAt !== undefined && this.#now() - this.#failedAt < INDEX_RETRY_MS;
  }

  #calls(sessionId: string): Map<string, Window> {
    let calls = this.#open.get(sessionId);
    if (calls === undefined) this.#open.set(sessionId, (calls = new Map()));
    return calls;
  }

  #byCall(sessionId: string, callId: string): [string, Window] | undefined {
    for (const e of this.#open.get(sessionId) ?? []) if (e[1].callId === callId) return e;
    return undefined;
  }

  /**
   * The adapter decoded call `providerId`'s announcement (module docs): a shell call's window
   * opens now, synchronously, before the line reaches the runtime; pending if the index is not
   * read yet. A second announcement of the same call changes nothing.
   */
  announced(sessionId: string, providerId: string, tool: string, input: unknown): void {
    const command = this.commandOf(tool, input);
    if (command === undefined) return;
    const calls = this.#calls(sessionId);
    if (calls.has(`p:${providerId}`)) return;
    const ix = this.#index;
    // Unread and not backing off: pending until the read resolves; backing off: derived without it.
    const pending = ix === undefined && !this.#backingOff();
    const derived = pending ? { hashes: new Set<string>(), opaque: true } : derive(command, ix, this.#d.finPath);
    calls.set(`p:${providerId}`, { callId: undefined, command, ...derived, pending, denied: false, named: [] });
    if (pending) void this.ready();
  }

  /** The runtime stored call `callId` for `providerId` (module docs): its announced window is bound to it. */
  bind(sessionId: string, providerId: string, callId: string): void {
    const w = this.#open.get(sessionId)?.get(`p:${providerId}`);
    if (w !== undefined && w.callId === undefined) w.callId = callId;
  }

  /** Call `providerId` was denied (module docs): its window matches no commit; its result still ends it. */
  denied(sessionId: string, providerId: string): void {
    const w = this.#open.get(sessionId)?.get(`p:${providerId}`);
    if (w !== undefined) w.denied = true;
  }

  /**
   * The runtime allowed call `callId` of `sessionId` (a policy allow or a person's): the fallback
   * of module docs, a window opens only when none was announced for the call (by `providerId`,
   * else by its bound call). Resolves once it is open, so the answer goes out after it.
   */
  async allowed(sessionId: string, callId: string | undefined, tool: string, input: unknown, providerId?: string): Promise<void> {
    // The CLI writes a call's `assistant` `tool_use` before its `can_use_tool` (whose
    // `tool_use_id` names it), so the call is announced and `callId` known here (verified
    // 2.1.321, Task 0). A prompt for a call not yet announced opens no window (its commits are
    // `none`). The window is short: allow → tool result took 7–46 ms for local tools there.
    const command = this.commandOf(tool, input);
    if (callId === undefined || command === undefined) return;
    const announced = providerId === undefined ? undefined : this.#open.get(sessionId)?.get(`p:${providerId}`);
    if (announced !== undefined) {
      announced.callId ??= callId;
      return;
    }
    if (this.#byCall(sessionId, callId) !== undefined) return;
    await this.ready();
    const index = this.#index;
    if (this.#byCall(sessionId, callId) !== undefined) return;
    const { hashes, opaque } = derive(command, index, this.#d.finPath);
    this.#calls(sessionId).set(`c:${callId}`, { callId, command, hashes, opaque, pending: false, denied: false, named: [] });
  }

  /** Call `callId`'s result came: its window closes; answers the txIds named on it while it was open. */
  close(sessionId: string, callId: string): string[] {
    const hit = this.#byCall(sessionId, callId);
    if (hit === undefined) return [];
    const calls = this.#open.get(sessionId)!;
    calls.delete(hit[0]);
    if (calls.size === 0) this.#open.delete(sessionId);
    return hit[1].named;
  }

  /** Whether a call of `sessionId` has a window that can still match (tests). */
  isOpen(sessionId: string, callId: string): boolean {
    const w = this.#byCall(sessionId, callId)?.[1];
    return w !== undefined && !w.denied;
  }

  /**
   * A commit of `sessionId` without a call (module docs): `argsHash` is its `fin-args-hash`
   * header (anything else counts as none). Ambiguous `txIds` are kept on every candidate.
   */
  match(sessionId: string, argsHash: string | undefined, txIds: ReadonlyArray<string>): Matched {
    const open = [...(this.#open.get(sessionId)?.values() ?? [])].filter((w) => !w.denied);
    const hash = argsHash !== undefined && HASH.test(argsHash) ? argsHash : undefined;
    // Without a hash, any call that may run `fin` is a candidate.
    const exact = open.filter((w) => (hash === undefined ? w.hashes.size > 0 : w.hashes.has(hash)));
    const candidates = open.filter((w) => w.opaque || exact.includes(w));
    if (candidates.length === 0) return { callId: null, attribution: "none" };
    if (candidates.length === 1 && hash !== undefined && exact.length === 1) {
      const w = candidates[0]!;
      // Before its bind the commit carries no call; its txIds are named on the call's result.
      if (w.callId === undefined) w.named.push(...txIds);
      return { callId: w.callId ?? null, attribution: "inferred" };
    }
    for (const w of candidates) w.named.push(...txIds);
    return { callId: null, attribution: "ambiguous" };
  }

  /**
   * `inner` with each stored call binding its announced window, and each tool result closing its
   * call's window first (a live result or a synthetic one) and naming the txIds named on it
   * (`agent.toolResult.txIds`).
   */
  journal(inner: RuntimeJournal): RuntimeJournal {
    return {
      session: (...a) => inner.session(...a),
      turn: (r) => inner.turn(r),
      capture: (r) => inner.capture(r),
      // The call node is stored: its announced window is bound to it (module docs).
      toolCall: (r) => {
        this.bind(r.session.id, r.providerId, r.callId);
        inner.toolCall(r);
      },
      toolResult: (r) => {
        const ambiguous = [...this.close(r.sessionId, r.callId), ...(r.ambiguous ?? [])];
        inner.toolResult(ambiguous.length === 0 ? r : { ...r, ambiguous });
      },
      approval: (r) => inner.approval(r),
    };
  }
}

/** The index loader over `finIndex` (the built-in tool's cache: once per `fin` binary). */
export function indexOf(load: () => Promise<FinIndex>): () => Promise<CommandIndex | undefined> {
  return () => load().then((i) => ({ commands: i.commands, globals: i.globals }), () => undefined);
}
