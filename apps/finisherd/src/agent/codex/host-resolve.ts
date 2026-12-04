// Which code-mode host Codex 0.167 starts (#831; `host.ts` checks it): Codex's own resolver,
// `codex-rs/install-context/src/lib.rs` at tag `rust-v0.167.0`, step for step, for the binary a
// launch runs (`real`, canonical: what `current_exe` names, Finisher launching the canonical path).
//
// 1. **The package layout** (`CodexPackageLayout::from_exe`), from the binary's folder:
//    - on Windows only, WinGet's: the folder holds `codex-package.json` with `layoutVersion: 1`
//      and `entrypoint` naming this very file; the folder is the package and its `bin`. Its verdict
//      (`wingetManifestVerdict`) is three-valued: accepted, rejected (Codex certainly rejects it
//      too, and goes on as Codex does) or uncertain (where serde_json and `JSON.parse` may read it
//      apart, or Finisher cannot read it whole where Codex may), which `host.ts` refuses whatever
//      the steps below would find;
//    - a folder named `bin`, `codex-resources` (its sibling `bin`) or macOS's
//      `CodexCLI.app/Contents/MacOS` (the bundle's sibling `bin`): that `bin` must be a folder and
//      its parent hold `codex-package.json`, else there is no layout.
//    The package's `codex-resources` (and `codex-path`) count when they are folders.
//    `manifestCandidates` names the manifests this step tests: one there (any entry) that gave no
//    layout is one Codex rejected, which `host.ts` refuses rather than taking the package-less path.
//    The answer reports each with its verdict (`ResolvedHost.manifests`), so two readings compare whole.
//    Each manifest is opened once (`HostFs.open`, a `ManifestFile`): its verdict, whether it is a
//    regular file, its identity and the release it names all come from that one descriptor and its
//    bytes, never from a second look at the path (Codex review of 885798e61); a launch's reading
//    (`oneReading`) keeps that record for every later question about the path.
// 2. **The standalone install** (`standalone_install_method`): the package folder (without a
//    layout, the binary's folder) under `<CODEX_HOME>/packages/standalone/releases`, both
//    canonical; its `codex-resources` counts when it is a folder. `CODEX_HOME` is the one the
//    session runs Codex on (`cli-home-choice.ts`).
//    Every name is the canonical binary's as the OS spells it on disk (`canonicalOf`), never the
//    configured spelling: Windows and macOS file systems fold case, Codex's comparisons do not.
// 3. **The host** (`code_mode_host_program`), the first regular file (links followed) of: the
//    layout's `codex-resources/<host>`, the standalone's `codex-resources/<host>`, then
//    `<folder>/<host>` where the folder is the layout's `bin`, else the standalone release folder,
//    else the binary's folder (canonical); else `<binary's folder>/<host>` as Codex names it last
//    (a bundle's `Contents/MacOS` when its package's `bin` holds none). Not a regular file there:
//    starting it fails, so Finisher refuses it (`found: false`).
import { closeSync, constants, fstatSync, lstatSync, openSync, readSync, realpathSync, type Stats, statSync } from "node:fs";
import { posix, win32 } from "node:path";
import { type CliIdentity, cliIdentity, sameIdentity } from "../cli/locate.ts";

/** The host's name on `platform`. */
export const codeModeHostName = (platform: NodeJS.Platform) => (platform === "win32" ? "codex-code-mode-host.exe" : "codex-code-mode-host");

const MANIFEST = "codex-package.json";
const RESOURCES = "codex-resources";

/** A file Finisher could not read whole, though Codex might: why (an error code, its size). */
export interface ReadUncertain {
  readonly uncertain: string;
}

/** A file's text from `HostFs.read`, else `undefined`, whatever the reason. */
export const plainText = (r: string | ReadUncertain | undefined): string | undefined => (typeof r === "string" ? r : undefined);

