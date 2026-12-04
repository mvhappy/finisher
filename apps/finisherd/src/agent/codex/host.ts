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
//   with the same identity, and the release evidence (the same package, its manifest the same
//   regular file, by identity, naming the same release), all judged on one reading
//   (`launchEvidence`, `host-resolve.ts` `oneReading`: each path asked about once, each manifest
//   opened once, its verdict, kind, identity and release all from that descriptor and its bytes;
//   a manifest or the host's file whose identity moved by the reading's end is a change); else
//   `{reason: binaryChanged}`. At the exec it is resolved with the
//   child's own `CODEX_HOME` too, which Finisher always sets (`childCodexHome`: none is
//   `codeModeHostHome`), and that whole reading (the host, the package, every manifest the
//   resolver tests with its verdict, the manifest's file and release, the host's file and the
//   manifests around it) must equal the first: only another host path is `codeModeHostHome`,
//   any other difference (an uncertain manifest included) `binaryChanged`. Codex starts the host
//   lazily, at the first code-mode call, after Finisher's last check: a file swapped in between
//   is a residual, as is the install rewritten after the reading's last read (whoever can write
//   there controls the `codex` itself); Finisher never vouches for a host Codex would not run on
//   the bytes Finisher read.
// - **Granted** to the session's sandbox (`codexLaunchGuard`), never the probe's (it starts none),
//   only from the resolver's answer for the detected, trusted `codex` (the trust binding the agent
//   profile relies on, `profile/codex_install.rs`): as the spawn's `helper`, so a standalone
//   install's host inside the denied `~/.codex` is granted as that one file, as its `codex` is
//   (#874's hole), with the `codex`'s package manifest (`packageManifest`, never `extraRead`),
//   which Codex's resolver tests to find its package, at its own path, a regular file there; the
//   profile grants each only where the launched `codex`'s Codex looks for it. One in any other
//   path the session's profile denies is `{reason: codeModeHostDenied}` (`hostDeniedRefusal`).
// - **Matching**: the host carries no version (neither a flag nor an embedded string; 0.167.1's
//   and 0.172.0's were searched), so the release is the `codex`'s package's `codex-package.json`,
//   and the host must be that package's: its own file (links followed) inside it and in no other
//   package (`hostPlacement`). `PROVIDER_UNAVAILABLE {reason: codeModeHostMismatch, at, version}`
//   (with `reported` for another release) when the manifest is a link, names no whole semver
//   release (empty, malformed, no `version`, `0.167.0garbage`) or another core than `codex
//   --version`'s, or the host lies in another package (a cross-package link) or outside the
//   `codex`'s; also when a `codex-package.json` Codex's resolver tests is there (any entry, links not
//   followed) and gave no package (`manifestRejected`: malformed, another entrypoint, a dangling
//   link, a folder, unreadable): a present manifest takes the package path and must validate, never
//   falling back to the package-less one; so is a WinGet manifest Finisher cannot tell Codex
//   accepts (`manifestUncertain`: duplicate keys, serde_json's private keys, a lone surrogate, deep
//   nesting, a non-integer `layoutVersion`), never the package-less path nor the package's `bin`,
//   and at launch `binaryChanged`. That catches a `codex` replaced by another release in a
//   package, not a host file copied in from another release; an install with no manifest entry
//   where Codex looks (and a host in no package) is checked for presence only.
//
// - **Not through a link**: Codex's lookup path must be the host's own file (`real`): a session
//   is granted that file, never a link to it, so a host Codex reaches through a link (at its
//   name, or a `codex-resources` folder linked elsewhere) is `PROVIDER_UNAVAILABLE {reason:
//   codeModeHostLinked, at}` at detection (`checkCodeModeHostVersion`), after the release checks.
//
// Each refusal's fix names the repair for the install kind the path shows (npm, pnpm, mise,
// Homebrew, Codex's standalone installer, WinGet).
import { posix, win32 } from "node:path";
import type { FinError } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import { fullyQualified } from "../platform-path.ts";
import { checkProbed, type CliIdentity, cliIdentity, defaultCheck, defaultIsFile, sameIdentity } from "../cli/locate.ts";
import { type CodexLayout, type HostFs, manifestCandidates, NODE_HOST_FS, oneReading, plainText, type ResolvedHost, resolveCodeModeHost, under } from "./host-resolve.ts";
import { deniedGrantHolding } from "./install.ts";
import { CODEX_SPEC } from "./locate.ts";
import { isCodexVersion } from "./version.ts";

