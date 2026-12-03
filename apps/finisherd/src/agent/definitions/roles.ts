// The role catalogue (8J Task 9; plugins-first-class §3.2, §4.4): every enabled pack's roles
// (`pack-content.ts`), each under its qualified id. The app's own seven are the bundled pack
// `@finisher/agents`'s (P0 Task 10): with it disabled, `editor` does not resolve (fc §2.5).
//
// - **Starting a session** names a role by its qualified id (`@pub/pack:name`), or by a short
//   name that §4.4's steps 5 and 6 resolve (`names.ts`): the one bundled
//   definition (`PackDefinition.shortName`), else `NAME_UNQUALIFIED {kind: role, name,
//   candidates}`. A registry or developer pack's role is reached by its id only. A disabled
//   pack's roles are not listed, so its role is `ROLE_UNKNOWN`, and its `fix` names the pack; a
//   short name only a disabled bundled pack defines is `NAME_UNQUALIFIED` whose fix names that
//   pack, read from the installed rows (`PackContent.heldOff`, P0 Decision 8). A session start
//   resolves its role in the planner, before any provider is spawned (P0 Task 10's design point).
// - **A session's role** is the one it recorded (agent 0022: `roleRecords`), by id, never the
//   bundled role of its local name: a session of `@a/pack:editor` is never the bundled editor.
//   A session recorded before 0022 knew only the app's roles: its local name is the short name's.
// - **Pinned** (agent 0025, 8J Task 12): a session runs the definition it started with
//   (`roleSnapshot`: its rules, prompt and spawn roles alike), never the role as loaded now, but
//   only while that role's id is still here: a pack removed, disabled or revoked leaves the
//   session no role (its rules then deny every call), the snapshot notwithstanding. A session
//   from agent formats 22 to 24 has no snapshot: it runs the role loaded now (`pinned: false`),
//   which resume reports (`roleChanged`) when its hash differs from the recorded one.
// - **A child** (7B Decision 17) is one its parent role's `spawn.roles` names: a local name is
//   the parent's own pack's, a qualified id another's. The reference is checked when the child
//   starts (§3.2 "references between packs are checked at use"): a missing target makes that
//   one child unavailable (`ROLE_UNKNOWN`), and nothing else.
// - **A saved prompt's role** (`promptRoleOf`, Task 10's `PromptRoleOf`): a pack prompt's local
//   role name is its own pack's role, else the short name's; a qualified one is that id.
// - **Visibility** (fc §2.3 "Visible to `agent` and `mcp` principals", `provenance.ts`
//   `agentVisible`): a developer pack's roles do not exist for an agent caller (`{agent: true}`):
//   it cannot start, spawn, list or be offered one as a candidate; a person can.
// - **Short names**: the roles of packs whose provenance gives them one (and a test's fixed
//   `host` roles); two of one local name are a build error
//   (`ROLE_INVALID {field: name, reason: bundledClash}`), thrown when the catalogue is built.
import type { RoleDefinition } from "@finisher/core-types";
import type { Rule, Session } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import { agentVisible } from "../../plugins/provenance.ts";
import type { Role } from "../roles.ts";
import { isQualified, type Named, packOf, resolveShort, shortIndex } from "./names.ts";
import { NO_PACK_CONTENT, type PackContent, type PackDefinition, type Viewer } from "./pack-content.ts";

interface Entry extends Named {
  readonly role: Role;
}

/** The role a session runs: what it recorded (`id`), and that role if it is here now. */
export interface SessionRole {
  readonly id: string;
  readonly role?: Role;
  /** Whether the session recorded its role's id (agent 0022); one that did not knew only the app's. */
  readonly recorded: boolean;
  /** Whether `role` is the definition pinned at start (agent 0025), not the one loaded now. */
  readonly pinned?: boolean;
}

