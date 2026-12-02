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
import type { CliHomeRule, NestedScan, ScanDir } from "./cli-home-rule.ts";
import type { PathEnv } from "./cli-paths.ts";
import { byName, credentialComponent, GIT_DIR } from "./cli-secrets.ts";
import { ownId, protectedFolders } from "./cli-identity.ts";
import { foldFor, oneCheck, perProcess, traversal } from "./cli-kernel.ts";

/** The most entries an inventory walk or a search scan reads before failing closed (review 7D codexo-2 N1). */
export const SCAN_BUDGET = 50_000;

/** The entry budget of a walk or scan on `env`: its `scanBudget`, else `SCAN_BUDGET`. */
const budgetOf = (env: PathEnv): number => env.scanBudget ?? SCAN_BUDGET;

/** A file's identity (`PathEnv.fileId`). */
export interface FileId {
  readonly key: string;
  readonly dev: string;
  readonly nlink: number;
  readonly isFile: boolean;
  /**
   * A folder. Absent (an injected `PathEnv`) means "not a file is a folder", the old reading. The
   * host's sets it, so a socket, FIFO or device (e.g. a Codex daemon's `*.sock` link) is neither.
   */
  readonly isDir?: boolean;
  /** Identity, link count and mtime: what changes when the file or folder does. */
  readonly stamp: string;
}