export { codeModeHostName, codexLayout, type HostFs, resolveCodeModeHost } from "./host-resolve.ts";

const HARNESS = "codex";
const MANIFEST = "codex-package.json";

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
  /** The `codex`'s package's manifest (`codex-package.json`), which Codex's resolver tests (granted to a session with the host). */
  readonly manifest?: string;
  /** The manifest's identity and its `version` as detection read them (`recheckCodeModeHost` compares both). */
  readonly manifestIdentity?: CliIdentity;
  readonly manifestVersion?: string;
  /** The host's file lies outside the `codex`'s package and in no package of its own: no release vouches for it. */
  readonly unplaced?: true;
  /** The host's file lies in another Codex package than the `codex`'s (a cross-package link): that package. */
  readonly foreign?: string;
  /** The `codex`'s package manifest is not a regular file at its own path (a link): the install is broken. */
  readonly manifestLinked?: true;
  /** A `codex-package.json` Codex's resolver tests, present (any entry) beside a `codex` it found no package for: one it did not accept (malformed, another entrypoint, a dangling link, a folder, unreadable). */
  readonly manifestRejected?: string;
  /** Codex reaches the host through a link (`path` is not `real`): the sandbox grants the file, never the link (`codeModeHostLinked`). */
  readonly linked?: true;
}

/**
 * A manifest the resolution `r` tested for a `codex` it found no package for (`layout` undefined),
 * present as any entry (`lstat`: a dangling link counts, which `isFile`/`isDir` miss): one it did
 * not accept. A present manifest never falls through to the package-less path (Codex reviews of
 * 3bd3cfb15: WinGet's flat layout in a folder named `bin`; of ed5b71bb3: a dangling link, on
 * Windows' flat layout and beside a POSIX package's `bin`).
 */
const rejectedManifest = (r: ResolvedHost): string | undefined => (r.layout === undefined ? r.manifests.find((m) => m.verdict !== "absent")?.at : undefined);

/** The repair command for the install `real` lies in (module docs). */
export function codexRepair(real: string): string {
  const r = real.replaceAll("\\", "/");
  if (r.includes("/mise/installs/") || r.includes("/.mise/")) return "`mise install codex@latest` (or `mise upgrade codex`)";
  if (r.includes("/.pnpm/") || r.includes("/pnpm/")) return "`pnpm add -g @openai/codex@latest`";
  if (r.includes("/Cellar/") || r.includes("/homebrew/") || r.includes("/linuxbrew/")) return "`brew upgrade codex` (or `brew reinstall codex`)";
  if (r.includes("/.codex/packages/")) return "Codex's own installer again, or `npm install -g @openai/codex@latest`";
  // WinGet's portable packages (`%LOCALAPPDATA%\Microsoft\WinGet\Packages\OpenAI.Codex_…`; the id is winget-pkgs' `manifests/o/OpenAI/Codex`).
  if (/\/winget\/packages\//i.test(r)) return "`winget upgrade OpenAI.Codex` (or `winget uninstall OpenAI.Codex`, then `winget install OpenAI.Codex`)";
  return "`npm install -g @openai/codex@latest`";
}

const repair = (real: string, host: string) => `update or repair your Codex install, so that it holds ${host} from the same release as its codex: ${codexRepair(real)}; then try again`;

const unavailable = (message: string, reason: string, real: string, host: string, more: Record<string, string> = {}): FinError =>
  finError("PROVIDER_UNAVAILABLE", message, { harness: HARNESS, reason, at: host, ...more }, repair(real, host));

/**
 * Where the canonical host file `real` lies against the `codex`'s package (`layout`): every
 * package it lies in by Codex's package shapes, the manifests the resolver tests for a binary in
 * its folder (`manifestCandidates`: `bin`, `codex-resources`, `CodexCLI.app/Contents/MacOS`
 * beside the package's `codex-package.json`; on Windows also one beside it, in a folder named
 * `bin` too), must be the `codex`'s (else `{foreign}`: a cross-package link, a package host
 * beside a `codex` of none, or a second package around the `codex`'s host), and a `codex` with a
 * package needs the file inside it (else `{unplaced}`). Nothing: the host is the `codex`'s
 * package's, or neither has one (presence only).
 */
function hostPlacement(real: string, layout: CodexLayout | undefined, platform: NodeJS.Platform, fs: HostFs): { unplaced?: true; foreign?: string } {
  return placementAmong(presentAround(real, platform, fs), real, layout, platform);
}

/** The manifests `hostPlacement` tests around the host's file `real` that are there (any entry). */
const presentAround = (real: string, platform: NodeJS.Platform, fs: HostFs): string[] => manifestCandidates(real, platform).filter((m) => fs.exists(m));

/** `hostPlacement` from the manifests found around `real` (`presentAround`). */
function placementAmong(present: readonly string[], real: string, layout: CodexLayout | undefined, platform: NodeJS.Platform): { unplaced?: true; foreign?: string } {
  const p = platform === "win32" ? win32 : posix;
  // Any entry named `codex-package.json` (a dangling link too) makes its folder a package (Codex
  // review of be8ea51ba: a flat manifest beside a host in `other\bin` was not looked for).
  const other = present.map((m) => p.dirname(m)).find((pkg) => pkg !== layout?.packageDir);
  if (other !== undefined) return { foreign: other };
  if (layout === undefined) return {};
  return under(real, layout.packageDir, platform) ? {} : { unplaced: true };
}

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
  const identity = (fs.identity ?? cliIdentity)(real);
  return { real, ...(identity === undefined ? {} : { identity }) };
}

