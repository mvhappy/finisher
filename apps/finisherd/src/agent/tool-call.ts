// A `toolCall` node's provider-neutral payload (arch D51; agent spec §3.2, "Design (2026-11-23,
// #322)"): the only module that reads a call's provider form (`{tool, input}`).
//
// - **Written** as v2 (`neutralOf`): the kind from the harness's table (each adapter's
//   `TOOL_KINDS`; an MCP tool is `mcp`, any other name `other`), and the `fin` commands it runs:
//   the built-in `fin` tool's one argv, every `fin` a CLI's shell line shows (`finRuns`; a line
//   outside its grammar is `opaque`), none for any other tool. Each command is named by its
//   registry id (D54's resolver), its name and words as written, and `fin`'s parse when the index
//   is read. Only what `fin` itself reports is copied; stdin, the directory, the environment and
//   the shell's other programs stay in `raw`. One cap: the neutral part's JSON is at most
//   `NEUTRAL_MAX` bytes, filled in order (each command's id, name and capped argv; then the
//   parses that still fit; the commands that do not are counted in `more`).
// - **Stored** (`storedForm`): a v2 payload over `INLINE_MAX` keeps its neutral part inline and
//   puts `raw.input` alone in the blob; any other payload over it goes whole to the blob.
// - **Read** (`readToolCall`, through `AgentStore.toolCall`, the one hydration path) as v2 from
//   all four stored forms: inline v1 `{tool, input}`, blob-only v1, inline v2, split v2. A v1 row
//   is upcast with today's tables and registry (a name no command has keeps it as its id, marked
//   `unknown`); rows are never rewritten, and a stored v2 keeps the id it was written with.
// - **Results** carry v2 only (`clientItem`, at the RPC edge); a split node's input stays in its blob.
// - **Journaled** (`journalOf`) as `agent.toolCall` v2: the kind, the command ids and `opaque`;
//   the content is the commands' ids and words with `raw`; `argsHash` hashes the raw input.
import type { KnownToolKind, Node, ToolCallPayload, ToolCommand, WatchItem } from "@finisher/contracts";
import { ARGV_BYTES_MAX, ARGV_WORDS_MAX, NEUTRAL_MAX, TOOL_NAME_MAX } from "@finisher/contracts";
import { REGISTRY, type Registry, resolveCommand } from "@finisher/contracts/registry";
import type { FinCommand } from "./builtin/fin-tool.ts";
import { TOOL_KINDS as BUILTIN_KINDS } from "./builtin/tools.ts";
import { TOOL_KINDS as CLAUDE_KINDS } from "./claude/map.ts";
import { type CommandIndex, commandAt, parsedArgs } from "./cli/attribution.ts";
import { finRuns } from "./cli/shell-words.ts";
import { TOOL_KINDS as CODEX_KINDS } from "./codex/map.ts";
import { shellToolsOf } from "./permissions.ts";
import { INLINE_MAX } from "./store-rows.ts";

/** What a call's neutral part is derived with: its harness's tables, `fin`'s index when read, the registry. */
export interface ToolCallContext {
  readonly kinds: Readonly<Record<string, KnownToolKind>>;
  readonly shellTools: ReadonlySet<string>;
  readonly index?: CommandIndex;
  readonly finPath?: string;
  readonly registry?: Registry;
}

const NO_KINDS: Readonly<Record<string, KnownToolKind>> = {};

/** The harness's tool kinds: an adapter's `TOOL_KINDS` (the fake harness runs the built-in tools). */
function kindsOf(harness: string): Readonly<Record<string, KnownToolKind>> {
  if (harness === "builtin" || harness === "fake") return BUILTIN_KINDS;
  if (harness === "claudeCode") return CLAUDE_KINDS;
  if (harness === "codex") return CODEX_KINDS;
  return NO_KINDS;
}

export function contextOf(harness: string, more: { readonly index?: CommandIndex | undefined; readonly finPath?: string | undefined; readonly registry?: Registry } = {}): ToolCallContext {
  return {
    kinds: kindsOf(harness),
    shellTools: shellToolsOf(harness as Parameters<typeof shellToolsOf>[0]),
    ...(more.index === undefined ? {} : { index: more.index }),
    ...(more.finPath === undefined ? {} : { finPath: more.finPath }),
    ...(more.registry === undefined ? {} : { registry: more.registry }),
  };
}

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const isWords = (v: unknown): v is string[] => Array.isArray(v) && v.every((w) => typeof w === "string");
const WORD = /^[a-z][a-zA-Z0-9-]*$/;
const bytes = (v: unknown) => Buffer.byteLength(JSON.stringify(v), "utf8");

