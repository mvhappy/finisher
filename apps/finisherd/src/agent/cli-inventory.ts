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
// - **Incomplete** (review 7D codexo-5; spec §7.4 point 3d): a listed folder or secret that could
//   not be read, resolved or listed in full (unreadable, a link loop, a folder past its own
//   `SCAN_BUDGET`, a `stat` failing other than "not there"). What it missed could be a hardlink, a
//   link to any file or a folder of secrets, so the check then **fails closed for every in-scope
//   decision** (`cli-paths.ts`, verdict `incomplete`, with its own deny message): any target or
//   search, single-link or not. Each listed folder has its own budget and its own walk, so neither
//   a large folder nor a prefix-only walk can stand in for or starve another.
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
  /**
   * Why it may have missed a secret, if it may (review 7D codexo-5, spec §7.4 point 3d): a listed
   * folder or secret that could not be read, resolved or listed in full. Non-empty fails every
   * in-scope decision closed (`cli-paths.ts`): what it missed could be a hardlink, a link to any
   * file, or a folder of secrets.
   */
  readonly incomplete: readonly string[];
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
 * f5d0799d): nothing is kept between decisions. Each secret path and listed folder is resolved
 * through every link on the way (`realpath`); where it lands elsewhere that place is a target —
 * the file, or a whole-folder secret's real subtree. **Each listed folder is its own walk**
 * (review 7D codexo-5 B1/B2): its own entry budget, so one large folder cannot starve another, and
 * its own record of what it walked, so a prefix-only walk never stands in for a whole one. A
 * whole-folder secret is walked to every depth (S1: no silent depth limit), following linked
 * child folders, each real folder once per walk. Whatever it could not read, resolve or list in
 * full makes it `incomplete`.
 */
function build(rule: CliHomeRule, env: PathEnv): Inventory {
  const ids = new Set<string>();
  const targets = new Set<string>();
  const incomplete: string[] = [];
  const count = (p: string) => {
    const id = idOf(env, p);
    if (id === "error") {
      incomplete.push(`${p}: its identity cannot be read`);
      return;
    }
    if (id === null || !id.isFile) return;
    if (id.nlink > 1) ids.add(id.key);
    // Reached through a link anywhere on its path (the file or a folder above it): its real place.
    const real = resolved(env, p);
    if (real === undefined) incomplete.push(`${p}: it cannot be resolved`);
    else if (real !== p) targets.add(real);
  };
  for (const f of rule.credentials) count(f);
  /** One listed folder: `prefixes` filter its top only; what passes is a secret, a folder whole. */
  const walkRoot = (root: string, prefixes: readonly string[] | undefined): void => {
    const budget = { n: SCAN_BUDGET };
    const walked = new Set<string>();
    const walk = (dir: string, top: boolean): void => {
      const self = idOf(env, dir);
      if (self === null || (self !== "error" && self.isFile)) return;
      if (self === "error") {
        incomplete.push(`${dir}: it cannot be read`);
        return;
      }
      const real = resolved(env, dir);
      if (real === undefined) {
        incomplete.push(`${dir}: it cannot be resolved`);
        return;
      }
      const whole = !top || prefixes === undefined;
      // A whole folder of secrets reached through a link: its real subtree is the secret's (before
      // any de-duplication, review 7D codexo-5 B2).
      if (whole && real !== dir) targets.add(real);
      // This walk has been here, with the same or wider coverage (a link cycle, a folder met twice).
      const key = `${whole ? "*" : "prefix"}:${real}`;
      if (walked.has(key) || (!whole && walked.has(`*:${real}`))) return;
      walked.add(key);
      const entries = env.readdir(dir);
      if (entries === null) {
        incomplete.push(`${dir}: it cannot be listed`);
        return;
      }
      for (const e of entries) {
        if (budget.n-- <= 0) {
          incomplete.push(`${root}: more than ${SCAN_BUDGET} entries`);
          return;
        }
        if (!whole && !named(e.name, prefixes)) continue;
        const child = env.path.join(dir, e.name);
        // A link's kind is its target's (a Windows junction included): a folder is walked whole.
        const isDir = e.isSymbolicLink ? (() => {
          const id = idOf(env, child);
          if (id === "error") {
            incomplete.push(`${child}: it cannot be read`);
            return undefined;
          }
          return id !== null && !id.isFile;
        })() : e.isDir;
        if (isDir === undefined) continue;
        if (isDir) walk(child, false);
        else count(child);
      }
    };
    walk(root, true);
  };
  const dirs: readonly ScanDir[] = [...rule.credentialDirs, ...(rule.protected?.dirs ?? [])];
  for (const d of dirs) walkRoot(d.dir, d.prefixes);
  return { ids, targets, incomplete };
}

/** The rule's inventory on `env`, built afresh (`build`): no decision uses another's. */
export function inventory(rule: CliHomeRule, env: PathEnv): Inventory {
  return build(rule, env);
}

/** Whether the inventory protects any identity (else no target needs a `stat`, no search a scan). */
export const guards = (inv: Inventory): boolean => inv.ids.size !== 0;

/** Why a file with this identity is refused: it shares a protected inode (or cannot be identified). */
function judgeId(inv: Inventory, id: FileId | null | "error"): AliasVerdict {
  if (id === null) return false;
  if (id === "error") return "incomplete";
  if (!id.isFile || id.nlink < 2) return false;
  return inv.ids.has(id.key) ? "aliased" : false;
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