/**
 * The host Codex at `real` starts (module docs), checked as `codex` is and with its identity
 * taken. Throws `PROVIDER_UNAVAILABLE {reason: codeModeHostMissing | codeModeHostUntrusted}`.
 */
export function checkCodeModeHost(real: string, deps: CodexHostDeps): CodexHost {
  const fake = deps.isFile !== undefined;
  // One reading (`oneReading`): the manifest's verdict, identity and release from one opening.
  const fs = oneReading(deps.fs ?? (fake ? { isFile: deps.isFile!, isDir: () => false, read: () => undefined, realpath: (p: string) => p, exists: deps.isFile! } : NODE_HOST_FS));
  const r = resolveCodeModeHost(real, deps.platform, deps.codexHome, fs);
  const host = r.path;
  if (r.manifestUncertain !== undefined) throw uncertainManifest(r.manifestUncertain, real, host);
  const manifest = r.layout === undefined ? undefined : (deps.platform === "win32" ? win32 : posix).join(r.layout.packageDir, MANIFEST);
  // The manifest is read and granted at its own path: a link there (to any file) is a broken install.
  const opened = manifest === undefined ? undefined : fs.open(manifest);
  const linked = opened !== undefined && !opened.own;
  const rejected = rejectedManifest(r);
  // Its identity and release as the resolver's opening read them: the launch's recheck wants both unchanged.
  const mIdentity = opened?.identity;
  const mVersion = versionOf(opened?.text);
  const evidence = { ...(mIdentity === undefined ? {} : { manifestIdentity: mIdentity }), ...(mVersion === undefined ? {} : { manifestVersion: mVersion }) };
  const base = { path: host, codex: real, ...(deps.codexHome === undefined ? {} : { codexHome: deps.codexHome }), ...(manifest === undefined ? {} : { manifest }), ...(linked ? { manifestLinked: true as const } : {}), ...(rejected === undefined ? {} : { manifestRejected: rejected }), ...evidence };
  const placed = (checked: { real: string }) => ({ ...base, ...hostPlacement(checked.real, r.layout, deps.platform, fs), ...(checked.real === host ? {} : { linked: true as const }), ...checked });
  if (!r.found || !(deps.isFile ?? defaultIsFile(deps.platform))(host)) {
    throw unavailable(`Codex's code-mode host is missing from your Codex install (Codex would start ${host}); without it a Codex session has no tools`, "codeModeHostMissing", real, host);
  }
  const untrusted = (why: string) => unavailable(`Finisher does not run Codex's code-mode host at ${host}: ${why}`, "codeModeHostUntrusted", real, host);
  if (deps.trust !== undefined) {
    const why = deps.trust(host);
    if (why !== undefined) throw untrusted(why);
    return { ...placed(resolvedOnly(host, fs)), trusted: false };
  }
  if (deps.dev === true || fake) return { ...placed(resolvedOnly(host, fs)), trusted: false };
  const c = defaultCheck(deps.platform)(host);
  if ("problem" in c) throw untrusted(c.problem);
  return { ...placed({ real: c.real, ...(c.identity === undefined ? {} : { identity: c.identity }) }), trusted: true };
}

