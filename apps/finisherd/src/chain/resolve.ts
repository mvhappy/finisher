// Stage 3 of the chain (spec §4.4, plan 5A Decision 15): references become current facts before
// any check. Pure functions of `(rule, payload, deps)`.
//
// Directories, paths and projects resolve before authorisation (reach needs them). Branch
// references resolve after it (`resolveWrites`): they need the project's engine, which an
// unauthorised caller must not get opened, and only the policy stage reads them.
import { realpath } from "node:fs/promises";
import { basename, dirname, isAbsolute, join, sep } from "node:path";
import { type BranchField, type FinError, isDevice, type Principal, type RpcRule, type RuleFacts, type Scope, WORKSPACE_DIR } from "@finisher/contracts";
import { readBeneath } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { CataloguedFile } from "../library/reach.ts";
import { resolveThroughLinks } from "../fs-links.ts";
import { locationPath, projectRoots, type RootDirs, type Roots } from "../media/roots.ts";
import { requireAbsolute, requireAbsoluteOpt } from "../paths.ts";

export { libraryReach } from "../library/reach.ts";

/** What the chain needs from the project registry. */
export interface ChainProjects {
  /** The project is open on this server now. */
  isOpen(projectId: string): boolean;
  /** The folder of an open project. */
  dirOf(projectId: string): string | undefined;
  /**
   * The folder a project that is not open would be reopened from (the registry's index), so
   * that reach can be checked before the handler opens it (review of Task 6, residual 10).
   */
  indexedDirOf?(projectId: string): string | undefined;
  /** A branch reference (a name, an id or `name#id`) as its id, through the store. */
  resolveBranch(projectId: string, ref: string): Effect.Effect<string, FinError>;
  /** Every branch with its author (`createdBy`) and parent (none for `main`), archived ones too. */
  branches(
    projectId: string,
  ): Effect.Effect<ReadonlyArray<{ readonly id: string; readonly createdBy: string; readonly parent?: string | null | undefined }>, FinError>;
  /**
   * 5D Decision 47: the one live catalogued row at an absolute path under a library's own root
   * (never an alias); several rows `PATH_AMBIGUOUS`. A principal with roots reaches a path
   * outside them only through such a row, in a library it reaches.
   */
  libraryFile?(path: string): Effect.Effect<CataloguedFile | undefined, FinError>;
  /**
   * A device's allowed roots (5B Decision 32): `server.projectRoots`, the library roots and the
   * folders of projects open here. `rootsOf` canonicalises them and skips missing ones; none
   * wired, a device reaches no path.
   */
  allowedRoots?(): Effect.Effect<ReadonlyArray<string>>;
  /**
   * Arch D40: the libraries' and linked folders' dirs a commit's asset locations resolve under
   * (a folder a live probe chose included); none wired, a location under one is inside no root.
   */
  assetRoots?(): RootDirs;
}

/** What the chain needs from the job engine (5C-2 Decision 4): it reads, never changes. */
export interface ChainJobs {
  /** Whose job `id` is to `principal`: `none` when unknown or not visible to it (`jobs/access.ts`). */
  relation(principal: Principal, id: string): "own" | "other" | "none";
  /** The scopes of `kind` when clients may submit it (`KindSpec.rpc`), else `undefined`. */
  kindScopes(kind: string): ReadonlyArray<Scope> | undefined;
  /** The `params` fields naming the branch of a `kind` clients may submit (`KindSpec.branchFields`, #534), else `undefined`. */
  kindBranchFields(kind: string): ReadonlyArray<BranchField> | undefined;
}

/** What the chain needs from the reviews store (5E Decisions 16–17, 23): it reads, never changes. */
export interface ChainReviews {
  /** An item's project and branch ids, or `undefined` when there is no such item. */
  item(id: string): { readonly projectId: string; readonly source?: string | undefined; readonly target?: string | undefined } | undefined;
  /** The branch ids the project's policy protects. */
  protectedBranches(projectId: string): ReadonlyArray<string>;
}

