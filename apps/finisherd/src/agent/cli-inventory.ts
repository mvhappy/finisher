// The `cliHome` guard's identity inventory (spec §7.4 point 3a; reviews 7D codex-o S1, codexo-2
// G1/S4/N1, opus-r3 S5): the inodes of the credential files a hardlink alias could share, and
// the bounded search scan that looks for such an alias. fin-node-free, like `cli-paths.ts`.
//
// - **Which files** (`CliHomeRule.credentials`, `.credentialDirs`): secrets only. The fixed-name
//   ones are `stat`ed; only folders whose secret names cannot be known are listed (HOME's
//   `.claude.json*`, the Anthropic `credentials/`, the federation cache, the secure-storage folder;
//   while unconfined `<server-data>/auth/`). A file counts when it is regular and `nlink > 1`: a
//   file with one link has no alias. A secret that is a symlink (or a link in a listed folder)
//   also records its file target (`targets`, review 7D codexo-3 B1), whatever its link count.
// - **Incomplete**: a listed folder that exists but cannot be read, a walk past `SCAN_BUDGET`, or a
//   `stat` failing other than "not there" (`EACCES`) leaves the inventory incomplete for that
//   folder's device (`*` when the device is unknown either). Then any `nlink > 1` regular file on
//   that device is refused (`incomplete`, with its own deny message): fail closed, but a hardlinked
//   `node_modules` on another device stays readable, and the case needs an unreadable credential
//   folder of the user's own.
// - **Cached** per rule and file system, and checked before each use by re-`stat`ing what it was
//   built from (each listed folder's identity and mtime, each counted file's identity and link
//   count; a missing one as missing) and by **re-listing each listed folder and comparing its
//   names** (PC run at f5d0799d: NTFS does not reliably bump a folder's mtime): a new file or link
//   there rebuilds it. A link made between that
//   check and the CLI's open is the race of spec §8.6.4 trade-off 8.
// - **Scan**: a search runs it only when the path check allows the search (review 7D opus-r3 S4),
//   and only while some identity is protected or the inventory is incomplete.
import type { CliHomeRule, ScanDir } from "./cli-home-rule.ts";
import type { PathEnv } from "./cli-paths.ts";

/** The most entries an inventory walk or a search scan reads before failing closed (review 7D codexo-2 N1). */
export const SCAN_BUDGET = 50_000;

/** A file's identity (`PathEnv.fileId`). */
export interface FileId {
  readonly key: string;
  readonly dev: string;
  readonly nlink: number;
  readonly isFile: boolean;
  /** Identity, link count and mtime: what changes when the file or folder does. */
  readonly stamp: string;
}

export interface Inventory {
  /** The protected identities (`dev:ino`). */
  readonly ids: ReadonlySet<string>;
  /**
   * Where a secret reached through a symlink really is (review 7D codexo-3 B1): the regular-file
   * target of a fixed-name secret or of a link in a listed folder, whatever its link count. It is
   * refused by path, before any exception (a credential linked into `skills/`).
   */
  readonly targets: ReadonlySet<string>;
  /** The devices of folders that could not be read in full (`*`: one whose device is unknown too). */
  readonly unknown: ReadonlySet<string>;
}

/** Why an identity check refuses, or false. */
export type AliasVerdict = false | "aliased" | "incomplete" | "unscannable";

/** `fileId`, with a failure other than "not there" as `"error"` (review 7D opus-r3 nit: `EACCES`). */
export function idOf(env: PathEnv, p: string): FileId | null | "error" {
  try {
    return env.fileId(p);
  } catch {
    return "error";
  }
}

interface Entry {
  readonly inv: Inventory;
  /** Each path the inventory read and what it saw (`stamp`, or `-` for nothing there). */
  readonly seen: ReadonlyMap<string, string>;
  /**
   * Each folder it listed, with its prefix and the names it saw (PC run at f5d0799d: NTFS does not
   * reliably bump a folder's mtime on a new entry, so a folder's stamp is not trusted alone).
   */
  readonly listed: ReadonlyMap<string, { readonly prefix: string | undefined; readonly names: string | null }>;
  /** False where a walk ran past the budget: rebuilt every time (still fail-closed: incomplete). */
  readonly cacheable: boolean;
}

const cache = new WeakMap<PathEnv, WeakMap<CliHomeRule, Entry>>();

const stampOf = (env: PathEnv, p: string): string => {
  const id = idOf(env, p);
  return id === null ? "-" : id === "error" ? "!" : id.stamp;
};

/** A symlink's regular-file target (`realpath`), or undefined: not a link, dangling, or not a file. */
function linkTarget(env: PathEnv, p: string, id: FileId | null | "error"): string | undefined {
  if (id === null || id === "error" || !id.isFile) return undefined;
  try {
    return env.lstat(p).isSymbolicLink() ? env.realpath(p) : undefined;
  } catch {
    return undefined;
  }
}