/**
 * `PROVIDER_UNAVAILABLE {reason: codeModeHostMismatch}` for a WinGet manifest Finisher cannot tell
 * Codex accepts (`host-resolve.ts` `wingetManifestVerdict`, Codex review of 88067b937): whichever
 * host Finisher picked, Codex may start another, so none is vouched for.
 */
const uncertainManifest = (manifest: string, real: string, host: string): FinError =>
  unavailable(
    `Finisher cannot tell whether Codex accepts its package manifest ${manifest} (Finisher could not read it whole, or it holds what Codex's JSON reader and Finisher's may read apart: a duplicate key, a key starting with $serde_json, a lone surrogate escape, deep nesting or a layoutVersion that is no integer), so it does not know which code-mode host Codex starts`,
    "codeModeHostMismatch",
    real,
    host,
  );

/** The version a `codex-package.json`'s text (`HostFs.read`'s) names, else `undefined`. */
function versionOf(read: ReturnType<HostFs["read"]>): string | undefined {
  const text = plainText(read);
  if (text === undefined) return undefined;
  try {
    const v = (JSON.parse(text) as { version?: unknown }).version;
    return typeof v === "string" && v !== "" ? v : undefined;
  } catch {
    return undefined;
  }
}

const posixOrWin = (p: string) => (/^[a-z]:\\|^\\\\/i.test(p) ? win32 : posix);

/**
 * A version's semver core (`major.minor.patch`), prerelease and build metadata left out; only for
 * a whole Semantic Versioning 2.0.0 version (`version.ts`), so `0.167.0garbage`, `v0.167.0` or a
 * padded one names no release (Codex review of 3bd3cfb15).
 */
const core = (v: string) => (isCodexVersion(v) ? v.split(/[-+]/, 1)[0] : undefined);

/**
 * Throws `PROVIDER_UNAVAILABLE {reason: codeModeHostMismatch}` when the `codex`'s package manifest
 * (`manifest`) is a link, names no release (empty, malformed, no semver `version`) or another
 * release (semver core) than `codex --version` printed (`version`), or when the host's file lies
 * outside that package (`unplaced`) or in another package (`foreign`; module docs). No package:
 * presence only. The release is `manifestVersion`, read from the bytes the resolver judged
 * (`checkCodeModeHost`), never the file read again.
 */
export function checkCodeModeHostVersion(host: Pick<CodexHost, "path" | "codex" | "manifest"> & Partial<Pick<CodexHost, "real" | "unplaced" | "foreign" | "manifestLinked" | "manifestRejected" | "manifestVersion" | "linked">>, version: string): void {
  checkRelease(host, version);
  if (host.linked === true) throw linkedHost(host.path, host.real ?? host.path, host.codex);
}

/**
 * `PROVIDER_UNAVAILABLE {reason: codeModeHostLinked}`: Codex looks for its host at `path`, a link
 * (at that name or a folder on its way) to the file `real`. A session's sandbox is granted the
 * file alone, never the link, and Linux's mount namespace hides the folder holding the link (the
 * home, a temporary folder) but for the granted files, so a confined Codex finds no host at
 * `path` and its first code-mode call fails (Codex review of d13a71c26). Refused on every OS:
 * Seatbelt reads a link only where it is granted too, and no Windows grant names one either.
 */
