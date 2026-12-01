// Codex's code-mode host in the user's own install (#831, owner decision of 2026-11-30; spec 7
// §4.6). Every model Codex 0.167 offers is `tool_mode: code_mode_only`: its one tool, `exec`, runs
// Codex's own tools (the shell, so `fin`) through `codex-code-mode-host[.exe]`. Finisher never
// ships one: it uses the user's install's, and refuses a Codex without a usable one instead of
// starting sessions with no tools.
//
// - **Which**: the one Codex itself starts for the binary a launch runs (`host-resolve.ts`, Codex
//   0.167's resolver: a package's `codex-resources` first, the standalone install's, then `bin`
//   or the binary's folder), with the `CODEX_HOME` sessions run Codex on.
// - **Present**: a regular file this account may run; else `PROVIDER_UNAVAILABLE {reason:
//   codeModeHostMissing, at}` (`at`: the path Codex would start).
// - **Trusted** as the `codex` is (`cli/trust.ts` on POSIX: owner, modes, ACLs, every folder and
//   link on its way; on Windows resolved only, as for `codex`), and its identity taken. Untrusted
//   is `PROVIDER_UNAVAILABLE {reason: codeModeHostUntrusted, at}`. A test-hooks build's
//   `FIN_CODEX_BIN`, which skips the search's trust check, skips it here too.
// - **Rechecked** (`recheckCodeModeHost`): before the probe and the session spawn, and as each
//   spawn's last step before the exec (`codexLaunchGuard`): resolved again (the same path), the
//   path checked again hop by hop (`checkedTarget`: a repointed link is seen), to the same file
//   with the same identity; else `{reason: binaryChanged}`. Codex starts the host lazily, at the
//   first code-mode call, after Finisher's last check: a file swapped in between is a residual.
// - **Matching**: the host carries no version (neither a flag nor an embedded string; 0.167.1's
//   and 0.172.0's were searched), so the release is read from the package's `codex-package.json`
//   (the layout's, as Codex reads it); a semver core other than `codex --version`'s is
//   `PROVIDER_UNAVAILABLE {reason: codeModeHostMismatch, at, version, reported}`. That catches a
//   `codex` replaced by another release in a package, not a host file copied in from another
//   release; an install without a manifest is checked for presence only.
//
// Each refusal's fix names the repair for the install kind the path shows (npm, pnpm, mise,
// Homebrew, Codex's standalone installer).
import { posix, win32 } from "node:path";
import type { FinError } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import { checkProbed, type CliIdentity, cliIdentity, defaultCheck, defaultIsFile, sameIdentity } from "../cli/locate.ts";
import { type HostFs, NODE_HOST_FS, resolveCodeModeHost } from "./host-resolve.ts";
import { CODEX_SPEC } from "./locate.ts";

export { codeModeHostName, codexLayout, type HostFs, resolveCodeModeHost } from "./host-resolve.ts";

const HARNESS = "codex";

