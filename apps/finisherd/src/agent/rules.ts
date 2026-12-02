// Command rules in the chain (sub-project 7B Decisions 3–7; spec §7.2): `allow | ask | deny` on
// command globs, from six layers, enforced at stage 5 for `agent` and `mcp` principals whatever the
// transport (`fin`, `fin mcp`, a hand-written client, the built-in tool all reach the same RPC).
// This module decides (`RuleSet`); the layers (`LayeredRules`) are `rule-layers.ts`, re-exported here; the stage-5 policy that
// applies them, with `where`'s resolution, grants and the decision record, is `command-rules.ts`.
//
// - **Names.** A call is named by every command it could be (`commandsOf`: shared RPCs, alias
//   ops, `batch` for several ops, `render` for a `media.render` job, always `rpc:<method>` last); each
//   name is evaluated and the strictest outcome wins, so a payload shaped to look like another
//   command can only tighten. **Old names** (arch D54, #325): a renamed command is also named by
//   its aliases, live or retired, so a `deny` or `ask` written for an old name holds for ever;
//   the refusal and the card name the current command (`matchedAs`: the spelling matched). A
//   remembered allow resolves its own spelling: a current name or a live alias lifts exactly
//   that command (never another command of the same RPC), a retired alias lifts nothing (the
//   card says so), anything else (`tool:`, `rpc:`) compares as written. A plugin command
//   (#550) is named by every spelling the host's record has in its set; a remembered allow lifts
//   it only through its current name or a live alias of it in the installed version, never a
//   sibling's name or a dropped one; a plugin spelling never recorded compares as written.
// - **Layers** (`managed` > `local` > `project` > `user` > `role` > `default`; owner decision 2026-11-08,
//   Claude Code's model): every applicable rule of every layer is combined. **A `deny` in any
//   layer wins, then an `ask`, then `allow`; no match is `allow`** within the scopes. Layer
//   order only breaks ties (which rule a refusal names) and gates trust: a local `allow` never
//   lifts a project `deny`, a role `allow` never lifts a user `ask` (only a remembered allow
//   lifts an ask, below), and nothing lifts a managed `deny` or `ask`. `local` applies always,
//   `project` only when trusted (`trust.ts`), `role` is the session's role's rules (`roles/*.json`),
//   `default` the server's compiled-in rules for every agent principal (`default-rules.ts`, 8J Task 4).
// - **A remembered allow lifts a matching ask** (owner decision 2026-11-08, Decisions 4 and 12):
//   the one exception to deny > ask > allow. Per name, a `deny` anywhere still wins and a
//   managed `ask` still stands; the asks of the other layers (local, project, user, role, default) are
//   lifted when an applicable *remembered* `allow` names exactly that name (its command is the
//   name, no glob, no `where`; its session or project scope already held to apply). Only that
//   name: an ask raised on another name of the same call stands, and the strictest name wins.
//   Only its project: a remembered allow (each is given in one project, `session` ones for one
//   session too) lifts an ask bound to its project (a project file's, a local rule's of the
//   project or of a session in it); an ask bound to none (user, role, a local rule for every
//   project) only when every project the call names has its own remembered allow.
//   **Remembered is proven, never claimed**: the rule's id, layer, project, session and command
//   must match the server's record of the `remember` that wrote it (`agent_remembered`,
//   `RuleStore.proves`; only allows are recorded; a project record names its file and only that
//   file proves it; trusting drops the records of the rules file's remembered rules it no longer
//   holds, every read those of `finisher.remembered.json`'s, #678). A rule's `source` (`approval:<id>`) is display only: files never set
//   it (the reader fills it), `agent.rules.add` writes its own, and a file rule reusing a
//   remembered id or claiming a source matches no record of its layer and project. A project
//   file's remembered rule lifts only while the file is trusted, as all its rules apply; one of
//   `finisher.remembered.json` while the project has a trust row on this server (#678, `trust.ts`).
//   **A portable one** (`tool:<Tool>(${project}/<relative>)`, #687 P1, or `${workspace}/…`, P4;
//   `portable-names.ts`) lifts only by a file target's portable name (`FileTargets`, `harnessLift`),
//   computed under the requesting session's workspace or project, and only for that project's own.
// - **`where`** conditions hold only on values the server resolved at stage 5; all present must
//   hold. Active now: `branch` (a reference resolved per project, against the branches the call
//   writes, acts on, forks from or reads, or the one its RPC defaults to when the call omits it:
//   #501), `mode` and `preset` (the session's mode and provider), `bytesOver` (the files a transaction's `asset.add` ops add and
//   its `asset.update` ops relink an asset to, a relative path in the project folder as the store
//   resolves it, each the size of the content its op's fingerprint names, which is what the
//   commit records, never the file's size on disk when the rule looks: #785, `added-bytes.ts`; a
//   call adding or relinking none is 0 bytes; **a size that cannot be known holds**, failing closed: only `deny` and `ask` rules
//   are ever evaluated), `minutesOver` (a render's output minutes, from its payload:
//   `render-minutes.ts`, 7G Task 13; unknown minutes do not hold), `pluginHolds` (the plugin the
//   call would run, from its per-plugin name: `rules-plugin-holds.ts`, 8J Task 4; a plugin that
//   cannot be resolved holds, a call that runs no plugin code does not; the plugin's "agents may
//   call this plugin unasked" tick exempts it from `default.plugin-egress` alone; a `plugin:?/…`
//   name is never lifted by a remembered allow; each per-plugin name reads its own plugin; an ask
//   of it is lifted only by a remembered allow from a card that asked egress, bound to that
//   plugin's version, egress fingerprint and tick epoch now, `egressCovered`, agent 0023, plugins 0013, 8J Task 4 review). The strictest outcome over a call's names names the highest
//   layer's ask (a project ask of `analysis.run` over the default ask of the plugin's name). **No source yet:** `costOver`
//   (no per-call cost estimate, #185, `rules-unknown-where.ts`): refused on write, and a read
//   rule's holds, failing closed as an unknown size: a `deny` or `ask` applies to every call its
//   other conditions hold for; an `allow` never fires (none decides; the gc lift skips it).
// - **Outcomes.** `deny` is `RULE_DENIED {rule, layer}` (exit 7). `ask` names the command, rule
//   and layer for the chain's ask: a session with an active run gets a durable card and
//   `APPROVAL_PENDING` (exit 8, `approvals.ts`), anything else 5A's `APPROVAL_REQUIRED`.
//   A dry run (an RPC that takes `dryRun`, with it set: `fin --dry-run`) passes an `ask`, as
//   it keeps nothing; a `deny` still refuses it. **A one-time grant** (7B Task 5, Decision 10:
//   a person's `allow` answer of exactly this session, command and arguments, not yet used)
//   lets an `ask` through once: it is consumed here, before the handler, and given back
//   (`Outcome.undo`) when the handler fails without committing (`approvals.ts`).
// - **Who.** Only `agent` and `mcp` principals (sp5 §4.4 gives people their own confirmation path; 8J Task 4b:
//   an `mcp` client meets every layer but `role`, has no session and its id is never read as one), but a gc
//   deletion asks every principal that is no person (`rules-gc.ts`, #731: a built-in managed ask). A
//   session's credential brings its session (project, role, mode); a hand-minted agent
//   credential has none, so the managed, user and local layers apply to it, with the local and
//   (trusted) project-file rules of every project its call names (stage 3's resolved projects:
//   `projectId`, `pinned`, a job's `project`, an opened folder's, and any `projectId`).
import type { Principal, Rule, RuleLayer, RuleWhere, Session } from "@finisher/contracts";
import { isPortable } from "./portable-names.ts";
import { neverRemembered } from "./remember-scopes.ts";
import { type PluginReach, pluginHoldsHolds } from "./rules-plugin-holds.ts";
import { isDefaultEgress } from "./default-rules.ts";
import { type CommandCandidate, type CommandNaming, NAMING } from "./command-of.ts";
import { globMatch } from "./glob.ts";
import type { RuleSource } from "./rule-layers.ts";
/** The long-render rule's minutes (7G Task 13), re-exported for the handlers' policy list. */
export { renderMinutes } from "./render-minutes.ts";
export { BUILTIN_GC_RULE } from "./rules-gc.ts";
export { type Layered, LayeredRules, type LayeredRulesDeps, type RuleContext, type RuleSource } from "./rule-layers.ts";