/** What the resolver reads (tests: a fake file system). */
export interface HostFs {
  /** A regular file, links followed (Rust's `Path::is_file`). */
  readonly isFile: (p: string) => boolean;
  /** A folder, links followed (`Path::is_dir`). */
  readonly isDir: (p: string) => boolean;
  /**
   * The file's text (a byte order mark kept); `undefined` only where Codex's read of it fails too
   * (absent, a dangling link, a folder, invalid UTF-8); `{ uncertain }` where Finisher could not
   * read it whole but Codex might (`NODE_HOST_FS`).
   */
  readonly read: (p: string) => string | ReadUncertain | undefined;
  /** The canonical path, `undefined` when it cannot be resolved. */
  readonly realpath: (p: string) => string | undefined;
  /**
   * An entry of any kind at `p`, links not followed (`lstat`): a dangling link, a folder or an
   * unreadable file count. What cannot be told (an error other than "not there") counts too.
   */
  readonly exists: (p: string) => boolean;
  /** The manifest at `p` read through one descriptor (`ManifestFile`); without it, pieced from the members above (a test's fake). */
  readonly open?: (p: string) => ManifestFile;
  /** `p`'s identity now (links followed), `undefined` when it has none; without it `cliIdentity`. */
  readonly identity?: (p: string) => CliIdentity | undefined;
}

/**
 * A `codex-package.json` as one open descriptor shows it: every answer about the file comes from
 * that descriptor and its bytes (module docs, 1).
 */
export interface ManifestFile {
  /** Its text, as `HostFs.read` gives it. */
  readonly text: string | ReadUncertain | undefined;
  /** A regular file (links followed): the descriptor's `fstat`; when it cannot be opened, the path's `stat` (no bytes then, so it names no release). */
  readonly file: boolean;
  /** The descriptor's identity (`fstat`); when it could not be opened, the path's `stat`'s (none when nothing is there). */
  readonly identity?: CliIdentity;
  /** At its own path: no link at or above it (`realpath`), the entry there (`lstat`, after the read) the descriptor's file. */
  readonly own: boolean;
}

/** `fs.open`, else the record pieced together from `fs`'s members (a fake's: no descriptor to share). */
export const openOf = (fs: HostFs): ((p: string) => ManifestFile) =>
  fs.open ??
  ((p) => {
    const identity = (fs.identity ?? cliIdentity)(p);
    return { text: fs.read(p), file: fs.isFile(p), own: fs.realpath(p) === p, ...(identity === undefined ? {} : { identity }) };
  });

/** One reading of the install (`oneReading`): each path asked about once, the manifests through one descriptor each. */
export interface HostReading extends HostFs {
  readonly open: (p: string) => ManifestFile;
  /**
   * A path this reading opened (a manifest) or `alsoAt` whose identity now is not what the reading
   * took (`HostFs.identity`): rewritten, replaced, made or removed while Finisher read; else
   * `undefined`. Called as the reading's last step.
   */
  readonly moved: (alsoAt?: { readonly path: string; readonly identity?: CliIdentity }) => string | undefined;
}

/**
 * `fs` as one reading: every answer kept per path, so no question about a path is asked twice and
 * every manifest is opened once; `read` is the opened record's text. A launch's recheck takes one
 * per resolution (`host.ts` `launchEvidence`).
 */
