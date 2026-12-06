// ProjectRegistry: open Engines, the `app.db` project index, per-(project, branch) op hubs and
// per-project event hubs fed by each engine's `onEvent`. Its shape and options: `project-registry-shape.ts`.
import { resolve } from "node:path";
import type { BranchView, CommitAnswer, CompactReport, ProjectStatusView, RebuildReport, VerifyReport } from "@finisher/core-types";
import type { FinError, TxGetResult } from "@finisher/contracts";
import { Engine } from "@finisher/fin-node";
import { Context, Effect, Layer, type Scope } from "effect";
import { makeBranchLocks } from "./branch-locks.ts";
import { BRANCH_ID, historyBranches, txBranch } from "./lock-targets.ts";
import { isBusy } from "./busy-retry.ts";
import { attempt, attemptJson, closedUnder, finError, isEngineDead } from "./errors.ts";
import type { CallMeta } from "./diagnostics.ts";
import { callEngine, type HistoryOp, type HistoryPayload, type HistoryResults, metaJson, publishResult, writeMetaJson, type Written } from "./history.ts";
import { Hubs } from "./hubs.ts";
import { routeEngineEvent } from "./engine-events.ts";
import { engineEvicted, opStream } from "./op-stream.ts";
import { projectIdIn } from "./chain/resolve.ts";
import { holdLibraries, type MediaJobPrepared, movedFrom, type OpenExpect, type OpenProject, pastOwnLong, type ProjectRef, pushRoots, rootsFor } from "./open-project.ts";
import { projectEvents, type StatusAt } from "./project-events.ts";
import { OpenShare } from "./open-share.ts";
import { ProjectIndex } from "./project-index.ts";
import { changed, openTrusted, type TrustedRoot } from "./project-root.ts";
import { branchReads } from "./branch-reads.ts";
import { ProjectBindings } from "./project-bindings.ts";
import type { ProjectRegistryShape, RegistryOptions } from "./project-registry-shape.ts";

export type { MediaJobPrepared, OpenExpect, ProjectRef, ProjectRegistryShape, RegistryOptions };

export class ProjectRegistry extends Context.Service<ProjectRegistry, ProjectRegistryShape>()(
  "finisherd/ProjectRegistry",
) {}

/** 10 minutes. */
export const DEFAULT_IDLE_CLOSE_MS = 10 * 60_000;

export const DEFAULT_HUB_CAPACITY = 1024;
const MAIN = "main";