const linkedHost = (path: string, real: string, codex: string): FinError =>
  finError(
    "PROVIDER_UNAVAILABLE",
    `Codex looks for its code-mode host at ${path}, a link to ${real}; a Codex session's sandbox is granted the host's own file, never a link to it, so Codex there would find no host`,
    { harness: HARNESS, reason: "codeModeHostLinked", at: path },
    `put the host's own file at ${path}, with no link at that name or in a folder on its way (copy ${real} there in place of the link), or reinstall Codex: ${codexRepair(codex)}; then try again`,
  );

/** The release checks of `checkCodeModeHostVersion`. */
function checkRelease(host: Parameters<typeof checkCodeModeHostVersion>[0], version: string): void {
  const file = host.real !== undefined && host.real !== host.path ? ` (${host.real})` : "";
  if (host.manifestRejected !== undefined) {
    throw unavailable(`Codex's package manifest ${host.manifestRejected} beside codex ${version} is not one Codex accepts (malformed, naming another entrypoint, or not a readable regular file: a dangling link, a folder), so no release vouches for the code-mode host at ${host.path}${file}`, "codeModeHostMismatch", host.codex, host.path, { version });
  }
  if (host.manifestLinked === true) {
    throw unavailable(`Codex's package manifest ${host.manifest} is a link, not the package's own file, so no release vouches for the code-mode host at ${host.path} beside codex ${version}`, "codeModeHostMismatch", host.codex, host.path, { version });
  }
  if (host.unplaced === true) {
    throw unavailable(`Codex's code-mode host at ${host.path}${file} lies outside the codex's package and in no Codex package, so no release vouches for it beside codex ${version}`, "codeModeHostMismatch", host.codex, host.path, { version });
  }
  if (host.foreign !== undefined) {
    const own = host.manifest === undefined ? "a codex of no package" : `the codex's package ${posixOrWin(host.manifest).dirname(host.manifest)}`;
    throw unavailable(`Codex's code-mode host at ${host.path}${file} lies in another Codex package (${host.foreign}) than ${own}, so its release is not the codex's ${version}`, "codeModeHostMismatch", host.codex, host.path, { version });
  }
  if (host.manifest === undefined) return;
  const reported = host.manifestVersion;
  if (reported === undefined || core(reported) === undefined) {
    throw unavailable(`Codex's package manifest ${host.manifest} names no release (no semver version in it), so nothing vouches for the code-mode host at ${host.path}${file} beside codex ${version}`, "codeModeHostMismatch", host.codex, host.path, { version });
  }
  if (core(reported) === core(version)) return;
  throw unavailable(`Codex's code-mode host at ${host.path}${file} came with Codex ${reported}, but the codex beside it is ${version}: the install is incomplete or mixed`, "codeModeHostMismatch", host.codex, host.path, { version, reported });
}

/** Whether `e` is one of the refusals above (the providers line still shows Codex as found). */
export const codeModeHostRefusal = (e: FinError): boolean => e.code === "PROVIDER_UNAVAILABLE" && /^codeModeHost/.test(String((e.details as { reason?: unknown } | null)?.reason));

/**
 * The `CODEX_HOME` of a Codex process with environment `env`, as Codex reads it when set
 * (`find_codex_home`: not empty, an existing folder, canonicalized; no `~` expansion). Finisher
 * sets it on every Codex process it starts that can run a turn (the sandbox: the session's chosen home, the probe's
 * throwaway `.codex`), so Codex's own fallbacks (the account database, Windows' Profile known
 * folder) are never used and never guessed here: unset, empty, relative or not a folder is
 * `{problem}`.
 */
export function childCodexHome(env: Readonly<Record<string, string | undefined>>, platform: NodeJS.Platform, fs: HostFs = NODE_HOST_FS): { readonly home: string } | { readonly problem: string } {
  const set = env.CODEX_HOME;
  if (set === undefined || set === "") return { problem: "Finisher started it without CODEX_HOME (a Finisher bug: it sets one on every Codex process that can run a turn)" };
  // Fully qualified: a Windows `\\x` is the current drive's, which the child may not share.
  if (!fullyQualified(set, platform)) return { problem: `its CODEX_HOME ${set} is not a fully qualified path (a Finisher bug)` };
  // Codex canonicalizes it and fails when that fails: so does the guard, never the raw path.
  const real = fs.realpath(set);
  if (real === undefined) return { problem: `its CODEX_HOME ${set} cannot be resolved (sign Codex in on it first, or set agents.codex.home to an existing folder)` };
  if (!fs.isDir(real)) return { problem: `its CODEX_HOME ${set} is not a folder` };
  return { home: real };
}

