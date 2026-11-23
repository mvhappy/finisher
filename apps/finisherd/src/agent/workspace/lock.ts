// A project's workspace lock (plan 7G Decision 13, "Races"): placing a workspace file
// (`asset.probe {place}`), the commit handler's placement marks and `workspace gc`'s deletion
// (Task 11) run one at a time per project. One per server, on the agent store's `placements`.
import { Effect } from "effect";

/** One project's serialised section: placement, the commit's placement marks, gc (Task 11). */
export class WorkspaceLock {
  readonly #tails = new Map<string, Promise<void>>();

  async #acquire(projectId: string): Promise<() => void> {
    const prev = this.#tails.get(projectId) ?? Promise.resolve();
    let release!: () => void;
    const mine = new Promise<void>((r) => (release = r));
    const tail = prev.then(() => mine);
    this.#tails.set(projectId, tail);
    await prev;
    return () => {
      release();
      if (this.#tails.get(projectId) === tail) this.#tails.delete(projectId);
    };
  }

  /** `effect` with the project's lock held. */
  with<A, E, R>(projectId: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> {
    return Effect.acquireUseRelease(
      Effect.promise(() => this.#acquire(projectId)),
      () => effect,
      (release) => Effect.sync(release),
    );
  }
}