export interface Inventory {
  /** The protected identities (`dev:ino`): every file it walked, whatever its link count (owner, 2026-11-16). */
  readonly ids: ReadonlySet<string>;
  /** Those with more than one link: only they can have another entry a search would meet. */
  readonly linked: ReadonlySet<string>;
  /** The protected folders by identity, each to its own path (`cli-identity.ts` `protectedFolders`). */
  readonly folders: ReadonlyMap<string, string>;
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
  /**
   * Every folder it walked, at its real place: `whole` for a folder of secrets walked to every
   * depth, else a top-level listing (review 7D codexo-12 C: none may lie in an agent-writable root,
   * which `sandbox.ts` checks when a session opens).
   */
  readonly walked: readonly { readonly dir: string; readonly real: string; readonly whole: boolean }[];
  /**
   * Every potential source it considered, found or not (review 7D codexo-13): a credential file, a
   * folder it walks or lists (git discovery's listings included), each with every place its walk
   * passes (`traversal`; a missing target's prospective place included). `whole` when what lies
   * below it counts too. The overlap rule (`cli-overlap.ts`) holds for every one, at every check.
   */
  readonly sources: readonly { readonly path: string; readonly passes: readonly string[]; readonly whole: boolean }[];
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

/** Neither a regular file nor a folder (a socket, FIFO or device): no credential, nothing to list. */
const isOther = (id: FileId): boolean => !id.isFile && id.isDir === false;

/** `p` resolved through every link on the way (`realpath`), or undefined where it cannot be. */
function resolved(env: PathEnv, p: string): string | undefined {
  try {
    return env.realpath(p);
  } catch {
    return undefined;
  }
}

/** How the platform's file system compares names (review 7D codexo-6 S1): case and NFC on macOS, case on Windows. */
export const foldOf = foldFor;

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
  // Every walked file's identity, kept as a list: the set is built only when a decision asks (an
  // incomplete inventory refuses every in-scope decision before any identity is looked up).
  const idList: string[] = [];
  const linked = new Set<string>();
  // The folders the walk met (a home's top-level folders, every walked one), by identity.
  const folderIds = new Map<string, string>();
  const targets = new Set<string>();
  const incomplete: string[] = [];
  const walkedAt: { dir: string; real: string; whole: boolean }[] = [];
  const sources: { path: string; passes: string[]; whole: boolean }[] = [];
  /**
   * Records `p` as a potential source and answers whether its kernel walk (every link hop, `..` as
   * the platform applies it) passes a per-process path (`/proc`, `/dev/fd`, `/dev/std*`) or cannot
   * be walked (review 7D codexo-11): such a source resolves in the CLI's process, not here, so it is
   * never resolved in finisherd and trusted.
   */
  // On every platform the walk is `traversal` (each component's `lstat`, each link's `readlink`,
  // Windows' textual target semantics on win32), so a link hop is seen there too, besides the final
  // `realpath` that records a source's real place (Windows PC run at db5d6921: win32 used to rely
  // on `realpath` alone). Per-process paths exist only off Windows.
  // `link`: a listing showed `p` as a link, so its walk reads the link text without an `lstat` first.
  /**
   * A link to a socket, FIFO or device at a stable place (a Codex daemon's `*.sock` links into
   * /tmp): no credential and nothing to list, so the walk passes it by. A walk that passes a
   * per-process path (`/proc`, `/dev/fd`, `/dev/std*`) or can't be walked is never passed by: it
   * resolves in the CLI's process, not here (review 7D codexo-12).
   */
  const passBy = (child: string, id: FileId | null): boolean => {
    if (id === null || !isOther(id)) return false;
    const walk = traversal(child, env, true);
    return walk !== null && !walk.some((x) => perProcess(x, env));
  };
  const checked = (p: string, whole: boolean, link = false): boolean => {
    const walk = traversal(p, env, link);
    sources.push({ path: p, passes: walk ?? [p], whole });
    return walk === null || walk.some((x) => perProcess(x, env));
  };
  // `known`: the real path when the caller has it (a plain entry of a resolved folder): no `realpath`.
  // `pre`: a link entry's identity, just read by its listing to learn its kind (no second `stat`);
  // a listing elsewhere in the check reads it afresh (review 7D codexo-2 R1).
  const count = (p: string, known?: string, pre?: FileId | null) => {
    // A source through a per-process path: what it names is the CLI process's, unknown here.
    if (known === undefined && checked(p, false, pre !== undefined)) {
      incomplete.push(`${p}: it resolves through a per-process path`);
      return;
    }
    const id = pre === undefined ? idOf(env, p) : pre;
    if (id === "error") {
      incomplete.push(`${p}: its identity cannot be read`);
      return;
    }
    if (id === null || !id.isFile) return;
    // Every walked file, whatever its link count (owner, 2026-11-16): a firmlink, a bind mount or
    // `/.vol` names a file with one link as well as a hard link does.
    idList.push(id.key);
    if (id.nlink > 1) linked.add(id.key);
    // Reached through a link anywhere on its path (the file or a folder above it): its real place.
    const real = known ?? resolved(env, p);
    if (real === undefined) incomplete.push(`${p}: it cannot be resolved`);
    else if (real !== p) targets.add(real);
  };
  for (const f of rule.credentials) count(f);
  /** One listed folder (`ScanDir`): its top level only, or whole. Its own budget and record. */
  const walkRoot = (d: ScanDir): void => {
    const budget = { n: budgetOf(env) };
    const walked = new Set<string>();
    const f = foldOf(env.platform);
    const prefixes = d.prefixes?.map(f);
    const except = new Set((d.except ?? []).map(f));
    const pathOnly = d.pathOnly === undefined ? undefined : new Set(d.pathOnly.map(f));
    const nested = new Map(Object.entries(d.nested ?? {}).map(([k, v]) => [f(k), v] as const));
    const counts = (name: string) => (prefixes === undefined || prefixes.some((x) => f(name).startsWith(x))) && !except.has(f(name));
    const walk = (dir: string, top: boolean, known?: string, pre?: FileId | null): void => {
      if (known === undefined && checked(dir, d.top !== true, pre !== undefined)) {
        incomplete.push(`${dir}: it resolves through a per-process path`);
        return;
      }
      const self = pre === undefined ? idOf(env, dir) : pre;
      if (self === null || (self !== "error" && self.isFile)) return;
      if (self === "error") {
        incomplete.push(`${dir}: it cannot be read`);
        return;
      }
      const real = known ?? resolved(env, dir);
      if (real === undefined) {
        incomplete.push(`${dir}: it cannot be resolved`);
        return;
      }
      const whole = d.top !== true;
      walkedAt.push({ dir, real, whole });
      if (!folderIds.has(self.key)) folderIds.set(self.key, dir);
      // A whole folder of secrets reached through a link: its real subtree is the secret's (before
      // any de-duplication, review 7D codexo-5 B2).
      if (whole && real !== dir) targets.add(real);
      // This walk has been here (a link cycle, a folder met twice).
      if (walked.has(real)) return;
      walked.add(real);
      // Every failure while listing denies, never throws (review 7D codexo-6 S3).
      try {
        const entries = env.readdir(dir);
        if (entries === null) {
          incomplete.push(`${dir}: it cannot be listed`);
          return;
        }
        for (const e of entries) {
          if (budget.n-- <= 0) {
            incomplete.push(`${d.dir}: more than ${budgetOf(env)} entries`);
            return;
          }
          const child = env.path.join(dir, e.name);
          // A link's kind is its target's (a Windows junction included).
          let isDir: boolean = e.isDir;
          let linkId: FileId | null | undefined;
          if (e.isSymbolicLink) {
            const id = idOf(env, child);
            if (id === "error") {
              incomplete.push(`${child}: it cannot be read`);
              continue;
            }
            // Not walked as a folder that can't be listed (`passBy`).
            if (passBy(child, id)) continue;
            isDir = id !== null && !id.isFile;
            linkId = id;
          }
          // The prefixes and the allow-list name regular files only (review 7D codexo-8 S2): a folder
          // goes through its home's classification whatever its name.
          if (top && !isDir && !counts(e.name)) continue;
          // A whole walk descends. A top-level listing descends only where its home says so: every
          // subfolder but the path-only ones, each walked whole as its own root (review 7D codexo-7),
          // or listed at its top where a nested entry classifies its own subfolders (#793).
          if (isDir) {
            if (whole) walk(child, false, e.isSymbolicLink ? undefined : env.path.join(real, e.name), linkId);
            else if (top && pathOnly !== undefined && !pathOnly.has(f(e.name))) subRoots.push(subRoot(child, nested.get(f(e.name))));
            else if (top && pathOnly !== undefined) {
              // Where git metadata may lie, by this entry's own spelling (classification folds case
              // where a volume may not): a home's `.git` and `plugins/`, each nested folder's clone.
              if (nestedRoots.has(d)) gitHomes.push({ at: child, kind: "clone" });
              else if (f(e.name) === f(GIT_DIR)) gitHomes.push({ at: child, kind: "git" });
              else if (f(e.name) === f("plugins")) gitHomes.push({ at: child, kind: "plugins" });
              // A path-only folder is not walked, but its identity is a protected folder's (its own
              // `lstat`, shared with the check; a link's, the `stat` its kind was read by).
              const key = linkId !== undefined ? (linkId === null ? null : linkId.key) : ownId(env, child);
              if (key === "error") incomplete.push(`${child}: its identity cannot be read`);
              else if (key !== null && key !== undefined && !folderIds.has(key)) folderIds.set(key, child);
            }
          } else count(child, e.isSymbolicLink ? undefined : env.path.join(real, e.name), linkId);
        }
      } catch (e) {
        incomplete.push(`${dir}: listing it failed (${(e as { code?: unknown }).code ?? "error"})`);
      }
    };
    walk(d.dir, true);
  };
  const subRoots: ScanDir[] = [];
  // The sub-roots a nested entry made (#793): each path-only folder in one may be a clone.
  const nestedRoots = new Set<ScanDir>();
  const subRoot = (dir: string, n: NestedScan | undefined): ScanDir => {
    if (n === undefined) return { dir };
    const r: ScanDir = { dir, top: true, pathOnly: n.pathOnly, ...(n.nested === undefined ? {} : { nested: n.nested }) };
    nestedRoots.add(r);
    return r;
  };
  // The path-only folders the listings met that may hold git metadata: a home's `.git` itself, its
  // `plugins/` (the marketplace and cache clones), a nested path-only folder (its own `.git`).
  const gitHomes: { readonly at: string; readonly kind: "git" | "plugins" | "clone" }[] = [];
  // A folder, or not one; a failure to tell is incomplete (review 7D codexo-9 S2).
  const isFolder = (p: string) => {
    const id = idOf(env, p);
    if (id === "error") incomplete.push(`${p}: its identity cannot be read`);
    return id !== null && id !== "error" && !id.isFile && !isOther(id);
  };
  /** Every git `config` and `config.worktree` under `g`, `objects/` never entered; bounded, fail-closed. */
  const GIT_CONFIGS = new Set(["config", "config.worktree"]);
  const gitWalk = (g: string): void => {
    const budget = { n: budgetOf(env) };
    const walked = new Set<string>();
    const walk = (dir: string): void => {
      if (checked(dir, true)) {
        incomplete.push(`${dir}: it resolves through a per-process path`);
        return;
      }
      // A folder reached through a link is walked at its real place, once (review 7D codexo-10 B).
      const real = resolved(env, dir);
      if (real === undefined) {
        incomplete.push(`${dir}: it cannot be resolved`);
        return;
      }
      if (walked.has(real)) return;
      walked.add(real);
      walkedAt.push({ dir, real, whole: true });
      try {
        const entries = env.readdir(dir);
        if (entries === null) {
          incomplete.push(`${dir}: it cannot be listed`);
          return;
        }
        for (const e of entries) {
          if (budget.n-- <= 0) {
            incomplete.push(`${g}: more than ${budgetOf(env)} entries`);
            return;
          }
          const child = env.path.join(dir, e.name);
          let isDir = e.isDir;
          if (e.isSymbolicLink) {
            const id = idOf(env, child);
            if (id === "error") {
              incomplete.push(`${child}: it cannot be read`);
              continue;
            }
            if (passBy(child, id)) continue;
            isDir = id !== null && !id.isFile;
          }
          if (isDir) {
            if (byName(e.name) !== "objects") walk(child);
          } else if (GIT_CONFIGS.has(byName(e.name))) count(child);
        }
      } catch (e) {
        incomplete.push(`${dir}: listing it failed (${(e as { code?: unknown }).code ?? "error"})`);
      }
    };
    walk(g);
  };
  /** `base` joined with `parts`, each `*` one listed level (folders only), bounded; a failure is incomplete. */
  const expand = (base: string, parts: readonly string[]): string[] => {
    let level = [base];
    for (const [i, part] of parts.entries()) {
      const next: string[] = [];
      for (const at of level) {
        if (part !== "*") {
          // Past the first step, only from a folder (review of #793): a file where a folder is
          // expected ends this expansion (it is counted where its listing met it), never makes a
          // path through a file that no walk can take. The per-process rule first, as below.
          if (i > 0) {
            if (checked(at, false)) {
              incomplete.push(`${at}: it resolves through a per-process path`);
              continue;
            }
            if (!isFolder(at)) continue;
          }
          next.push(env.path.join(at, part));
          continue;
        }
        // The per-process rule before any skip (review 7D codexo-12 B): a candidate the daemon sees
        // as missing or as a file may still be the CLI process's folder.
        if (checked(at, true)) {
          incomplete.push(`${at}: it resolves through a per-process path`);
          continue;
        }
        if (!isFolder(at)) continue;
        try {
          const entries = env.readdir(at);
          // A folder known to exist that cannot be listed: incomplete (review 7D codexo-9 S2).
          if (entries === null) {
            incomplete.push(`${at}: it cannot be listed`);
            continue;
          }
          let n = budgetOf(env);
          for (const e of entries) {
            if (n-- <= 0) {
              incomplete.push(`${at}: more than ${budgetOf(env)} entries`);
              break;
            }
            if (e.isDir || e.isSymbolicLink) next.push(env.path.join(at, e.name));
          }
        } catch {
          incomplete.push(`${at}: listing it failed`);
        }
      }
      level = next;
    }
    return level;
  };
  const gitDirs = (): string[] =>
    gitHomes.flatMap(({ at, kind }) =>
      kind === "git" ? [at] : kind === "clone" ? expand(at, [GIT_DIR]) : [...expand(at, ["marketplaces", "*", GIT_DIR]), ...expand(at, ["cache", "*", "*", "*", GIT_DIR])],
    ).filter((g) => {
      // The per-process rule before the folder test (review 7D codexo-12 B).
      if (checked(g, true)) {
        incomplete.push(`${g}: it resolves through a per-process path`);
        return false;
      }
      return isFolder(g);
    });
  const dirs: readonly ScanDir[] = [...rule.credentialDirs, ...(rule.protected?.dirs ?? [])];
  for (const d of dirs) walkRoot(d);
  // The home subfolders the top-level listings found to walk, each under its own budget.
  for (let i = 0; i < subRoots.length; i++) walkRoot(subRoots[i]!);
  // The git metadata of the home itself and of every plugin and marketplace clone (reviews 7D
  // codexo-8 B1, codexo-9 B1; Codex's `.tmp/plugins/`, #793): every `config` and `config.worktree`
  // under each `.git`, its submodules' gitdirs (`modules/**`, any depth: `yVs` clones with
  // --recurse-submodules) and worktrees included, by a bounded walk that never enters an object
  // store and fails closed.
  for (const g of gitDirs()) gitWalk(g);
  const folders = protectedFolders([...rule.roots, ...(rule.protected?.roots ?? [])], folderIds, env);
  for (const u of folders.unreadable) incomplete.push(`${u}: its identity cannot be read`);
  let ids: Set<string> | undefined;
  return {
    get ids() {
      return (ids ??= new Set(idList));
    },
    linked,
    folders: folders.at,
    targets,
    incomplete,
    walked: walkedAt,
    sources,
  };
}