export function oneReading(fs: HostFs): HostReading {
  const once = <T>(f: (p: string) => T) => {
    const seen = new Map<string, T>();
    return (p: string): T => {
      if (!seen.has(p)) seen.set(p, f(p));
      return seen.get(p) as T;
    };
  };
  const opened = new Map<string, ManifestFile>();
  const raw = openOf(fs);
  const open = (p: string): ManifestFile => {
    let m = opened.get(p);
    if (m === undefined) opened.set(p, (m = raw(p)));
    return m;
  };
  const now = fs.identity ?? cliIdentity;
  const same = (a: CliIdentity | undefined, b: CliIdentity | undefined) => (a === undefined ? b === undefined : sameIdentity(a, b));
  return {
    isFile: once(fs.isFile),
    isDir: once(fs.isDir),
    read: (p) => open(p).text,
    realpath: once(fs.realpath),
    exists: once(fs.exists),
    open,
    identity: now,
    moved: (alsoAt) => {
      for (const [p, m] of opened) if (!same(m.identity, now(p))) return p;
      return alsoAt !== undefined && !same(alsoAt.identity, now(alsoAt.path)) ? alsoAt.path : undefined;
    },
  };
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

/** Far above any real manifest (a few hundred bytes); a larger file is not read (`uncertain`). */
export const MANIFEST_READ_CAP = 1 << 20;

/**
 * Read failures Codex's `std::fs::read` of the same path certainly shares: nothing there (a
 * dangling link too), a path through a file, a folder. Every other one is Finisher's alone as far
 * as it can tell (Codex review of 68bbd246b): a permission error (`EACCES`, `EPERM`) included,
 * since Codex reads the manifest under its session's sandbox (on Windows another token, with the
 * grant Finisher makes at launch), not as `finisherd`, and a Windows sharing violation passes.
 */
const CODEX_FAILS_TOO = new Set(["ENOENT", "ENOTDIR", "EISDIR"]);

const identityOf = (st: Stats): CliIdentity => ({ dev: st.dev, ino: st.ino, size: st.size, mtimeMs: st.mtimeMs, ctimeMs: st.ctimeMs });

/** The text of the open regular file `fd` (`st` its `fstat`), capped at `MANIFEST_READ_CAP`: a larger one `{ uncertain }`, invalid UTF-8 `undefined`. */
function readText(fd: number, st: Stats): string | ReadUncertain | undefined {
  const tooLarge = { uncertain: `larger than ${MANIFEST_READ_CAP} bytes` };
  if (st.size > MANIFEST_READ_CAP) return tooLarge;
  // One byte over the cap: a file grown since `fstat` is seen, never read whole.
  const buf = Buffer.alloc(MANIFEST_READ_CAP + 1);
  let n = 0;
  for (let k = -1; n < buf.length && k !== 0; n += k) k = readSync(fd, buf, n, buf.length - n, null);
  if (n > MANIFEST_READ_CAP) return tooLarge;
  try {
    return UTF8.decode(buf.subarray(0, n));
  } catch (e) {
    return e instanceof TypeError ? undefined : { uncertain: String(e) };
  }
}

/** Whether `p` names, with no link at or above it, the file `identity` (taken from a descriptor). */
function ownPath(p: string, identity: CliIdentity): boolean {
  try {
    return realpathSync.native(p) === p && sameIdentity(identity, identityOf(lstatSync(p)));
  } catch {
    return false;
  }
}

/**
 * The file at `p` as Codex reads it (`HostFs.open`), through one descriptor: opened non-blocking
 * (a FIFO never hangs `finisherd`), its kind and identity that descriptor's `fstat`, its text read
 * from it, capped at `MANIFEST_READ_CAP`. A folder's text is `undefined`, any other non-regular
 * file's, a larger one's or an unknown error's `{ uncertain }`, invalid UTF-8's `undefined`.
 */
function openManifest(p: string): ManifestFile {
  let fd: number;
  try {
    fd = openSync(p, constants.O_RDONLY | (constants.O_NONBLOCK ?? 0));
  } catch (e) {
    const code = (e as NodeJS.ErrnoException).code;
    // No descriptor, so no bytes and no release: the path's `stat` answers the kind and identity.
    const st = stat(p);
    return { text: code !== undefined && CODEX_FAILS_TOO.has(code) ? undefined : { uncertain: code ?? String(e) }, file: st?.isFile() === true, own: false, ...(st === undefined ? {} : { identity: identityOf(st) }) };
  }
  try {
    const st = fstatSync(fd);
    const identity = identityOf(st);
    const text = st.isDirectory() ? undefined : st.isFile() ? readText(fd, st) : { uncertain: "not a regular file" };
    return { text, file: st.isFile(), identity, own: ownPath(p, identity) };
  } catch (e) {
    return { text: { uncertain: (e as NodeJS.ErrnoException).code ?? String(e) }, file: false, own: false };
  } finally {
    closeSync(fd);
  }
}

export const NODE_HOST_FS: HostFs = {
  isFile: (p) => stat(p)?.isFile() === true,
  isDir: (p) => stat(p)?.isDirectory() === true,
  read: (p) => openManifest(p).text,
  open: openManifest,
  identity: (p) => cliIdentity(p),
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
  /** A WinGet manifest Finisher cannot tell Codex accepts (`wingetManifestVerdict`): which host Codex starts is not known. */
  readonly manifestUncertain?: string;
  /** Every manifest the resolver tests (`manifestCandidates`), in order, with what it made of it (`ManifestSeen`). */
  readonly manifests: readonly ManifestSeen[];
}

/**
 * A `codex-package.json` the resolver tests and its verdict: `absent` (no entry, `HostFs.exists`),
 * `accepted` (it gave the layout), `rejected` (an entry that gave none), `uncertain` (a WinGet
 * manifest Finisher cannot tell Codex accepts) or `untested` (an entry Codex never reaches: a
 * package root's, past an accepted WinGet manifest or beside no `bin` folder; still no package,
 * so `host.ts` refuses it beside a `codex` of none).
 */
export interface ManifestSeen {
  readonly at: string;
  readonly verdict: "absent" | "accepted" | "rejected" | "uncertain" | "untested";
}

const pathOf = (platform: NodeJS.Platform) => (platform === "win32" ? win32 : posix);

/**
 * The package of `bin` (`CodexPackageLayout::from_bin_dir`): `bin` a folder and its parent's
 * manifest a regular file, judged on that manifest's one opening (`HostFs.open`). `binMissing`:
 * Codex never tested the manifest (`bin` no folder).
 */
function fromBin(bin: string, platform: NodeJS.Platform, fs: HostFs): { readonly layout?: CodexLayout; readonly binMissing?: true } {
  const p = pathOf(platform);
  if (!fs.isDir(bin)) return { binMissing: true };
  const pkg = p.dirname(bin);
  if (!openOf(fs)(p.join(pkg, MANIFEST)).file) return {};
  const res = p.join(pkg, RESOURCES);
  return { layout: { packageDir: pkg, binDir: bin, ...(fs.isDir(res) ? { resourcesDir: res } : {}) } };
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

/** Nesting serde_json certainly parses (its limit is 127 levels): far below that limit. */
const CERTAIN_DEPTH = 64;

/** An integer token, the only number text Finisher reads as serde_json's `as_i64` does. */
const INTEGER = /^-?(?:0|[1-9]\d*)$/;

/**
 * Whether the valid JSON `text` holds anything `JSON.parse` and the `codex` binary's serde_json
 * (1.0.149 with `arbitrary_precision`) may read apart: a duplicate key in any object (JSON.parse
 * sees the last value only, serde_json parses each), a key starting with `$serde_json` (serde_json's
 * private number and raw-value tokens: `{"$serde_json::private::Number":"1"}` is a number to it), a
 * lone surrogate escape in a string or key, or nesting deeper than `CERTAIN_DEPTH`. Keys compare
 * decoded (`"\u0061"` is `"a"`), as both parsers compare them. A plain scan: `text` already parsed,
 * so a string after `{` or an object's `,` is a key and every other string a value.
 */
function ambiguous(text: string): boolean {
  // Each open container: an object's keys so far, `undefined` for an array.
  const open: (Set<string> | undefined)[] = [];
  let atKey = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === '"') {
      let j = i + 1;
      while (text[j] !== '"') j += text[j] === "\\" ? 2 : 1;
      const s = JSON.parse(text.slice(i, j + 1)) as string;
      if (!s.isWellFormed()) return true;
      const keys = open.at(-1);
      if (atKey && keys !== undefined) {
        if (s.startsWith("$serde_json") || keys.has(s)) return true;
        keys.add(s);
      }
      atKey = false;
      i = j;
    } else if (c === "{" || c === "[") {
      open.push(c === "{" ? new Set() : undefined);
      if (open.length > CERTAIN_DEPTH) return true;
      atKey = c === "{";
    } else if (c === "}" || c === "]") {
      open.pop();
      atKey = false;
    } else if (c === ",") {
      atKey = open.at(-1) !== undefined;
    }
  }
  return false;
}