export type Layer = RuleLayer;
export type RuleOutcome = { readonly effect: "allow"; readonly lifted?: Rule; readonly liftedFor?: string } | { readonly effect: "deny"; readonly rule: Rule; readonly layer: Layer } | { readonly effect: "ask"; readonly rule: Rule; readonly layer: Layer };

/** Ties between rules of one effect go to the higher layer. */
export const LAYER_ORDER: readonly Layer[] = ["managed", "local", "project", "user", "role", "default"];
const RANK: Readonly<Record<Layer, number>> = Object.fromEntries(LAYER_ORDER.map((l, i) => [l, i])) as Record<Layer, number>;

/** What stage 5 resolved about a call, for `where` (absent: not known, so the condition does not hold). */
export interface Resolved {
  /** Every branch id the call writes, acts on, forks from or reads. */
  readonly branches: readonly string[];
  /** The ids `where.branch` references resolve to in the call's project (an unknown one is absent). */
  readonly refs: ReadonlyMap<string, string>;
  /** What the call's `asset.add` ops add and `asset.update` ops relink to (0: none); absent: a size that cannot be known. */
  readonly bytes?: number;
  readonly minutes?: number;
  readonly costMicros?: number;
  /** The plugin the call would run (`where.pluginHolds`); absent: it runs none. */
  readonly plugin?: PluginReach;
  /** Each per-plugin name's plugin (`pluginReachesOf`): a name's rules read its own (`RuleSet.evaluate`). */
  readonly plugins?: ReadonlyMap<string, PluginReach>;
}