/** The rule's inventory on `env`, built afresh (`build`): no decision uses another's. */
export function inventory(rule: CliHomeRule, env: PathEnv): Inventory {
  return build(rule, oneCheck(env));
}

/** Whether a protected file has another hard link somewhere (else no search needs an identity scan: a file with one link has no other entry to find). */
export const guards = (inv: Inventory): boolean => inv.linked.size !== 0;

/** Why a file with this identity is refused: it shares a protected inode (or cannot be identified). */
function judgeId(inv: Inventory, id: FileId | null | "error"): AliasVerdict {
  if (id === null) return false;
  if (id === "error") return "incomplete";
  if (!id.isFile) return false;
  // No stable file id (an inode or device number of 0): it cannot be told apart, so it is refused.
  if (id.key.endsWith(":0") || id.dev === "0") return "unscannable";
  return inv.ids.has(id.key) ? "aliased" : false;
}

/** A target that is a protected file by identity, whatever its spelling or link count (or may be one). */
export function aliasOf(inv: Inventory, env: PathEnv, p: string): AliasVerdict {
  return inv.ids.size !== 0 ? judgeId(inv, idOf(env, p)) : false;
}

/**
 * A bounded walk of a search's `root` (links not followed, as `rg --hidden` walks): the first
 * alias it finds, or `unscannable` for a folder it cannot read or a walk past the budget (fail
 * closed, review 7D codexo-2 S4).
 */
