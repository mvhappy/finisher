// The rule layers as the server holds them (sub-project 7B; spec §7.2; `rules.ts` module docs): every
// applicable rule of a call from the managed, local, project, user, role and default layers (the
// last the server's compiled-in rules, `default-rules.ts`, for every call with or without a
// session: 8J Task 4), with what the
// proven remembered allows among them may lift (moved from `rules.ts`, #687 P5). A rule naming
// `where.costOver` is logged once per load (#185, `rules-unknown-where.ts` `UnknownWhereLog`): the
// server's own layers at start (`sayUnknownWhere`), and whatever a call's layers bring after.
//
// The `role` layer is the session's role by the id it recorded (8J Task 9, `definitions/roles.ts`
// `ofSession`), a pack's or the host's, never the bundled role of its local name; a recorded role
// that is not here now (its pack removed or disabled) denies every call (`role.unreadable`), as an
// unreadable file does, so its rules are never silently dropped.
//
// `${folder:<id>}` and `${library:<id>}` lines (#687 P5, `portable-roots.ts`): a deny is bound to
// its root's registered folder, or (its root not mapped here) applies to nothing and is kept apart
// (`Layered.inert`, listed `unmapped`); an allow counts as remembered only when its record is
// proven and bound to the root's mapping now (`rootBinding`).
import type { Rule, Session } from "@finisher/contracts";
import { type FileSnapshot, prefetchFiles, withSnapshot } from "./file-cache.ts";
import type { Late } from "./path-identity.ts";
import type { PathWorker } from "./path-worker.ts";
import { bindPortable, isPortable, isWorkspaceDeny } from "./portable-names.ts";
import { bindingFor, isRootCommand, type MappedRoot, type RootRegistry, rootOf } from "./portable-roots.ts";
import { DEFAULT_RULES } from "./default-rules.ts";
import { RoleCatalogue } from "./definitions/roles.ts";
import type { Role } from "./roles.ts";
import type { LocalRule, RuleStore } from "./rule-store.ts";
import { UnknownWhereLog } from "./rules-unknown-where.ts";
import type { EgressBinding, Lifts, RememberedScope } from "./rules.ts";
import { managedRules, NO_PROJECT_RULES, projectFiles, projectLayer, type ProjectRules, projectRules, pruneRemembered, RULES_FILE, unreadable, userRules } from "./trust.ts";

/** Where a call stands for the rule layers. */
export interface RuleContext {
  readonly session?: Session;
  /** The call's projects: the session's and every one the call names. */
  readonly projectIds?: readonly string[];
  /** Their files as read off the event loop (`RuleSource.prefetch`); none: read now (a person's listing, a test). */
  readonly files?: FileSnapshot;
}

/** Every applicable rule of a call, and whether each project's file applies. */
export interface Layered {
  readonly rules: readonly Rule[];
  /** What the proven remembered allows of `rules` may lift (`RuleSet`). */
  readonly lifts?: Lifts;
  readonly projects: ReadonlyMap<string, ProjectRules>;
  /** Project rules that apply to nothing here: a root deny whose root is not mapped on this server (#687 P5). */
  readonly inert?: readonly Rule[];
  /** The mapped roots the layers were taken with (#687 P5): the file tools' names and lifts use the same. */
  readonly roots?: readonly MappedRoot[];
  /** The project files did not answer in time (`RuleContext.files`): every call is denied by `project.unreadable`, late. */
  readonly late?: Late;
}

export interface RuleSource {
  layers(ctx: RuleContext): Layered;
  /** Reads the project files `ctx`'s layers need off the event loop, bounded (#530 re-check): pass them as `RuleContext.files`. */
  prefetch?(ctx: RuleContext): Promise<FileSnapshot>;
}

/** What `prefetch` holds an untrusted project's files as (never read). */
const UNTRUSTED = "untrusted";

/** The project ids of a call (`RuleContext`): the session's first. */
const idsOf = (ctx: RuleContext): string[] => [...new Set([...(ctx.session === undefined ? [] : [ctx.session.projectId]), ...(ctx.projectIds ?? [])])];

export interface LayeredRulesDeps {
  readonly serverData: string;
  readonly store: RuleStore;
  /** The role catalogue, or the host's role files alone. */
  readonly roles: RoleCatalogue | ReadonlyMap<string, Role>;
  /** The folder of a project (open, else indexed), for its `finisher.rules.json`. */
  readonly dirOf: (projectId: string) => string | undefined;
  /** The server's linked folders and libraries (#687 P5); none: no root line applies or lifts. */
  readonly roots?: RootRegistry;
  /** The server's log, for the rules naming `where.costOver` (#185); none: not said. */
  readonly log?: (line: string) => void;
  /** Reads the project files off the event loop (`prefetch`); default this finisherd's path worker. */
  readonly worker?: PathWorker;
}

