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
// - **`FIN_CODEX_BIN`** (a `test-hooks` build of fin-node only: `fake-codex` or a fetched real
//   binary) replaces the search, as before (`pin.ts` `devCodexBinary`).
import { homedir } from "node:os";
import { posix, win32 } from "node:path";
import { type CliSearch, type CliSpec, absolute, cliNotInstalled, cliSearch, type LocateInput, locateCli } from "../cli/locate.ts";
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

/** Codex's search for this machine's `arch` (`cli/locate.ts`). */
export function codexSpec(arch: string = process.arch): CliSpec {
  return {
    harness: "codex",
    name: "codex",
    product: "Codex",
    installFix: "install Codex (`npm install -g @openai/codex`, or its native build), or set agents.codex.path in settings.json to its absolute path",
    // `%APPDATA%\npm\codex.cmd` beside `node_modules\@openai\codex`.
    shimNative: (shim, isFile) => codexPackageNative(win32.join(win32.dirname(shim), "node_modules", "@openai", "codex"), "win32", arch, isFile),
    // `…/@openai/codex/bin/codex.js`, resolved from `bin/codex` (a link); any other file is native.
    posixNative: (real, isFile) => {
      if (posix.extname(real) !== ".js") return real;
      if (posix.basename(posix.dirname(real)) !== "bin") return undefined;
      return codexPackageNative(posix.dirname(posix.dirname(real)), process.platform === "win32" ? "linux" : process.platform, arch, isFile);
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
export function locateCodex(i: LocateInput, spec: CliSpec = CODEX_SPEC): Promise<string> {
  return locateCli(spec, i);
}