/**
 * Everything the launch's recheck judges, read in one pass for one Codex home (`launchEvidence`):
 * the resolution as the resolver reports it (the host, the package, every manifest it tests with
 * its verdict), the package manifest's file and release, and the host's file with the manifests
 * around it. Two readings compare whole (`sameEvidence`), never field by field (Codex review of
 * 05ec2424a: a rejected manifest that appeared between two readings changed no field compared).
 */
interface LaunchEvidence {
  readonly resolved: ResolvedHost;
  /** The package manifest as the resolver's one opening of it showed it (`ManifestFile`). */
  readonly manifest?: { readonly at: string; readonly own: boolean; readonly file: boolean; readonly identity?: CliIdentity; readonly version?: string };
  readonly file: { readonly real: string; readonly identity?: CliIdentity } | { readonly problem: string };
  /** The manifests present around the host's file (`hostPlacement`'s reading). */
  readonly around: readonly string[];
  /** A manifest opened, or the host's file, whose identity moved before the reading ended (`HostReading.moved`). */
  readonly moved?: string;
}

/**
 * One reading (`oneReading`, Codex review of 885798e61): the resolver opens each manifest once,
 * and its verdict, the package manifest's kind, identity and release all come from that opening;
 * the host's identity is its check's (`checkedTarget`'s last `lstat`, or `stat` unchecked). Last,
 * every file the reading took an identity of is looked at again: one rewritten, replaced, made or
 * removed meanwhile is `moved`, so no reading mixes two states of a file.
 */
function launchEvidence(host: CodexHost, platform: NodeJS.Platform, base: HostFs, home: string | undefined): LaunchEvidence {
  const fs = oneReading(base);
  const resolved = resolveCodeModeHost(host.codex, platform, home, fs);
  const at = resolved.layout === undefined ? undefined : (platform === "win32" ? win32 : posix).join(resolved.layout.packageDir, MANIFEST);
  const opened = at === undefined ? undefined : fs.open(at);
  const version = versionOf(opened?.text);
  const manifest = at === undefined || opened === undefined ? undefined : { at, own: opened.own, file: opened.file, ...(opened.identity === undefined ? {} : { identity: opened.identity }), ...(version === undefined ? {} : { version }) };
  const checked = host.trusted ? defaultCheck(platform)(resolved.path) : resolvedOnly(resolved.path, fs);
  const file = "problem" in checked ? { problem: checked.problem } : { real: checked.real, ...(checked.identity === undefined ? {} : { identity: checked.identity }) };
  const around = "real" in file ? presentAround(file.real, platform, fs) : [];
  const moved = fs.moved("real" in file ? { path: file.real, ...(file.identity === undefined ? {} : { identity: file.identity }) } : undefined);
  return { resolved, ...(manifest === undefined ? {} : { manifest }), file, around, ...(moved === undefined ? {} : { moved }) };
}

/** The evidence as one canonical text: keys sorted at every level, so two readings compare whole. */
const canonical = (v: unknown): string => JSON.stringify(v, (_k, x: unknown) => (x !== null && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1))) : x));

/** A reading less the host's path and file, which another Codex home may change (`codeModeHostHome`): what the package is. */
const packagePart = (e: LaunchEvidence) => ({ layout: e.resolved.layout, manifestUncertain: e.resolved.manifestUncertain, manifests: e.resolved.manifests, manifest: e.manifest });

/**
 * The host detection checked, still what Codex will start (module docs): read once
 * (`launchEvidence`) and judged against detection: resolved again to the same path, the same
 * package and manifest verdicts, the manifest the same regular file naming the same release, the
 * host's path checked again as it was (hop by hop when trusted) to the same file and identity and
 * placement. `child` is the environment of the process about to start: the host is resolved with
 * its Codex home and that whole reading must equal the first (another host path alone is
 * `codeModeHostHome`; anything else that differs, `binaryChanged`). Throws `PROVIDER_UNAVAILABLE
 * {reason: binaryChanged | codeModeHostHome}` with the repair, also when none was checked.
 */
