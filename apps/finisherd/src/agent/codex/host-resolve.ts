// Which code-mode host Codex 0.167 starts (#831; `host.ts` checks it): Codex's own resolver,
// `codex-rs/install-context/src/lib.rs` at tag `rust-v0.167.0`, step for step, for the binary a
// launch runs (`real`, canonical: what `current_exe` names, Finisher launching the canonical path).
//
// 1. **The package layout** (`CodexPackageLayout::from_exe`), from the binary's folder:
//    - on Windows only, WinGet's: the folder holds `codex-package.json` with `layoutVersion: 1`
//      and `entrypoint` naming this very file; the folder is the package and its `bin`. Read as
//      Codex reads it (`parseAsCodex`): the integer token `1` alone, never `1.0` or `1e0`;
//    - a folder named `bin`, `codex-resources` (its sibling `bin`) or macOS's
//      `CodexCLI.app/Contents/MacOS` (the bundle's sibling `bin`): that `bin` must be a folder and
//      its parent hold `codex-package.json`, else there is no layout.
//    The package's `codex-resources` (and `codex-path`) count when they are folders.
//    `manifestCandidates` names the manifests this step tests: one there (any entry) that gave no
//    layout is one Codex rejected, which `host.ts` refuses rather than taking the package-less path.
// 2. **The standalone install** (`standalone_install_method`): the package folder (without a
//    layout, the binary's folder) under `<CODEX_HOME>/packages/standalone/releases`, both
//    canonical; its `codex-resources` counts when it is a folder. `CODEX_HOME` is the one the
//    session runs Codex on (`cli-home-choice.ts`).
// 3. **The host** (`code_mode_host_program`), the first regular file (links followed) of: the
//    layout's `codex-resources/<host>`, the standalone's `codex-resources/<host>`, then
//    `<folder>/<host>` where the folder is the layout's `bin`, else the standalone release folder,
//    else the binary's folder (canonical); else `<binary's folder>/<host>` as Codex names it last
//    (a bundle's `Contents/MacOS` when its package's `bin` holds none). Not a regular file there:
//    starting it fails, so Finisher refuses it (`found: false`).
import { lstatSync, readFileSync, realpathSync, statSync } from "node:fs";
import { posix, win32 } from "node:path";

/** The host's name on `platform`. */
export const codeModeHostName = (platform: NodeJS.Platform) => (platform === "win32" ? "codex-code-mode-host.exe" : "codex-code-mode-host");

const MANIFEST = "codex-package.json";
const RESOURCES = "codex-resources";

/** What the resolver reads (tests: a fake file system). */
export interface HostFs {
  /** A regular file, links followed (Rust's `Path::is_file`). */
  readonly isFile: (p: string) => boolean;
  /** A folder, links followed (`Path::is_dir`). */
  readonly isDir: (p: string) => boolean;
  /** The file's text, `undefined` when it cannot be read or is not UTF-8 (a byte order mark kept). */
  readonly read: (p: string) => string | undefined;
  /** The canonical path, `undefined` when it cannot be resolved. */
  readonly realpath: (p: string) => string | undefined;
  /**
   * An entry of any kind at `p`, links not followed (`lstat`): a dangling link, a folder or an
   * unreadable file count. What cannot be told (an error other than "not there") counts too.
   */
  readonly exists: (p: string) => boolean;
}

const stat = (p: string) => {
  try {
    return statSync(p);
  } catch {
    return undefined;
  }
};

// Codex reads the bytes (`serde_json::from_slice`): invalid UTF-8 is a rejected manifest, a BOM
// no whitespace (Node's `utf8` would replace the one and the default decoder strip the other).
const UTF8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export const NODE_HOST_FS: HostFs = {
  isFile: (p) => stat(p)?.isFile() === true,
  isDir: (p) => stat(p)?.isDirectory() === true,
  read: (p) => {
    try {
      return UTF8.decode(readFileSync(p));
    } catch {
      return undefined;
    }
  },
  realpath: (p) => {
    try {
      // The OS's realpath, as Rust's `canonicalize` (Node's JS one folds `..` lexically: `link/..`).
      return realpathSync.native(p);
    } catch {
      return undefined;
    }
  },
  exists: (p) => {
    try {
      lstatSync(p);
      return true;
    } catch (e) {
      const code = (e as NodeJS.ErrnoException).code;
      return code !== "ENOENT" && code !== "ENOTDIR";
    }
  },
};

