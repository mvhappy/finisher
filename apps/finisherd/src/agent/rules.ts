// Command rules in the chain (sub-project 7B Decisions 3–7; spec §7.2): `allow | ask | deny` on
// command globs, from five layers, enforced at stage 5 for `agent` principals whatever the
// transport (`fin`, `fin mcp`, a hand-written client, the built-in tool all reach the same RPC).
// This module decides (`RuleSet`) and holds the layers (`LayeredRules`); the stage-5 policy that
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
// - **Layers** (`managed` > `local` > `project` > `user` > `role`; owner decision 2026-11-08,
//   Claude Code's model): every applicable rule of every layer is combined. **A `deny` in any
//   layer wins, then an `ask`, then `allow`; no match is `allow`** within the scopes. Layer
//   order only breaks ties (which rule a refusal names) and gates trust: a local `allow` never
//   lifts a project `deny`, a role `allow` never lifts a user `ask` (only a remembered allow
//   lifts an ask, below), and nothing lifts a managed `deny` or `ask`. `local` applies always,
//   `project` only when trusted (`trust.ts`), `role` is the session's role's rules (`roles/*.json`).
// - **A remembered allow lifts a matching ask** (owner decision 2026-11-08, Decisions 4 and 12):
//   the one exception to deny > ask > allow. Per name, a `deny` anywhere still wins and a
//   managed `ask` still stands; the asks of the other layers (local, project, user, role) are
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
//   #501), `mode` and `preset` (the session's mode and provider), `bytesOver` (the files a transaction's `asset.add` ops add, by size on disk, a
//   relative path in the project folder as the store resolves it; a call adding none is 0
//   bytes; **a size that cannot be known holds**, failing closed: only `deny` and `ask` rules
//   are ever evaluated), `minutesOver` (a render's output minutes, from its payload:
//   `render-minutes.ts`, 7G Task 13; unknown minutes do not hold). **Inert until its source
//   exists:** `costOver` (no per-call cost estimate yet; a condition with no value never holds).
// - **Outcomes.** `deny` is `RULE_DENIED {rule, layer}` (exit 7). `ask` names the command, rule
//   and layer for the chain's ask: a session with an active run gets a durable card and
//   `APPROVAL_PENDING` (exit 8, `approvals.ts`), anything else 5A's `APPROVAL_REQUIRED`.
//   A dry run (an RPC that takes `dryRun`, with it set: `fin --dry-run`) passes an `ask`, as
//   it keeps nothing; a `deny` still refuses it. **A one-time grant** (7B Task 5, Decision 10:
//   a person's `allow` answer of exactly this session, command and arguments, not yet used)
//   lets an `ask` through once: it is consumed here, before the handler, and given back
//   (`Outcome.undo`) when the handler fails without committing (`approvals.ts`).
// - **Who.** Only `agent` principals (sp5 §4.4 gives people their own confirmation path), but a gc
//   deletion asks every principal that is no person (`rules-gc.ts`, #731: a built-in managed ask). A
//   session's credential brings its session (project, role, mode); a hand-minted agent
//   credential has none, so the managed, user and local layers apply to it, with the local and
//   (trusted) project-file rules of every project its call names (stage 3's resolved projects:
//   `projectId`, `pinned`, a job's `project`, an opened folder's, and any `projectId`).
import type { Principal, Rule, RuleLayer, RuleWhere, Session } from "@finisher/contracts";
import { bindPortable, isPortable, isWorkspaceDeny } from "./portable-names.ts";
import { NEVER_REMEMBERED } from "./remember-scopes.ts";
import { type CommandCandidate, type CommandNaming, NAMING } from "./command-of.ts";
import { globMatch } from "./glob.ts";
import type { Role } from "./roles.ts";
import type { LocalRule, RuleStore } from "./rule-store.ts";
import { managedRules, NO_PROJECT_RULES, projectLayer, type ProjectRules, projectRules, pruneRemembered, userRules } from "./trust.ts";
/** The long-render rule's minutes (7G Task 13), re-exported for the handlers' policy list. */
export { renderMinutes } from "./render-minutes.ts";
export { BUILTIN_GC_RULE } from "./rules-gc.ts";

