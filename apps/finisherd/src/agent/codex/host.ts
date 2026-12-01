// Codex's code-mode host in the user's own install (#831, owner decision of 2026-11-30; spec 7
// §4.6). Every model Codex 0.167 offers is `tool_mode: code_mode_only`: its one tool, `exec`, runs
// Codex's own tools (the shell, so `fin`) through `codex-code-mode-host[.exe]`, which Codex starts
// from the folder of its own binary. Finisher never ships one: it uses the one beside the user's
// `codex`, and refuses a Codex without a usable one instead of starting sessions with no tools.
//
// - **Where**: beside `real`, the canonical path of the native `codex` detection resolved
//   (`locate.ts`), so a `codex` reached through a link has its host beside the link's target.
// - **Present**: a regular file this account may run; else `PROVIDER_UNAVAILABLE {reason:
//   codeModeHostMissing, at}`.
// - **Trusted** as the `codex` is (`cli/trust.ts`, the search's own check: owner, modes, ACLs,
//   every folder and link on its way), and its identity taken: a launch refuses another file
//   (`checkHostProbed`, before the spawn and as its last step before the exec), as it does for
//   `codex`. Untrusted is `PROVIDER_UNAVAILABLE {reason: codeModeHostUntrusted, at}`. A test-hooks
//   build's `FIN_CODEX_BIN`, which skips the search's trust check, skips it here too.
// - **Matching**: the host prints no version, but npm's platform package and Codex's standalone
//   install both hold `codex-package.json` beside `bin/` naming the version they installed; when
//   it is there and differs from what `codex --version` printed, the host may be another
//   release's: `PROVIDER_UNAVAILABLE {reason: codeModeHostMismatch, at, version, reported}`. An
//   install without the file (Homebrew, a build from source) is checked for presence only.
//
// Each refusal's fix names the repair for the install kind the path shows (npm, pnpm, mise,
// Homebrew, Codex's standalone installer).
import { readFileSync, realpathSync } from "node:fs";
import { posix, win32 } from "node:path";
import type { FinError } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import { checkProbed, cliIdentity, defaultCheck, defaultIsFile, type Located } from "../cli/locate.ts";

const HARNESS = "codex";
const pathOf = (platform: NodeJS.Platform) => (platform === "win32" ? win32 : posix);

/** The host's name on `platform`. */
export const codeModeHostName = (platform: NodeJS.Platform) => (platform === "win32" ? "codex-code-mode-host.exe" : "codex-code-mode-host");

/** Where Codex at `real` (canonical) looks for its host. */
export function codeModeHostPath(real: string, platform: NodeJS.Platform): string {
  const p = pathOf(platform);
  return p.join(p.dirname(real), codeModeHostName(platform));
}

/** The repair command for the install `real` lies in (module docs). */
export function codexRepair(real: string): string {
  const r = real.replaceAll("\\", "/");
  if (r.includes("/mise/installs/") || r.includes("/.mise/")) return "`mise install codex@latest` (or `mise upgrade codex`)";
  if (r.includes("/.pnpm/") || r.includes("/pnpm/")) return "`pnpm add -g @openai/codex@latest`";
  if (r.includes("/Cellar/") || r.includes("/homebrew/") || r.includes("/linuxbrew/")) return "`brew upgrade codex` (or `brew reinstall codex`)";
  if (r.includes("/.codex/packages/")) return "Codex's own installer again, or `npm install -g @openai/codex@latest`";
  return "`npm install -g @openai/codex@latest`";
}

export interface CodexHostDeps {
  readonly platform: NodeJS.Platform;
  /** Whether `p` is a regular file this account may run (default: the real check; a test's fake file system is not trust-checked, as in `cli/locate.ts`). */
  readonly isFile?: (p: string) => boolean;
  /** Why `p` must not run (detection's `trust` seam: the same answer as for `codex`), else `undefined`. */
  readonly trust?: (p: string) => string | undefined;
  /** `FIN_CODEX_BIN` named the `codex`: resolved, not trust-checked (as `findCodex` does). */
  readonly dev?: boolean;
  /** `codex-package.json`'s text, `undefined` when there is none (default: read; tests). */
  readonly readPackage?: (p: string) => string | undefined;
}