/** A Codex package (`CodexPackageLayout`): its root (holding the manifest), `bin` and resources. */
export interface CodexLayout {
  readonly packageDir: string;
  readonly binDir: string;
  readonly resourcesDir?: string;
}

export interface ResolvedHost {
  /** The path Codex starts (as it names it: not resolved). */
  readonly path: string;
  /** A regular file there (else Codex's start fails). */
  readonly found: boolean;
  /** The package, when the binary is in one: its manifest names the release. */
  readonly layout?: CodexLayout;
}

const pathOf = (platform: NodeJS.Platform) => (platform === "win32" ? win32 : posix);

function fromBin(bin: string, platform: NodeJS.Platform, fs: HostFs): CodexLayout | undefined {
  const p = pathOf(platform);
  if (!fs.isDir(bin)) return undefined;
  const pkg = p.dirname(bin);
  if (!fs.isFile(p.join(pkg, MANIFEST))) return undefined;
  const res = p.join(pkg, RESOURCES);
  return { packageDir: pkg, binDir: bin, ...(fs.isDir(res) ? { resourcesDir: res } : {}) };
}

/** A macOS bundle's `CodexCLI.app/Contents/MacOS` folder `dir`: the folder holding the bundle, else `undefined`. */
function bundleParent(dir: string, platform: NodeJS.Platform): string | undefined {
  const p = pathOf(platform);
  const contents = p.dirname(dir);
  const bundle = p.dirname(contents);
  return p.basename(dir) === "MacOS" && p.basename(contents) === "Contents" && p.basename(bundle) === "CodexCLI.app" ? p.dirname(bundle) : undefined;
}

/**
 * Every `codex-package.json` Codex's resolver tests for the canonical binary `exe` (module docs,
 * 1): on Windows the one beside it (a folder named `bin` too), and the package root's of a `bin`,
 * `codex-resources` or bundle folder. One present (any entry) that gave no layout is one Codex
 * rejected; for a host's file, each one present makes its folder a package (`host.ts`).
 */
export function manifestCandidates(exe: string, platform: NodeJS.Platform): readonly string[] {
  const p = pathOf(platform);
  const dir = p.dirname(exe);
  const name = p.basename(dir);
  const root = name === "bin" || name === RESOURCES ? p.dirname(dir) : bundleParent(dir, platform);
  return [...(platform === "win32" ? [p.join(dir, MANIFEST)] : []), ...(root === undefined ? [] : [p.join(root, MANIFEST)])];
}

/** serde_json's nesting limit (`remaining_depth: 128`, an error on reaching 0): 127 levels parse. */
const MAX_DEPTH = 127;

/** A lone UTF-16 surrogate, which serde_json refuses in a string or a key (`\ud800`). */
const loneSurrogate = (s: string) => !s.isWellFormed();

/**
 * `text` as Codex's `serde_json::from_slice::<serde_json::Value>` (serde_json 1.0.149) parses it,
 * else `undefined`; with each number's source text (`token(holder, key)`), as the `codex` binary's
 * serde_json, built with `arbitrary_precision` (`codex-exec-server-protocol`'s feature), keeps it and
 * compares it (`as_i64` parses the text: `1.0`, `1e0` are not 1). `JSON.parse` folds `1.0` into 1,
 * so the token comes from the reviver's `context.source` (JSON.parse source text access, V8 since
 * Node 21; the repo's engines are Node 26): without one, `token` is `undefined` and no layout
 * follows (fails closed). Beyond `JSON.parse`'s grammar serde_json refuses a lone surrogate escape
 * and nesting deeper than `MAX_DEPTH`; invalid UTF-8 and a BOM are the reader's (`NODE_HOST_FS`).
 * A later duplicate key wins in both; an out-of-range number (`1e400`) parses in both.
 */