/** The six layers as the server holds them (module docs; `trust.ts` for the files). */
export class LayeredRules implements RuleSource {
  readonly #d: LayeredRulesDeps;
  readonly #unknownWhere: UnknownWhereLog | undefined;
  readonly #roles: RoleCatalogue;

  constructor(d: LayeredRulesDeps) {
    this.#d = d;
    this.#roles = RoleCatalogue.of(d.roles);
    this.#unknownWhere = d.log === undefined ? undefined : new UnknownWhereLog(d.log);
  }

  /** Logs the rules of the server's own layers (managed, local, user) naming `where.costOver` (the start, module docs). */
  sayUnknownWhere(): void {
    const log = this.#unknownWhere;
    if (log === undefined) return;
    try {
      log.note([...managedRules(this.#d.serverData), ...this.#d.store.all(), ...userRules(this.#d.serverData)]);
    } catch (e) {
      this.#d.log?.(`agent rules: the rules could not be read for where.costOver: ${e instanceof Error ? e.message : String(e)}`);
    }
  }

  get serverData(): string {
    return this.#d.serverData;
  }

  /** The server's mapped roots now (#687 P5). */
  roots(): readonly MappedRoot[] {
    return this.#d.roots?.roots() ?? [];
  }

  /** A project's rules, from `files` when given (`prefetch`, off the event loop), else read now. */
  project(projectId: string | undefined, files?: FileSnapshot): ProjectRules {
    if (projectId === undefined) return NO_PROJECT_RULES;
    const p = withSnapshot(files, () => projectRules(this.#d.dirOf(projectId), this.#d.store.trustOf(projectId)));
    // A remembered rule neither file holds any more loses its record now (#678 review), never by a read older than its write (#530 re-check).
    pruneRemembered(this.#d.store, projectId, p, files?.takenAt);
    return p;
  }

  /** The files of `ctx`'s projects, read in the path worker (`file-cache.ts` `prefetchFiles`). */
  async prefetch(ctx: RuleContext, o: { readonly untrusted?: "read" } = {}): Promise<FileSnapshot> {
    const trusted: string[] = [];
    const untrusted: string[] = [];
    for (const id of idsOf(ctx)) {
      const dir = this.#d.dirOf(id);
      // `untrusted: "read"`: a status shown to a person (`agent.session.get`), not a decision: every project is read.
      if (dir !== undefined) (o.untrusted !== "read" && this.#d.store.trustOf(id) === undefined ? untrusted : trusted).push(dir);
    }
    const snap = await prefetchFiles(trusted.flatMap((d) => projectFiles(d)), this.#d.worker);
    if (untrusted.length === 0) return snap;
    // With no trust row neither file applies (`trust.ts`): never read, so a dead mount there denies nothing (held unread: no prune).
    // A path a trusted project reads too (two ids, one folder) keeps its read: never the placeholder (#530 re-check).
    const files = new Map(snap.files);
    for (const d of untrusted) for (const f of projectFiles(d)) if (!files.has(f.path)) files.set(f.path, { error: UNTRUSTED });
    return { ...snap, files };
  }

  /** Whether a project of `ctx` has a trust row now but its files were held unread as untrusted at `prefetch` (trusted since): late. */
  #trustedSince(ctx: RuleContext, files: FileSnapshot): boolean {
    return idsOf(ctx).some((id) => {
      const dir = this.#d.dirOf(id);
      if (dir === undefined || this.#d.store.trustOf(id) === undefined) return false;
      return projectFiles(dir).some((f) => {
        const got = files.files.get(f.path);
        return got !== undefined && "error" in got && got.error === UNTRUSTED;
      });
    });
  }

  layers(ctx: RuleContext): Layered {
    if (ctx.files === undefined) return this.#layers(ctx);
    const files = ctx.files;
    const layered = withSnapshot(files, () => this.#layers(ctx));
    // Trusted between `prefetch` and now: its files were never read for this decision, so it is late too.
    if (!files.late && !this.#trustedSince(ctx, files)) return layered;
    // Not read in time (a project on a mount that does not answer): denied, late, never decided without its rules.
    return { ...layered, rules: [unreadable("project", RULES_FILE), ...layered.rules], late: { what: "rulesFile" } };
  }

  /** A per-plugin allow's approved egress (`RememberedScope.egress`, agent 0023); none for any other. */
  #egressOf(layer: "local" | "project", projectId: string, r: Rule): { readonly egress?: EgressBinding } {
    if (!r.command.startsWith("plugin:")) return {};
    const egress = this.#d.store.egressOf(layer, projectId, r.id);
    return egress === undefined ? {} : { egress };
  }

  /** The `role` layer of `s` (module docs): keeps the stored rules from start (agent 0025) when recorded, falling back to `ofSession` for older sessions. */
  #roleRules(s: Session): readonly Rule[] {
    const stored = this.#roles.storedRules(s.id);
    if (stored === "corrupt") return [unreadable("role", `role:${s.roleId ?? s.role}`)];
    if (stored !== undefined) return stored;
    const { id, role, recorded } = this.#roles.ofSession(s);
    if (role !== undefined) return role.rules;
    return recorded ? [unreadable("role", `role:${id}`)] : [];
  }

  #layers(ctx: RuleContext): Layered {
    const ids = idsOf(ctx);
    const projects = new Map(ids.map((id) => [id, this.project(id, ctx.files)]));
    const role = ctx.session === undefined ? [] : this.#roleRules(ctx.session);
    // The local rules of each project (those naming none come back for each: kept once).
    const local = new Map<string, LocalRule>();
    for (const id of ids.length === 0 ? [undefined] : ids) for (const r of this.#d.store.applicable(id, ctx.session?.id)) local.set(r.id, r);
    // Proven remembered allows: a local rule by its own row, a project rule by its file's project.
    const remembered = new Map<Rule, RememberedScope>();
    const projectOf = new Map<Rule, string>();
    for (const r of local.values()) {
      const bound = r.projectId ?? (r.sessionId === undefined ? undefined : ctx.session?.projectId);
      if (bound !== undefined) projectOf.set(r, bound);
      if (r.projectId !== undefined && this.#d.store.proves(r, undefined)) remembered.set(r, { projectId: r.projectId, ...(r.sessionId === undefined ? {} : { sessionId: r.sessionId }), ...this.#egressOf("local", r.projectId, r) });
    }
    // A project's rules as they apply here: its remembered portable denies bound to its folder (#687 P1), or to their root's (P5).
    const roots = this.roots();
    const inert: Rule[] = [];
    const applied = new Map([...projects].map(([id, p]) => [id, projectRulesHere(projectLayer(p), this.#d.dirOf(id), roots, inert)]));
    for (const [id, rules] of applied) {
      for (const r of rules) {
        projectOf.set(r, id);
        // A root allow lifts only while its record's binding is the root's mapping now (P5).
        if (this.#d.store.proves(r, id) && (!isRootCommand(r.command) || boundNow(this.#d.store.bindingOf(id, r.id), bindingFor(roots, r.command)))) remembered.set(r, { projectId: id, ...this.#egressOf("project", id, r) });
      }
    }
    const rules = [...managedRules(this.#d.serverData), ...local.values(), ...[...applied.values()].flat(), ...userRules(this.#d.serverData), ...role, ...DEFAULT_RULES];
    // Said once per load, not per call (module docs).
    this.#unknownWhere?.note(rules, projectOf);
    return {
      lifts: { remembered, projectOf, projectIds: ids },
      rules,
      projects,
      inert,
      roots,
    };
  }
}

/** Whether a root allow's recorded binding is its root's mapping now (none mapped: never). */
const boundNow = (recorded: string | null | undefined, now: string | undefined): boolean => now !== undefined && recorded === now;

/**
 * A project's rules, its `${project}` portable denies bound to its folder (`path-rules.ts` resolves it; with none here dropped); a `${workspace}` one unbound (#687 P4, `path-rule-folders.ts`);
 * a `${folder:<id>}` or `${library:<id>}` one bound to its root's registered folder, or (not mapped here) put in `inert` (P5).
 */
function projectRulesHere(rules: readonly Rule[], dir: string | undefined, roots: readonly MappedRoot[], inert: Rule[]): readonly Rule[] {
  return rules.flatMap((r) => {
    if (r.effect !== "deny" || !isPortable(r.command) || isWorkspaceDeny(r)) return [r];
    if (!isRootCommand(r.command)) return dir === undefined ? [] : [bindPortable(r, dir)];
    const root = rootOf(roots, r.command);
    if (root === undefined) inert.push(r);
    return root === undefined ? [] : [bindPortable(r, root.root)];
  });
}