export type Layer = RuleLayer;
export type RuleOutcome = { readonly effect: "allow"; readonly lifted?: Rule; readonly liftedFor?: string } | { readonly effect: "deny"; readonly rule: Rule; readonly layer: Layer } | { readonly effect: "ask"; readonly rule: Rule; readonly layer: Layer };

/** Ties between rules of one effect go to the higher layer. */
export const LAYER_ORDER: readonly Layer[] = ["managed", "local", "project", "user", "role"];
const RANK: Readonly<Record<Layer, number>> = Object.fromEntries(LAYER_ORDER.map((l, i) => [l, i])) as Record<Layer, number>;

/** What stage 5 resolved about a call, for `where` (absent: not known, so the condition does not hold). */
export interface Resolved {
  /** Every branch id the call writes, acts on, forks from or reads. */
  readonly branches: readonly string[];
  /** The ids `where.branch` references resolve to in the call's project (an unknown one is absent). */
  readonly refs: ReadonlyMap<string, string>;
  /** What the call's `asset.add` ops add (0: none); absent: a size that cannot be known. */
  readonly bytes?: number;
  readonly minutes?: number;
  readonly costMicros?: number;
}

export const NOTHING_RESOLVED: Resolved = { branches: [], refs: new Map(), bytes: 0 };

/** Whether a rule's `where` holds for one call. */
export function holds(w: RuleWhere | undefined, session: Session | undefined, r: Resolved): boolean {
  if (w === undefined) return true;
  if (w.mode !== undefined && session?.mode !== w.mode) return false;
  if (w.preset !== undefined && session?.provider !== w.preset) return false;
  if (w.branch !== undefined) {
    const id = r.refs.get(w.branch);
    if (id === undefined || !r.branches.includes(id)) return false;
  }
  const over = (limit: number | undefined, value: number | undefined) => limit === undefined || (value !== undefined && value > limit);
  // Unknown bytes hold (fail closed); unknown minutes and cost do not (inert, module docs).
  const bytes = w.bytesOver === undefined || r.bytes === undefined || r.bytes > w.bytesOver;
  return bytes && over(w.minutesOver, r.minutes) && over(w.costOver, r.costMicros);
}