export function scanForAlias(root: string, inv: Inventory, env: PathEnv, budget: { n: number } = { n: budgetOf(env) }): AliasVerdict {
  // A listing that fails part way, or any other error, is a folder it could not check (review 7D codexo-6 S3).
  try {
    return scanOf(root, inv, env, budget);
  } catch {
    return "unscannable";
  }
}

function scanOf(root: string, inv: Inventory, env: PathEnv, budget: { n: number }): AliasVerdict {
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
    const v = e.isDir ? scanOf(child, inv, env, budget) : judgeId(inv, idOf(env, child));
    if (v !== false) return v;
  }
  return false;
}

/**
 * A bounded walk of a search's `root` inside a CLI home (links not followed, as `rg` walks): `home`
 * where an entry is a `.git` or a credential file name (review 7D codexo-8 B1), `unscannable` where
 * it cannot be listed in full or runs past the budget; any failure is `unscannable`, never thrown.
 */
export function scanForNames(root: string, env: PathEnv): false | "home" | "unscannable" {
  const budget = { n: budgetOf(env) };
  const walk = (dir: string): false | "home" | "unscannable" => {
    const entries = env.readdir(dir);
    if (entries === null) {
      // Nothing there, or a file (its own name was judged): nothing to scan. A folder it cannot list: refused.
      const id = idOf(env, dir);
      return id === null || (id !== "error" && id.isFile) ? false : "unscannable";
    }
    for (const e of entries) {
      if (budget.n-- <= 0) return "unscannable";
      if (credentialComponent(byName(e.name), true)) return "home";
      if (e.isDir && !e.isSymbolicLink) {
        const v = walk(env.path.join(dir, e.name));
        if (v !== false) return v;
      }
    }
    return false;
  };
  try {
    return walk(root);
  } catch {
    return "unscannable";
  }
}
