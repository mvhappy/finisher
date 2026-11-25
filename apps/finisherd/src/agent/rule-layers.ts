// The rule layers as the server holds them (sub-project 7B; spec §7.2; `rules.ts` module docs): every
// applicable rule of a call from the managed, local, project, user and role layers, with what the
// proven remembered allows among them may lift (moved from `rules.ts`, #687 P5).
import type { Rule, Session } from "@finisher/contracts";
import { bindPortable, isPortable, isWorkspaceDeny } from "./portable-names.ts";
import type { Role } from "./roles.ts";
import type { LocalRule, RuleStore } from "./rule-store.ts";
import type { Lifts, RememberedScope } from "./rules.ts";
import { managedRules, NO_PROJECT_RULES, projectLayer, type ProjectRules, projectRules, pruneRemembered, userRules } from "./trust.ts";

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