/** Where a remembered allow was given: its project, and its session when session-scoped. */
export interface RememberedScope {
  readonly projectId: string;
  readonly sessionId?: string;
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
    const covered = input.files !== undefined ? undefined : this.#covered(input.liftedBy === undefined ? [input.command] : [input.command, input.liftedBy], input.session);
    const spellings = input.spellings ?? [input.command];
    let [ask, lifted]: (Rule | undefined)[] = [];
    for (const rule of this.rules) {
      if (!spellings.some((s) => decides(rule, s)) || !holds(rule.where, input.session, input.resolved)) continue;
      if (rule.effect === "deny") return { effect: "deny", rule, layer: rule.layer };
      if (ask === undefined && (covered === undefined ? this.#filesLift(rule, input.files!, input.session) : this.#lifted(rule, covered))) lifted ??= rule;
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
  #covered(names: readonly string[], session: Session | undefined, portable?: string): Set<string> {
    const covered = new Set<string>();
    for (const [rule, scope] of this.#remembered(session)) {
      // A portable allow: only by the target's portable name, for the session's own project (module docs).
      if (isPortable(rule.command)) {
        if (portable === rule.command && scope.projectId === session?.projectId) covered.add(scope.projectId);
        continue;
      }
      // A command no card offers to remember never lifts, by any record (#668: one written before).
      const lifts = this.#liftsFor(rule.command);
      if (lifts !== undefined && names.includes(lifts) && !NEVER_REMEMBERED.has(lifts.replace(/^rpc:/, ""))) covered.add(scope.projectId);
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
      ask ??= { ...o, command: (files === undefined ? undefined : this.#cardOf(o.rule, files, session)) ?? stand ?? command, ...via, ...(retired === undefined ? {} : { retiredRemembered: retired }), ...(never ? { remember: false as const } : {}) };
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

/** Where a call stands for the rule layers. */
export interface RuleContext {
  readonly session?: Session;
  /** The call's projects: the session's and every one the call names. */
  readonly projectIds?: readonly string[];
}

/** Every applicable rule of a call, and whether each project's file applies. */
export interface Layered {
  readonly rules: readonly Rule[];
  /** What the proven remembered allows of `rules` may lift (`RuleSet`). */
  readonly lifts?: Lifts;
  readonly projects: ReadonlyMap<string, ProjectRules>;
}

export interface RuleSource {
  layers(ctx: RuleContext): Layered;
}

export interface LayeredRulesDeps {
  readonly serverData: string;
  readonly store: RuleStore;
  readonly roles: ReadonlyMap<string, Role>;
  /** The folder of a project (open, else indexed), for its `finisher.rules.json`. */
  readonly dirOf: (projectId: string) => string | undefined;
}

/** The five layers as the server holds them (module docs; `trust.ts` for the files). */
export class LayeredRules implements RuleSource {
  readonly #d: LayeredRulesDeps;

  constructor(d: LayeredRulesDeps) {
    this.#d = d;
  }

  get serverData(): string {
    return this.#d.serverData;
  }

  project(projectId: string | undefined): ProjectRules {
    if (projectId === undefined) return NO_PROJECT_RULES;
    const p = projectRules(this.#d.dirOf(projectId), this.#d.store.trustOf(projectId));
    // A remembered rule neither file holds any more loses its record now (#678 review).
    pruneRemembered(this.#d.store, projectId, p);
    return p;
  }

  layers(ctx: RuleContext): Layered {
    const ids = [...new Set([...(ctx.session === undefined ? [] : [ctx.session.projectId]), ...(ctx.projectIds ?? [])])];
    const projects = new Map(ids.map((id) => [id, this.project(id)]));
    const role = ctx.session === undefined ? [] : (this.#d.roles.get(ctx.session.role)?.rules ?? []);
    // The local rules of each project (those naming none come back for each: kept once).
    const local = new Map<string, LocalRule>();
    for (const id of ids.length === 0 ? [undefined] : ids) for (const r of this.#d.store.applicable(id, ctx.session?.id)) local.set(r.id, r);
    // Proven remembered allows: a local rule by its own row, a project rule by its file's project.
    const remembered = new Map<Rule, RememberedScope>();
    const projectOf = new Map<Rule, string>();
    for (const r of local.values()) {
      const bound = r.projectId ?? (r.sessionId === undefined ? undefined : ctx.session?.projectId);
      if (bound !== undefined) projectOf.set(r, bound);
      if (r.projectId !== undefined && this.#d.store.proves(r, undefined)) remembered.set(r, { projectId: r.projectId, ...(r.sessionId === undefined ? {} : { sessionId: r.sessionId }) });
    }
    // A project's rules as they apply here: its remembered portable denies bound to its folder (#687 P1).
    const applied = new Map([...projects].map(([id, p]) => [id, projectRulesHere(projectLayer(p), this.#d.dirOf(id))]));
    for (const [id, rules] of applied) {
      for (const r of rules) {
        projectOf.set(r, id);
        if (this.#d.store.proves(r, id)) remembered.set(r, { projectId: id });
      }
    }
    return {
      lifts: { remembered, projectOf, projectIds: ids },
      rules: [
        ...managedRules(this.#d.serverData),
        ...local.values(),
        ...[...applied.values()].flat(),
        ...userRules(this.#d.serverData),
        ...role,
      ],
      projects,
    };
  }
}

/** A project's rules, its `${project}` portable denies bound to its folder (`path-rules.ts` resolves it; with none here dropped); a `${workspace}` one unbound (#687 P4, `path-rule-folders.ts`). */
const projectRulesHere = (rules: readonly Rule[], dir: string | undefined): readonly Rule[] =>
  rules.flatMap((r) => (r.effect !== "deny" || !isPortable(r.command) || isWorkspaceDeny(r) ? [r] : dir === undefined ? [] : [bindPortable(r, dir)]));