/** What the chain asks of plugin commands (8B Task 9): whether a command name writes. */
export interface ChainPluginCommands {
  /** `true`/`false` for a command `principal` may run, `undefined` for any other name. */
  writes(principal: Principal, name: string): Effect.Effect<boolean | undefined>;
}

export interface Resolved {
  /** The payload the handler receives (canonical paths in place of the given ones). */
  readonly payload: unknown;
  /** Every project the call touches: reach is checked on each. */
  readonly projects: ReadonlyArray<string>;
  /** Every path it reads or creates, canonical: reach is checked on each. */
  readonly paths: ReadonlyArray<string>;
  /** The paths of `paths` a library row may reach (`asset.probe`'s: Decision 47). */
  readonly probePaths: ReadonlyArray<string>;
  readonly facts: RuleFacts;
  /** `project.open`: the project its folder names, when the folder says. */
  readonly openedProject?: string;
  /** `asset.probe`: the project whose folder every path must be in (for principals with roots). */
  readonly pathsIn?: string;
  /**
   * `project.open`'s canonical folder: a device's path to check (5B Decision 32). Other
   * principals with roots are checked by the project it names (a folder is reach by its id).
   */
  readonly openDir?: string;
  /** By id (#318): the recorded folder, shown in a refusal instead of `openDir` (where a link in its place leads). */
  readonly openDirShown?: string;
  /**
   * #503: each of `paths` as the caller sent it, shown in a refusal instead of the canonical path
   * (where a link on the way leads, which a caller out of reach must not learn).
   */
  readonly shown?: ReadonlyMap<string, string>;
  /**
   * A refusal the authoriser returns once every scope and every path is in reach (#503): the
   * workspace-link refusal names the link's target, which only a caller reaching it may see.
   */
  readonly afterReach?: FinError;
}

const field = (payload: unknown, path: string): unknown =>
  path.split(".").reduce<unknown>((v, k) => (v !== null && typeof v === "object" ? (v as Record<string, unknown>)[k] : undefined), payload);

/**
 * The real path of `p` (absolute and normalised). A path that does not exist (yet) is its
 * nearest existing ancestor's real path joined with the rest, so a symlinked folder above a
 * missing file is still followed (review of Task 5, M2); the rest has no symlink, as it does
 * not exist. A path no ancestor of which resolves stays as given.
 */
export function canonicalPath(p: string): Promise<string> {
  return canonicalWith(p, (at) => realpath(at));
}

/**
 * A real path with no UTF-8 spelling: a name's raw bytes that are not UTF-8 (Linux), an
 * unpaired surrogate (Windows, or sent). Its string form names another file (each such byte
 * reads as U+FFFD) or none, so it is refused, never used (second review of arch-schema9 batch 2).
 */
export class PathNotUtf8 extends Error {
  constructor() {
    super("the path has no UTF-8 spelling");
  }
}

/**
 * `realpath(p)` read as bytes, answered only when those bytes are its string's UTF-8 form, else
 * `PathNotUtf8`; strict (a path that does not exist fails, as `realpath`). `p` itself must be
 * well formed: an unpaired surrogate reaches the filesystem as U+FFFD.
 */
export async function realPathUtf8(p: string): Promise<string> {
  if (!p.isWellFormed()) throw new PathNotUtf8();
  const bytes = await realpath(p, { encoding: "buffer" });
  const real = bytes.toString("utf8");
  if (!Buffer.from(real, "utf8").equals(bytes)) throw new PathNotUtf8();
  return real;
}

/** `canonicalPath` whose real part is read by `realPathUtf8`: `PathNotUtf8` when it has no UTF-8 spelling. */
export function canonicalPathUtf8(p: string): Promise<string> {
  if (!p.isWellFormed()) return Promise.reject(new PathNotUtf8());
  return canonicalWith(p, realPathUtf8);
}

async function canonicalWith(p: string, real: (at: string) => Promise<string>): Promise<string> {
  const rest: string[] = [];
  let at = p;
  for (;;) {
    try {
      const r = await real(at);
      return rest.length === 0 ? r : join(r, ...rest.reverse());
    } catch (e) {
      if (e instanceof PathNotUtf8) throw e;
      const up = dirname(at);
      if (up === at) return p;
      rest.push(basename(at));
      at = up;
    }
  }
}