export interface RoleCatalogueDeps {
  /** Tests: fixed roles by local name (`loadRoles`), reached by short name like a bundled pack's; the server passes none. */
  readonly host?: ReadonlyMap<string, Role>;
  readonly packs?: PackContent;
  /** The role id a session recorded (agent 0022), or none for one recorded before. */
  readonly recordOf?: (sessionId: string) => string | undefined;
  /** The role definition a session pinned at start (agent 0025), none for one from before, `"corrupt"` when unreadable. */
  readonly snapshotOf?: (sessionId: string) => Role | "corrupt" | undefined;
}

/** A pack's role as a session uses it: its rules the `role` layer, sourced by its id. */
function fromPack(p: PackDefinition<RoleDefinition>): Role {
  const rules: Rule[] = p.definition.rules.map((r) => ({ ...r, layer: "role", source: `role:${p.id}`, createdAt: 0 }) as Rule);
  return { ...p.definition, id: p.id, sha256: p.sha256, rules } as Role;
}

function clash(name: string, ids: readonly string[]): never {
  throw finError("ROLE_INVALID", `two roles a short name reaches are called ${name}: ${ids.join(", ")}`, { file: `${name}.json`, field: "name", reason: "bundledClash" }, "a build bundles one definition of each local name (plugins-first-class §4.4 step 5)");
}

export class RoleCatalogue {
  readonly #d: RoleCatalogueDeps;
  readonly #packs: PackContent;

  constructor(d: RoleCatalogueDeps) {
    this.#d = d;
    this.#packs = d.packs ?? NO_PACK_CONTENT;
    // The build error: checked now, not at the first start.
    this.check();
  }

