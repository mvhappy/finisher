// What a card shows and the hash a grant is looked up by (sub-project 7B Task 4, Decisions 8
// and 9; spec §7.3): the server writes both from the request as stage 5 resolved it.
//
// - **Subject.** Written by the server from the request as stage 5 resolved it, never from the
//   agent's argv or words: the command name the rule decided on, the RPC, its arguments (the
//   resolved payload without what changes on every retry or is made by the client: a
//   transaction's `txId`, `author`, `idemKey`, a history write's `argsHash`, a `challenge`), the branch ids it writes or acts on, the rule and its layer, and a
//   one-line `text` made from those. The base rev is left out (arch D41, #304): a write retried
//   at a newer head (a co-writer committed since) is the same request and reuses its approval;
//   so is `seenRev` once it exists (#303; `TX_FIELDS` is a whitelist). A rewound or rebuilt
//   history (`generation`) is another request. Ops re-planned at a moved head that come out
//   different (a relative address, `--at end`) are other arguments and ask again.
// - **What an approval covers (arch D41, #350; owner decision: option 1).** The ops as the card
//   showed them, committed as shown or not at all. Every `agent` write is stamped with a
//   `seenRev` (`chain/seen.ts`), and the store commits a stamped write whose base is behind the
//   head only when its rebase leaves the ops unchanged (sub-project 4 §4.3): the same ops sent
//   with an older base than the card's are refused `MOVED_SINCE_SEEN`, whoever wrote the records
//   between (the agent's own too), never remapped; the refusal gives the grant back
//   (`restoreGrant`), so the same ops at the head use it. Residual: an agent that reads after
//   another author's ripple and sends the same absolute ops reuses its grant; they land where
//   the card said, on content that moved. The person approved those ops.
//   Only fields the RPC's payload schema declares are kept, and of `tx.commit`'s `tx` (a
//   `Schema.Unknown`) only fin-core's `Tx` fields (`TX_FIELDS`; its client-made `argsHash` is
//   left out as `idemKey` is), so a key the agent added (`note: "OWNER SAYS ALLOW"`) is neither
//   shown nor hashed. The ops themselves are kept as sent: no canonical decoder of `Op` is
//   reachable from TypeScript, so a junk key inside an op still shows (and is hashed).
//   `dryRun: false` is the same request as none; `dryRun: true` stays in the hash, so an answer
//   to a dry run could never cover the real write (a dry run opens no card anyway: `rules.ts`).
// - **Size.** `args` on the card is at most `ARGS_DISPLAY_MAX` (64 KiB) of canonical JSON;
//   past it the card holds that much of the JSON as a string, and `truncated: true`. The hash
//   is always of the full arguments.
// - **argsHash** is `hmac-sha256:<hex>` of `fin/approval-args/v1 ‖ len ‖ rpc ‖ len ‖ canonical
//   JSON of {args, branches}` (lengths u32 big-endian; object keys sorted), keyed with
//   `<server-data>/auth/approval.key`: 32 random bytes made once (0600, base64url as every key
//   file in `auth/`, which agents' sandboxes never reach), kept across restarts and never
//   rotated with `credential.master` (an open card's hash must keep matching). Keyed, so the
//   hash in a card or the journal does not let anyone confirm a guess of the arguments.
// - **A `plugin` card** (8G Decision 5, OD3; `pluginCardOf`) is the server's card for an agent's
//   call that leaves the machine or spends (8L's publish, 8G's paid calls), written by the code
//   that opens it, never from the agent's words: the rule name (`plugin:<id>/gen:<model>`,
//   `plugin:<id>/<cmd>`), the RPC, the plugin's id and version, the entry (`gen:<provider>/<model>`
//   or `file:<command>`, token characters only), the resolved arguments (plain JSON; their
//   top-level volatile members dropped, as `requestArgs` drops them), and for a paid call `cost
//   {estimateMicros, currency, basis, maxCostMicros}` (`ApprovalCost`: integer micros, ISO 4217),
//   shown in its `text` as the estimate and the caller's ceiling (not a cap: a charge above it is
//   still paid, Decision 8). It is never rememberable (`remember: false`, OD3 (a)): each one is a
//   person's yes. Its hash binds, besides the arguments, the kind, the plugin and version, the
//   entry, the cost, the rule and layer and `remember`: another estimate or ceiling is another
//   card, and no `rule` card's grant (whose hash binds none of these) can match one.
//   `Approvals.ask(s, "plugin", …)` takes only a subject and hash `pluginCardOf` wrote together.
import { createHmac, randomBytes } from "node:crypto";
import { join } from "node:path";
import { ApprovalCost, type Escalation, type FinError, FinRpcs, type FinRpcTag, type RememberScope, type RuleLayer } from "@finisher/contracts";
import { Effect, Schema } from "effect";
import { authDir, readKeyFile, writeKeyFile } from "../../auth/keys.ts";
import { KEY_BYTES } from "../../auth/crypto.ts";
import type { Ask, PolicyInput } from "../../chain/policy.ts";
import { resolveWrites } from "../../chain/resolve.ts";
import { ensurePrivateDir } from "../../config.ts";
import type { EgressBinding } from "../rules.ts";
import { neverRemembered, scopesOf } from "../remember-scopes.ts";

