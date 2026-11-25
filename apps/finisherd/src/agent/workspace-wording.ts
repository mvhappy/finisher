// What the console says of a `${workspace}` portable rule (#687 P4, #671): one answer, or one
// line of `finisher.remembered.json`, holds that relative path in every session's own workspace
// of the project. Shared by the answer's confirmation (`console.ts`), the rule listing and the
// trust prompt (`console-rules.ts`).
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