const canonical = (p: string): Effect.Effect<string> => Effect.promise(() => canonicalPath(p));

/**
 * 7G Task 10: a probe to place (`asset.probe {place: true}`) of a path in the project's
 * `workspace/` whose file, through a link, lies outside it is refused up front. The probe would
 * link the file the link names while `fin` records the workspace path it sent, which the commit
 * refuses (`workspaceAsset`, whose fix is to add the same path again): a loop.
 */
function workspaceLinkOut(deps: ChainProjects, projectId: string, sent: string, real: string): Effect.Effect<FinError | undefined> {
  return Effect.gen(function* () {
    const dir = deps.dirOf(projectId) ?? (yield* indexedProjectDir(deps, projectId));
    if (dir === undefined) return undefined;
    const realWs = yield* canonical(join(dir, WORKSPACE_DIR));
    if (inside(real, realWs)) return undefined;
    // Named in the workspace: as sent (a link on the way below it), or once the folders above the file are followed.
    const forms = [join(dir, WORKSPACE_DIR), join(yield* canonical(dir), WORKSPACE_DIR)];
    const above = join(yield* canonical(dirname(sent)), basename(sent));
    if (![sent, above].some((p) => forms.concat(realWs).some((f) => p !== f && inside(p, f)))) return undefined;
    return finError(
      "PATH_NOT_ALLOWED",
      `${sent} is a link in the agent workspace to a file outside it, which cannot be placed`,
      { tag: "asset.probe", path: sent, reason: "workspaceLink" },
      `copy the file itself into the workspace, or add the file the link names: fin asset add ${real}`,
    );
  });
}

/** The most of `finisher.project.json` read before authorisation. */
export const PROJECT_FILE_MAX = 64 * 1024;

/**
 * The project id `<dir>/finisher.project.json` names, if it can be read: a regular file (not a
 * symlink, FIFO or device), at most 64 KiB, read before any check, so it must not block or
 * flood (review of Task 5, M3). Read through fin-node's `readBeneath` from `dir`'s real path, so
 * a link at the file is refused on its open handle on every platform (#503: Windows has no
 * `O_NOFOLLOW`, and a linked file could make a stale folder seem to name a project).
 */
export async function projectIdIn(dir: string): Promise<string | undefined> {
  return (await projectFileIn(dir))?.id;
}

/** The id and name `<dir>/finisher.project.json` names, read as `projectIdIn` reads it (`project.list`, #318). */
export async function projectFileIn(dir: string): Promise<{ id: string; name?: string } | undefined> {
  try {
    const real = await realpath(dir);
    const bytes = await readBeneath(real, join(real, "finisher.project.json"), PROJECT_FILE_MAX);
    const file = JSON.parse(bytes.toString("utf8")) as { id?: unknown; name?: unknown } | null;
    const id = file?.id;
    if (typeof id !== "string" || id.length === 0) return undefined;
    return typeof file?.name === "string" ? { id, name: file.name } : { id };
  } catch {
    return undefined;
  }
}