/** Whether a stored payload is v2 (its shape as written; a result is checked by the contract). */
export const isV2 = (p: unknown): p is ToolCallPayload => isObject(p) && p.v === 2 && Array.isArray(p.commands) && isObject(p.raw) && typeof p.raw.tool === "string";

/** The registry's commands as an index without flags: names a command when `fin`'s own index is not read. */
const REGISTRY_INDEXES = new WeakMap<Registry, CommandIndex>();
function registryIndex(registry: Registry): CommandIndex {
  let i = REGISTRY_INDEXES.get(registry);
  if (i === undefined) {
    const commands = registry.commands.filter((c) => c.dynamic !== true).map((c): FinCommand => ({ name: c.name, id: c.id, write: c.write, paths: [], ...(c.aliases === undefined ? {} : { aliases: c.aliases }) }));
    REGISTRY_INDEXES.set(registry, (i = { commands, globals: [] }));
  }
  return i;
}

interface Read {
  readonly command: ToolCommand;
  readonly args?: NonNullable<ToolCommand["args"]>;
}

/** One `fin` argv: its command (by id, as written), capped words and its parse; none when it names no command word. */
function commandOf(argv: readonly string[], ctx: ToolCallContext, upcast: boolean): Read | undefined {
  const registry = ctx.registry ?? REGISTRY;
  const at = commandAt(argv, ctx.index ?? registryIndex(registry));
  let name = at?.words.join(".");
  if (name === undefined) {
    const words: string[] = [];
    for (const a of argv) {
      if (!WORD.test(a) || words.length === 2) break;
      words.push(a);
    }
    if (words.length === 0) return undefined;
    name = words.join(".");
  }
  const r = resolveCommand(name, registry);
  const kept: string[] = [];
  let size = 0;
  for (const w of argv) {
    const b = Buffer.byteLength(w, "utf8");
    if (kept.length === ARGV_WORDS_MAX || size + b > ARGV_BYTES_MAX) break;
    kept.push(w);
    size += b;
  }
  const command: ToolCommand = {
    id: r.kind === "unknown" ? (at?.command.id ?? name) : r.command.id,
    name,
    argv: kept,
    ...(kept.length < argv.length ? { argvMore: argv.length - kept.length } : {}),
    ...(upcast && r.kind === "unknown" ? { unknown: true as const } : {}),
  };
  const parsed = ctx.index === undefined || at === undefined ? undefined : parsedArgs(argv, ctx.index);
  return parsed === undefined ? { command } : { command, args: { args: [...parsed.args], flags: Object.fromEntries(Object.entries(parsed.flags).map(([k, v]) => [k, [...v]])) } };
}

/** `c` with its parse, in the contract's key order. */
const withArgs = ({ id, name, argv, ...rest }: ToolCommand, args: Read["args"]): ToolCommand => ({ id, name, argv, ...(args === undefined ? {} : { args }), ...rest });

function derive(tool: string, input: unknown, ctx: ToolCallContext, upcast: boolean, fin = false): ToolCallPayload {
  const kind: KnownToolKind = fin ? "fin" : (ctx.kinds[tool] ?? (tool.startsWith("mcp__") || tool.startsWith("mcp:") ? "mcp" : "other"));
  let argvs: ReadonlyArray<readonly string[]> = [];
  let opaque = false;
  if (kind === "fin") {
    const argv = isObject(input) ? input.argv : undefined;
    if (isWords(argv)) argvs = [argv];
  } else if (ctx.shellTools.has(tool)) {
    const line = isObject(input) ? input.command : undefined;
    if (typeof line === "string") ({ runs: argvs, opaque } = finRuns(line, ctx.finPath));
    else opaque = true;
  }
  const read = argvs.flatMap((argv) => commandOf(argv, ctx, upcast) ?? []);
  // One cap on the neutral part (module docs): the commands in order, then the parses that still fit.
  const sized = (commands: ToolCommand[], more: number) => bytes({ v: 2, kind, commands, ...(opaque ? { opaque: true } : {}), ...(more > 0 ? { more } : {}) });
  const commands: ToolCommand[] = [];
  for (const r of read) {
    if (sized([...commands, r.command], read.length - commands.length - 1) > NEUTRAL_MAX) break;
    commands.push(r.command);
  }
  const more = read.length - commands.length;
  commands.forEach((c, i) => {
    const args = read[i]!.args;
    if (args === undefined) return;
    const next = [...commands];
    next[i] = withArgs(c, args);
    if (sized(next, more) <= NEUTRAL_MAX) commands[i] = next[i];
  });
  return {
    v: 2,
    kind,
    commands,
    ...(opaque ? { opaque: true as const } : {}),
    ...(more > 0 ? { more } : {}),
    // A write cuts the name by code points; a v1 read keeps the stored name whole.
    raw: { tool: upcast ? tool : Array.from(tool).slice(0, TOOL_NAME_MAX).join(""), ...(input === undefined ? {} : { input }) },
  };
}