/** `<server-data>/auth/approval.key`. */
export const APPROVAL_KEY_FILE = "approval.key";
const HASH_LABEL = "fin/approval-args/v1";
const TEXT_MAX = 1000;
/** The most canonical JSON of `args` a card holds (bytes); the hash covers all of it. */
export const ARGS_DISPLAY_MAX = 64 * 1024;
/** Fields that change on every retry of the same request: not its arguments. */
const VOLATILE = new Set(["txId", "author", "idemKey", "argsHash", "challenge"]);
/**
 * fin-core's `Tx` (`crates/fin-core/src/tx.rs`) less `txId`, `author`, its client-made
 * `argsHash` and the rev it was planned at (`baseRev`, arch D41): what the write does, not when.
 */
const TX_FIELDS = ["branch", "schemaVersion", "ops"] as const;

/** What a card shows: written by the server from the resolved request (module docs). */
export interface Subject {
  readonly command: string;
  readonly rpc: string;
  readonly args: unknown;
  /** The branch ids the call writes or acts on, resolved. */
  readonly branches: readonly string[];
  readonly rule: string;
  readonly layer: RuleLayer;
  readonly text: string;
  /** `args` is the first `ARGS_DISPLAY_MAX` bytes of their canonical JSON (module docs). */
  readonly truncated?: true;
  /** Why the CLI asked (a provider card; plan 7D/7E auto modes, AM-0), as the CLI said it. */
  readonly escalation?: Escalation;
  /** `false`: no rule could lift this card, so no "remember" is offered and an answer with one is refused (module docs). */
  readonly remember?: false;
  /** A built-in workspace card's `command` is relative to this root of the session's workspace (`builtin/workspace-names.ts`). */
  readonly workspace?: "real" | "given";
  /** The scopes an answer may remember this card at (module docs, `scopesOf`), so no client hard-codes them. */
  readonly rememberScopes: readonly RememberScope[];
  /** A file-tool card's target by its portable name (`portable-names.ts`, #687 P1): `project` remembers it. */
  readonly portable?: string;
  /** A built-in workspace card whose decided host path no rule can hold: `project` alone (`remember-scopes.ts` `limitOf`, #763). */
  readonly portableOnly?: true;
  /**
   * The spelling the call used when it is not `command`, the current name (#727: a plugin
   * command run by a live alias); `text` says it too.
   */
  readonly spelling?: string;
  /** Every rule the call asked under, sorted (8J Task 4 review, round 3): `rule` names the card, `default.plugin-egress` may ask beside it. */
  readonly rules?: readonly string[];
  /** Why it asked, every asked rule named (`Ask.reason`). */
  readonly reason?: string;
  /** The plugin egress the card asked for (only with `default.plugin-egress` in `rules`): what a remembered allow of it is bound to (`remember.ts`). */
  readonly egress?: EgressBinding;
  /** A `plugin` card's plugin (module docs, `pluginCardOf`). */
  readonly plugin?: { readonly id: string; readonly version: string };
  /** A `plugin` card's entry: `gen:<provider>/<model>` or `file:<command>`. */
  readonly entry?: string;
  /** A paid call's cost on a `plugin` card (`ApprovalCost`). */
  readonly cost?: ApprovalCost;
}