export function resolve(
  rule: RpcRule,
  payload: unknown,
  deps: ChainProjects,
  job?: {
    readonly principal: Principal;
    readonly jobs?: ChainJobs | undefined;
    readonly reviews?: ChainReviews | undefined;
    readonly pluginCommands?: ChainPluginCommands | undefined;
  },
): Effect.Effect<Resolved, FinError> {
  return Effect.gen(function* () {
    const want = new Set(rule.resolve ?? []);
    const projects: string[] = [];
    const paths: string[] = [];
    const probePaths: string[] = [];
    let out = payload as Record<string, unknown>;
    let facts: RuleFacts = {};
    let openedProject: string | undefined;
    let openDir: string | undefined;
    let openDirShown: string | undefined;
    let afterReach: FinError | undefined;
    const shown = new Map<string, string>();
    /** A checked path, canonical, and the form a refusal shows (the first one sent, #503). */
    const check = (real: string, sent: string) => {
      paths.push(real);
      if (!shown.has(real)) shown.set(real, sent);
    };
    if (want.has("project")) {
      for (const k of ["projectId", "pinned"]) {
        const v = field(payload, k);
        if (typeof v === "string") projects.push(v);
      }
      // Serving a project that is not open reopens it (Decision 15): `project.write`.
      if (projects.some((id) => !deps.isOpen(id))) facts = { ...facts, reopens: true };
    }
    // A job's project is checked for reach; nothing is opened for it.
    if (want.has("jobProject")) {
      const v = field(payload, "project");
      if (typeof v === "string") projects.push(v);
    }
    // A rule that reads jobs without the engine's view of them would let every call through
    // as `none` with no kind scopes: a wiring defect, never an open rule (review L1).
    if ((want.has("jobKind") || want.has("job")) && job?.jobs === undefined) {
      return yield* Effect.fail(finError("INTERNAL", "a jobs rule reached the chain without the job engine", { reason: "noJobs" }));
    }
    // A kind clients may not submit has no scopes to add: its handler answers JOB_KIND_UNKNOWN.
    if (want.has("jobKind")) {
      const kind = field(payload, "kind");
      const scopes = typeof kind === "string" ? job?.jobs?.kindScopes(kind) : undefined;
      if (scopes !== undefined) facts = { ...facts, kindScopes: scopes };
      const branchFields = typeof kind === "string" ? job?.jobs?.kindBranchFields(kind) : undefined;
      if (branchFields !== undefined) facts = { ...facts, kindBranchFields: branchFields };
    }
    // A writing command needs `project.write`: a rule without the commands' view would let
    // every run through on `project.read` alone, a wiring defect, never an open rule.
    if (want.has("pluginCommand")) {
      if (job?.pluginCommands === undefined) return yield* Effect.fail(finError("INTERNAL", "a plugin command rule reached the chain without the commands", { reason: "noPluginCommands" }));
      const name = field(payload, "name");
      const writes = typeof name === "string" ? yield* job.pluginCommands.writes(job.principal, name) : undefined;
      if (writes !== undefined) facts = { ...facts, commandWrites: writes };
    }
    if (want.has("job")) {
      const id = field(payload, "job");
      const rel = typeof id === "string" && job !== undefined && job.jobs !== undefined ? job.jobs.relation(job.principal, id) : "none";
      facts = { ...facts, job: rel };
    }
    // A review item: its project is checked for reach, and its branches join the payload (5E
    // Decision 23). An item outside the caller's reach is `REVIEW_NOT_FOUND`, as an unknown one.
    if (want.has("review")) {
      if (job?.reviews === undefined) {
        return yield* Effect.fail(finError("INTERNAL", "a reviews rule reached the chain without the reviews store", { reason: "noReviews" }));
      }
      const id = field(payload, "itemId");
      const item = typeof id === "string" ? job.reviews.item(id) : undefined;
      const reach = item !== undefined && (job.principal.projects === "*" || job.principal.projects.includes(item.projectId));
      if (item === undefined || !reach) {
        return yield* Effect.fail(finError("REVIEW_NOT_FOUND", "no such review item", { itemId: typeof id === "string" ? id : null }, "Check the item's id with a list of the project's reviews."));
      }
      projects.push(item.projectId);
      if (!deps.isOpen(item.projectId)) facts = { ...facts, reopens: true };
      out = { ...out, projectId: item.projectId, ...(item.source === undefined ? {} : { source: item.source }), ...(item.target === undefined ? {} : { target: item.target }) };
    }
    // The handler gets the canonical folder, so it opens what was checked (review H2).
    if (want.has("openDir")) {
      // By folder or by id (arch D50, #318), exactly one. By id the folder is the recorded one.
      // This stage runs before the scope check, so it never fails on an id: for a caller without
      // the rule's scopes or the id in reach nothing is even looked up (neither the answer nor its
      // timing tells it which ids exist); an unknown or moved id resolves no project, so the
      // authoriser answers a limited caller as for one out of reach, a device's roots are still
      // checked on the folder, and the handler refuses the rest (a stale recorded path is none).
      const byId = typeof out.projectId === "string" ? out.projectId : undefined;
      if ((byId === undefined) === (out.dir === undefined) || (byId !== undefined && out.relocate !== undefined)) {
        return yield* Effect.fail(finError("INVALID_REQUEST", "project.open takes a folder (dir) or a project id, one of them, and a relocation only a folder", {}, "Send dir or projectId."));
      }
      const p = job?.principal;
      const reaches = byId !== undefined && p !== undefined && rule.scopes.every((s) => p.scopes.includes(s)) && (p.projects === "*" || p.projects.includes(byId));
      const found = reaches ? (deps.dirOf(byId) ?? deps.indexedDirOf?.(byId)) : undefined;
      const recorded = found === undefined ? undefined : yield* Effect.option(requireAbsolute("dir", found));
      if (byId === undefined || recorded?._tag === "Some") {
        const dir = yield* Effect.flatMap(byId === undefined ? requireAbsolute("dir", String(out.dir)) : Effect.succeed(found!), canonical);
        out = { ...out, dir };
        openDir = dir;
        if (byId !== undefined) openDirShown = found;
        const named = yield* Effect.promise(() => projectIdIn(dir));
        openedProject = byId === undefined || named === byId ? named : undefined;
        if (openedProject !== undefined) projects.push(openedProject);
        facts = { ...facts, attached: openedProject !== undefined && deps.isOpen(openedProject) };
      }
    }
    // Without `dir` (#318) the handler places the project in the server's project folder: no path named, none checked.
    if (want.has("createDir") && out.dir !== undefined) {
      const sent = yield* requireAbsolute("dir", String(out.dir));
      const dir = yield* canonical(sent);
      check(dir, sent);
      out = { ...out, dir };
    }
    let pathsIn: string | undefined;
    if (want.has("probePath")) {
      const sent = yield* requireAbsolute("path", String(out.path));
      const path = yield* canonical(sent);
      // Only for a caller with the rule's scopes and the project in reach (#503), as `openDir`:
      // this stage runs before the scope check. The refusal names where the link leads, so the
      // authoriser returns it only once the path (canonical) is in reach too: a device has
      // `projects: "*"` but only the allowed roots.
      const pid = out.projectId;
      const p = job?.principal;
      const reaches = p !== undefined && rule.scopes.every((s) => p.scopes.includes(s)) && (p.projects === "*" || (typeof pid === "string" && p.projects.includes(pid)));
      if (out.place === true && typeof pid === "string" && reaches) {
        afterReach = yield* workspaceLinkOut(deps, pid, sent, path);
      }
      check(path, sent);
      probePaths.push(path);
      out = { ...out, path };
      // Protocol 2: the probe is for this project, so only its folder counts as a root.
      if (typeof out.projectId === "string") pathsIn = out.projectId;
    }
    if (want.has("importDir")) {
      const dir = yield* requireAbsoluteOpt("importDir", out.importDir as string | undefined);
      if (dir !== undefined) {
        const real = yield* canonical(dir);
        check(real, dir);
        out = { ...out, importDir: real };
      }
    }
    if (want.has("outDir")) {
      // Files written for `projectId` go inside that project's folder, whatever other projects
      // the principal may reach (as a probe's path does).
      const dir = yield* requireAbsoluteOpt("out", out.out as string | undefined);
      if (dir !== undefined) {
        const real = yield* canonical(dir);
        check(real, dir);
        out = { ...out, out: real };
        if (typeof out.projectId === "string") pathsIn = out.projectId;
      }
    }
    if (want.has("outFile")) {
      // An export's `out` (6E Task 14): a file, absolute or relative to its project's folder, that
      // need not exist yet. Its canonical path is checked for reach (an agent or MCP principal:
      // inside the project's folder; a device: the allowed roots); the handler gets it as sent,
      // and the destination rules (`media/destination.ts`) resolve and report it themselves.
      const file = out.out;
      if (typeof file === "string") {
        const pid = typeof out.projectId === "string" ? out.projectId : undefined;
        const dir = pid === undefined ? undefined : (deps.dirOf(pid) ?? deps.indexedDirOf?.(pid));
        if (!isAbsolute(file) && dir === undefined) {
          return yield* Effect.fail(finError("INVALID_PATH", "out is relative to the project's folder, which is not known here", { field: "out", path: file }, "send an absolute path, or open the project first"));
        }
        // Resolved as the writer resolves it: a dangling link counts as its target (review addendum).
        const target = isAbsolute(file) ? file : join(dir as string, file);
        // A loop or too many links: the writer could not write there either; refused, never guessed.
        const real = yield* Effect.tryPromise({ try: () => resolveThroughLinks(target), catch: () => finError("INVALID_PATH", "out cannot be resolved: a loop or too many links", { field: "out", path: file }, "name a folder of the project") });
        check(real, file);
        if (pid !== undefined) pathsIn = pid;
      }
    }
    // A commit's file paths (readiness audit CTRL-9; 6E Task 24, the precondition of refreshing
    // a vetted original): each `PATH_OPS` op's `location` (arch D40), resolved under the
    // project's folder and the server's roots (`assetRoots`) as fin-node resolves it and reached
    // as a probe's path is, inside the committing project's folder, a library root its project
    // references (`extraRoots`) or a library row the principal reaches; checked and never
    // rewritten (the model keeps the location as sent). Followed through links; a location
    // whose root has no folder here (or whose project folder is not known) is inside no root.
    // An unrestricted principal has no roots: nothing is resolved for it.
    if (want.has("txPaths")) {
      const p = job?.principal;
      const restricted = p === undefined || isDevice(p) || p.projects !== "*";
      const added = restricted ? opFiles(field(out, "tx.ops")) : [];
      if (added.length > 0) {
        const pid = typeof out.projectId === "string" ? out.projectId : undefined;
        const dir = pid === undefined ? undefined : (deps.dirOf(pid) ?? deps.indexedDirOf?.(pid));
        const roots = dir === undefined ? undefined : projectRoots(dir, deps.assetRoots?.());
        for (const f of added) {
          const abs = opFilePath(f, roots);
          const real = abs === undefined ? opFileText(f) : yield* canonical(abs);
          check(real, opFileShown(f, abs));
          probePaths.push(real);
        }
        if (pid !== undefined) pathsIn = pid;
      }
    }
    // `library.add`'s root is checked, never rewritten: the library canonicalises it natively
    // (a network share's form). A relative one stays as given: it is inside no root.
    const checkOnly = (p: unknown) => (typeof p !== "string" ? Effect.void : Effect.map(isAbsolute(p) ? canonical(p) : Effect.succeed(p), (c) => check(c, p)));
    if (want.has("libraryRoot")) yield* checkOnly(out.root);
    // `media.folder.map`'s root is checked the same way and handed on as the canonical folder
    // checked: the handler writes that one (it refuses any other), so a link retargeted after
    // the check cannot move the mapping (review of arch-schema9 batch 2). A relative one stays
    // as given, for the handler to refuse.
    // A root whose real path has no UTF-8 spelling is refused here (`notUtf8`): its string
    // names a sibling, which the check and the write would both see instead.
    if (want.has("folderRoot")) {
      const sent = out.root;
      if (typeof sent === "string" && isAbsolute(sent)) {
        const root = yield* Effect.tryPromise({
          try: () => canonicalPathUtf8(sent),
          catch: () => finError("INVALID_REQUEST", "root: its real path has no UTF-8 spelling", { field: "root", reason: "notUtf8" }, "Rename the folder so that its path is valid UTF-8."),
        });
        check(root, sent);
        out = { ...out, root };
      } else yield* checkOnly(sent);
    }
    // `registry.add`'s folder and root file: checked the same way (review of Task 11).
    if (want.has("registryPaths")) {
      yield* checkOnly((out.cfg as { path?: unknown } | undefined)?.path);
      yield* checkOnly((out.root as { path?: unknown } | undefined)?.path);
    }
    // A write into a protected branch needs another scope (5E Decision 17): read from the policy,
    // for a project the caller reaches only. Nothing is opened here, before authorisation (its
    // reach and reopen checks): a review item's target is a branch id already; a reference is
    // resolved only while its project is open. Unset, the call asks for `project.write`, which
    // a reopen needs anyway, and the policy stage checks the target again (Task 5 review, S1).
    if (rule.protectedNeeds !== undefined && job?.reviews !== undefined) {
      const pid = typeof out.projectId === "string" ? out.projectId : undefined;
      if (pid !== undefined && (job.principal.projects === "*" || job.principal.projects.includes(pid))) {
        const protectedIds = job.reviews.protectedBranches(pid);
        if (want.has("review")) {
          if (typeof out.target === "string") facts = { ...facts, protectedTarget: protectedIds.includes(out.target) };
        } else if (typeof out.into === "string" && deps.isOpen(pid)) {
          // `ChainProjects` has no lookup that never opens: a project closed between `isOpen`
          // and this call is reopened by it. Accepted (Task 6 review, N2): closing races are
          // rare, the principal's project reach was checked above, and the policy stage checks
          // the target again after authorisation.
          const target = yield* Effect.orElseSucceed(deps.resolveBranch(pid, out.into), () => undefined);
          if (target !== undefined) facts = { ...facts, protectedTarget: protectedIds.includes(target) };
        }
      }
    }
    return {
      payload: out,
      projects,
      paths,
      probePaths,
      facts,
      ...(openedProject === undefined ? {} : { openedProject }),
      ...(pathsIn === undefined ? {} : { pathsIn }),
      ...(openDir === undefined ? {} : { openDir }),
      ...(openDirShown === undefined ? {} : { openDirShown }),
      ...(shown.size === 0 ? {} : { shown }),
      ...(afterReach === undefined ? {} : { afterReach }),
    };
  });
}