/** The v2 payload of a call the provider announced as `tool` with `input`. */
export function neutralOf(tool: string, input: unknown, ctx: ToolCallContext): ToolCallPayload {
  return derive(tool, input, ctx, false);
}

/**
 * A stored `toolCall` node's payload as v2, from any of its four stored forms (module docs):
 * `blob` is its blob's parsed JSON (`raw.input` of a split v2, the whole v1 of a blob-only row).
 */
export function readToolCall(node: Pick<Node, "payload" | "blobRef">, blob: unknown, ctx: ToolCallContext): ToolCallPayload {
  const p = node.payload;
  if (isV2(p)) return node.blobRef === undefined || blob === undefined ? p : { ...p, raw: { ...p.raw, input: blob } };
  const v1 = p === undefined ? blob : p;
  if (isV2(v1)) return v1;
  // A v1 call with no tool name was rebuilt as `fin` (the old builder's default): it reads as one.
  const named = isObject(v1) && typeof v1.tool === "string";
  return derive(named ? (v1.tool as string) : "fin", isObject(v1) ? v1.input : undefined, ctx, true, !named);
}

/** The most command ids one `agent.toolCall` entry lists: fin-core's `MAX_TOOL_COMMANDS` (`events_agent.rs` pins them equal). Past it the entry's `commands` are cut without a marker; its content keeps every command. */
export const JOURNAL_COMMANDS_MAX = 16;

/** What the journal's `agent.toolCall` (v2) takes of a call announced as `p` (module docs). */
export function journalOf(p: ToolCallPayload) {
  return {
    tool: p.kind as string,
    commands: p.commands.slice(0, JOURNAL_COMMANDS_MAX).map((c) => c.id),
    opaque: p.opaque === true,
    /** The raw input's JSON text, as `argsHash` has hashed it since 7A (`null` for none). */
    rawText: JSON.stringify(p.raw.input ?? null),
    content: { commands: p.commands.map(({ id, argv, args }) => ({ id, argv, ...(args === undefined ? {} : { args }) })), raw: p.raw },
  };
}

/** How long a failed index load is remembered before the next try. */
export const INDEX_RETRY_MS = 60_000;
/** How often a loaded index is checked again: `finIndex` keys on the binary's mtime and size, so a
 * replaced `fin` gives a new index (#612) and an unchanged one costs a `stat`. */
export const INDEX_CHECK_MS = 5_000;
/** How long one load may take before it is given up (`finIndex`'s own spawn timeout is 30 s). */
export const INDEX_LOAD_MS = 45_000;

/** `load()`, refused when it has not answered within `ms`. */
function withDeadline<T>(load: () => Promise<T>, ms: number): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<never>((_, fail) => {
    timer = setTimeout(() => fail(new Error("fin's index did not load in time")), ms);
    (timer as { unref?: () => void }).unref?.();
  });
  return Promise.race([(async () => load())(), late]).finally(() => clearTimeout(timer));
}

/**
 * Where a store reads `fin`'s index for the parse (`wiring.ts` sets the server's `fin`). Nothing
 * waits on it: until the index has loaded (and while a failed load is remembered, 60 s), commands
 * are named from the registry without their parse, so a slow or hanging `fin` never holds a
 * session's queue or a watch. A loaded index is checked again in the background every
 * `INDEX_CHECK_MS` (#612); a check that fails or answers nothing keeps the index it had.
 */
