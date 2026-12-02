// The role catalogue (8J Task 9; plugins-first-class §3.2, §4.4): the host's role files and every
// installed pack's roles (`pack-content.ts`), each under its qualified id.
//
// - **Starting a session** names a role by its qualified id (`@pub/pack:name`), or by a short
//   name that §4.4's steps 5 and 6 resolve (`names.ts`): the kernel's or the one bundled
//   definition, else `NAME_UNQUALIFIED {kind: role, name, candidates}`. A registry pack's role is
//   reached by its id only. A disabled pack's role is refused `PLUGIN_DISABLED {plugin}` and
//   listed with that problem (`list`); an id nothing defines is `ROLE_UNKNOWN`.
// - **A session's role** is the one it recorded (agent 0022: `roleRecords`), by id, never the
//   bundled role of its local name: a session of `@a/pack:editor` is never the bundled editor.
//   A session recorded before 0022 knew only the bundled roles: its local name is the host's.
// - **A child** (7B Decision 17) is one its parent role's `spawn.roles` names: a local name is
//   the parent's own pack's, a qualified id another's. The reference is checked when the child
//   starts (§3.2 "references between packs are checked at use"): a missing target makes that
//   one child unavailable (`ROLE_UNKNOWN`), and nothing else.
// - **Bundled** are the host's files (which take `@finisher/agents`'s ids, plan Decision 7) and
//   bundled packs' roles; two of one local name are a build error (`ROLE_INVALID {field: name,
//   reason: bundledClash}`), thrown when the catalogue is built.
import type { Rule, Session } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import type { Role } from "../roles.ts";
import { bundledIndex, isQualified, type Named, packOf, resolveShort } from "./names.ts";
import { NO_PACK_CONTENT, type PackContent, type PackRole } from "./pack-content.ts";

interface Entry extends Named {
  readonly role: Role;
  /** A pack's role: its pack id. */
  readonly pack?: string;
}

/** A catalogue line: a role that may be used, or one that may not, with why. */
export interface RoleListing {
  readonly id: string;
  readonly problem?: { readonly code: "PLUGIN_DISABLED"; readonly plugin: string };
}

/** The role a session runs: what it recorded (`id`), and that role if it is here now. */
export interface SessionRole {
  readonly id: string;
  readonly role?: Role;
  /** Whether the session recorded its role's id (agent 0022); one that did not knew only the host's. */
  readonly recorded: boolean;
}

export interface RoleCatalogueDeps {
  /** The host's role files by local name (`loadRoles`). */
  readonly host: ReadonlyMap<string, Role>;
  readonly packs?: PackContent;
  /** The role id a session recorded (agent 0022), or none for one recorded before. */
  readonly recordOf?: (sessionId: string) => string | undefined;
}

/** A pack's role as a session uses it: its rules the `role` layer, sourced by its id. */
function fromPack(p: PackRole): Role {
  const rules: Rule[] = p.definition.rules.map((r) => ({ ...r, layer: "role", source: `role:${p.id}`, createdAt: 0 }) as Rule);
  return { ...p.definition, id: p.id, sha256: p.sha256, rules } as Role;
}

function clash(name: string, ids: readonly string[]): never {
  throw finError("ROLE_INVALID", `two bundled roles are called ${name}: ${ids.join(", ")}`, { file: `${name}.json`, field: "name", reason: "bundledClash" }, "a build bundles one definition of each local name (plugins-first-class §4.4 step 5)");
}

export class RoleCatalogue {
  readonly #d: RoleCatalogueDeps;
  readonly #packs: PackContent;