/**
 * Whether the call writes or acts on a branch: its rule writes, or its payload names one of the
 * rule's `targets` (a `presence.update` without a drag names none: it only shows where its
 * sender looks, #691).
 */
export function actsOnBranch(rule: RpcRule, payload: unknown): boolean {
  return rule.writes !== undefined || (rule.targets ?? []).some((f) => typeof field(payload, f) === "string");
}

/** The ids of the branches the call writes to or acts on (its `writes` and `targets` fields), through the store. */
export function resolveWrites(rule: RpcRule, payload: unknown, deps: ChainProjects): Effect.Effect<ReadonlyArray<string>, FinError> {
  const projectId = field(payload, "projectId");
  const refs = [...(rule.writes ?? []), ...(rule.targets ?? [])].map((f) => field(payload, f)).filter((v): v is string => typeof v === "string");
  if (typeof projectId !== "string" || refs.length === 0) return Effect.succeed([]);
  return Effect.forEach(refs, (ref) => deps.resolveBranch(projectId, ref));
}

/**
 * The ops whose `location` names a file the model records as an asset's: a principal with roots
 * may commit one only for a file inside them (`txPaths`). 7G Task 9's `asset.update` is listed
 * ahead of the op, so its landing cannot reopen the hole.
 */
export const PATH_OPS: ReadonlySet<string> = new Set(["asset.add", "asset.update"]);