export function recheckCodeModeHost(host: CodexHost | undefined, platform: NodeJS.Platform, fs: HostFs = NODE_HOST_FS, child?: Readonly<Record<string, string | undefined>>): string {
  if (host === undefined) {
    throw finError("PROVIDER_UNAVAILABLE", "Finisher could not check which code-mode host Codex starts", { harness: HARNESS, reason: "binaryChanged" }, "try again: Finisher checks the host first");
  }
  const changed = (why: string) =>
    finError("PROVIDER_UNAVAILABLE", `Codex's code-mode host changed since Finisher checked it (${host.path}: ${why})`, { harness: HARNESS, reason: "binaryChanged", at: host.path }, repair(host.codex, host.path));
  const uncertainNow = (m: string) => changed(`its package manifest ${m} is now one Finisher cannot tell Codex accepts`);
  const packageNow = (e: LaunchEvidence) => changed(`its codex's package is now ${e.resolved.layout?.packageDir ?? "none"}`);
  const movedNow = (e: LaunchEvidence) => (e.moved === undefined ? undefined : changed(`${e.moved} changed while Finisher read it`));
  const first = launchEvidence(host, platform, fs, host.codexHome);
  const again = first.resolved;
  const torn = movedNow(first);
  if (torn !== undefined) throw torn;
  if (again.manifestUncertain !== undefined) throw uncertainNow(again.manifestUncertain);
  if (again.path !== host.path) throw changed("Codex would now start another file");
  // The release evidence too: the same package, its manifest the same regular file naming the same release.
  const rejected = rejectedManifest(again);
  if (rejected !== host.manifestRejected) throw changed(`a package manifest Codex does not accept is now at ${rejected ?? host.manifestRejected}`);
  const m = first.manifest;
  if (m?.at !== host.manifest) throw packageNow(first);
  if (m !== undefined) {
    if (!m.own || !m.file) throw changed(`its package manifest ${m.at} is no longer a regular file there`);
    if (host.manifestIdentity === undefined || !sameIdentity(host.manifestIdentity, m.identity)) throw changed(`its package manifest ${m.at} is another file now`);
    if (m.version === undefined || host.manifestVersion === undefined || core(m.version) === undefined || core(m.version) !== core(host.manifestVersion)) throw changed(`its package manifest ${m.at} names another release now`);
  }
  if (child !== undefined) {
    const own = childCodexHome(child, platform, fs);
    if ("problem" in own) {
      throw finError("PROVIDER_UNAVAILABLE", `Finisher does not start this Codex process: ${own.problem}, so which code-mode host it starts is not known`, { harness: HARNESS, reason: "codeModeHostHome" }, "try again; if it persists, report it: Finisher sets CODEX_HOME on every Codex process that can run a turn");
    }
    const home = own.home;
    // The whole reading, equal to the first (Codex reviews of 68bbd246b and 05ec2424a): any
    // difference since the checks above is a host Finisher never vouched for, even when this
    // resolution still names the same path.
    const second = launchEvidence(host, platform, fs, home);
    const tornToo = movedNow(second);
    if (tornToo !== undefined) throw tornToo;
    if (second.resolved.manifestUncertain !== undefined) throw uncertainNow(second.resolved.manifestUncertain);
    if (canonical(second) !== canonical(first)) {
      if (canonical(packagePart(second)) !== canonical(packagePart(first))) {
        if (canonical(second.resolved.layout) !== canonical(again.layout)) throw packageNow(second);
        throw changed("what Codex's resolver sees changed while Finisher checked it (its package manifests)");
      }
      const there = second.resolved.path;
      if (there === host.path) throw changed("what Codex's resolver sees changed while Finisher checked it (the host's file)");
      throw finError(
        "PROVIDER_UNAVAILABLE",
        `with this process's Codex home (${home}) Codex would start the code-mode host ${there}, not ${host.path}, which Finisher checked for the home ${host.codexHome ?? "none"}`,
        { harness: HARNESS, reason: "codeModeHostHome", at: there },
        `reinstall Codex so that its package names its own host (${codexRepair(host.codex)}), or run finisherd on the Codex home the install belongs to; then try again`,
      );
    }
  }
  const now = first.file;
  if ("problem" in now) throw changed(now.problem);
  if (now.real !== host.real) throw changed(`it now leads to ${now.real}`);
  if (host.identity === undefined || !sameIdentity(host.identity, now.identity)) throw changed("it is another file now");
  // Its placement afresh (Codex review of 3bd3cfb15): a package that appeared around the same file
  // since detection (`other/codex-package.json` beside a linked host's `bin`) makes it another
  // package's, which no release check vouched for.
  const placed = placementAmong(first.around, now.real, again.layout, platform);
  if (placed.foreign !== undefined) throw changed(`it now lies in another Codex package (${placed.foreign})`);
  if (placed.unplaced === true) throw changed("it now lies outside the codex's package");
  return host.real;
}

