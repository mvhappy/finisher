// A project's commit locks, one per branch (U2 stage 3 Task 10, (a′); sub-project 4 spec §4.9.7
// check 1, D1): writes to different branches no longer queue behind each other in finisherd;
// writes to one branch stay serial (commit + publish, so its hub sees revs in commit order).
//
// Lock order: the project lock first, then each branch lock in id order (`main`, then by number
// and tag, the bare id first), then the engine (whose writer and mutex the engine takes itself).
// A per-branch holder holds the project lock shared; a call with no branch to name (a close, a
// move, the registry's own long call, a recovery) holds it exclusively, so it waits for every
// per-branch holder and they for it. Each lock serves waiters in arrival order, so an exclusive
// waiter is not starved by a stream of shared ones.
import { Effect } from "effect";

type Mode = "shared" | "exclusive";

interface Waiter {
  readonly mode: Mode;
  readonly grant: () => void;
}

/** A first-come, first-served lock with shared and exclusive holders. */
class FifoLock {
  #shared = 0;
  #exclusive = false;
  readonly #queue: Waiter[] = [];

  get idle(): boolean {
    return this.#shared === 0 && !this.#exclusive && this.#queue.length === 0;
  }

  /** Whether any holder or waiter is here (for tests: the lock in use). */
  get busy(): boolean {
    return !this.idle;
  }

  enqueue(w: Waiter): void {
    this.#queue.push(w);
    this.#pump();
  }

  /** Removes `w` if it is still waiting: whether it was. */
  cancel(w: Waiter): boolean {
    const i = this.#queue.indexOf(w);
    if (i < 0) return false;
    this.#queue.splice(i, 1);
    this.#pump();
    return true;
  }

  release(mode: Mode): void {
    if (mode === "exclusive") this.#exclusive = false;
    else this.#shared -= 1;
    this.#pump();
  }

  #pump(): void {
    for (;;) {
      const head = this.#queue[0];
      if (head === undefined || this.#exclusive) return;
      if (head.mode === "exclusive" && this.#shared > 0) return;
      this.#queue.shift();
      if (head.mode === "exclusive") this.#exclusive = true;
      else this.#shared += 1;
      head.grant();
    }
  }
}

/** A branch id's place in lock order (fin-core `branch::order_key`). */
export function branchOrderKey(id: string): [number, number, string, string] {
  if (id === "main") return [0, 0, "", id];
  const m = /^br(\d+)(?:_([0-9a-z]+))?$/.exec(id);
  if (m !== null) return [1, Number(m[1]), m[2] ?? "", id];
  return [2, 0, "", id];
}

/** `ids` once each, in lock order. */
export function inIdOrder(ids: Iterable<string>): string[] {
  const cmp = (a: string, b: string): number => {
    const [x, y] = [branchOrderKey(a), branchOrderKey(b)];
    for (let i = 0; i < 4; i++) if (x[i] !== y[i]) return x[i]! < y[i]! ? -1 : 1;
    return 0;
  };
  return [...new Set(ids)].sort(cmp);
}

/** A project's commit locks (module docs). */
export interface BranchLocks {
  /** Runs `effect` holding the project lock shared and the lock of each of `branches` (ids). */
  readonly branches: (branches: ReadonlyArray<string>) => <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.Effect<A, E, R>;
  /** Runs `effect` holding the project lock exclusively: no per-branch holder runs meanwhile. */
  readonly project: <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.Effect<A, E, R>;
  /** Whether `branch`'s lock is held or waited for (tests). */
  readonly busy: (branch: string) => boolean;
}

export function makeBranchLocks(): BranchLocks {
  const project = new FifoLock();
  const byBranch = new Map<string, FifoLock>();
  const lockOf = (b: string): FifoLock => {
    let l = byBranch.get(b);
    if (l === undefined) byBranch.set(b, (l = new FifoLock()));
    return l;
  };
  const forget = (b: string, l: FifoLock): void => {
    if (l.idle && byBranch.get(b) === l) byBranch.delete(b);
  };

  /** Takes each step in order (each waits for the one before); resolves to the release of all. */
  const takeAll = (steps: ReadonlyArray<readonly [FifoLock, Mode, string | undefined]>): Effect.Effect<() => void> =>
    Effect.callback<() => void>((resume) => {
      const held: Array<readonly [FifoLock, Mode, string | undefined]> = [];
      let waiting: { lock: FifoLock; w: Waiter } | undefined;
      let released = false;
      const releaseAll = (): void => {
        if (released) return;
        released = true;
        for (const [l, m] of held.reverse()) l.release(m);
        for (const [l, , b] of steps) if (b !== undefined) forget(b, l);
      };
      const next = (i: number): void => {
        const step = steps[i];
        if (step === undefined) {
          waiting = undefined;
          resume(Effect.succeed(releaseAll));
          return;
        }
        const [lock, mode] = step;
        const w: Waiter = {
          mode,
          grant: () => {
            held.push(step);
            next(i + 1);
          },
        };
        waiting = { lock, w };
        lock.enqueue(w);
      };
      next(0);
      // Interrupted while waiting: stop waiting and let go of what was taken.
      return Effect.sync(() => {
        if (waiting !== undefined) waiting.lock.cancel(waiting.w);
        releaseAll();
      });
    });

  /** `effect` under the locks of `steps`: the wait may be interrupted, the effect's release not. */
  const under =
    (steps: () => ReadonlyArray<readonly [FifoLock, Mode, string | undefined]>) =>
    <A, E, R>(effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> =>
      Effect.uninterruptibleMask((restore) =>
        Effect.flatMap(restore(Effect.suspend(() => takeAll(steps()))), (release) => Effect.ensuring(restore(effect), Effect.sync(release))),
      );

  return {
    branches: (branches) => under(() => [[project, "shared", undefined], ...inIdOrder(branches).map((b) => [lockOf(b), "exclusive", b] as const)]),
    project: under(() => [[project, "exclusive", undefined]]),
    busy: (branch) => byBranch.get(branch)?.busy ?? false,
  };
}
