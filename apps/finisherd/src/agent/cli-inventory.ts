// The `cliHome` guard's identity inventory (spec §7.4 point 3a; reviews 7D codex-o S1, codexo-2
// G1/S4/N1, opus-r3 S5): the inodes of the credential files a hardlink alias could share, and
// the bounded search scan that looks for such an alias. fin-node-free, like `cli-paths.ts`.
//
// - **Which files** (`CliHomeRule.credentials`, `.credentialDirs`): secrets only. The fixed-name
//   ones are `stat`ed; only folders whose secret names cannot be known are listed (HOME's
//   `.claude.json*`, the Anthropic `credentials/`, the federation cache, the secure-storage folder;
//   while unconfined `<server-data>/auth/`). A file counts when it is regular and `nlink > 1`: a
//   file with one link has no alias. A secret reached through a link (the file, or a folder on its
//   way, a listed folder or a linked child folder) also records where it really is (`targets`,
//   reviews 7D codexo-3 B1, codexo-4 B1), whatever its link count.
// - **Incomplete**: a listed folder that exists but cannot be read, a walk past `SCAN_BUDGET`, or a
//   `stat` failing other than "not there" (`EACCES`) leaves the inventory incomplete for that
//   folder's device (`*` when the device is unknown either). Then any `nlink > 1` regular file on
//   that device is refused (`incomplete`, with its own deny message): fail closed, but a hardlinked
//   `node_modules` on another device stays readable, and the case needs an unreadable credential
//   folder of the user's own.
// - **Recomputed on every check** (reviews 7D codexo-4 B1/S1, the PC run at f5d0799d): no cache
//   that could go stale (NTFS does not reliably bump a folder's mtime; a same-inode move or a
//   repointed link left old targets). Each secret path and listed folder is resolved through every
//   link, file or directory, and where it lands elsewhere that place is a target. A link made
//   between this check and the CLI's open is the race of spec §8.6.4 trade-off 8.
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
   * Where a secret reached through a link really is (reviews 7D codexo-3 B1, codexo-4 B1): the file
   * (any link count), or a whole-folder secret's real subtree. Refused by path, before any
   * exception (a credential, or the credential folder, linked into `skills/`).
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

/** `p` resolved through every link on the way (`realpath`), or undefined where it cannot be. */
function resolved(env: PathEnv, p: string): string | undefined {
  try {
    return env.realpath(p);
  } catch {
    return undefined;
  }
}

/** Whether a listed folder entry passes its prefixes (none: every entry). */
const named = (name: string, prefixes: readonly string[] | undefined) => prefixes === undefined || prefixes.some((x) => name.startsWith(x));

/**
 * The inventory, **recomputed on every check** (reviews 7D codexo-4 B1/S1 and the PC run at
 * f5d0799d: a cache trusted folder stamps NTFS does not bump, and kept targets that a same-inode
 * move or a repointed link had made stale). The folders are few and small; nothing is kept between
 * decisions. Each secret path and listed folder is resolved through every link on the way, file or
 * directory (`realpath`): where it lands elsewhere, that place is a target — the file, or for a
 * whole-folder secret (no name prefix) the folder's subtree.
 */
function build(rule: CliHomeRule, env: PathEnv): Inventory {
  const ids = new Set<string>();
  const targets = new Set<string>();
  const unknown = new Set<string>();
  const count = (p: string) => {
    const id = idOf(env, p);
    if (id === "error") {
      unknown.add("*");
      return;
    }
    if (id === null || !id.isFile) return;
    if (id.nlink > 1) ids.add(id.key);
    // Reached through a link anywhere on its path (the file or a folder above it): its real place.
    const real = resolved(env, p);
    if (real === undefined) unknown.add(id.dev);
    else if (real !== p) targets.add(real);
  };
  for (const f of rule.credentials) count(f);
  const budget = { n: SCAN_BUDGET };
  const visited = new Set<string>();
  const walk = (dir: string, depth: number, prefixes: readonly string[] | undefined): void => {
    const self = idOf(env, dir);
    if (self === null || (self !== "error" && self.isFile)) return;
    if (self === "error") {
      unknown.add("*");
      return;
    }
    const real = resolved(env, dir);
    if (real === undefined) {
      unknown.add(self.dev);
      return;
    }
    // A link cycle, or a folder met twice: once is enough.
    if (visited.has(real)) return;
    visited.add(real);
    // A whole-folder secret reached through a link: its real subtree is the secret's.
    if (prefixes === undefined && real !== dir) targets.add(real);
    const entries = env.readdir(dir);
    if (entries === null) {
      unknown.add(self.dev);
      return;
    }
    for (const e of entries) {
      if (budget.n-- <= 0) {
        unknown.add(self.dev);
        return;
      }
      if (!named(e.name, prefixes)) continue;
      const child = env.path.join(dir, e.name);
      if (e.isSymbolicLink) {
        // Its kind is its target's: a folder is walked (bounded, cycle-free), a file counted.
        const id = idOf(env, child);
        if (id === "error") unknown.add("*");
        else if (id !== null && !id.isFile) {
          if (depth > 1) walk(child, depth - 1, undefined);
        } else count(child);
      } else if (e.isDir) {
        if (depth > 1) walk(child, depth - 1, undefined);
      } else count(child);
    }
  };
  const dirs: readonly ScanDir[] = [...rule.credentialDirs, ...(rule.protected?.dirs ?? [])];
  for (const d of dirs) walk(d.dir, d.depth, d.prefixes);
  return { ids, targets, unknown };
}

/** The rule's inventory on `env`, built afresh (`build`): no decision uses another's. */
export function inventory(rule: CliHomeRule, env: PathEnv): Inventory {
  return build(rule, env);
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