export const NOTHING_RESOLVED: Resolved = { branches: [], refs: new Map(), bytes: 0 };

/** Whether a rule's `where` holds for one call; `egress`: the rule is `default.plugin-egress`, which the plugin's tick exempts it from (`pluginHoldsHolds`). */
export function holds(w: RuleWhere | undefined, session: Session | undefined, r: Resolved, egress = false): boolean {
  if (w === undefined) return true;
  if (w.mode !== undefined && session?.mode !== w.mode) return false;
  if (w.preset !== undefined && session?.provider !== w.preset) return false;
  if (w.branch !== undefined) {
    const id = r.refs.get(w.branch);
    if (id === undefined || !r.branches.includes(id)) return false;
  }
  const over = (limit: number | undefined, value: number | undefined) => limit === undefined || (value !== undefined && value > limit);
  // Unknown bytes and cost hold (fail closed); unknown minutes do not (module docs).
  const failClosed = (limit: number | undefined, value: number | undefined) => limit === undefined || value === undefined || value > limit;
  return failClosed(w.bytesOver, r.bytes) && over(w.minutesOver, r.minutes) && failClosed(w.costOver, r.costMicros) && pluginHoldsHolds(w.pluginHolds, r.plugin, egress);
}

/** Where a remembered allow was given: its project, and its session when session-scoped. */
export interface RememberedScope {
  readonly projectId: string;
  readonly sessionId?: string;
  /**
   * The plugin egress it was approved for (`agent_remembered.egressBinding`, 8J Task 4 review):
   * it lifts a `where.pluginHolds` ask only for that plugin while the plugin's egress
   * (`PluginRecord.egress`) is within these tokens. Absent: it lifts no such ask.
   */
  readonly egress?: EgressBinding;
}

