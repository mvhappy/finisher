// Where the user's own Codex is (#874, owner decision A of 2026-11-29: Finisher runs the user's
// `codex`, as T3 Code does; the pin is the drift reference, `pin.ts`). The shared search of
// `cli/locate.ts`: `agents.codex.path` (absolute or `~/`), else the login `PATH`, the server's own,
// then the usual install folders, every candidate trust-checked on POSIX.
//
// - **Fallback folders.** POSIX: `~/.local/bin`, `/opt/homebrew/bin`, `/usr/local/bin`, and the
//   npm global prefix's `bin` when `finisherd`'s environment names it (`NPM_CONFIG_PREFIX`), else
//   `~/.npm-global/bin`. Windows: `%APPDATA%\npm`, `%USERPROFILE%\.local\bin`.
// - **Only the native build runs.** npm installs `codex` as a Node launcher (`bin/codex.js` of
//   `@openai/codex`) that starts the platform package's binary,
//   `@openai/codex-<platform>-<arch>/vendor/<target triple>/bin/codex[.exe]`: the launcher (on
//   Windows its `.cmd`/`.ps1` shim) stands for that binary when its package holds it (beside it,
//   as npm and pnpm lay it out, or nested under its own `node_modules`), else it is passed over.
//   A provisioned macOS package's `bin/codex` (upstream `provisioned_macos_cli_package.py` at
//   rust-v0.167.0) is a shell launcher that execs `../CodexCLI.app/Contents/MacOS/codex`: it
//   stands for that binary, recognised by layout alone (`provisionedNative`), never by its text.
// - **`FIN_CODEX_BIN`** (a `test-hooks` build of fin-node only: `fake-codex` or a fetched real
//   binary) replaces the search, as before (`pin.ts` `devCodexBinary`).
import { closeSync, openSync, readSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { posix, win32 } from "node:path";
import { type CliSearch, type CliSpec, absolute, cliNotInstalled, cliSearch, type LocateInput, type Located, locateCli } from "../cli/locate.ts";
import { codexTarget } from "./pin.ts";

/** Rust's target triple of each npm platform package (`@openai/codex`'s own `bin/codex.js` table). */
const TRIPLES: Readonly<Record<string, string>> = {
  "linux-x64": "x86_64-unknown-linux-musl",
  "linux-arm64": "aarch64-unknown-linux-musl",
  "darwin-x64": "x86_64-apple-darwin",
  "darwin-arm64": "aarch64-apple-darwin",
  "win32-x64": "x86_64-pc-windows-msvc",
  "win32-arm64": "aarch64-pc-windows-msvc",
};

/**
 * The native binary of the `@openai/codex` package at `pkg` (its folder), for `platform`/`arch`:
 * the platform package beside it or under its own `node_modules`, else its own `vendor/`.
 */
export function codexPackageNative(pkg: string, platform: NodeJS.Platform, arch: string, isFile: (p: string) => boolean): string | undefined {
  const target = codexTarget(platform, arch);
  const triple = target === undefined ? undefined : TRIPLES[target];
  if (triple === undefined) return undefined;
  const p = platform === "win32" ? win32 : posix;
  const exe = platform === "win32" ? "codex.exe" : "codex";
  const tail = ["vendor", triple, "bin", exe];
  return [p.join(p.dirname(pkg), `codex-${target}`, ...tail), p.join(pkg, "node_modules", "@openai", `codex-${target}`, ...tail), p.join(pkg, ...tail)].find((f) => isFile(f));
}

/** The first bytes of `p` as text, or `""` (a fake path in a test). */
function headOf(p: string): string {
  let fd: number | undefined;
  try {
    fd = openSync(p, "r");
    const buf = Buffer.alloc(4096);
    return buf.subarray(0, readSync(fd, buf, 0, buf.length, 0)).toString("utf8");
  } catch {
    return "";
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

/**
 * The `@openai/codex` package a shell shim at `real` starts (`#!` first, then a path ending in
 * `@openai/codex/bin/codex.js`, taken against the shim's folder), else `undefined`.
 */
export function shimPackage(real: string, read: (p: string) => string = headOf): string | undefined {
  const head = read(real);
  if (!head.startsWith("#!")) return undefined;
  const m = /([^\s"'`=]*@openai\/codex)\/bin\/codex\.js/.exec(head);
  if (m === null) return undefined;
  const rel = m[1]!.replace(/^\$\{?basedir\}?\//, "");
  return posix.isAbsolute(rel) ? posix.normalize(rel) : posix.join(posix.dirname(real), rel);
}

/** Whether `p` is a regular file (links followed), whatever its modes. */
function plainFile(p: string): boolean {
  try {
    return statSync(p).isFile();
  } catch {
    return false;
  }
}

/**
 * The binary a provisioned macOS package's launcher `real` (canonical) execs: `real` is
 * `<package>/bin/codex`, `<package>/codex-package.json` a regular file (`manifest`) and
 * `<package>/CodexCLI.app/Contents/MacOS/codex` one this account may run (`isFile`); else
 * `undefined`. The layout alone decides (the launcher resolves its own links, then execs that
 * path), and Codex started there finds its package from the bundle, as Codex's resolver does.
 */
export function provisionedNative(real: string, isFile: (p: string) => boolean, os: NodeJS.Platform, manifest: (p: string) => boolean = plainFile): string | undefined {
  if (os !== "darwin" || posix.basename(real) !== "codex" || posix.basename(posix.dirname(real)) !== "bin") return undefined;
  const pkg = posix.dirname(posix.dirname(real));
  const native = posix.join(pkg, "CodexCLI.app", "Contents", "MacOS", "codex");
  return manifest(posix.join(pkg, "codex-package.json")) && isFile(native) ? native : undefined;
}

/**
 * Codex's search for this machine's `arch` (`cli/locate.ts`); `readHead` reads a shim and
 * `manifest` tells a provisioned package's manifest is there (tests).
 */
export function codexSpec(arch: string = process.arch, readHead: (p: string) => string = headOf, manifest: (p: string) => boolean = plainFile): CliSpec {
  return {
    harness: "codex",
    name: "codex",
    product: "Codex",
    installFix: "install Codex (`npm install -g @openai/codex`, or its native build), or set agents.codex.path in settings.json to its absolute path",
    // `%APPDATA%\npm\codex.cmd` beside `node_modules\@openai\codex`.
    shimNative: (shim, isFile) => codexPackageNative(win32.join(win32.dirname(shim), "node_modules", "@openai", "codex"), "win32", arch, isFile),
    // `…/@openai/codex/bin/codex.js`, resolved from `bin/codex` (a link), a shell shim that
    // starts it (pnpm's and mise's `node_modules/.bin/codex`), or a provisioned macOS package's
    // launcher (`provisionedNative`); any other file is native.
    // The search's platform, not this process's (a test searching a Linux layout on macOS).
    posixNative: (real, isFile, os) => {
      if (posix.extname(real) === ".js") {
        if (posix.basename(posix.dirname(real)) !== "bin") return undefined;
        return codexPackageNative(posix.dirname(posix.dirname(real)), os, arch, isFile);
      }
      const bundled = provisionedNative(real, isFile, os, manifest);
      if (bundled !== undefined) return bundled;
      const pkg = shimPackage(real, readHead);
      return pkg === undefined ? real : (codexPackageNative(pkg, os, arch, isFile) ?? real);
    },
  };
}

export const CODEX_SPEC: CliSpec = codexSpec();

export const codexNotInstalled = (reason: string) => cliNotInstalled(CODEX_SPEC, reason);

/** The usual install folders' Codex, tried after `PATH` (module docs), under `home`. */
export function codexFallbacks(platform: NodeJS.Platform, home: string, env: Readonly<Record<string, string | undefined>> = {}): string[] {
  if (platform === "win32") {
    const appData = env.APPDATA !== undefined && absolute(env.APPDATA, platform) ? [win32.join(env.APPDATA, "npm", "codex.exe")] : [];
    return [...appData, ...(absolute(home, platform) ? [win32.join(home, ".local", "bin", "codex.exe")] : [])];
  }
  const own = posix.isAbsolute(home) ? [posix.join(home, ".local", "bin", "codex")] : [];
  const prefix = env.NPM_CONFIG_PREFIX ?? env.npm_config_prefix;
  const npm = prefix !== undefined && posix.isAbsolute(prefix) ? posix.join(prefix, "bin", "codex") : posix.isAbsolute(home) ? posix.join(home, ".npm-global", "bin", "codex") : undefined;
  return [...own, "/opt/homebrew/bin/codex", "/usr/local/bin/codex", ...(npm === undefined ? [] : [npm])];
}

/** The server's search for Codex (as `claudeSearch`). */
export function codexSearch(
  platform: NodeJS.Platform,
  o: { loginPath?: (() => Promise<string | undefined>) & { refresh?: () => void }; registry?: () => Promise<string | undefined>; home?: string; env?: Readonly<Record<string, string | undefined>> } = {},
): CliSearch {
  const home = o.home ?? homedir();
  return cliSearch(platform, codexFallbacks(platform, home, o.env ?? process.env), { ...o, home });
}

/** The user's Codex (module docs). Rejects `PROVIDER_UNAVAILABLE`. */
export function locateCodex(i: LocateInput, spec: CliSpec = CODEX_SPEC): Promise<Located> {
  return locateCli(spec, i);
}
