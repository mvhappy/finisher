// The session's workspace as its CLI works in it (#374; spec agent §8.6.4): captured once, when
// the session sandbox opens, and judged against by the path rules (`path-rules.ts`), the CLI-home
// guard (`cli-paths.ts` `cliHomeVerdict`) and the plan/Q3a write check (`insideAsOpened`).
//
// - **Captured, never resolved again.** `real` is the workspace's real path at open
//   (`sandbox.ts`: the CLI is spawned there, so a `<project>/workspace` link the user retargets
//   or removes later does not move it); `given` is its configured spelling,
//   `<project>/workspace/<session>`, normalised lexically and never resolved.
// - **`given` only widens what counts as spelled inside the workspace:** a relative rule's folder
//   and a folder-less rule are also taken under it, and a search rooted under it is placed
//   inside. Containment stays on `real`: after a retarget, a request spelled through the link
//   resolves elsewhere and is outside (it fails closed).
// - **A request with no sandbox** (no captured workspace) passes the configured spelling as a
//   string and keeps the per-request resolution: its real path now, else as written (unresolved).
import { envOf, type PathEnv } from "./cli-kernel.ts";

/** The workspace captured at sandbox open (module docs). */
export interface SessionWorkspace {
  /** Its real path when the sandbox opened: the CLI's cwd. */
  readonly real: string;
  /** Its configured spelling, `<project>/workspace/<session>`, never resolved. */
  readonly given: string;
}

/** The captured workspace, or (no sandbox) its configured spelling, resolved per request (module docs). */
export type WorkspaceOf = SessionWorkspace | string;

/**
 * The CLI's cwd (module docs): the captured real path; with no capture, the spelling's real path
 * now, else the spelling as written and `resolved: false` (its link removed, say).
 */
export function workspaceCwd(w: WorkspaceOf, platform: NodeJS.Platform | PathEnv = process.platform): { readonly cwd: string; readonly resolved: boolean } {
  if (typeof w !== "string") return { cwd: w.real, resolved: true };
  try {
    return { cwd: envOf(platform).realpath(w), resolved: true };
  } catch {
    return { cwd: w, resolved: false };
  }
}

/** The workspace's configured spelling (module docs). */
export const givenOf = (w: WorkspaceOf): string => (typeof w === "string" ? w : w.given);
