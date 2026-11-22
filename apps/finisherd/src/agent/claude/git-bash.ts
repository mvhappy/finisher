// Git Bash for Claude Code's `Bash` on native Windows (plan 7D Task 20 item 10; auto-modes plan
// AM-14, owner Q1(b) and Q-W, 2026-11-18). Claude Code runs its `Bash` tool through Git for
// Windows' `bash.exe`, unsandboxed (its own sandbox covers macOS, Linux and WSL2 only). Detection
// (`detect.ts`) looks for the one the CLI will use, so a host without it gets the fix on the
// providers line and a refused session, not a broken one.
//
// - **The lookup** (`findGitBash`, pure, testable on every OS): `CLAUDE_CODE_GIT_BASH_PATH` when
//   `finisherd` has it (an absolute path to an existing `bash.exe`), else the `bash.exe` of the Git
//   for Windows install whose `git.exe` is on `PATH` (`<root>\cmd\git.exe`, `<root>\bin\git.exe`
//   or `<root>\mingw64\bin\git.exe` → `<root>\bin\bash.exe`). TODO(7D Task 18): 2.1.321's exact
//   lookup order and its error text without one; and whether it starts at all without it (if it
//   does, a role that runs no commands could start).
// - **The variable** reaches the CLI process only with `finisherd`'s own value
//   (`sandbox-env.ts`, `EXTRA_VALUES`): `launch.ts` passes it on Windows when `finisherd` has it.
import { win32 } from "node:path";
import type { FinError } from "@finisher/contracts";
import { finError } from "../../errors.ts";

/** The variable Claude Code reads for its Git Bash. */
export const GIT_BASH_ENV = "CLAUDE_CODE_GIT_BASH_PATH";

/** The fix of a Windows host with no Git Bash (AM-14). */
export const GIT_BASH_FIX = "install Git for Windows, or set CLAUDE_CODE_GIT_BASH_PATH for the server";

export interface GitBashHost {
  /** `finisherd`'s environment (`PATH` or `Path`, `CLAUDE_CODE_GIT_BASH_PATH`). */
  readonly env: Readonly<Record<string, string | undefined>>;
  /** Whether `p` is a file (tests: a fake file system). */
  readonly isFile: (p: string) => boolean;
}

/** Where the Git Bash was found. */
export interface GitBash {
  readonly path: string;
  readonly source: "env" | "git";
}

/** A value of `CLAUDE_CODE_GIT_BASH_PATH` the CLI may be given: an absolute path to a `bash.exe`. */
export const isGitBashPath = (v: string): boolean => win32.isAbsolute(v) && win32.basename(v).toLowerCase() === "bash.exe";

/** The Git Bash Claude Code will use on this Windows host (module docs), or null. */
export function findGitBash(h: GitBashHost): GitBash | null {
  const set = h.env[GIT_BASH_ENV];
  if (set !== undefined && set !== "") return isGitBashPath(set) && h.isFile(set) ? { path: set, source: "env" } : null;
  const path = h.env.PATH ?? h.env.Path ?? "";
  for (const dir of path.split(";")) {
    if (dir === "" || !win32.isAbsolute(dir) || !h.isFile(win32.join(dir, "git.exe"))) continue;
    const leaf = win32.basename(dir).toLowerCase();
    const parent = win32.dirname(dir);
    const root = leaf === "bin" && win32.basename(parent).toLowerCase() === "mingw64" ? win32.dirname(parent) : leaf === "cmd" || leaf === "bin" ? parent : undefined;
    if (root === undefined) continue;
    const bash = win32.join(root, "bin", "bash.exe");
    if (h.isFile(bash)) return { path: bash, source: "git" };
  }
  return null;
}

/** The refusal of a Claude Code session on Windows with no Git Bash (AM-14). */
export function gitBashMissing(): FinError {
  return finError("PROVIDER_UNAVAILABLE", "Claude Code needs Git Bash on Windows and none was found (gitBash: missing)", { harness: "claudeCode", reason: "gitBashMissing", gitBash: "missing" }, GIT_BASH_FIX);
}