  /** Two roles one short name reaches are a build error (`ROLE_INVALID {reason: bundledClash}`): throws. */
  check(): void {
    shortIndex(this.#entries(), clash);
  }

  /** A catalogue of `roles`, given as one or as fixed roles alone (tests). */
  static of(roles: RoleCatalogue | ReadonlyMap<string, Role>): RoleCatalogue {
    return roles instanceof RoleCatalogue ? roles : new RoleCatalogue({ host: roles });
  }

  /** The fixed roles (short names), then every enabled pack's roles `v` may see. */
  #entries(v: Viewer = {}): Entry[] {
    const host = [...(this.#d.host ?? new Map<string, Role>()).values()].map((role) => ({ id: role.id, local: role.name, shortName: true, role }));
    // A fixed role replaces a pack's of the same id (a test's edited copy of a bundled role) and
    // takes its short name from any pack's (a test's own role set beside `@finisher/agents`).
    const fixed = new Set(host.map((h) => h.id));
    const shorts = new Set(host.map((h) => h.local));
    const seen = this.#packs.roles().filter((p) => !fixed.has(p.id) && (v.agent !== true || agentVisible.toAgents(p)));
    const packs = seen.map((p) => ({ id: p.id, local: p.local, shortName: p.shortName && !shorts.has(p.local), role: fromPack(p) }));
    return [...host, ...packs];
  }

  /** The role a starter named: a qualified id, else §4.4 steps 5 and 6 (module docs). */
  resolve(ref: string, v: Viewer = {}): Role {
    const entries = this.#entries(v);
    if (!isQualified(ref)) return resolveShort("role", ref, shortIndex(entries, clash), entries, (name) => this.#packs.heldOff?.("roles", name) ?? []).role;
    return entries.find((e) => e.id === ref)?.role ?? this.#unknown(ref, entries);
  }

  /** The role of qualified id `id`, if its pack is enabled (and `v` may see it). */
  byId(id: string, v: Viewer = {}): Role | undefined {
    return this.#entries(v).find((x) => x.id === id)?.role;
  }

  /** The role a bare `name` reaches now (§4.4 step 5), if any: never an error. */
  short(name: string): Role | undefined {
    return shortIndex(this.#entries(), clash).get(name)?.role;
  }

  /** Every role `v` may see, as loaded: the catalogue's listing (`review.policy` checks names against it). */
  all(v: Viewer = {}): readonly Role[] {
    return this.#entries(v).map((e) => e.role);
  }

  /**
   * The role `s` runs (module docs): by its recorded id, the definition it pinned at start while
   * that id is here (none when it is not, or its pin is unreadable: fails closed), else the one
   * loaded now; one recorded before agent 0022, the short name's.
   */
  ofSession(s: Pick<Session, "id" | "role">): SessionRole {
    const id = this.#d.recordOf?.(s.id);
    if (id !== undefined) {
      const current = this.byId(id);
      if (current === undefined) return { id, recorded: true };
      const pinned = this.#d.snapshotOf?.(s.id);
      if (pinned === "corrupt") return { id, recorded: true, pinned: true };
      return pinned === undefined ? { id, role: current, recorded: true, pinned: false } : { id, role: pinned, recorded: true, pinned: true };
    }
    const role = this.short(s.role);
    return role === undefined ? { id: s.role, recorded: false } : { id: role.id, role, recorded: false };
  }

  /**
   * The child role `ref` a session of `parent` starts (7B Decision 17): one its `spawn.roles`
   * names, resolved now; `ROLE_UNKNOWN` when the list does not name it or its target is not here.
   * An agent (Visibility, fc §2.3) is offered only the entries that resolve for it: one missing,
   * disabled or a developer pack's (which cannot be told apart) is not there for it, in the match
   * and in the refusal alike, and only a person is told which pack to install or enable.
   */
  child(parent: Role, ref: string, v: Viewer = {}): Role {
    const home = packOf(parent.id);
    const qualify = (e: string) => (isQualified(e) || home === undefined ? e : `${home}:${e}`);
    const declared = parent.spawn?.roles ?? [];
    const listed = v.agent === true ? declared.filter((e) => this.byId(qualify(e), v) !== undefined) : declared;
    const match = listed.filter((e) => e === ref || qualify(e) === ref);
    const options = (): string => {
      if (listed.length > 0) return `spawn one of: ${listed.join(", ")}`;
      return declared.length === 0 ? `a ${parent.name} session spawns no children` : "ask a person to install or enable the roles this role spawns";
    };
    const refuse = (why: string, fix?: string): never => {
      throw finError("ROLE_UNKNOWN", why, { role: ref, parentRole: parent.name, roles: [...listed] }, fix ?? options());
    };
    if (ref === "") return refuse("a child needs a role");
    if (match.length !== 1) return refuse(`a ${parent.name} session may not spawn a ${ref} child`);
    const target = qualify(match[0]!);
    return this.byId(target, v) ?? refuse(`no role ${target} is here for a ${parent.name} session's child`, enableFix(target));
  }

  /**
   * Task 10's `PromptRoleOf` (`prompts.ts`): the role a prompt of `pack` (none: a person's
   * or a project's) names. A qualified name is that id; a local one is the prompt's own pack's
   * role, else the role its short name reaches; none when nothing is here (the prompt is then
   * unavailable with its problem).
   */
  promptRoleOf(pack: string | undefined, name: string, v: Viewer = {}): Role | undefined {
    if (isQualified(name)) return this.byId(name, v);
    const own = pack === undefined ? undefined : this.byId(`${pack}:${name}`, v);
    return own ?? shortIndex(this.#entries(v), clash).get(name)?.role;
  }

  /** The qualified ids of every role `v` may see: the catalogue's listing. */
  ids(v: Viewer = {}): readonly string[] {
    return this.#entries(v).map((e) => e.id);
  }

  #unknown(ref: string, entries: readonly Entry[]): never {
    const roles = entries.map((e) => e.id);
    throw finError("ROLE_UNKNOWN", `no agent role ${ref} is here`, { role: ref, roles }, enableFix(ref));
  }
}

/** What to do about a qualified id nothing here defines: its pack may be disabled or not installed. */
function enableFix(id: string): string {
  const pack = packOf(id);
  return pack === undefined ? "name a role that is here" : `a person installs or enables ${pack} (\`fin plugin enable ${pack}\`), or names another role`;
}