export function parseAsCodex(text: string): { readonly value: unknown; readonly token: (holder: object, key: string) => string | undefined } | undefined {
  const tokens = new WeakMap<object, Map<string, string>>();
  const depth = new WeakMap<object, number>();
  let refused = false;
  const reviver = function (this: object, key: string, v: unknown, context?: { readonly source?: string }): unknown {
    if (loneSurrogate(key) || (typeof v === "string" && loneSurrogate(v))) refused = true;
    if (typeof v === "number" && typeof context?.source === "string") {
      const m = tokens.get(this) ?? new Map<string, string>();
      tokens.set(this, m.set(key, context.source));
    }
    if (typeof v === "object" && v !== null) {
      // Bottom-up: each child's depth is known when its holder is revived.
      let d = 1;
      for (const c of Object.values(v) as unknown[]) if (typeof c === "object" && c !== null) d = Math.max(d, 1 + (depth.get(c) ?? 0));
      depth.set(v, d);
      if (d > MAX_DEPTH) refused = true;
    }
    return v;
  };
  let value: unknown;
  try {
    value = JSON.parse(text, reviver as (this: unknown, key: string, v: unknown) => unknown);
  } catch {
    return undefined;
  }
  return refused ? undefined : { value, token: (holder, key) => tokens.get(holder)?.get(key) };
}

/** `CodexPackageLayout::from_exe` for the canonical binary `exe` (module docs, 1). */
export function codexLayout(exe: string, platform: NodeJS.Platform, fs: HostFs = NODE_HOST_FS): CodexLayout | undefined {
  const p = pathOf(platform);
  const dir = p.dirname(exe);
  if (platform === "win32") {
    const text = fs.read(p.join(dir, MANIFEST));
    const parsed = text === undefined ? undefined : parseAsCodex(text);
    const meta = parsed !== undefined && typeof parsed.value === "object" && parsed.value !== null && !Array.isArray(parsed.value) ? (parsed.value as { entrypoint?: unknown }) : undefined;
    // `metadata["layoutVersion"] == 1`: serde_json's `as_i64() == Some(1)`, on the token's own text.
    if (meta !== undefined && parsed?.token(meta, "layoutVersion") === "1" && meta.entrypoint === p.basename(exe)) {
      const res = p.join(dir, RESOURCES);
      return { packageDir: dir, binDir: dir, ...(fs.isDir(res) ? { resourcesDir: res } : {}) };
    }
  }
  const name = p.basename(dir);
  if (name === "bin") return fromBin(dir, platform, fs);
  if (name === RESOURCES) return fromBin(p.join(p.dirname(dir), "bin"), platform, fs);
  const root = bundleParent(dir, platform);
  return root === undefined ? undefined : fromBin(p.join(root, "bin"), platform, fs);
}

/** Whether `child` is `parent` or under it, component by component and case as written (Rust's `Path::starts_with` on canonical paths). */
export function under(child: string, parent: string, platform: NodeJS.Platform): boolean {
  const parts = (x: string) => pathOf(platform).normalize(x).split(platform === "win32" ? /[\\/]/ : "/").filter((c) => c !== "");
  const [c, p] = [parts(child), parts(parent)];
  return p.length <= c.length && p.every((x, i) => x === c[i]);
}

/**
 * The host Codex at `exe` (canonical) starts with `codexHome` as its `CODEX_HOME` (module docs).
 * `codexHome` absent or unresolvable: no standalone install, as in Codex.
 */
export function resolveCodeModeHost(exe: string, platform: NodeJS.Platform, codexHome: string | undefined, fs: HostFs = NODE_HOST_FS): ResolvedHost {
  const p = pathOf(platform);
  const name = codeModeHostName(platform);
  const layout = codexLayout(exe, platform, fs);
  const home = codexHome === undefined || codexHome === "" ? undefined : fs.realpath(codexHome);
  const releaseDir = layout?.packageDir ?? p.dirname(exe);
  const standalone = home !== undefined && under(releaseDir, p.join(home, "packages", "standalone", "releases"), platform);
  const standaloneRes = standalone && fs.isDir(p.join(releaseDir, RESOURCES)) ? p.join(releaseDir, RESOURCES) : undefined;
  const at = (path: string): ResolvedHost => ({ path, found: true, ...(layout === undefined ? {} : { layout }) });
  for (const res of [layout?.resourcesDir, standaloneRes]) {
    if (res !== undefined && fs.isFile(p.join(res, name))) return at(p.join(res, name));
  }
  const dir = layout?.binDir ?? (standalone ? releaseDir : (fs.realpath(p.dirname(exe)) ?? undefined));
  if (dir !== undefined && fs.isFile(p.join(dir, name))) return at(p.join(dir, name));
  // Codex's last answer, used whatever it is: beside the binary.
  const last = p.join(p.dirname(exe), name);
  return { path: last, found: fs.isFile(last), ...(layout === undefined ? {} : { layout }) };
}
