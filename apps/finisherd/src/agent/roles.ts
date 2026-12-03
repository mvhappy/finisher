// Agent roles (sub-project 7 §6.2; plan 7B Decision 14, role schema v1): data, not code, one
// file per role, named `<name>.json`. The app's own seven ship in the bundled pack
// `@finisher/agents` (`resources/plugins/bundled/agents/roles`, P0 Task 10) and reach a session
// through the pack consumer (`definitions/roles.ts`) like any pack's; this module holds the
// role's type and the reader of a folder of role files (`loadRoles`, given the pack's folder).
//
//   {name, title, prompt: {text, skills: [topic…]}, modeCeiling, defaultMode,
//    models: {builtin?, claudeCode?, codex?, local?}, rules: [{id, effect, command, where?}…],
//    tools: {allow: [tool…]}, budget, spawn?: {roles: [name…], maxChildren?}, critic?: true}
//
// - **Identity** (8J Task 5, plugins-first-class §3.2, §4.1): a role is its qualified id,
//   `<pack>:<name>`, and the SHA-256
//   of its file's RFC 8785 canonical JSON (fin-plugin-api's, through `parseRole`). A session records both.
// - **Critic** is what a role declares (`critic: true`), never its name: it brings the critic's
//   branch rule and the `by: critic` attribution; which critics the `auto` merge gate accepts is
//   the person's record (`reviews/policy.ts`, `agent/critics.ts`).
// - **Mode.** A role may narrow its mode, never widen it: `modeCeiling` caps what a starter may
//   ask for (`MODE_INVALID` above it) and `defaultMode` sits at or below it. A role holds no
//   scopes of its own, so it cannot widen what its mode grants.
// - **Rules.** A role's rules are the `role` layer of the rule store. In the file a rule is
//   `{id, effect, command, where?}`; `layer`, `source` and `createdAt` are not the file's to
//   say (a file that names them is `ROLE_INVALID`), the loader fills them: layer `role`,
//   source `role:<name>`, `createdAt` 0 (bundled data has no creation time). A role `allow`
//   never overrides another layer's `ask` or `deny` (evaluation, `rules.ts`), so it cannot widen;
//   a literal `allow` naming a scope no session may hold is refused as an obvious authoring mistake
//   (scopes gate on their own). A rule naming `where.costOver` is refused (`notSupported`, #185:
//   no per-call cost estimate yet, `rules-unknown-where.ts`): a shipped role never holds one.
//   The server's own rules are the `default` layer (`default-rules.ts`, 8J Task 4), which every
//   role inherits: a rule id starting `default.` is refused (`reservedId`), so a role can neither
//   drop nor redefine one.
// - **Tools.** `tools.allow` is the allow-set of tool names: the built-in agent's (`fin`,
//   `workspace_*`) and the Claude Code vocabulary 7D builds `--tools` from (the CLI enables
//   exactly the named tools it maps, plan 7D Decision 2; a tool a newer CLI adds stays off). A
//   name outside that vocabulary (a scope, say) is refused.
// - **Skills** are `fin guide` topics (7G): slugs the server resolves; the prompt only names them.
// - **Spawn.** `spawn.roles` are the roles a session of this one may start as children
//   (Decision 17); every name must be another file in the directory (itself included).
// - **Where the schema lives** (8J Task 7, plugins-first-class §3.2): in Rust,
//   `fin_plugin_api::definitions` (`RoleDefinition`, generated into `@finisher/core-types`),
//   reached through fin-node's `parseRole`, so a pack's role is refused at install validation for
//   what refuses it here, with the same field and reason. The scopes a role may not allow are
//   the contracts' `NEVER_SESSION_SCOPES`, which the crate mirrors. Here stay only the checks
//   that need the directory: the file is named for its role, and `spawn.roles` name roles in it.
// - **A bad file** is `ROLE_INVALID {file, field, reason}`, `reason` the crate's stable word
//   (`reservedId`, `neverSessionScope`, `notSupported`, ...) or this reader's (`nameMismatch`,
//   `unknownRole`, `notPack`). A pack's files are refused at install validation for the same
//   (fin-plugin-api `validate::agent_content`), so a bad bundled role fails its pack's install.
import { readdirSync, readFileSync } from "node:fs";
import { type Harness, type Mode, ROLE_ID_PATTERN, type Rule, type BudgetSpec } from "@finisher/contracts";
import { parseRole } from "@finisher/fin-node";
import { finError } from "../errors.ts";

