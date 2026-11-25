// What the console says of a `${workspace}` portable rule (#687 P4, #671): one answer, or one
// line of `finisher.remembered.json`, holds that relative path in every session's own workspace
// of the project; and (P5) of a `${folder:<id>}` or `${library:<id>}` one: that one file of the
// linked folder or library, on every server that maps it. Shared by the answer's confirmation
// (`console.ts`), the rule listing and the trust prompt (`console-rules.ts`).
import { PORTABLE_WORKSPACE, portableRootOf } from "@finisher/contracts";
import { safe } from "../console/safe.ts";

/** Whether `command` is a `${workspace}` portable rule (`tool:<Tool>(${workspace}/<relative>)`). */
export const isWorkspaceRule = (command: string): boolean => command.startsWith("tool:") && command.includes(`(${PORTABLE_WORKSPACE}/`) && portableRootOf(command) === "workspace";

/** The relative part of a `${workspace}` rule (`notes/a.md`). */
const relOf = (command: string): string => command.slice(command.indexOf(`(${PORTABLE_WORKSPACE}/`) + PORTABLE_WORKSPACE.length + 2, -1);

/** What a project remember of a `${workspace}` rule reaches, after "in the project's shared finisher.remembered.json"; empty for any other rule. */
export function workspaceReach(decision: string, command: string): string {
  if (!isWorkspaceRule(command)) return "";
  const rel = safe(relOf(command));
  return decision === "deny"
    ? `: every session of this project is refused ${rel} in its own workspace, on every server that trusts the project`
    : `: agents then do this without asking at ${rel} in every session's own workspace of this project, on this server now and on another once a person trusts the project there`;
}

/** A listed `${workspace}` rule's note (`console-rules.ts` `ruleLine`). */
export const workspaceNote = (command: string): string => (isWorkspaceRule(command) ? "  [each session's own workspace]" : "");

/** The trust prompt's line after the adoption block's head, when a `${workspace}` line is adopted. */
export const WORKSPACE_TRUST_LINE = `A ${PORTABLE_WORKSPACE} line holds in every session's own workspace of this project.`;

/** The root a `${folder:<id>}` or `${library:<id>}` rule names, and its relative part (P5). */
function rootRuleOf(command: string): { readonly kind: "folder" | "library"; readonly id: string; readonly rel: string } | undefined {
  const m = /^tool:[^(]*\(\$\{(folder|library):([0-9a-z]{26})\}\/(.*)\)$/.exec(command);
  return m === null ? undefined : { kind: m[1] as "folder" | "library", id: m[2]!, rel: m[3]! };
}

/** `linked folder <id>` or `library <id>`. */
const rootLabel = (kind: "folder" | "library", id: string): string => (kind === "folder" ? `linked folder ${id}` : `library ${id}`);

/**
 * What a project remember of a root rule reaches (P5), after "in the project's shared
 * finisher.remembered.json": that one file of the root, named with its folder on this server (the
 * card's host path less the relative part); empty for any other rule.
 */
export function rootReach(decision: string, command: string, hostCommand: string): string {
  const r = rootRuleOf(command);
  if (r === undefined) return "";
  const host = hostCommand.slice(hostCommand.indexOf("(") + 1, -1);
  const root = host.endsWith(`/${r.rel}`) || host.endsWith(`\\${r.rel.replaceAll("/", "\\")}`) ? host.slice(0, host.length - r.rel.length - 1) : host;
  const what = `this one file of ${rootLabel(r.kind, r.id)} (${safe(root)} on this server)`;
  return decision === "deny"
    ? `: ${what} is refused in this project, on every server that maps that ${r.kind} and trusts the project; it follows the ${r.kind} wherever it is mapped`
    : `: ${what}, for this project, on every server that maps that ${r.kind} and adopts the rule; it stops applying here if the ${r.kind} is mapped elsewhere`;
}

/** A listed root rule's note (`console-rules.ts` `ruleLine`): it applies to nothing here, and why. */
export function rootNote(r: { readonly command: string; readonly rootState?: "unmapped" | "changed" }): string {
  const root = rootRuleOf(r.command);
  if (root === undefined || r.rootState === undefined) return "";
  return r.rootState === "unmapped" ? `  [${root.kind} ${root.id}: not mapped here, applies to nothing]` : "  [mapping changed since remembered: lifts nothing, trust again]";
}

/** A root line of the trust prompt's own block: the root and its folder on this server (people only). */
export function rootTrustLine(r: { readonly command: string; readonly rootPath?: string }): string {
  const root = rootRuleOf(r.command);
  return root === undefined ? "" : `  (${root.kind} ${root.id} (${safe(r.rootPath ?? "?")} on this server))`;
}

/** Whether `command` is a root rule (`${folder:<id>}`, `${library:<id>}`). */
export const isRootRule = (command: string): boolean => rootRuleOf(command) !== undefined;

/** A command's root tokens in host form, for a deny hint: `<absolute path of folder <id>>` (P5). */
export const rootHostForm = (command: string): string => command.replace(/\$\{(folder|library):([0-9a-z]{26})\}/, "<absolute path of $1 $2>");
