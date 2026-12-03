// Saved prompts of the enabled packs (8J Task 10; plugins-first-class §4.4, §14.0 answer 4).
//
// - **Identity.** A pack's prompt is `@publisher/name:<local>` and runs by that id. It is the
//   same definition the install validated (`PackContent`); only what needs the rest of the
//   server is checked here, at use.
// - **Short names.** Only a *bundled* pack's prompt may be named short (step 5: it ranks with the
//   bundle, below the owner's settings and a trusted project's, which keeps agent §6.4's order).
//   A registry or developer pack's prompt never takes a short name, so installing a pack that
//   ships `outro` changes nothing about what `outro` means; a bare name only such a pack defines
//   is `NAME_UNQUALIFIED` with the qualified spellings (step 6).
// - **A prompt's role** is the role's local name. It is looked up when the prompt is listed and
//   run, never trusted from the install: a pack prompt whose role is missing, or whose mode is
//   above that role's ceiling, is unavailable (`unknownRole`, `aboveCeiling`) with the problem
//   shown, and nothing else changes.
import type { ListedSavedPrompt } from "@finisher/contracts";
import type { SavedPrompt } from "@finisher/core-types";
import { finError } from "../../errors.ts";
import { bundledAgentsPack } from "../../plugins/bundled-packs.ts";
import { MODE_RANK, type Role } from "../roles.ts";
import { agentVisible } from "../../plugins/provenance.ts";
import { duplicateBundleName } from "./bundle-names.ts";
import type { PackContent, Viewer } from "./pack-content.ts";

export type { Viewer } from "./pack-content.ts";

/**
 * The role a prompt of `pack` (`undefined`: the host's own files and a person's) names by its
 * local `name`, as `viewer` may see it: the pack's own role first, else the short name's
 * (`RoleCatalogue.promptRoleOf`).
 */
export type PromptRoleOf = (pack: string | undefined, name: string, viewer?: Viewer) => Role | undefined;

/** A prompt that cannot be used as it is: where it is from, which field, why and the crate's word. */
export interface PromptProblem {
  readonly source: string;
  readonly field: string;
  readonly reason: string;
  readonly problem?: string;
}

/** `INVALID_REQUEST {source, field, reason, problem}`: the refusal of a saved prompt, at load or at use. */
export function promptRefusal(p: PromptProblem) {
  return finError("INVALID_REQUEST", `saved prompt (${p.source}): ${p.field === "" ? "" : `${p.field}: `}${p.reason}`, { source: p.source, field: p.field, reason: p.reason, ...(p.problem === undefined ? {} : { problem: p.problem }) }, "a saved prompt is {name, title, role, mode, template, params} (fin_plugin_api::definitions)");
}

/** The problem with `p`'s role (missing, or the mode above its ceiling), or none. */
export function roleProblem(p: SavedPrompt, source: string, role: Role | undefined): PromptProblem | undefined {
  if (role === undefined) return { source, field: "role", reason: `no agent role named ${p.role}`, problem: "unknownRole" };
  if (MODE_RANK[p.mode] > MODE_RANK[role.modeCeiling]) return { source, field: "mode", reason: `the ${role.name} role works in ${role.modeCeiling} mode at most`, problem: "aboveCeiling" };
  return undefined;
}

/** A qualified id, `@publisher/name:<local>`, as opposed to a short name (`names.ts`). */
export { isQualified } from "./names.ts";

/** One prompt of a pack: how it lists, its canonical content hash, whether its name may be short, and why it cannot run. */
export interface PackPromptEntry {
  readonly listed: ListedSavedPrompt;
  /** The SHA-256 (hex) of the prompt definition's RFC 8785 canonical JSON (8J Task 12). */
  readonly sha256: string;
  /** A bundled pack's: its local name takes part in the bundle's short names. */
  readonly short: boolean;
  readonly problem?: PromptProblem;
}

/** Every enabled pack's prompts `viewer` may see (no developer pack's for an agent, fc §2.3), each checked against its role (`roleOf`). */
export function packPromptEntries(content: PackContent, roleOf: PromptRoleOf, viewer: Viewer = {}): PackPromptEntry[] {
  return content.prompts().filter((d) => viewer.agent !== true || agentVisible.toAgents(d)).map((d) => {
    const listed: ListedSavedPrompt = { ...d.definition, id: d.id, source: "pack", packSource: d.source };
    const problem = roleProblem(d.definition, d.id, roleOf(d.pack, d.definition.role, viewer));
    return { listed, sha256: d.sha256, short: d.shortName, ...(problem === undefined ? {} : { problem }) };
  });
}

/**
 * The bundle's build check (fc §4.4 step 5): no two prompts that come with the app, the host's
 * files (`host`, their local names) and the bundled packs' (`shortName`), share a local name.
 * Throws at the server's start; the list's own guard stays for a pack that is enabled later.
 */
export function checkBundleNames(host: Iterable<string>, content: PackContent): void {
  const names = [...host].map((name) => ({ name, id: `${bundledAgentsPack()}:${name}` }));
  for (const d of content.prompts()) if (d.shortName) names.push({ name: d.local, id: d.id });
  const twice = duplicateBundleName(names);
  if (twice !== undefined) throw finError("INTERNAL", `saved prompt ${twice.name} is defined more than once by what comes with the app (${twice.ids.join(", ")}): a build error`, { kind: "savedPrompt", name: twice.name, ids: [...twice.ids] });
}