/** What a Codex process started from detection `d` needs: the last checks before its exec, and the read grant of the host it starts. */
export interface CodexLaunchGuard {
  readonly beforeExec: (env: Readonly<Record<string, string | undefined>>) => void;
  readonly extraRead: readonly string[];
  /** The host as the spawn's `helper` (`extraRead`'s, with it): one file of a denied `~/.codex` when a standalone install keeps it there. */
  readonly helper?: string;
  /**
   * The `codex`'s package manifest as the spawn's `packageManifest`, never in `extraRead`: Codex's
   * resolver tests it to find its package, and so the host in `codex-resources`; without it a
   * confined Codex would see no package (Seatbelt denies the file's metadata, Linux's namespace
   * hides it) and start another host, or none. The path at the package as it is, a regular file
   * there (a linked one is `codeModeHostMismatch` at detection, and the spawn refuses it).
   */
  readonly packageManifest?: string;
}

/**
 * The guard of a Codex spawn (module docs). Both check, as the last step before the exec, the
 * `codex` and the host resolved with the child's own Codex home. Only a session (`starts`) is
 * granted the host: the probe never starts one (its proof is `command/exec`) and stays apart from
 * the user's install beyond the binary, so a host under a path its profile denies (`~/.codex`,
 * the probe running on a throwaway home) never fails the probe's policy.
 */
export function codexLaunchGuard(d: { readonly real?: string; readonly identity?: CliIdentity; readonly host?: CodexHost }, platform: NodeJS.Platform, o: { readonly starts: boolean }): CodexLaunchGuard {
  return {
    beforeExec: (env) => {
      checkProbed(CODEX_SPEC, d.real, d.identity);
      recheckCodeModeHost(d.host, platform, NODE_HOST_FS, env);
    },
    extraRead: o.starts && d.host !== undefined ? [d.host.real] : [],
    ...(o.starts && d.host !== undefined ? { helper: d.host.real } : {}),
    ...(o.starts && d.host?.manifest !== undefined ? { packageManifest: d.host.manifest } : {}),
  };
}

/**
 * A session spawn the agent profile refused because a grant that holds the host lies in a path it
 * denies (`SANDBOX_UNAVAILABLE`, `need: "<field>: <path> is inside the denied path <root>"`), as
 * the refusal it is: `PROVIDER_UNAVAILABLE {reason: codeModeHostDenied, at}`. The refused path is
 * the host's own file or a folder holding it (an npm layout's platform-triple folder, the host's
 * own folder), matched by `install.ts` `deniedGrantHolding`, the binary's matcher too; any other
 * error, or another path's, as it is.
 */
export function hostDeniedRefusal(e: FinError, host: CodexHost | undefined, platform: NodeJS.Platform = process.platform): FinError {
  const d = host === undefined ? undefined : deniedGrantHolding(e, host.real, platform);
  if (host === undefined || d === undefined) return e;
  const { grant: refused, root } = d;
  return finError(
    "PROVIDER_UNAVAILABLE",
    `Codex's code-mode host ${host.path} lies in ${refused}, inside ${root}, which a Codex session's sandbox never reads`,
    { harness: HARNESS, reason: "codeModeHostDenied", at: host.path },
    `install Codex outside ${root} (${codexRepair(host.codex)}), or keep its code-mode host beside it rather than linked into ${root}; then try again`,
  );
}