/**
 * What Codex certainly makes of a WinGet manifest (`text`, as `HostFs.read` gives it) beside a binary named `entrypoint`: `metadata["layoutVersion"] == 1` and its `entrypoint`
 * naming the binary, read with `serde_json::from_slice::<serde_json::Value>` (Codex reviews of
 * be8ea51ba and 88067b937). Finisher does not chase serde_json's every reading; it answers only
 * where it is sure:
 * - `accepted`: plain JSON Finisher fully understands, an object whose `layoutVersion` is the
 *   integer token `1` and whose `entrypoint` is `entrypoint`;
 * - `rejected`: Codex rejects it too: absent (a dangling link), a folder, invalid UTF-8, invalid JSON (a byte order mark
 *   included), not an object, no such `entrypoint`, a `layoutVersion` absent, not a number or
 *   another integer token (`as_i64` parses the text: `2`, `-1`, `10000000000000000000`);
 * - `uncertain`: where the two parsers may disagree (`ambiguous`), a `layoutVersion` token that is
 *   no integer (`1.0`, `1e0`: serde_json keeps the text), or no token to read (`JSON.parse`'s
 *   reviver `context.source`, Node 21+), or a file Finisher could not read whole where Codex may
 *   (`ReadUncertain`: larger than `MANIFEST_READ_CAP`, not a regular file, a permission or I/O
 *   error; Codex review of 68bbd246b). `host.ts` refuses it: never the package-less path.
 */