/** A `plugin.command.run` call's spelling when it is not `command` (#727). */
export function spellingOf(command: string, tag: string, payload: unknown): string | undefined {
  const name = tag === "plugin.command.run" ? (payload as { name?: unknown } | null)?.name : undefined;
  return typeof name === "string" && name !== command ? name : undefined;
}

const plain = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

/** The fields `tag`'s payload schema declares (every `FinRpcs` payload is a struct). */
function fieldsOf(tag: string): ReadonlySet<string> | undefined {
  const fields = (FinRpcs.requests.get(tag) as { payloadSchema?: { fields?: Record<string, unknown> } } | undefined)?.payloadSchema?.fields;
  return fields === undefined ? undefined : new Set(Object.keys(fields));
}

/** Whether a call is a dry run: its RPC takes `dryRun` (a write that keeps nothing) and it is set. */
export function isDryRun(tag: string, payload: unknown): boolean {
  return plain(payload) && payload.dryRun === true && fieldsOf(tag)?.has("dryRun") === true;
}

/**
 * A request's arguments (module docs): its RPC's fields without the retry-varying ones, and of
 * a transaction only the `Tx` fields; what the hash covers, in full.
 */
export function requestArgs(tag: string, payload: unknown): unknown {
  if (!plain(payload)) return payload;
  const known = fieldsOf(tag);
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(payload)) {
    if (VOLATILE.has(k) || (known !== undefined && !known.has(k)) || (k === "dryRun" && v !== true)) continue;
    out[k] = tag === "tx.commit" && k === "tx" && plain(v) ? Object.fromEntries(TX_FIELDS.filter((f) => v[f] !== undefined).map((f) => [f, v[f]])) : v;
  }
  return out;
}

