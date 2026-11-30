// Where Claude Code's CLI is (plan 7D Decision 22; #874, the way T3 Code finds it): the shared
// search of `cli/locate.ts` (the setting, the login `PATH`, the server's own, the install folders,
// the trust check) for `claude`. `detect.ts` runs what this finds; the sign-in commands print it.
//
// - On Windows only the native build (`claude.exe`) runs: an npm shim (`claude.cmd`, `.bat`,
//   `.ps1`) or a Node script needs a shell, and Node in the container hits `WINDOWS_NODE_PIPES`.
//   A shim whose own package holds the native build (`node_modules\@anthropic-ai\claude-code\bin\claude.exe`
//   beside it) is that build; any other shim is passed over for a native build later on `PATH` or
//   in a fallback folder, and refused `npmShim` ("install the native build") when there is none.
import { homedir } from "node:os";
import { posix, win32 } from "node:path";
import {
  absolute,
  type CliResolveInput,
  type CliSearch,
  type CliSpec,
  cliNotInstalled,
  cliSearch,
  invalidateCliSearch,
  type LocateInput,
  type Located,
  locateCli,
  resolveCli,
} from "../cli/locate.ts";

export { defaultIsFile, LOGIN_WAIT_MS } from "../cli/locate.ts";

export type ResolveInput = CliResolveInput;
/** How the server looks beyond its own `PATH` (`claudeSearch`). */
export type ClaudeSearch = CliSearch;

/** Claude Code's search (`cli/locate.ts`). */
export const CLAUDE_SPEC: CliSpec = {
  harness: "claudeCode",
  name: "claude",
  product: "Claude Code",
  installFix: "install Claude Code's native build, or set agents.claudeCode.path in settings.json to its absolute path",
  shimNative: (shim, isFile) => {
    const exe = win32.join(win32.dirname(shim), "node_modules", "@anthropic-ai", "claude-code", "bin", "claude.exe");
    return isFile(exe) ? exe : undefined;
  },
};

export const notInstalled = (reason: string) => cliNotInstalled(CLAUDE_SPEC, reason);

/**
 * The CLI to run (module docs): `setting`, else the first native `claude` in the absolute entries
 * of `pathEnv`, else the first of `fallbacks`. Throws `PROVIDER_UNAVAILABLE`.
 */
export function resolveClaudePath(i: ResolveInput): string {
  return resolveCli(CLAUDE_SPEC, i).path;
}

/** The usual install folders' CLI, tried after `PATH` (module docs), under `home`. */
export function claudeFallbacks(platform: NodeJS.Platform, home: string): string[] {
  if (platform === "win32") return absolute(home, platform) ? [win32.join(home, ".local", "bin", "claude.exe")] : [];
  const own = posix.isAbsolute(home) ? [posix.join(home, ".local", "bin", "claude"), posix.join(home, ".claude", "local", "claude")] : [];
  return [...own, "/opt/homebrew/bin/claude", "/usr/local/bin/claude"];
}

/** Forgets the registry's `Path` and the login `PATH` (detection's caches cleared: `invalidateClaudeDetection`). */
export function invalidateClaudeSearch(): void {
  invalidateCliSearch();
}

/**
 * The server's search (module docs): on POSIX `loginPath` (the server's login `PATH` resolver), on
 * Windows the registry's `Path` (`registry`, default `readRegistryPath`), and the fallback folders
 * under `home` (default this account's).
 */
export function claudeSearch(
  platform: NodeJS.Platform,
  o: { loginPath?: (() => Promise<string | undefined>) & { refresh?: () => void }; registry?: () => Promise<string | undefined>; home?: string } = {},
): ClaudeSearch {
  const home = o.home ?? homedir();
  return cliSearch(platform, claudeFallbacks(platform, home), { ...o, home });
}

/** The CLI (module docs): the setting, else the login `PATH`, `ownPath` and the fallbacks searched. Rejects `PROVIDER_UNAVAILABLE`. */
export function locateClaude(i: LocateInput): Promise<Located> {
  return locateCli(CLAUDE_SPEC, i);
}