/**
 * A remembered allow's approved plugin egress (`RememberedScope.egress`): only from a card that
 * asked `default.plugin-egress`, with the plugin's version, egress fingerprint (`egressTokens`)
 * and tick epoch then (`PluginRecord.tick`).
 */
export interface EgressBinding {
  readonly plugin: string;
  readonly version: string;
  readonly tokens: readonly string[];
  readonly tick: string;
}

/**
 * Whether `binding` covers the plugin `reach` resolved to now (module docs, round 4): the same
 * plugin at the same version, exactly the approved egress fingerprint (a secret's mode
 * included), and its tick unchanged since (setting or clearing it renews the epoch). Any update
 * asks again once. An unresolved plugin, or one without an epoch: never.
 */
export function egressCovered(binding: EgressBinding | undefined, reach: PluginReach | undefined): boolean {
  if (binding === undefined || reach?.kind !== "plugin" || reach.id !== binding.plugin) return false; // kind-check: a PluginReach, not a principal
  const r = reach.record;
  const same = r.egress.length === binding.tokens.length && r.egress.every((t) => binding.tokens.includes(t));
  return r.tick !== undefined && r.tick === binding.tick && r.version === binding.version && same;
}

/** What a remembered allow may lift in one call (module docs). */
export interface Lifts {
  /** The allows of the call's rules proven to be a `remember`'s (`RuleStore.proves`), with their scope. */
  readonly remembered: ReadonlyMap<Rule, RememberedScope>;
  /** The project a project-bound rule applies to (a project file's, a local rule's own or its session's). */
  readonly projectOf?: ReadonlyMap<Rule, string>;
  /** The call's projects: a rule bound to none applies to each of them. */
  readonly projectIds: readonly string[];
}

const NO_LIFTS: Lifts = { remembered: new Map(), projectIds: [] };

/**
 * A file tool's targets as the kernel resolves them (`path-rules.ts` `RequestPaths.targets`):
 * each one's name, `tool:<Tool>(<resolved path>)` (on Windows spelled with `/`), and whether a
 * remembered allow of it may lift an ask (not when its `..` walk reaches another file). Null:
 * never lifted (a search, a path that does not normalise or is not resolved, more than
 * `MAX_TARGETS`, an oversized input). `portable`: its portable name under the session's project
 * (`portable-names.ts`), which a portable remembered allow of that project lifts too (module docs).
 */
export type FileTargets = readonly { readonly name: string; readonly liftable: boolean; readonly portable?: string }[] | null;

/** Whether `rule` can decide a call named `command`: an `allow` never does (only a remembered one lifts an ask, and it has no `where`). */
export const decides = (rule: Rule, command: string): boolean => rule.effect !== "allow" && globMatch(rule.command, command);

/** One command a call could be and every spelling it goes by (`decide`); `command` absent: a name that is no registry command. */
interface Named {
  readonly command?: string;
  readonly spellings: string[];
  /** The spellings that belong to another command of a merged plugin set (`via: sibling`, #550). */
  readonly siblings: Set<string>;
}

/** What `decide` answers: the outcome, the name it was decided on and how the rule matched. */
export type Decided = RuleOutcome & {
  readonly command?: string;
  readonly remember?: false;
  /** The old name a rule matched through (arch D54). */
  readonly matchedAs?: string;
  /** `matchedAs` is another command's name or alias in a set a plugin's versions merged (#550), not an old name of this one. */
  readonly sibling?: true;
  /** A remembered allow of this command's retired name, which lifts nothing (arch D54). */
  readonly retiredRemembered?: string;
};

/** The applicable rules of one call, every layer together. */
export class RuleSet {
  readonly rules: readonly Rule[];
  readonly #lifts: Lifts;
  readonly #naming: CommandNaming;