export interface Role {
  /** The qualified id, `<pack>:<name>` (§4.4). */
  readonly id: string;
  /** The SHA-256 (hex) of the definition's RFC 8785 canonical JSON. */
  readonly sha256: string;
  /** The local name: branch names, the session author, `spawn.roles`. */
  readonly name: string;
  /** Declares the critic (8J Task 5): the branch rule, `by: critic`, a recordable critic. */
  readonly critic?: true;
  readonly title: string;
  readonly prompt: { readonly text: string; readonly skills: readonly string[] };
  readonly modeCeiling: Mode;
  readonly defaultMode: Mode;
  /** The model a session of this role uses when the starter names none, per harness (and preset). */
  readonly models: { readonly builtin?: string; readonly claudeCode?: string; readonly codex?: string; readonly local?: string };
  /** The role layer of the rule store, `layer`, `source` and `createdAt` filled by the loader. */
  readonly rules: readonly Rule[];
  readonly tools: { readonly allow: readonly string[] };
  /** The role's budget: lower than the server's defaults, never higher. */
  readonly budget: BudgetSpec;
  readonly spawn?: { readonly roles: readonly string[]; readonly maxChildren?: number };
}

/** `plan` < `draft` < `auto`. */
export const MODE_RANK: Readonly<Record<Mode, number>> = { plan: 0, draft: 1, auto: 2 };

/** The tool names a role may allow: the built-in agent's, and Claude Code's (spec §4.5); `fin_plugin_api`'s `ROLE_TOOLS`, which checks them. */
export const KNOWN_TOOLS: ReadonlySet<string> = new Set([
  "fin", "workspace_read", "workspace_write", "workspace_list",
  "Read", "Edit", "Write", "Grep", "Glob", "Bash", "WebFetch", "WebSearch",
]);

function invalid(file: string, field: string, reason: string, words: string = reason): never {
  throw finError("ROLE_INVALID", `role file ${file}: ${field === "" ? "" : `${field}: `}${words}`, { file, field, reason }, `fix ${file} (role schema v1, fin_plugin_api::definitions)`);
}

function decodeRole(text: string, file: string, pack: string): Role {
  const parsed = parseRole(text);
  if (!parsed.ok) return invalid(file, parsed.field, parsed.reason, parsed.message);
  const r = parsed.definition;
  if (file !== `${r.name}.json`) invalid(file, "name", "nameMismatch", `must match the file name (${r.name}.json)`);
  const rules: Rule[] = r.rules.map((x) => ({ ...x, layer: "role", source: `role:${r.name}`, createdAt: 0 }) as Rule);
  return { ...r, id: `${pack}:${r.name}`, sha256: parsed.sha256, rules } as Role;
}

/** The roles in `dir` (a pack's role folder), by name; their ids are `<pack>:<name>`. */
export function loadRoles(dir: URL, pack: string): ReadonlyMap<string, Role> {
  // A qualified id is `@publisher/name:<local>` (§4.4); any local name fits after a valid pack.
  if (!ROLE_ID_PATTERN.test(`${pack}:x`) || !pack.startsWith("@")) invalid("", "pack", "notPack", `${JSON.stringify(pack)} is not a pack id (@publisher/name)`);
  const roles = new Map<string, Role>();
  for (const f of readdirSync(dir).filter((n) => n.endsWith(".json")).sort()) {
    let text = "";
    try {
      text = readFileSync(new URL(f, dir), "utf8");
    } catch (e) {
      invalid(f, "", "unreadable", `cannot be read (${String((e as { code?: unknown }).code ?? "error")})`);
    }
    const role = decodeRole(text, f, pack);
    roles.set(role.name, role);
  }
  for (const role of roles.values()) {
    role.spawn?.roles.forEach((n, i) => {
      if (!roles.has(n)) invalid(`${role.name}.json`, `spawn.roles[${i}]`, "unknownRole", `${n} is not a role in this directory`);
    });
  }
  return roles;
}

export function roleUnknown(name: string, roles: ReadonlyMap<string, Role>): never {
  throw finError("ROLE_UNKNOWN", `no agent role named ${name}`, { role: name, roles: [...roles.keys()] }, `use one of: ${[...roles.keys()].join(", ")}`);
}

/** The role's default model for a harness (the `local` preset has its own); none when it names none. */
export function roleModel(role: Role, harness: Harness, preset?: "openrouter" | "local"): string | undefined {
  if (harness === "claudeCode") return role.models.claudeCode;
  if (harness === "codex") return role.models.codex;
  return preset === "local" ? role.models.local : role.models.builtin;
}

/**
 * The effective budget: the role's, where the starter asks for more the role's wins (a role
 * may lower the server's defaults; the starter may set any limit the role leaves open, and
 * lower one the role set).
 */
export function budgetFor(role: Role, asked: BudgetSpec | undefined): BudgetSpec {
  const out: Record<string, number> = { ...(role.budget as Record<string, number>) };
  for (const [k, v] of Object.entries(asked ?? {})) {
    if (typeof v !== "number") continue;
    const cap = out[k];
    out[k] = cap === undefined ? v : Math.min(cap, v);
  }
  return out as BudgetSpec;
}