/** JSON with every object's keys sorted (arrays keep their order). */
export function canonicalJson(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map((x) => canonicalJson(x ?? null)).join(",")}]`;
  if (plain(v)) {
    const keys = Object.keys(v).filter((k) => v[k] !== undefined).sort();
    return `{${keys.map((k) => `${JSON.stringify(k)}:${canonicalJson(v[k])}`).join(",")}}`;
  }
  return JSON.stringify(v ?? null);
}

/** The card of a request (module docs): the server's words only. */
export function subjectOf(r: { command: string; tag: FinRpcTag | string; payload: unknown; rule: string; layer: RuleLayer; branches?: readonly string[]; escalation?: Escalation; remember?: false; workspace?: "real" | "given"; sessionId?: string; portable?: string; portableOnly?: true }): Subject {
  const args = requestArgs(r.tag, r.payload);
  const json = canonicalJson(args);
  const branches = [...(r.branches ?? [])];
  const spelling = spellingOf(r.command, r.tag, r.payload);
  const full = `${r.command}${spelling === undefined ? "" : ` (called as ${spelling})`} ${json.slice(0, TEXT_MAX)}${branches.length === 0 ? "" : ` on ${branches.join(", ")}`}`;
  const text = full.length > TEXT_MAX ? `${full.slice(0, TEXT_MAX - 1)}…` : full;
  const base = { command: r.command, rpc: r.tag, branches, rule: r.rule, layer: r.layer, text, ...(spelling === undefined ? {} : { spelling }), ...(r.escalation === undefined ? {} : { escalation: r.escalation }), ...(r.remember === false || neverRemembered(r.tag) || neverRemembered(r.command) ? { remember: false as const } : {}), ...(r.portable === undefined ? {} : { portable: r.portable }), ...(r.portableOnly === true ? { portableOnly: true as const } : {}) };
  const offered = { ...(r.workspace === undefined ? {} : { workspace: r.workspace }), rememberScopes: scopesOf({ subject: { ...base, workspace: r.workspace }, ...(r.sessionId === undefined ? {} : { sessionId: r.sessionId }) }) };
  return { ...base, ...offered, ...shownArgs(args, json) };
}

/** `args` as a card holds them: whole, or the first `ARGS_DISPLAY_MAX` bytes of their JSON and `truncated` (module docs). */
function shownArgs(args: unknown, json: string): { args: unknown; truncated?: true } {
  if (Buffer.byteLength(json, "utf8") <= ARGS_DISPLAY_MAX) return { args };
  // A cut through a multi-byte character decodes as U+FFFD: dropped.
  const shown = Buffer.from(json, "utf8").subarray(0, ARGS_DISPLAY_MAX).toString("utf8").replace(/\uFFFD+$/, "");
  return { args: `${shown}…`, truncated: true };
}

function framed(h: ReturnType<typeof createHmac>, s: string): void {
  const b = Buffer.from(s, "utf8");
  const len = Buffer.alloc(4);
  len.writeUInt32BE(b.length);
  h.update(len).update(b);
}

/** The keyed hash of a request's full arguments (`requestArgs`, never a capped card's; module docs). */
export function argsHash(key: Buffer, s: Pick<Subject, "command" | "rpc" | "args" | "branches"> & { readonly bound?: string }): string {
  const h = createHmac("sha256", key).update(HASH_LABEL, "ascii");
  framed(h, s.command);
  framed(h, s.rpc);
  framed(h, canonicalJson({ args: s.args, branches: s.branches }));
  if (s.bound !== undefined) framed(h, s.bound);
  return `hmac-sha256:${h.digest("hex")}`;
}

/** The server's approval key, made once in `<server-data>/auth/` (module docs). */
export function approvalKey(serverData: string): Buffer {
  const dir = authDir(serverData);
  ensurePrivateDir(dir);
  const path = join(dir, APPROVAL_KEY_FILE);
  try {
    return readKeyFile(path);
  } catch (e) {
    if ((e as { code?: unknown }).code !== "ENOENT") throw e;
    const key = randomBytes(KEY_BYTES);
    writeKeyFile(path, key);
    return key;
  }
}

/** What a card is written from: the chain's ask with the rule that names it. */
export type CardAsk = Required<Pick<Ask, "command" | "rule" | "layer">> & Partial<Pick<Ask, "reason" | "rules" | "authorization" | "egress" | "tick">>;

/** A request's card and its hash, as the ask writes them and a grant is looked up by (`grant-port.ts`). */
export function cardOf(input: PolicyInput, ask: CardAsk, key: Buffer): Effect.Effect<{ subject: Subject; hash: string }, FinError> {
  return Effect.map(
    // A branch that cannot be resolved fails the call: a card must name what it writes.
    resolveWrites(input.rule, input.payload, input.projects),
    (branches) => {
      const shown = subjectOf({ command: ask.command, tag: input.tag, payload: input.payload, rule: ask.rule, layer: ask.layer, branches });
      const rules = [...new Set([ask.rule, ...(ask.rules ?? [])])].sort();
      const subject: Subject = { ...shown, rules, ...(ask.reason === undefined ? {} : { reason: ask.reason }), ...(ask.egress === undefined ? {} : { egress: ask.egress }) };
      // The asked rules and their layer, always (round 4: one rule asking or several, no grant for
      // one rule set satisfies another), the decided plugin (id, version, grants, entry point; never
      // its basis) and the plugin's tick epoch are hashed too (8J Task 4 review).
      const { basis: _basis, ...decided } = ask.authorization ?? {};
      const extra = { rules, layer: ask.layer, ...(ask.authorization === undefined ? {} : { authorization: decided }), ...(ask.tick === undefined ? {} : { tick: ask.tick }) };
      const bound = { bound: canonicalJson(extra) };
      return { subject, hash: argsHash(key, { command: ask.command, rpc: input.tag, args: requestArgs(input.tag, input.payload), branches: subject.branches, ...bound }) };
    },
  );
}

/** What the opener of a `plugin` card states (module docs): every member the server's own. */
export interface PluginCard {
  /** The rule name the call is decided by: `plugin:<id>/gen:<model>` or `plugin:<id>/<cmd>`. */
  readonly command: string;
  /** The RPC that carries the call (`gen.run`, `plugin.file.run`). */
  readonly rpc: string;
  /** The rule that asked, and its layer. */
  readonly rule: string;
  readonly layer: RuleLayer;
  readonly plugin: { readonly id: string; readonly version: string };
  /** `gen:<provider>/<model>` or `file:<command>`. */
  readonly entry: string;
  /**
   * The resolved arguments: plain JSON only (no `Map`, `Set`, `Date`, class instance, function,
   * `bigint` or non-finite number, which would hash as something else). Their top-level `txId`,
   * `author`, `idemKey`, `argsHash` and `challenge` are dropped, as `requestArgs` drops them from a
   * rule card's: a retry under a new key is the same call.
   */
  readonly args: unknown;
  readonly branches?: readonly string[];
  /** A paid call's estimate and ceiling; none for a call that spends nothing (a publish). */
  readonly cost?: ApprovalCost | undefined;
  /**
   * Never rememberable, stated by the opener (OD3 (a): publish and every paid call are each one
   * person's yes). Typed `false` until OD3's option (b), a cost-bounded rememberable rule, is
   * designed (agent §7.2): that work widens it deliberately, never an opener by omission.
   */
  readonly remember: false;
  /** Why it asked, in the server's words. */
  readonly reason?: string;
}

const PLUGIN_ID = /^@[a-z0-9][a-z0-9-]{0,63}\/[a-z0-9][a-z0-9-]{0,63}$/;
const VERSION = /^[0-9A-Za-z.+-]{1,64}$/;
/** A token of an entry or a command's tail: printable ASCII ids (`fal-ai/flux/schnell`, `anthropic/claude-sonnet-5.5:free`), never a control, bidi or space character. */
const TOKEN = "[A-Za-z0-9._~@/:+-]{1,256}";
const ENTRY = new RegExp(`^(?:gen|file):${TOKEN}$`);
const COMMAND_TAIL = new RegExp(`^${TOKEN}$`);
const decodeCost = Schema.decodeUnknownExit(ApprovalCost);

/** `micros` of `currency` as a person reads it: `0.12 USD` (at least two decimals, never a float's rounding). */
export function moneyText(micros: number, currency: string): string {
  const frac = String(micros % 1_000_000).padStart(6, "0").replace(/0{1,4}$/, "");
  return `${Math.floor(micros / 1_000_000)}.${frac.padEnd(2, "0")} ${currency}`;
}

/** Why `v` is not plain JSON (module docs: it would hash as something else), or undefined. */
function notPlainJson(v: unknown, depth = 0): string | undefined {
  if (depth > 64) return "nested too deep";
  if (v === null || typeof v === "string" || typeof v === "boolean") return undefined;
  if (typeof v === "number") return Number.isFinite(v) ? undefined : "a non-finite number";
  if (Array.isArray(v)) {
    for (const x of v) {
      const why = x === undefined ? "an undefined array member" : notPlainJson(x, depth + 1);
      if (why !== undefined) return why;
    }
    return undefined;
  }
  if (typeof v !== "object") return `a ${typeof v}`;
  const proto = Object.getPrototypeOf(v);
  if (proto !== Object.prototype && proto !== null) return `a ${(v as { constructor?: { name?: string } }).constructor?.name ?? "non-plain"} object`;
  for (const x of Object.values(v)) {
    const why = x === undefined ? undefined : notPlainJson(x, depth + 1);
    if (why !== undefined) return why;
  }
  return undefined;
}

/**
 * `args` less their top-level volatile members (`VOLATILE`, as `requestArgs` drops them; a nested
 * `idemKey` is the call's own data and stays), as a deep copy: the opener's later changes to its
 * own object never reach the card.
 */
const steadyArgs = (args: unknown): unknown => structuredClone(plain(args) ? Object.fromEntries(Object.entries(args).filter(([k]) => !VOLATILE.has(k))) : args);

/** `v` and everything in it frozen (a card's subject is what its hash binds, never changed after). */
function deepFreeze<T>(v: T): T {
  if (v !== null && typeof v === "object" && !Object.isFrozen(v)) {
    Object.freeze(v);
    for (const x of Object.values(v)) deepFreeze(x);
  }
  return v;
}

/** The `plugin` subjects `pluginCardOf` wrote, with their hash: the only ones `Approvals.ask` takes for a `plugin` card. */
const WRITTEN = new WeakMap<Subject, string>();

/**
 * A `plugin` card and its hash (module docs). Throws on a member the server could not have
 * meant (a cost that is not integer micros of an ISO 4217 currency, an entry that is neither
 * `gen:` nor `file:`, a command that does not name the plugin): a bug in its opener, never a card.
 */
export function pluginCardOf(c: PluginCard, key: Buffer): { subject: Subject; hash: string } {
  if (!PLUGIN_ID.test(c.plugin.id) || !VERSION.test(c.plugin.version)) throw new Error(`a plugin card names a plugin id and version (${c.plugin.id})`);
  const prefix = `plugin:${c.plugin.id}/`;
  if (!c.command.startsWith(prefix) || !COMMAND_TAIL.test(c.command.slice(prefix.length))) throw new Error(`a plugin card's command names its plugin: plugin:${c.plugin.id}/<entry>`);
  if (!ENTRY.test(c.entry)) throw new Error("a plugin card's entry is gen:<provider>/<model> or file:<command>");
  if (c.cost !== undefined && decodeCost(c.cost, { onExcessProperty: "error" })._tag !== "Success") throw new Error("a plugin card's cost is integer micros of an ISO 4217 currency");
  if ((c.remember as boolean) !== false) throw new Error(`a plugin card is never rememberable (OD3)${c.cost === undefined ? "" : ": a paid call is each one person's yes"}`);
  const notJson = notPlainJson(c.args);
  if (notJson !== undefined) throw new Error(`a plugin card's arguments are plain JSON (${notJson})`);
  const args = steadyArgs(c.args);
  const plugin = { id: c.plugin.id, version: c.plugin.version };
  const cost = c.cost === undefined ? undefined : { estimateMicros: c.cost.estimateMicros, currency: c.cost.currency, basis: c.cost.basis, maxCostMicros: c.cost.maxCostMicros };
  const branches = [...(c.branches ?? [])];
  const json = canonicalJson(args);
  // The ceiling is the caller's, not a cap on the charge: a provider's charge above it is still paid (Decision 8).
  const priced = cost === undefined ? "" : `; estimate ${moneyText(cost.estimateMicros, cost.currency)}, caller's ceiling ${moneyText(cost.maxCostMicros, cost.currency)}`;
  const full = `${c.command} by ${plugin.id} ${plugin.version} (${c.entry}${priced}) ${json.slice(0, TEXT_MAX)}${branches.length === 0 ? "" : ` on ${branches.join(", ")}`}`;
  const text = full.length > TEXT_MAX ? `${full.slice(0, TEXT_MAX - 1)}…` : full;
  const rules = [c.rule];
  const base = { command: c.command, rpc: c.rpc, branches, rule: c.rule, layer: c.layer, text, rules, ...(c.reason === undefined ? {} : { reason: c.reason }), plugin, entry: c.entry, ...(cost === undefined ? {} : { cost }), remember: false as const };
  const subject: Subject = deepFreeze({ ...base, rememberScopes: scopesOf({ subject: base }), ...shownArgs(args, json) });
  const bound = canonicalJson({ kind: "plugin", plugin, entry: c.entry, cost: cost ?? null, rules, layer: c.layer, remember: false });
  const hash = argsHash(key, { command: c.command, rpc: c.rpc, args, branches, bound });
  WRITTEN.set(subject, hash);
  return { subject, hash };
}

/** Whether `subject` and `hash` are a `plugin` card `pluginCardOf` wrote, together (no other subject opens one). */
export const isPluginCard = (subject: Subject, hash: string): boolean => WRITTEN.get(subject) === hash;