export class ToolCallSource {
  readonly #load: (() => Promise<CommandIndex | undefined>) | undefined;
  readonly #finPath: string | undefined;
  readonly #now: () => number;
  #index: CommandIndex | undefined;
  #loading: Promise<void> | undefined;
  #failedAt: number | undefined;
  #checkedAt = 0;

  constructor(load?: () => Promise<CommandIndex | undefined>, finPath?: string, now: () => number = Date.now) {
    this.#load = load;
    this.#finPath = finPath;
    this.#now = now;
  }

  /**
   * Starts loading the index unless a load is in flight, the last one failed less than
   * `INDEX_RETRY_MS` ago, or a loaded index was checked less than `INDEX_CHECK_MS` ago. A load
   * that has not answered after `INDEX_LOAD_MS` is given up (a failure), so a hung `fin` never
   * stops later checks; a failed check keeps the index it had (#612).
   */
  warm(): void {
    if (this.#load === undefined || this.#loading !== undefined) return;
    const now = this.#now();
    if (this.#failedAt !== undefined && now - this.#failedAt < INDEX_RETRY_MS) return;
    if (this.#index !== undefined && now - this.#checkedAt < INDEX_CHECK_MS) return;
    this.#checkedAt = now;
    const fail = () => void (this.#failedAt = this.#now());
    const loaded = (i: CommandIndex | undefined) => {
      if (i === undefined) return fail();
      this.#index = i;
      this.#failedAt = undefined;
      this.#checkedAt = this.#now();
    };
    this.#loading = withDeadline(this.#load, INDEX_LOAD_MS)
      .then(loaded, fail)
      .finally(() => (this.#loading = undefined));
  }

  /** The load in flight, if any (tests). */
  async ready(): Promise<void> {
    await this.#loading;
  }

  context(harness: string): ToolCallContext {
    this.warm();
    return contextOf(harness, { index: this.#index, finPath: this.#finPath });
  }

  /** The v2 payload of a call announced in a session of `harness` (the runtime's `toolStarted`). */
  neutral(harness: string, tool: string, input: unknown): ToolCallPayload {
    return neutralOf(tool, input, this.context(harness));
  }

  /** `readToolCall` with this source's context for an upcast. */
  read(node: Pick<Node, "payload" | "blobRef">, blob: unknown, harness: () => string): ToolCallPayload {
    const stored = node.payload === undefined ? blob : node.payload;
    return readToolCall(node, blob, isV2(stored) ? contextOf("") : this.context(harness()));
  }
}

/** A provider's form of a stored payload, v1 or v2 (`raw`), for a reader that rebuilds or shows it. */
export function rawOf(payload: unknown): { readonly tool: string; readonly input?: unknown } | undefined {
  if (isV2(payload)) return payload.raw;
  if (!isObject(payload)) return undefined;
  // A v1 call with no tool name is `fin`, as the old builder sent it (`readToolCall` reads it so too).
  const tool = typeof payload.tool === "string" ? payload.tool : "fin";
  return payload.input === undefined ? { tool } : { tool, input: payload.input };
}

/** How a node's payload is stored (module docs): inline JSON, a blob, or both for a large v2 `toolCall`. */
export function storedForm(kind: string, payload: unknown): { readonly inline: string | null; readonly blob: Buffer | null } {
  const json = JSON.stringify(payload ?? null);
  const all = Buffer.from(json, "utf8");
  if (all.byteLength <= INLINE_MAX) return { inline: json, blob: null };
  if (kind === "toolCall" && isV2(payload) && payload.raw.input !== undefined) {
    const { input, ...raw } = payload.raw;
    return { inline: JSON.stringify({ ...payload, raw }), blob: Buffer.from(JSON.stringify(input), "utf8") };
  }
  return { inline: null, blob: all };
}

/**
 * A watch item as it leaves (the RPC edge): a `toolCall` node carries v2, without the input a
 * blob holds. A node whose blob cannot be read leaves as stored; nothing else is touched.
 */
export async function clientItem(item: WatchItem, read: (node: Node) => Promise<ToolCallPayload>): Promise<WatchItem> {
  if (item.type !== "nodeAdded" || item.node.kind !== "toolCall") return item;
  try {
    const p = await read(item.node);
    const payload = item.node.blobRef === undefined ? p : { ...p, raw: { tool: p.raw.tool } };
    return { ...item, node: { ...item.node, payload } };
  } catch {
    return item;
  }
}