function build(rule: CliHomeRule, env: PathEnv): Entry {
  const ids = new Set<string>();
  const targets = new Set<string>();
  const unknown = new Set<string>();
  const seen = new Map<string, string>();
  const listed = new Map<string, { prefix: string | undefined; names: string | null }>();
  let cacheable = true;
  const count = (p: string) => {
    const id = idOf(env, p);
    if (id === "error") {
      unknown.add("*");
      seen.set(p, "!");
      return;
    }
    seen.set(p, id === null ? "-" : id.stamp);
    if (id !== null && id.isFile && id.nlink > 1) ids.add(id.key);
    const t = linkTarget(env, p, id);
    if (t !== undefined) targets.add(t);
  };
  for (const f of rule.credentials) count(f);
  const budget = { n: SCAN_BUDGET };
  const walk = (dir: string, depth: number, prefix: string | undefined): void => {
    const self = idOf(env, dir);
    seen.set(dir, self === null ? "-" : self === "error" ? "!" : self.stamp);
    if (self === null || (self !== "error" && self.isFile)) return;
    if (self === "error") {
      unknown.add("*");
      return;
    }
    const entries = env.readdir(dir);
    if (entries === null) {
      unknown.add(self.dev);
      // Unreadable now: a later check that can list it rebuilds.
      listed.set(dir, { prefix, names: null });
      return;
    }
    const names: string[] = [];
    for (const e of entries) {
      if (budget.n-- <= 0) {
        unknown.add(self.dev);
        cacheable = false;
        return;
      }
      if (prefix !== undefined && !e.name.startsWith(prefix)) continue;
      names.push(e.name);
      const child = env.path.join(dir, e.name);
      // A link is never followed as a folder; a link to a file is a secret by its target (B1).
      if (e.isSymbolicLink) count(child);
      else if (e.isDir) {
        if (depth > 1) walk(child, depth - 1, undefined);
      } else count(child);
    }
    listed.set(dir, { prefix, names: names.sort().join("\0") });
  };
  const dirs: readonly ScanDir[] = [...rule.credentialDirs, ...(rule.protected?.dirs ?? [])];
  for (const d of dirs) walk(d.dir, d.depth, d.prefix);
  return { inv: { ids, targets, unknown }, seen, listed, cacheable };
}

/** A listed folder's names now (its prefix applied), as `build` records them; null where it cannot be listed. */
function namesOf(env: PathEnv, dir: string, prefix: string | undefined): string | null {
  const entries = env.readdir(dir);
  if (entries === null) return null;
  const names: string[] = [];
  let n = SCAN_BUDGET;
  for (const e of entries) {
    if (n-- <= 0) return null;
    if (prefix === undefined || e.name.startsWith(prefix)) names.push(e.name);
  }
  return names.sort().join("\0");
}

/**
 * The rule's inventory on `env`: cached, rebuilt when anything it was built from changed — a file's
 * or folder's identity, link count or stamp, or a listed folder's names (re-listed on every check:
 * the folders are few and small, and a folder's mtime alone is not trusted).
 */
export function inventory(rule: CliHomeRule, env: PathEnv): Inventory {
  let byRule = cache.get(env);
  if (byRule === undefined) cache.set(env, (byRule = new WeakMap()));
  const hit = byRule.get(rule);
  if (hit !== undefined && hit.cacheable && [...hit.seen].every(([p, s]) => s !== "!" && stampOf(env, p) === s) && [...hit.listed].every(([d, l]) => namesOf(env, d, l.prefix) === l.names)) return hit.inv;
  const fresh = build(rule, env);
  byRule.set(rule, fresh);
  return fresh.inv;
}

/** Whether the inventory protects anything at all (else no target needs a `stat`). */
export const guards = (inv: Inventory): boolean => inv.ids.size !== 0 || inv.unknown.size !== 0;

/** Why a file with this identity is refused: it shares a protected inode, or may (the inventory incomplete on its device). */
function judgeId(inv: Inventory, id: FileId | null | "error"): AliasVerdict {
  if (id === null) return false;
  if (id === "error") return "incomplete";
  if (!id.isFile || id.nlink < 2) return false;
  if (inv.ids.has(id.key)) return "aliased";
  return inv.unknown.has("*") || inv.unknown.has(id.dev) ? "incomplete" : false;
}

/** A target that is a hardlink alias of a protected file (or may be one). */
export function aliasOf(inv: Inventory, env: PathEnv, p: string): AliasVerdict {
  return guards(inv) ? judgeId(inv, idOf(env, p)) : false;
}

/**
 * A bounded walk of a search's `root` (links not followed, as `rg --hidden` walks): the first
 * alias it finds, or `unscannable` for a folder it cannot read or a walk past the budget (fail
 * closed, review 7D codexo-2 S4).
 */
export function scanForAlias(root: string, inv: Inventory, env: PathEnv, budget: { n: number } = { n: SCAN_BUDGET }): AliasVerdict {
  const entries = env.readdir(root);
  if (entries === null) {
    const id = idOf(env, root);
    // A regular file: judged by identity. A folder (or an unknowable kind) it cannot list: refused.
    return id !== null && id !== "error" && id.isFile ? judgeId(inv, id) : "unscannable";
  }
  for (const e of entries) {
    if (budget.n-- <= 0) return "unscannable";
    if (e.isSymbolicLink) continue;
    const child = env.path.join(root, e.name);
    const v = e.isDir ? scanForAlias(child, inv, env, budget) : judgeId(inv, idOf(env, child));
    if (v !== false) return v;
  }
  return false;
}