const unavailable = (message: string, reason: string, real: string, host: string, more: Record<string, string> = {}): FinError =>
  finError(
    "PROVIDER_UNAVAILABLE",
    message,
    { harness: HARNESS, reason, at: host, ...more },
    `update or repair your Codex install, so that it holds ${host} from the same release as its codex: ${codexRepair(real)}; then try again`,
  );

/** `host` resolved and its identity taken, no trust check (`FIN_CODEX_BIN`, a test's seam). */
function resolved(host: string): Located {
  let real = host;
  try {
    real = realpathSync(host);
  } catch {
    // A test's fake path: as given.
  }
  const identity = cliIdentity(real);
  return { path: host, real, ...(identity === undefined ? {} : { identity }) };
}

/**
 * The host beside the user's `codex` at `real` (module docs), checked as `codex` is and with its
 * identity taken. Throws `PROVIDER_UNAVAILABLE {reason: codeModeHostMissing | codeModeHostUntrusted}`.
 */
export function checkCodeModeHost(real: string, deps: CodexHostDeps): Located {
  const host = codeModeHostPath(real, deps.platform);
  if (!(deps.isFile ?? defaultIsFile(deps.platform))(host)) {
    throw unavailable(`Codex's code-mode host is missing from your Codex install (Finisher looked for ${host}); without it a Codex session has no tools`, "codeModeHostMissing", real, host);
  }
  const untrusted = (why: string) => unavailable(`Finisher does not run Codex's code-mode host at ${host}: ${why}`, "codeModeHostUntrusted", real, host);
  if (deps.trust !== undefined) {
    const why = deps.trust(host);
    if (why !== undefined) throw untrusted(why);
    return resolved(host);
  }
  if (deps.dev === true || deps.isFile !== undefined) return resolved(host);
  const c = defaultCheck(deps.platform)(host);
  if ("problem" in c) throw untrusted(c.problem);
  return { path: host, ...c };
}

/** The version `codex-package.json` beside `bin/` names, else `undefined` (module docs). */
function packageVersion(real: string, platform: NodeJS.Platform, read: (p: string) => string | undefined): string | undefined {
  const p = pathOf(platform);
  const bin = p.dirname(real);
  if (p.basename(bin) !== "bin") return undefined;
  const text = read(p.join(p.dirname(bin), "codex-package.json"));
  if (text === undefined) return undefined;
  try {
    const v = (JSON.parse(text) as { version?: unknown }).version;
    return typeof v === "string" && v !== "" ? v : undefined;
  } catch {
    return undefined;
  }
}

const readOrNone = (p: string): string | undefined => {
  try {
    return readFileSync(p, "utf8");
  } catch {
    return undefined;
  }
};

/**
 * Throws `PROVIDER_UNAVAILABLE {reason: codeModeHostMismatch}` when the install's
 * `codex-package.json` names another version than `codex --version` printed (`version`; module docs).
 */
export function checkCodeModeHostVersion(real: string, version: string, deps: Pick<CodexHostDeps, "platform" | "readPackage">): void {
  const reported = packageVersion(real, deps.platform, deps.readPackage ?? readOrNone);
  if (reported === undefined || reported === version) return;
  const host = codeModeHostPath(real, deps.platform);
  throw unavailable(`Codex's code-mode host at ${host} came with Codex ${reported}, but the codex beside it is ${version}: the install is incomplete or mixed`, "codeModeHostMismatch", real, host, { version, reported });
}

/** Whether `e` is one of the refusals above (the providers line still shows Codex as found). */
export const codeModeHostRefusal = (e: FinError): boolean => e.code === "PROVIDER_UNAVAILABLE" && /^codeModeHost/.test(String((e.details as { reason?: unknown } | null)?.reason));

const HOST_SPEC = { harness: HARNESS, product: "Codex's code-mode host" } as const;

/**
 * Before a launch, and as the spawn's last step before the exec: the host detection checked is
 * still that file (`checkProbed`: `PROVIDER_UNAVAILABLE {reason: binaryChanged}` otherwise, or
 * when detection checked none).
 */
export function checkHostProbed(host: Located | undefined): string {
  return checkProbed(HOST_SPEC, host?.real, host?.identity);
}