  constructor(rules: readonly Rule[], lifts: Lifts = NO_LIFTS, naming: CommandNaming = NAMING) {
    this.rules = [...rules].sort((a, b) => RANK[a.layer] - RANK[b.layer]);
    this.#lifts = lifts;
    this.#naming = naming;
  }

  /** The command a remembered allow's own spelling lifts (module docs): a retired alias none. */
  #liftsFor(spelling: string): string | undefined {
    const r = this.#naming.resolve(spelling);
    return r.kind === "unknown" ? spelling : r.kind === "retired" ? undefined : r.command.name;
  }

  /** The names of a call grouped by command, in order: a spelling is the registry's or stands alone. */
  #group(names: readonly (string | CommandCandidate)[]): Named[] {
    const groups = new Map<string, Named>();
    for (const n of names) {
      const c: CommandCandidate = typeof n === "string" ? this.#candidate(n) : n;
      const key = c.command === undefined ? `\u0000${c.spelling}` : c.command;
      const g = groups.get(key) ?? { ...(c.command === undefined ? {} : { command: c.command }), spellings: [], siblings: new Set<string>() };
      groups.set(key, g);
      if (!g.spellings.includes(c.spelling)) g.spellings.push(c.spelling);
      if (c.via === "sibling") g.siblings.add(c.spelling);
    }
    return [...groups.values()];
  }

  #candidate(spelling: string): CommandCandidate {
    const r = this.#naming.resolve(spelling);
    return r.kind === "unknown" ? { spelling, via: "rpc" } : { command: r.command.name, spelling, via: r.kind };
  }

  /**
   * One name's outcome: a `deny` anywhere, else the highest-layer `ask` no remembered allow of
   * exactly this name lifts (a managed one never is), else `allow`.
   */
  evaluate(input: { readonly command: string; readonly spellings?: readonly string[]; readonly liftedBy?: string; readonly files?: FileTargets; readonly principal?: Principal; readonly session?: Session; readonly resolved: Resolved }): RuleOutcome {
    // A file tool's ask is lifted by its targets' resolved names alone, never by its text (a
    // link's spelling; review B-1 of 87d6dc149).
    const lifting = input.liftedBy === undefined ? [input.command] : [input.command, input.liftedBy];
    const covered = input.files !== undefined ? undefined : this.#covered(lifting, input.session);
    const spellings = input.spellings ?? [input.command];
    // This name's plugin (a call may name several: `Resolved.plugins`).
    const own = input.resolved.plugins === undefined ? undefined : spellings.map((s) => input.resolved.plugins!.get(s)).find((r) => r !== undefined);
    const resolved: Resolved = own === undefined ? input.resolved : { ...input.resolved, plugin: own };
    // An egress ask is lifted only by allows approved for this plugin's egress now (module docs).
    let egress: Set<string> | undefined;
    const coveredFor = (rule: Rule): Set<string> | undefined => {
      if (covered === undefined || rule.where?.pluginHolds === undefined) return covered;
      return (egress ??= this.#covered(lifting, input.session, undefined, (scope) => egressCovered(scope.egress, resolved.plugin)));
    };
    let [ask, lifted]: (Rule | undefined)[] = [];
    for (const rule of this.rules) {
      if (!spellings.some((s) => decides(rule, s)) || !holds(rule.where, input.session, resolved, isDefaultEgress(rule))) continue;
      if (rule.effect === "deny") return { effect: "deny", rule, layer: rule.layer };
      const by = coveredFor(rule);
      if (ask === undefined && (by === undefined ? this.#filesLift(rule, input.files!, input.session) : this.#lifted(rule, by))) lifted ??= rule;
      else ask ??= rule;
    }
    return ask === undefined ? { effect: "allow", ...(lifted === undefined ? {} : { lifted }) } : { effect: "ask", rule: ask, layer: ask.layer };
  }

  /** The remembered allows that apply to `session` (no `where`, its session's when session-scoped), with their scope. */
  *#remembered(session: Session | undefined): Iterable<[Rule, RememberedScope]> {
    for (const rule of this.rules) {
      const scope = rule.effect === "allow" ? this.#lifts.remembered.get(rule) : undefined;
      if (scope !== undefined && rule.where === undefined && (scope.sessionId === undefined || scope.sessionId === session?.id)) yield [rule, scope];
    }
  }

  /**
   * The projects a remembered allow of exactly one of `names` covers (for its session, if it has
   * one). A name is a command's current name or no registry spelling; the allow's own spelling
   * is resolved first (module docs: a live alias stands for its command, a retired one for none).
   */
  #covered(names: readonly string[], session: Session | undefined, portable?: string, bound?: (scope: RememberedScope) => boolean): Set<string> {
    const covered = new Set<string>();
    for (const [rule, scope] of this.#remembered(session)) {
      if (bound !== undefined && !bound(scope)) continue;
      // A portable allow: only by the target's portable name, for the session's own project (module docs).
      if (isPortable(rule.command)) {
        if (portable === rule.command && scope.projectId === session?.projectId) covered.add(scope.projectId);
        continue;
      }
      // A command no card offers to remember never lifts, by any record (#668: one written before).
      const lifts = this.#liftsFor(rule.command);
      if (lifts !== undefined && names.includes(lifts) && !neverRemembered(lifts.replace(/^rpc:/, ""))) covered.add(scope.projectId);
    }
    return covered;
  }

  /** A remembered allow of `command`'s retired name that would apply here (the card says it lifts nothing). */
  #retiredFor(command: string, session: Session | undefined): string | undefined {
    for (const [rule] of this.#remembered(session)) {
      const r = this.#naming.resolve(rule.command);
      if (r.kind === "retired" && r.command.name === command) return rule.command;
    }
    return undefined;
  }

  /**
   * Whether a remembered allow of exactly `command` lifts `ask` (`evaluate`'s rule): never a deny or a managed ask.
   * Only the remembered rule's spelling is resolved, not `command`'s: pass a current name or a non-registry target
   * (its one caller, `path-rules.ts`, passes `tool:` names).
   */
  lifts(ask: Rule, command: string, session: Session | undefined, portable?: string): boolean {
    return ask.effect === "ask" && this.#lifted(ask, this.#covered([command], session, portable));
  }

  /** A file tool's ask is lifted when each target is liftable and lifts it by its own resolved name. */
  #filesLift(ask: Rule, files: FileTargets, session: Session | undefined): boolean {
    return files !== null && files.length > 0 && files.every((t) => t.liftable && this.#lifted(ask, this.#covered([t.name], session, t.portable)));
  }

  /** The name a file tool's card for `ask` names: its first target not lifted, else its first; undefined when it does not normalise. */
  #cardOf(ask: Rule, files: FileTargets, session: Session | undefined): string | undefined {
    if (files === null || files.length === 0) return undefined;
    return (files.find((t) => !(t.liftable && this.#lifted(ask, this.#covered([t.name], session, t.portable)))) ?? files[0]!).name;
  }

  /** An ask is lifted when every project it applies to in this call is covered; a managed one never is. */
  #lifted(ask: Rule, covered: ReadonlySet<string>): boolean {
    if (ask.layer === "managed" || covered.size === 0) return false;
    const bound = this.#lifts.projectOf?.get(ask);
    const projects = bound === undefined ? this.#lifts.projectIds : [bound];
    return projects.length > 0 && projects.every((p) => covered.has(p));
  }

  /**
   * The strictest outcome over every name a call could be, with the name it was decided on. A
   * bare tool name (`tool:X`) is never remembered (`remember.ts`), so an ask on it stands for the
   * request: its card names `specific` (the request's most specific name), whose remembered allow
   * lifts it for this request only. A file tool's (`files`, `path-rules.ts` `RequestPaths`) card
   * names a target's resolved path instead, and only remembered allows of every target's resolved
   * name lift its asks, bare or not (review B-1 of 87d6dc149: a link's spelling never lifts); an
   * ask none could lift (null, or a target never liftable) says `remember: false` for its card.
   */
  decide(commands: readonly (string | CommandCandidate)[], session: Session | undefined, resolved: Resolved, specific?: string, files?: FileTargets): Decided {
    let [ask, lifted]: (Decided | undefined)[] = [];
    const never = files === null || (files !== undefined && (files.length === 0 || files.some((t) => !t.liftable)));
    // A command's spellings are decided together (arch D54): the outcome names the command.
    for (const { command: of, spellings, siblings } of this.#group(commands)) {
      const command = of ?? spellings[0]!;
      const stand = of === undefined && specific !== undefined && specific !== command && BARE_TOOL.test(command) ? specific : undefined;
      const o = this.evaluate({ command, spellings, ...(stand === undefined ? {} : { liftedBy: stand }), ...(files === undefined ? {} : { files }), ...(session === undefined ? {} : { session }), resolved });
      if (o.effect === "allow") {
        // `lifted`: for the decision record (#747).
        if (o.lifted !== undefined) lifted ??= { ...o, liftedFor: command };
        continue;
      }
      const matched = spellings.find((s) => globMatch(o.rule.command, s));
      const via = matched === undefined || matched === command ? {} : { matchedAs: matched, ...(siblings.has(matched) ? { sibling: true as const } : {}) };
      if (o.effect === "deny") return { ...o, command, ...via };
      const retired = of === undefined ? undefined : this.#retiredFor(of, session);
      // The highest layer's ask over every name of the call (finding 7: a higher layer's ask on
      // an old name wins over a default ask on the per-plugin name); on a tie, the first name's.
      if (ask !== undefined && RANK[o.layer] >= RANK[(ask as { readonly layer: Layer }).layer]) continue;
      ask = { ...o, command: (files === undefined ? undefined : this.#cardOf(o.rule, files, session)) ?? stand ?? command, ...via, ...(retired === undefined ? {} : { retiredRemembered: retired }), ...(never ? { remember: false as const } : {}) };
    }
    return ask ?? lifted ?? { effect: "allow" };
  }
}

/** A bare tool name: `tool:X`, no input text. */
const BARE_TOOL = /^tool:[^(]*$/;

/** The rule a CLI harness's request no rule decided asks under (`harnessLift`; never stored or listed). */
export const HARNESS_ASK_RULE = "harness.ask";

/**
 * What lifts `harness.ask` for a CLI harness's request that no rule decided (plan 7D/7E auto
 * modes, AM-2; owner, 2026-11-18, Q2(a)): only a proven remembered allow (`lifts.remembered`,
 * `RuleStore.proves`) whose command is exactly `name` (the request's most specific name), with no
 * `where`, given in the session's project and, when session-scoped, in this session. An exact
 * lookup, never a glob match (review B-1: a name is the request's whole input, up to 1 MiB, and
 * matching it as a pattern was quadratic). A file target's `portable` name is looked up too (a
 * portable remembered allow, #687 P1). Answers the remembered rule, else undefined (ask).
 */
export function harnessLift(name: string, s: Session, rules: readonly Rule[], lifts: Lifts | undefined, portable?: string): Rule | undefined {
  if (lifts === undefined) return undefined;
  for (const rule of rules) {
    if (rule.effect !== "allow" || rule.where !== undefined || (rule.command !== name && rule.command !== portable)) continue;
    const scope = lifts.remembered.get(rule);
    if (scope !== undefined && scope.projectId === s.projectId && (scope.sessionId === undefined || scope.sessionId === s.id)) return rule;
  }
  return undefined;
}