/** The file a [`PATH_OPS`] op names: its `location` (schema 9), or a `path` string (a shape no schema-9 op has, still checked). */
export type OpFile = { readonly location: unknown } | { readonly path: string };

/** The files a tx's `ops` name: each [`PATH_OPS`] op's `location`, or its `path` string. */
export function opFiles(ops: unknown): OpFile[] {
  if (!Array.isArray(ops)) return [];
  return ops.flatMap((o): OpFile[] => {
    const op = field(o, "op");
    if (typeof op !== "string" || !PATH_OPS.has(op)) return [];
    const location = field(o, "location");
    if (location !== undefined) return [{ location }];
    const path = field(o, "path");
    return typeof path === "string" ? [{ path }] : [];
  });
}

/** `f` as an absolute path under `roots` (`undefined`: it leads nowhere, or the project's roots are not known). */
export function opFilePath(f: OpFile, roots: Roots | undefined): string | undefined {
  if ("path" in f && f.path === "") return undefined;
  // A Windows drive-relative path (`C:foo`) leads nowhere, as a legacy location's (#619).
  if ("path" in f && process.platform === "win32" && /^[A-Za-z]:(?![\\/])/.test(f.path)) return undefined;
  if (roots === undefined) return "path" in f && isAbsolute(f.path) ? f.path : undefined;
  return "path" in f ? (isAbsolute(f.path) ? f.path : join(roots.project, f.path)) : locationPath(roots, f.location);
}