export function makeProjectRegistry(
  serverData: string,
  { hubCapacity = DEFAULT_HUB_CAPACITY, libraryUse, idleCloseMs = DEFAULT_IDLE_CLOSE_MS, onOpened, onRebuilt, onCommitted, commitGate, reservedTxId, rootDirs, onRootsChanged, openedForTest }: RegistryOptions = {},
): Effect.Effect<ProjectRegistryShape, never, Scope.Scope> {
  return Effect.gen(function* () {
    const index = yield* Effect.acquireRelease(
      Effect.sync(() => new ProjectIndex(serverData)),
      (idx) => Effect.sync(() => idx.close()),
    );
    const byId = new Map<string, OpenProject>();
    const byDir = new Map<string, string>();
    /** In-flight opens, so concurrent `open(dir)` calls share one Engine. */
    const opening = new OpenShare<OpenProject>();
    /** In-flight creates by folder: creates of one folder run one after another. */
    const creating = new Map<string, Promise<OpenProject>>();
    /** Creates with an idempotency key this process made, by folder (`create`'s retries). */
    const created = new Map<string, { idemKey: string; name: string; rate: string; projectId: string }>();
    const hubs = new Hubs(hubCapacity);
    /** Engines still closing, by folder: an open of the folder waits for its old engine to let go. */
    const closingDirs = new Map<string, Promise<void>>();
    /** Projects the registry closed (idle, `project.close`) and their folders, until they reopen. */
    const closedHere = new Map<string, string>();
    let closed = false; // Set once shutdown starts: engines that finish opening later are closed at once.
    const relocating = new Map<string, Promise<OpenProject>>(); // Relocations under way, by project (`relocateOnce`).
    let epochs = 0; // The last engine's `epoch`.
    const roots = new Map<string, TrustedRoot>(); // Each project's folder as its last engine opened it (`rootOf`, #626).
    const bindings = new ProjectBindings((p) => byId.get(p.engine.projectId) === p, (id) => touch(id)); // Sessions' (U2 stage 3 Task 11).

    yield* Effect.addFinalizer(() =>
      Effect.suspend(() => {
        closed = true;
        const closes = Effect.forEach(
          [...byId.values()],
          (p) =>
            // Waiting for the project lock means no commit is in flight when the engine closes.
            p.locks.project(
              Effect.promise(() => {
                p.release?.();
                p.release = () => {};
                return p.engine.close().catch(() => undefined);
              }),
            ),
          { discard: true },
        );
        // And the closes already under way (an idle close, `project.close`, an eviction).
        return Effect.andThen(closes, Effect.promise(() => Promise.all([...closingDirs.values()])));
      }),
    );

    const shuttingDown = () => finError("SERVER_SHUTTING_DOWN", "finisherd is shutting down", {}, "retry once the server is back");

    const onEngineEvent = (p: OpenProject, json: string, seq: number): void => {
      if (byId.get(p.engine.projectId) !== p) return;
      if (routeEngineEvent(hubs, p, json, seq, evict) === "rebuilt" && onRebuilt !== undefined) queueMicrotask(() => onRebuilt(p.engine.projectId));
    };

    const register = ({ engine, root }: { engine: Engine; root: TrustedRoot }, dir: string, name?: string): OpenProject => {
      if (closed) {
        void engine.close().catch(() => undefined);
        throw shuttingDown();
      }
      const existing = byId.get(engine.projectId);
      if (existing) {
        // Same project reached through another path string (a link): keep the first engine; the
        // second one only read (LEASE_HELD). A move was handled before opening (`relocation`).
        void engine.close().catch(() => undefined);
        byDir.set(dir, existing.engine.projectId);
        return existing;
      }
      epochs += 1;
      const project: OpenProject = { engine, epoch: epochs, dir, locks: makeBranchLocks(), active: 0, lastUsed: Date.now(), retired: false };
      byId.set(engine.projectId, project);
      closedHere.delete(engine.projectId);
      byDir.set(dir, engine.projectId);
      roots.set(engine.projectId, root);
      index.touch(engine.projectId, dir, name);
      engine.onEvent((json, seq) => onEngineEvent(project, json, seq));
      pushRoots(project, rootDirs);
      bindings.attachAll(project);
      if (libraryUse !== undefined) holdLibraries(project, libraryUse, rootDirs);
      if (onOpened !== undefined) queueMicrotask(() => onOpened(engine.projectId));
      onRootsChanged?.();
      return project;
    };

    /**
     * Forgets a dead engine so the next `get`/`open` reopens the project from disk. Its
     * subscribers end with `ENGINE_CLOSED`: nothing would feed them now, and the events it
     * still had queued (a rewind, maybe) are lost, so they are treated like a rebuild.
     */
    const evict = (p: OpenProject): void => {
      void forget(p, "evicted").catch(() => undefined);
    };

    /**
     * Unregisters `p`, ends its streams and closes its engine (after its in-flight calls).
     * `moved`: its folder is elsewhere now and reopens there at once, so its streams go on.
     */
    const forget = (p: OpenProject, reason: "evicted" | "closed" | "moved"): Promise<void> => {
      const id = p.engine.projectId;
      if (byId.get(id) !== p) return Promise.resolve();
      byId.delete(id);
      p.retired = reason !== "evicted";
      if (reason === "closed") closedHere.set(id, p.dir);
      onRootsChanged?.();
      const dirs = new Set([p.dir]);
      for (const [dir, pid] of byDir) {
        if (pid !== id) continue;
        byDir.delete(dir);
        dirs.add(dir);
      }
      if (reason !== "moved") {
        hubs.endAll(id, 0, () => engineEvicted(id, reason));
        hubs.endEvents(id, engineEvicted(id, reason));
      }
      p.release?.();
      p.release = () => {};
      bindings.detach(p);
      const closing = p.engine.close();
      const settled = closing.then(
        () => undefined,
        () => undefined,
      );
      for (const dir of dirs) closingDirs.set(dir, settled);
      void settled.then(() => {
        for (const dir of dirs) if (closingDirs.get(dir) === settled) closingDirs.delete(dir);
      });
      return closing;
    };

    /** `project.close` and the idle close: under the project lock, so no commit is in flight. */
    const closeProject = (p: OpenProject, onlyIfIdle: boolean): Effect.Effect<boolean, FinError> =>
      p.locks.project(
        Effect.suspend(() => {
          if (byId.get(p.engine.projectId) !== p) return Effect.succeed(false);
          if (onlyIfIdle && !idle(p, Date.now())) return Effect.succeed(false);
          return Effect.as(attempt(() => forget(p, "closed")), true);
        }),
      );

    const idle = (p: OpenProject, now: number): boolean =>
      p.active === 0 && !hubs.holds(p.engine.projectId) && !bindings.holds(p.engine.projectId) && now - p.lastUsed >= idleCloseMs;

    /** Marks `p` used now, e.g. when its last subscriber left. */
    const touch = (projectId: string): void => {
      const p = byId.get(projectId);
      if (p !== undefined) p.lastUsed = Date.now();
    };

    if (idleCloseMs > 0) {
      const sweep = setInterval(() => {
        const now = Date.now();
        for (const p of byId.values()) if (idle(p, now)) Effect.runFork(Effect.ignore(closeProject(p, true)));
      }, Math.min(idleCloseMs, 60_000));
      sweep.unref();
      yield* Effect.addFinalizer(() => Effect.sync(() => clearInterval(sweep)));
    }

    /** `effect` counted as a call in flight on `p` (the idle close waits for it). */
    const using = <A>(p: OpenProject, effect: Effect.Effect<A, FinError>): Effect.Effect<A, FinError> =>
      Effect.ensuring(
        Effect.andThen(Effect.sync(() => void (p.active += 1)), effect),
        Effect.sync(() => void ((p.active -= 1), (p.lastUsed = Date.now()))),
      );

    /** One engine call on `p`; a panic or a dead engine evicts `p`. */
    const engineCall = <A>(p: OpenProject, f: (engine: Engine, roots: string) => Promise<string>): Effect.Effect<A, FinError> =>
      Effect.tapError(attemptJson<A>(() => f(p.engine, JSON.stringify(rootsFor(p.dir, rootDirs)))), (e) => Effect.sync(() => (isEngineDead(e) ? evict(p) : undefined)));

    /**
     * `effect` (an engine call on `p`) once the registry's own long call on `p` (`locked`) is
     * over; one that met its `ENGINE_BUSY` anyway (sent just before it took the store) runs again
     * after it. A client never meets the `ENGINE_BUSY` of a long call it did not ask for (#363:
     * the matte sweep at every open); a client's own long call's (D4) stays its answer.
     */
    const afterOwnLong = <A>(p: OpenProject, effect: Effect.Effect<A, FinError>): Effect.Effect<A, FinError> =>
      Effect.suspend(() => {
        const own = p.ownLong;
        const seen = p.ownLongs ?? 0;
        return Effect.catchIf(
          own === undefined ? effect : Effect.andThen(Effect.promise(() => own), effect),
          (e) => isBusy(e) && (p.ownLong !== undefined || (p.ownLongs ?? 0) !== seen),
          () => afterOwnLong(p, effect),
        );
      });

    /** `effect` as the registry's own long call on `p` (`afterOwnLong`); the commit lock keeps one at a time. */
    const asOwnLong = <A>(p: OpenProject, effect: Effect.Effect<A, FinError>): Effect.Effect<A, FinError> =>
      Effect.suspend(() => {
        let over = (): void => undefined;
        const mine = new Promise<void>((r) => (over = r));
        p.ownLong = mine;
        p.ownLongs = (p.ownLongs ?? 0) + 1;
        return Effect.ensuring(
          effect,
          Effect.sync(() => {
            if (p.ownLong === mine) p.ownLong = undefined;
            over();
          }),
        );
      });

    /** An engine call on `p`, after the registry's own long call (`afterOwnLong`); a panic or a dead engine evicts `p`. */
    const call = <A>(p: OpenProject, f: (engine: Engine, roots: string) => Promise<string>): Effect.Effect<A, FinError> =>
      using(p, afterOwnLong(p, engineCall<A>(p, f)));


    /**
     * `f` on the open project; when the registry closed the engine under it (between `get` and
     * the call: a closed engine refuses a call before doing anything), once more on a reopened one.
     */
    const withOpen = <A>(projectId: string, f: (p: OpenProject) => Effect.Effect<A, FinError>): Effect.Effect<A, FinError> =>
      Effect.flatMap(get(projectId), (p) =>
        Effect.catchIf(f(p), (e) => p.retired && closedUnder(e), () => Effect.flatMap(get(projectId), f)),
      );

    const openDir = (dir: string, relocate: boolean, expected?: string): Promise<OpenProject> => {
      if (closed) return Promise.reject(shuttingDown());
      const id = byDir.get(dir);
      const known = id === undefined ? undefined : byId.get(id);
      if (known) {
        if (expected !== undefined && known.engine.projectId !== expected) return Promise.reject(changed(dir, expected));
        index.touch(known.engine.projectId, known.dir);
        return Promise.resolve(known);
      }
      // The store checks the folder still holds `expected` before it locks or leases anything;
      // a closing engine of the folder lets go of its lease and database first.
      const start = () =>
        (closingDirs.get(dir) ?? Promise.resolve())
          .then(() => relocation(dir, relocate, expected))
          .then(async (moved) => {
            if (moved !== undefined) return moved;
            const { engine, root } = await openTrusted(dir, () => Engine.open(serverData, dir, { relocate, ...(expected === undefined ? {} : { expectId: expected }) }), false, openedForTest);
            // And again before `register`: a project other than the one checked is never taken on.
            if (expected !== undefined && engine.projectId !== expected) {
              await engine.close().catch(() => undefined); // Closed before a retry opens the project again (#626).
              throw changed(dir, expected);
            }
            return register({ engine, root }, dir);
          });
      return opening.run(dir, expected, start, changed, () => openDir(dir, relocate, expected));
    };

    /**
     * The project `dir` holds, when it is open here at another folder it was moved from (review
     * #32), taken on at `dir`; `undefined` otherwise. Decided before any engine opens at `dir`:
     * a second engine of the project, open while the first lets go, would take its lease. One
     * relocation per project at a time: another path to the new folder joins it.
     */
    const relocation = async (dir: string, relocate: boolean, expected: string | undefined): Promise<OpenProject | undefined> => {
      const id = await projectIdIn(dir);
      if (id === undefined || (expected !== undefined && id !== expected)) return undefined;
      const old = byId.get(id);
      if (relocating.has(id) || old === undefined) return relocating.get(id);
      if (!(await movedFrom(old.dir, dir, id))) return relocating.get(id);
      if (relocating.has(id) || byId.get(id) !== old) return relocating.get(id);
      const next = relocated(old, dir, relocate).finally(() => relocating.delete(id));
      relocating.set(id, next);
      return next;
    };

    /**
     * The old folder's engine has lost its lease (its check reads the old path). The index
     * records `dir` first (a call in between waits for this open), the old engine closes after
     * its in-flight calls (streams go on: same project, same history) and the project reopens
     * at `dir`, writable. A reopen that
     * fails ends the streams (`ENGINE_CLOSED {reason: closed}`) and leaves the project closed
     * here, at `dir`: the next call reopens it.
     */
    const relocated = async (old: OpenProject, dir: string, relocate: boolean): Promise<OpenProject> => {
      const id = old.engine.projectId;
      index.touch(id, dir);
      for (const [folder, made] of created) if (made.projectId === id) created.delete(folder);
      await Effect.runPromise(old.locks.project(Effect.promise(() => forget(old, "moved").catch(() => undefined))));
      // An eviction that raced this one closes without the lock: its lease must be let go too.
      await (closingDirs.get(old.dir) ?? Promise.resolve());
      try {
        if (closed) throw shuttingDown();
        return register(await openTrusted(dir, () => Engine.open(serverData, dir, { relocate, expectId: id }), false, openedForTest), dir);
      } catch (e) {
        if (!closed && !byId.has(id)) {
          closedHere.set(id, dir);
          onRootsChanged?.();
          hubs.endAll(id, 0, () => engineEvicted(id, "closed"));
          hubs.endEvents(id, engineEvicted(id, "closed"));
        }
        throw e;
      }
    };

    const ref = (p: OpenProject): Effect.Effect<ProjectRef, FinError> =>
      Effect.map(
        call<number>(p, async (e) => String(await e.head(MAIN))),
        (rev) => ({ projectId: p.engine.projectId, rev }),
      );

    /** An open project by id; after a restart or eviction it is reopened from the `app.db` index. */
    const get = (projectId: string): Effect.Effect<OpenProject, FinError> =>
      Effect.suspend(() => {
        const open = byId.get(projectId);
        if (open) return Effect.succeed(open);
        if (closed) return Effect.fail(shuttingDown());
        const dir = index.dirOf(projectId);
        if (dir === undefined) {
          return Effect.fail(
            finError("PROJECT_NOT_FOUND", `no project with id ${projectId}`, { projectId }, "open the project by its directory first"),
          );
        }
        return Effect.flatMap(attempt(() => openDir(dir, false, projectId)), (p) =>
          p.engine.projectId === projectId
            ? Effect.succeed(p)
            : Effect.fail(
                finError("PROJECT_NOT_FOUND", `project ${projectId} is no longer at ${dir}`, { projectId, dir }, "open the project by its directory"),
              ),
        );
      });

    /** `f` on the engine of `projectId`, its JSON answer parsed. */
    const on = <A>(projectId: string, f: (engine: Engine, roots: string) => Promise<string>): Effect.Effect<A, FinError> =>
      withOpen(projectId, (p) => call<A>(p, f));

    /** `f` on the engine open now, never reopening the project (an op stream's later reads, NODE-9); waits for a relocation. */
    const onOpen = <A>(projectId: string, f: (engine: Engine, roots: string) => Promise<string>): Effect.Effect<A, FinError> =>
      Effect.suspend(() => {
        const p = byId.get(projectId);
        if (p !== undefined) return Effect.catchIf(call<A>(p, f), (e) => p.retired && closedUnder(e), () => onOpen<A>(projectId, f));
        const moving = relocating.get(projectId);
        if (moving !== undefined) return Effect.flatMap(attempt(() => moving), (q) => call<A>(q, f));
        return Effect.fail(engineEvicted(projectId, closedHere.has(projectId) ? "closed" : "evicted"));
      });

    /** The reads at a branch id on the engine open now (`whileOpen`). */
    const openReads = branchReads((_id, branch) => Effect.succeed(branch), onOpen);

    /** The status and the last event it covers, from the engine that read it (`project.events`). */
    const statusAt = (projectId: string): Effect.Effect<StatusAt, FinError> =>
      withOpen(projectId, (p) =>
        Effect.map(call<{ status: ProjectStatusView; seq: number }>(p, (e) => e.statusAt()), (r) => ({ status: r.status, seq: r.seq, source: p.epoch })),
      );

    /** The id a branch reference names (`BRANCH_NOT_FOUND` when none does); `main` needs no call. */
    const resolveBranch = (projectId: string, branch: string): Effect.Effect<string, FinError> =>
      branch === MAIN ? Effect.succeed(MAIN) : on<string>(projectId, (e) => e.resolveBranch(branch));

    /**
     * The id `r` (a name or an id) names now, for its lock: an id needs no engine call (no
     * branch name reads as an id, fin-core `name_rules`); a name is resolved after the
     * registry's own long call (`pastOwnLong`), never keyed by itself because the engine was
     * busy. One that names no branch locks as written (the engine refuses the call).
     */
    const lockId = (p: OpenProject, r: string): Effect.Effect<string, FinError> =>
      r === MAIN || BRANCH_ID.test(r)
        ? Effect.succeed(r.toLowerCase())
        : Effect.catchIf(
            attemptJson<string>(() => pastOwnLong(p, () => p.engine.resolveBranch(r))),
            (e) => e.code === "BRANCH_NOT_FOUND" || e.code === "BRANCH_AMBIGUOUS",
            () => Effect.succeed(r),
          );

    /**
     * `effect` under `p`'s locks of the branches `refs` name (U2 stage 3 Task 10), each by its
     * id (`lockId`), so a name and an id of one branch share its lock. A name that names
     * another branch once the locks are held (a rename between) takes the locks again, at most
     * twice; then the call runs (the engine answers it).
     */
    const underBranches =
      (p: OpenProject, refs: ReadonlyArray<string>) =>
      <A>(effect: Effect.Effect<A, FinError>): Effect.Effect<A, FinError> => {
        const ids = Effect.forEach(refs, (r) => lockId(p, r));
        const same = (a: ReadonlyArray<string>, b: ReadonlyArray<string>) => a.length === b.length && a.every((x, i) => x === b[i]);
        const once = (n: number): Effect.Effect<A, FinError> =>
          Effect.flatMap(ids, (held) =>
            Effect.flatMap(
              p.locks.branches(held)(
                Effect.flatMap(refs.every((r) => r === MAIN || BRANCH_ID.test(r)) ? Effect.succeed(held) : ids, (now) =>
                  same(held, now) || n >= 2 ? Effect.map(effect, (value) => ({ value })) : Effect.succeed(undefined),
                ),
              ),
              (out) => (out === undefined ? once(n + 1) : Effect.succeed(out.value)),
            ),
          );
        return once(0);
      };

    /** `reservedTxId`'s refusal of a request (none: it passes). */
    const reserved = (request: unknown): Effect.Effect<void, FinError> => {
      const refused = reservedTxId?.(request);
      return refused === undefined ? Effect.void : Effect.fail(refused);
    };

    /** A history call's locks: its branches (`historyBranches`), or the project lock for a call that names none to lock (`recover`). */
    const underHistory =
      (p: OpenProject, op: HistoryOp, payload: HistoryPayload) =>
      <A>(effect: Effect.Effect<A, FinError>): Effect.Effect<A, FinError> => {
        const refs = historyBranches(op, payload);
        return refs === undefined ? p.locks.project(effect) : underBranches(p, refs)(effect);
      };

    return {
      create: (dir, name, rate, idemKey) =>
        Effect.suspend(() => {
          if (closed) return Effect.fail(shuttingDown());
          const abs = resolve(dir);
          const once = async (): Promise<OpenProject> => {
            // A retry of a create this process made, its engine still open: that engine is the
            // answer (no second engine opened). Anything else goes to fin-store, which opens
            // the project for a matching key or refuses (PROJECT_EXISTS, IDEM_KEY_REUSED).
            const made = created.get(abs);
            const open = made === undefined ? undefined : byId.get(made.projectId);
            if (open && idemKey !== undefined && made?.idemKey === idemKey && made.name === name && made.rate === rate) {
              return open;
            }
            const p = register(await openTrusted(abs, () => Engine.create(serverData, abs, name, rate, { idemKey }), true, openedForTest), abs, name);
            if (idemKey !== undefined) created.set(abs, { idemKey, name, rate, projectId: p.engine.projectId });
            return p;
          };
          // One create per folder at a time, so a concurrent retry finds the first one's engine.
          const next = (creating.get(abs) ?? Promise.resolve()).catch(() => undefined).then(once);
          creating.set(abs, next);
          next
            .finally(() => {
              if (creating.get(abs) === next) creating.delete(abs);
            })
            .catch(() => undefined);
          return Effect.flatMap(
            attempt(() => next),
            ref,
          );
        }),

      open: (dir, relocate = false, expect = {}) =>
        Effect.suspend(() => {
          if (expect.attachOnly === true && expect.projectId !== undefined) {
            const p = byId.get(expect.projectId);
            // Closed here by the registry: attaching reopens it, as any call would.
            if (p === undefined && closedHere.has(expect.projectId)) return Effect.flatMap(get(expect.projectId), ref);
            if (p === undefined) {
              const fix = "open the project by its folder again";
              return Effect.fail(finError("PROJECT_NOT_FOUND", `project ${expect.projectId} is not open here`, { projectId: expect.projectId, dir }, fix));
            }
            return ref(p);
          }
          return Effect.flatMap(attempt(() => openDir(resolve(dir), relocate, expect.projectId)), ref);
        }),

      commit: (projectId, tx, generation, meta, reach, dryRun = false) =>
        withOpen(projectId, (p) =>
          using(p, Effect.andThen(Effect.andThen(reserved(tx), (dryRun ? commitGate?.dry : commitGate)?.(projectId, rootsFor(p.dir, rootDirs), tx, reach) ?? Effect.void), underBranches(p, [txBranch(tx)])(
            Effect.uninterruptible(
              Effect.map(
                call<Written<CommitAnswer>>(p, (e) =>
                  (dryRun ? e.planCommit : e.commit).call(e, JSON.stringify(tx), generation === undefined ? undefined : JSON.stringify(generation), writeMetaJson(meta)),
                ),
                (written) => publishResult(hubs, projectId, written, dryRun, (c) => onCommitted?.(projectId, c)),
              ),
            ),
          ))),
        ),

      snapshot: (projectId, requested) =>
        Effect.flatMap(resolveBranch(projectId, requested), (branch) => on(projectId, (e) => e.snapshot(branch))),

      snapshotAt: (projectId, requested, rev) =>
        Effect.flatMap(resolveBranch(projectId, requested), (branch) => on(projectId, (e) => e.snapshotAt(branch, rev))),

      branches: (projectId, all) =>
        Effect.map(on<BranchView[]>(projectId, (e) => e.branches(all)), (branches) => ({ branches })),

      history: <O extends HistoryOp>(projectId: string, op: O, payload: HistoryPayload, meta?: CallMeta) =>
        withOpen(projectId, (p) =>
          using(p, Effect.andThen(reserved(payload), underHistory(p, op, payload)(
            Effect.uninterruptible(
              Effect.map(
                call<Written<HistoryResults[O]>>(p, (e) => callEngine(e, op, payload, meta)),
                (written) => publishResult(hubs, projectId, written, payload.dryRun === true, (c) => onCommitted?.(projectId, c)),
              ),
            ),
          ))),
        ),

      subscribe: (projectId, requested, fromRev, generation, source) =>
        opStream({ hubs, resolveBranch, on, onOpen, released: () => touch(projectId) }, projectId, requested, fromRev, generation, source),

      events: (projectId) => projectEvents({ hubs, capacity: hubCapacity, statusAt, released: () => touch(projectId) }, projectId),
      close: (projectId) =>
        Effect.suspend(() => {
          const p = byId.get(projectId);
          return Effect.map(p === undefined ? Effect.succeed(false) : closeProject(p, false), (closed) => ({ closed }));
        }),
      status: (projectId) => on<ProjectStatusView>(projectId, (e) => e.status()),
      takeover: (projectId, confirm, branch) => on<ProjectStatusView>(projectId, (e) => e.takeover(confirm, branch)),
      verify: (projectId) => on<VerifyReport>(projectId, (e) => e.verify()),
      rebuild: (projectId) => on<RebuildReport>(projectId, (e) => e.rebuild()),
      compact: (projectId) => on<CompactReport>(projectId, (e) => e.compact()),
      txGet: (projectId, txId) => on<TxGetResult>(projectId, async (e) => (await e.txGet(txId)) ?? "null"),
      acknowledgeRewind: (projectId, requested, generation, meta) =>
        Effect.flatMap(resolveBranch(projectId, requested), (branch) =>
          on<boolean>(projectId, async (e) => String(await e.acknowledgeRewind(branch, generation, metaJson(meta)))),
        ),
      acknowledgeSalvage: (projectId, copy, meta) => on<boolean>(projectId, async (e) => String(await e.acknowledgeSalvage(copy, metaJson(meta)))),
      ensure: (projectId) => Effect.asVoid(get(projectId)),
      bind: (projectId, branch) => withOpen(projectId, (p) => using(p, attempt(() => bindings.add(p, branch)))),
      isOpen: (projectId) => byId.has(projectId) || closedHere.has(projectId),
      dirOf: (projectId) => byId.get(projectId)?.dir ?? closedHere.get(projectId),
      rootsOf: (projectId) => {
        const dir = byId.get(projectId)?.dir ?? closedHere.get(projectId);
        return dir === undefined ? undefined : rootsFor(dir, rootDirs);
      },
      rootsChanged: () => {
        for (const p of byId.values()) pushRoots(p, rootDirs);
        onRootsChanged?.();
      },
      rootOf: (projectId) => Effect.flatMap(Effect.suspend(() => (roots.has(projectId) ? Effect.void : get(projectId))), () => Effect.sync(() => roots.get(projectId))),
      openDirs: () => [...byId.values()].map((p) => p.dir).concat([...closedHere.values()]),
      knownDirs: () => [...new Set([...byId.values()].map((p) => p.dir).concat([...closedHere.values()], closed ? [] : index.dirs()))],
      indexedDirOf: (projectId) => (closed ? undefined : index.dirOf(projectId)),
      listing: () => (closed ? undefined : { index, live: (id: string) => byId.has(id) }),
      resolveBranch,
      whileOpen: {
        snapshot: (projectId, branch) => onOpen(projectId, (e) => e.snapshot(branch)),
        onBranch: openReads.onBranch,
        prepareMediaJob: openReads.prepareMediaJob,
      },
      on,
      locked: (projectId, f) =>
        Effect.suspend(() => {
          const p = byId.get(projectId);
          if (p === undefined) return Effect.fail(engineEvicted(projectId, closedHere.has(projectId) ? "closed" : "evicted"));
          return using(p, p.locks.project(Effect.uninterruptible(asOwnLong(p, engineCall(p, (e) => f(e))))));
        }),
      ...branchReads(resolveBranch, on),

      hubCount: () => hubs.size,
      engineOf: (projectId) => byId.get(projectId)?.engine,
    } satisfies ProjectRegistryShape;
  });
}

export function layerProjectRegistry(serverData: string, options?: RegistryOptions): Layer.Layer<ProjectRegistry> {
  return Layer.effect(ProjectRegistry, makeProjectRegistry(serverData, options));
}