export function wingetManifestVerdict(text: string | ReadUncertain | undefined, entrypoint: string): "accepted" | "rejected" | "uncertain" {
  if (text === undefined) return "rejected";
  if (typeof text !== "string") return "uncertain";
  const tokens = new WeakMap<object, Map<string, string>>();
  const reviver = function (this: object, key: string, v: unknown, context?: { readonly source?: string }): unknown {
    if (typeof v === "number" && typeof context?.source === "string") tokens.set(this, (tokens.get(this) ?? new Map<string, string>()).set(key, context.source));
    return v;
  };
  let value: unknown;
  try {
    value = JSON.parse(text, reviver as (this: unknown, key: string, v: unknown) => unknown);
  } catch (e) {
    // A grammar error is one in serde_json too; anything else (the stack) is not known.
    return e instanceof SyntaxError ? "rejected" : "uncertain";
  }
  if (ambiguous(text)) return "uncertain";
  if (typeof value !== "object" || value === null || Array.isArray(value)) return "rejected";
  const meta = value as { readonly layoutVersion?: unknown; readonly entrypoint?: unknown };
  if (!Object.hasOwn(meta, "entrypoint") || meta.entrypoint !== entrypoint) return "rejected";
  if (!Object.hasOwn(meta, "layoutVersion") || typeof meta.layoutVersion !== "number") return "rejected";
  const token = tokens.get(meta)?.get("layoutVersion");
  if (token === undefined || !INTEGER.test(token)) return "uncertain";
  return token === "1" ? "accepted" : "rejected";
}

/**
 * `CodexPackageLayout::from_exe` for the canonical binary `exe` (module docs, 1), with the WinGet
 * manifest Finisher cannot tell Codex accepts (`uncertain`, `wingetManifestVerdict`), if any.
 */