/** `f` as given, relative (inside no root) when it leads nowhere. */
export function opFileText(f: OpFile): string {
  if ("path" in f) return f.path;
  const path = field(f.location, "path");
  return typeof path === "string" && !isAbsolute(path) ? path : "";
}

/**
 * `f` as a refusal shows it (#503: as sent, never where a link leads): a `path`, or a project
 * location's path, as given; another root's location as `abs`, its path joined under the root
 * unresolved (a relative form would read as the project's), else as `opFileText`.
 */
export function opFileShown(f: OpFile, abs: string | undefined): string {
  if ("path" in f) return f.path;
  const path = field(f.location, "path");
  if (field(f.location, "root.kind") === "project" && typeof path === "string") return path;
  return abs ?? opFileText(f);
}

/** Whether `path` is `root` or inside it. */
export function inside(path: string, root: string): boolean {
  return path === root || path.startsWith(root.endsWith(sep) ? root : root + sep);
}

/**
 * The folder the index records for a project that is not open, canonical, and only while it still
 * names the project (an index entry is stale once the project moved); never opens it.
 */
export function indexedProjectDir(deps: ChainProjects, id: string): Effect.Effect<string | undefined> {
  const indexed = deps.indexedDirOf?.(id);
  if (indexed === undefined) return Effect.succeed(undefined);
  return Effect.flatMap(canonical(indexed), (d) => Effect.map(Effect.promise(() => projectIdIn(d)), (named) => (named === id ? d : undefined)));
}