/** The host detection checked (module docs). */
export interface CodexHost {
  /** The path Codex starts (as it names it). */
  readonly path: string;
  /** `path` resolved: the file checked. */
  readonly real: string;
  readonly identity?: CliIdentity;
  /** Checked by the trust check (`checkedTarget`), else only resolved (`FIN_CODEX_BIN`, a test's seam). */
  readonly trusted: boolean;
  /** What it was resolved for: the canonical `codex` and the `CODEX_HOME`, to resolve it again. */
  readonly codex: string;
  readonly codexHome?: string;
  /** The package's manifest (`codex-package.json`), when the binary is in a package. */
  readonly manifest?: string;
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

const repair = (real: string, host: string) => `update or repair your Codex install, so that it holds ${host} from the same release as its codex: ${codexRepair(real)}; then try again`;

const unavailable = (message: string, reason: string, real: string, host: string, more: Record<string, string> = {}): FinError =>
  finError("PROVIDER_UNAVAILABLE", message, { harness: HARNESS, reason, at: host, ...more }, repair(real, host));

export interface CodexHostDeps {
  readonly platform: NodeJS.Platform;
  /** The `CODEX_HOME` sessions run Codex on (its standalone install, `host-resolve.ts`). */
  readonly codexHome?: string;
  /** Whether `p` is a regular file this account may run (default: the real check; a test's fake file system is not trust-checked, as in `cli/locate.ts`). */
  readonly isFile?: (p: string) => boolean;
  /** Why `p` must not run (detection's `trust` seam: the same answer as for `codex`), else `undefined`. */
  readonly trust?: (p: string) => string | undefined;
  /** `FIN_CODEX_BIN` named the `codex`: resolved, not trust-checked (as `findCodex` does). */
  readonly dev?: boolean;
  /** What the resolver reads (default the real file system; tests). */
  readonly fs?: HostFs;
}

/** `path` resolved and its identity taken, no trust check. */
function resolvedOnly(path: string, fs: HostFs): { real: string; identity?: CliIdentity } {
  const real = fs.realpath(path) ?? path;
  const identity = cliIdentity(real);
  return { real, ...(identity === undefined ? {} : { identity }) };
}

/**
 * The host Codex at `real` starts (module docs), checked as `codex` is and with its identity
 * taken. Throws `PROVIDER_UNAVAILABLE {reason: codeModeHostMissing | codeModeHostUntrusted}`.
 */
export function checkCodeModeHost(real: string, deps: CodexHostDeps): CodexHost {
  const fake = deps.isFile !== undefined;
  const fs = deps.fs ?? (fake ? { isFile: deps.isFile!, isDir: () => false, read: () => undefined, realpath: (p: string) => p } : NODE_HOST_FS);
  const r = resolveCodeModeHost(real, deps.platform, deps.codexHome, fs);
  const host = r.path;
  const base = { path: host, codex: real, ...(deps.codexHome === undefined ? {} : { codexHome: deps.codexHome }), ...(r.layout === undefined ? {} : { manifest: (deps.platform === "win32" ? win32 : posix).join(r.layout.packageDir, "codex-package.json") }) };
  if (!r.found || !(deps.isFile ?? defaultIsFile(deps.platform))(host)) {
    throw unavailable(`Codex's code-mode host is missing from your Codex install (Codex would start ${host}); without it a Codex session has no tools`, "codeModeHostMissing", real, host);
  }
  const untrusted = (why: string) => unavailable(`Finisher does not run Codex's code-mode host at ${host}: ${why}`, "codeModeHostUntrusted", real, host);
  if (deps.trust !== undefined) {
    const why = deps.trust(host);
    if (why !== undefined) throw untrusted(why);
    return { ...base, ...resolvedOnly(host, fs), trusted: false };
  }
  if (deps.dev === true || fake) return { ...base, ...resolvedOnly(host, fs), trusted: false };
  const c = defaultCheck(deps.platform)(host);
  if ("problem" in c) throw untrusted(c.problem);
  return { ...base, real: c.real, ...(c.identity === undefined ? {} : { identity: c.identity }), trusted: true };
}

/** `codex-package.json`'s version, else `undefined`. */
function manifestVersion(path: string | undefined, read: (p: string) => string | undefined): string | undefined {
  const text = path === undefined ? undefined : read(path);
  if (text === undefined) return undefined;
  try {
    const v = (JSON.parse(text) as { version?: unknown }).version;
    return typeof v === "string" && v !== "" ? v : undefined;
  } catch {
    return undefined;
  }
}

/** A version's semver core (`major.minor.patch`), prerelease and build metadata left out. */
const core = (v: string) => /^v?(\d+)\.(\d+)\.(\d+)/.exec(v.trim())?.slice(1, 4).map(Number).join(".");

/**
 * Throws `PROVIDER_UNAVAILABLE {reason: codeModeHostMismatch}` when the package's manifest names
 * another release (semver core) than `codex --version` printed (`version`; module docs).
 */
export function checkCodeModeHostVersion(host: Pick<CodexHost, "path" | "codex" | "manifest">, version: string, read: (p: string) => string | undefined = NODE_HOST_FS.read): void {
  const reported = manifestVersion(host.manifest, read);
  if (reported === undefined || core(reported) === undefined || core(reported) === core(version)) return;
  throw unavailable(`Codex's code-mode host at ${host.path} came with Codex ${reported}, but the codex beside it is ${version}: the install is incomplete or mixed`, "codeModeHostMismatch", host.codex, host.path, { version, reported });
}

/** Whether `e` is one of the refusals above (the providers line still shows Codex as found). */
export const codeModeHostRefusal = (e: FinError): boolean => e.code === "PROVIDER_UNAVAILABLE" && /^codeModeHost/.test(String((e.details as { reason?: unknown } | null)?.reason));

/**
 * The host detection checked, still what Codex will start (module docs): resolved again to the same
 * path, that path checked again as it was (hop by hop when trusted) to the same file and identity.
 * Throws `PROVIDER_UNAVAILABLE {reason: binaryChanged}` with the repair, also when none was checked.
 */
export function recheckCodeModeHost(host: CodexHost | undefined, platform: NodeJS.Platform, fs: HostFs = NODE_HOST_FS): string {
  if (host === undefined) {
    throw finError("PROVIDER_UNAVAILABLE", "Finisher could not check which code-mode host Codex starts", { harness: HARNESS, reason: "binaryChanged" }, "try again: Finisher checks the host first");
  }
  const changed = (why: string) =>
    finError("PROVIDER_UNAVAILABLE", `Codex's code-mode host changed since Finisher checked it (${host.path}: ${why})`, { harness: HARNESS, reason: "binaryChanged", at: host.path }, repair(host.codex, host.path));
  if (resolveCodeModeHost(host.codex, platform, host.codexHome, fs).path !== host.path) throw changed("Codex would now start another file");
  const now = host.trusted ? defaultCheck(platform)(host.path) : resolvedOnly(host.path, fs);
  if ("problem" in now) throw changed(now.problem);
  if (now.real !== host.real) throw changed(`it now leads to ${now.real}`);
  if (host.identity === undefined || !sameIdentity(host.identity, now.identity)) throw changed("it is another file now");
  return host.real;
}

/** What a Codex process started from detection `d` needs: the last checks before its exec, and its host's read grant. */
export interface CodexLaunchGuard {
  readonly beforeExec: () => void;
  readonly extraRead: readonly string[];
}

/** The guard of the probe's and the session's spawn (module docs). */
export function codexLaunchGuard(d: { readonly real?: string; readonly identity?: CliIdentity; readonly host?: CodexHost }, platform: NodeJS.Platform): CodexLaunchGuard {
  return {
    beforeExec: () => {
      checkProbed(CODEX_SPEC, d.real, d.identity);
      recheckCodeModeHost(d.host, platform);
    },
    // The validated host (Codex starts it from inside the sandbox): granted as the file it is.
    extraRead: d.host === undefined ? [] : [d.host.real],
  };
}