export function codexLayoutVerdict(given: string, platform: NodeJS.Platform, fs: HostFs = NODE_HOST_FS): { readonly layout?: CodexLayout; readonly uncertain?: string; readonly manifests: readonly ManifestSeen[] } {
  const p = pathOf(platform);
  // Codex's `canonical_exe` (`canonicalOf`): the entrypoint is compared with the on-disk name.
  const exe = canonicalOf(given, fs);
  if (exe === undefined) return { manifests: [] };
  const dir = p.dirname(exe);
  const name = p.basename(dir);
  const root = name === "bin" || name === RESOURCES ? p.dirname(dir) : bundleParent(dir, platform);
  const rootManifest = root === undefined ? undefined : p.join(root, MANIFEST);
  // Each manifest opened once (`HostFs.open`): its verdict is judged on that descriptor's bytes.
  const seen = (at: string, verdict: Exclude<ManifestSeen["verdict"], "absent">): ManifestSeen => ({ at, verdict: (verdict === "rejected" || verdict === "untested") && !fs.exists(at) ? "absent" : verdict });
  let uncertain: string | undefined;
  const manifests: ManifestSeen[] = [];
  if (platform === "win32") {
    const manifest = p.join(dir, MANIFEST);
    const verdict = wingetManifestVerdict(openOf(fs)(manifest).text, p.basename(exe));
    manifests.push(seen(manifest, verdict));
    if (verdict === "accepted") {
      const res = p.join(dir, RESOURCES);
      if (rootManifest !== undefined) manifests.push(seen(rootManifest, "untested"));
      return { layout: { packageDir: dir, binDir: dir, ...(fs.isDir(res) ? { resourcesDir: res } : {}) }, manifests };
    }
    if (verdict === "uncertain") uncertain = manifest;
  }
  const found = root === undefined ? {} : fromBin(name === "bin" ? dir : p.join(root, "bin"), platform, fs);
  const layout = found.layout;
  // No `bin` folder: Codex never tests the root manifest; one there is untested (still no package).
  if (rootManifest !== undefined) manifests.push(seen(rootManifest, found.binMissing === true ? "untested" : layout === undefined ? "rejected" : "accepted"));
  return { ...(layout === undefined ? {} : { layout }), ...(uncertain === undefined ? {} : { uncertain }), manifests };
}

/**
 * The binary `exe` as Codex's `canonical_absolute_path` (`std::fs::canonicalize`) names it: the
 * OS's own realpath (`HostFs.realpath`, `realpathSync.native`), so every component is spelled as
 * on disk, never as configured (Codex review of d13a71c26: Windows' `GetFinalPathNameByHandleW`,
 * which both call, gives `Codex-….exe` for a setting spelled `codex-….exe`, and Codex compares
 * the WinGet manifest's `entrypoint` with that name byte for byte). Unresolvable: `undefined`, as
 * Codex's `canonical_absolute_path` gives `None`: no package, no manifest tested, no standalone
 * install, only the host beside the binary as given (Opus re-check of e51cff141: never the given
 * spelling, which could accept a layout Codex never sees).
 */
const canonicalOf = (exe: string, fs: HostFs): string | undefined => fs.realpath(exe);

/** `CodexPackageLayout::from_exe` for the canonical binary `exe` (module docs, 1). */
export const codexLayout = (exe: string, platform: NodeJS.Platform, fs: HostFs = NODE_HOST_FS): CodexLayout | undefined => codexLayoutVerdict(exe, platform, fs).layout;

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
  // Codex's last answer, used whatever it is: beside the binary.
  const last = p.join(p.dirname(exe), name);
  const canonical = canonicalOf(exe, fs);
  // Not canonical: Codex sees no package and no standalone install and goes straight to `last`.
  if (canonical === undefined) return { path: last, found: fs.isFile(last), manifests: [] };
  const { layout, uncertain, manifests } = codexLayoutVerdict(exe, platform, fs);
  const more = { ...(uncertain === undefined ? {} : { manifestUncertain: uncertain }), manifests };
  const home = codexHome === undefined || codexHome === "" ? undefined : fs.realpath(codexHome);
  // Both canonical, as Codex compares them (`standalone_install_method`), on-disk spelling included.
  const releaseDir = layout?.packageDir ?? p.dirname(canonical);
  const standalone = home !== undefined && under(releaseDir, p.join(home, "packages", "standalone", "releases"), platform);
  const standaloneRes = standalone && fs.isDir(p.join(releaseDir, RESOURCES)) ? p.join(releaseDir, RESOURCES) : undefined;
  const at = (path: string): ResolvedHost => ({ path, found: true, ...(layout === undefined ? {} : { layout }), ...more });
  for (const res of [layout?.resourcesDir, standaloneRes]) {
    if (res !== undefined && fs.isFile(p.join(res, name))) return at(p.join(res, name));
  }
  const dir = layout?.binDir ?? (standalone ? releaseDir : (fs.realpath(p.dirname(exe)) ?? undefined));
  if (dir !== undefined && fs.isFile(p.join(dir, name))) return at(p.join(dir, name));
  return { path: last, found: fs.isFile(last), ...(layout === undefined ? {} : { layout }), ...more };
}