/**
 * The folders a principal with roots may use (`agent`, `mcp`, `device`: spec §4.4): its
 * projects' folders, each with its `workspace/`, canonical; an open project's from the
 * registry, one that is not open from the index it would be reopened from, and only while that
 * folder still names the project (review of Tasks 8–9, L6: an index entry is stale once the
 * project moved, and `project.create` inside the old folder opens nothing that would notice;
 * the handlers that open it check again, `probe.ts` re-reads the open folder); `only`: just
 * that project's (a probe for it). A `device` has `projects: "*"` but the server's allowed
 * roots (5B Decision 32: `allowedRoots`, canonical; a root that does not exist is skipped,
 * never created; `only` does not narrow them). `undefined`: no roots (any path).
 */
export function rootsOf(principal: Principal, deps: ChainProjects, only?: string): Effect.Effect<ReadonlyArray<string> | undefined> {
  if (isDevice(principal)) {
    if (deps.allowedRoots === undefined) return Effect.succeed([]);
    return Effect.flatMap(deps.allowedRoots(), (roots) =>
      Effect.promise(async () => {
        const real = await Promise.all(roots.map((r) => realpath(r).catch(() => undefined)));
        return [...new Set(real.filter((r): r is string => r !== undefined))];
      }),
    );
  }
  if (principal.projects === "*") return Effect.succeed(undefined);
  const ids = only === undefined ? principal.projects : principal.projects.filter((id) => id === only);
  return Effect.map(
    Effect.forEach(ids, (id) => {
      const open = deps.dirOf(id);
      if (open !== undefined) return Effect.map(canonical(open), (d): string | undefined => d);
      return indexedProjectDir(deps, id);
    }),
    (dirs) => dirs.filter((d): d is string => d !== undefined),
  );
}
