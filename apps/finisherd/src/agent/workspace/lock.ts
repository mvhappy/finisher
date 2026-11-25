// A project's workspace lock (plan 7G Decision 13, "Races"): placing a workspace file
// (`asset.probe {place}`), the commit handler's placement marks and `workspace gc`'s deletion
// (Task 11) run one at a time per project. One per server, on the agent store's `placements`.
// Placing's copy into staging and its probe run outside the lock (#668), one placing at a time
// per project (`staging`, so scratch disk holds at most one staged file per project), and gc
// never lists a staging file a placing still uses (`inFlight`).
import { Effect } from "effect";

/** One project's serialised section: placement, the commit's placement marks, gc (Task 11). */
export class WorkspaceLock {
  readonly #tails = new Map<string, Promise<void>>();
  readonly #stagingTails = new Map<string, Promise<void>>();
  readonly #inFlight = new Map<string, Set<string>>();

  static async #acquire(tails: Map<string, Promise<void>>, projectId: string): Promise<() => void> {
    const prev = tails.get(projectId) ?? Promise.resolve();
    let release!: () => void;
    const mine = new Promise<void>((r) => (release = r));
    const tail = prev.then(() => mine);
    tails.set(projectId, tail);
    await prev;
    return () => {
      release();
      if (tails.get(projectId) === tail) tails.delete(projectId);
    };
  }

  static #held<A, E, R>(tails: Map<string, Promise<void>>, projectId: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> {
    return Effect.acquireUseRelease(
      Effect.promise(() => WorkspaceLock.#acquire(tails, projectId)),
      () => effect,
      (release) => Effect.sync(release),
    );
  }

  /** `effect` with the project's lock held. */
  with<A, E, R>(projectId: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> {
    return WorkspaceLock.#held(this.#tails, projectId, effect);
  }

  /**
   * `effect` (a placing that stages into `.finisher/tmp/place/<name>` and removes it when done) in
   * the project's staging queue, one at a time; `name` counts as in flight from the call until
   * `effect` ends, waiting in the queue too.
   */
  staging<A, E, R>(projectId: string, name: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> {
    const add = Effect.sync(() => {
      const names = this.#inFlight.get(projectId) ?? new Set<string>();
      names.add(name);
      this.#inFlight.set(projectId, names);
    });
    const drop = Effect.sync(() => {
      const names = this.#inFlight.get(projectId);
      names?.delete(name);
      if (names?.size === 0) this.#inFlight.delete(projectId);
    });
    return Effect.acquireUseRelease(add, () => WorkspaceLock.#held(this.#stagingTails, projectId, effect), () => drop);
  }

  /** The names under `.finisher/tmp/place/` the project's placings use now (gc never lists them). */
  inFlight(projectId: string): ReadonlySet<string> {
    return this.#inFlight.get(projectId) ?? new Set();
  }
}