  constructor(d: RoleCatalogueDeps) {
    this.#d = d;
    this.#packs = d.packs ?? NO_PACK_CONTENT;
    // The build error: checked now, not at the first start.
    bundledIndex(this.#entries(), clash);
  }

  /** A catalogue of `roles`, given as one or as the host's files alone. */
  static of(roles: RoleCatalogue | ReadonlyMap<string, Role>): RoleCatalogue {
    return roles instanceof RoleCatalogue ? roles : new RoleCatalogue({ host: roles });
  }

  /** The host's files (bundled, always enabled), then every pack's roles. */
  #entries(): Entry[] {
    const host = [...this.#d.host.values()].map((role) => ({ id: role.id, name: role.name, bundled: true, enabled: true, role }));
    const packs = this.#packs.roles().map((p) => ({ id: p.id, name: p.name, bundled: p.pack.bundled, enabled: p.pack.enabled, role: fromPack(p), pack: p.pack.id }));
    return [...host, ...packs];
  }

  /** The role a starter named: a qualified id, else §4.4 steps 5 and 6 (module docs). */
  resolve(ref: string): Role {
    const entries = this.#entries();
    if (!isQualified(ref)) return resolveShort("role", ref, bundledIndex(entries, clash), entries).role;
    const found = entries.find((e) => e.id === ref);
    if (found === undefined) this.#unknown(ref, entries);
    return this.#usable(found);
  }

  /** The enabled role of qualified id `id`. */
  byId(id: string): Role | undefined {
    const e = this.#entries().find((x) => x.id === id);
    return e?.enabled === true ? e.role : undefined;
  }

  /** The role `s` runs (module docs): by its recorded id; one recorded before agent 0022, the host's of its name. */
  ofSession(s: Pick<Session, "id" | "role">): SessionRole {
    const id = this.#d.recordOf?.(s.id);
    if (id !== undefined) {
      const role = this.byId(id);
      return role === undefined ? { id, recorded: true } : { id, role, recorded: true };
    }
    const host = this.#d.host.get(s.role);
    return host === undefined ? { id: s.role, recorded: false } : { id: host.id, role: host, recorded: false };
  }

  /**
   * The child role `ref` a session of `parent` starts (7B Decision 17): one its `spawn.roles`
   * names, resolved now. `ROLE_UNKNOWN` when the list does not name it or its target is not
   * here; `PLUGIN_DISABLED` when its pack is disabled.
   */
  child(parent: Role, ref: string): Role {
    const listed = parent.spawn?.roles ?? [];
    const home = packOf(parent.id);
    const qualify = (e: string) => (isQualified(e) || home === undefined ? e : `${home}:${e}`);
    const match = listed.filter((e) => e === ref || qualify(e) === ref);
    const refuse = (why: string): never => {
      throw finError(
        "ROLE_UNKNOWN",
        why,
        { role: ref, parentRole: parent.name, roles: [...listed] },
        listed.length === 0 ? `a ${parent.name} session spawns no children` : `spawn one of: ${listed.join(", ")}`,
      );
    };
    if (ref === "") return refuse("a child needs a role");
    if (match.length !== 1) return refuse(`a ${parent.name} session may not spawn a ${ref} child`);
    const target = qualify(match[0]!);
    const found = this.#entries().find((e) => e.id === target);
    if (found === undefined) return refuse(`no role ${target} is here for a ${parent.name} session's child`);
    return this.#usable(found);
  }

  /** Every role, by id: a disabled pack's with its problem. */
  list(): readonly RoleListing[] {
    return this.#entries().map((e) => (e.enabled || e.pack === undefined ? { id: e.id } : { id: e.id, problem: { code: "PLUGIN_DISABLED" as const, plugin: e.pack } }));
  }

  #usable(e: Entry): Role {
    if (e.enabled) return e.role;
    const plugin = e.pack ?? packOf(e.id) ?? e.id;
    throw finError("PLUGIN_DISABLED", `the role ${e.id} is in ${plugin}, which is disabled`, { plugin }, `a person enables ${plugin} (\`fin plugin enable ${plugin}\`), or start another role`);
  }

  #unknown(ref: string, entries: readonly Entry[]): never {
    const roles = entries.filter((e) => e.enabled).map((e) => e.id);
    throw finError("ROLE_UNKNOWN", `no agent role ${ref}`, { role: ref, roles }, `use one of: ${roles.join(", ")}`);
  }
}
