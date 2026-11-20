// The source marks (arch D42, #352): an in-process shared/exclusive mark per `(project, source
// branch)` between the reads that open a `branchReview` item of a source (`review.request`,
// re-derivation's plan-and-open) and the last writer's end that archives it (`archive.ts`).
//
// - **Shared** (`shared`): a count. A request or a re-derivation that finds the source being
//   archived waits for that archive to finish, then takes the mark; it never refuses early, so
//   its own archived check answers exactly (an archive that failed never yields "archived").
//   Re-entrant: a request that asks again under its own mark only raises the count.
// - **Exclusive** (`exclusive`): taken in one synchronous step, only at count 0 and with no
//   other archive, never waited for: the archive is best effort, so a busy source is simply not
//   archived. Released (and its waiters woken) however the archive ends.
import { Effect } from "effect";

interface Mark {
  readers: number;
  /** Set while an archive holds the source; resolved when it ends. */
  archiving?: { readonly done: Promise<void>; readonly end: () => void };
}

export class SourceMarks {
  readonly #marks = new Map<string, Mark>();

  #key = (projectId: string, source: string) => `${projectId}\0${source}`;

  #acquire(key: string): Effect.Effect<void> {
    return Effect.suspend(() => {
      const m = this.#marks.get(key);
      if (m?.archiving !== undefined) {
        const done = m.archiving.done;
        return Effect.andThen(
          Effect.promise(() => done),
          () => this.#acquire(key),
        );
      }
      const mark = m ?? { readers: 0 };
      mark.readers += 1;
      this.#marks.set(key, mark);
      return Effect.void;
    });
  }

  #release(key: string): Effect.Effect<void> {
    return Effect.sync(() => {
      const m = this.#marks.get(key);
      if (m === undefined) return;
      m.readers -= 1;
      if (m.readers <= 0 && m.archiving === undefined) this.#marks.delete(key);
    });
  }

  /** Runs `e` with the source marked shared (waiting out an archive in progress first). */
  shared<A, E>(projectId: string, source: string, e: Effect.Effect<A, E>): Effect.Effect<A, E> {
    const key = this.#key(projectId, source);
    return Effect.acquireUseRelease(this.#acquire(key), () => e, () => this.#release(key));
  }

  /**
   * Runs `e` with the source marked exclusive when, in one synchronous step, nothing holds it
   * and `ready()` is true; else answers `undefined` without running it.
   */
  exclusive<A, E>(projectId: string, source: string, ready: () => boolean, e: Effect.Effect<A, E>): Effect.Effect<A | undefined, E> {
    const key = this.#key(projectId, source);
    // Uninterruptible from the mark to its finalizer: an interruption between the two would
    // leave the source marked for good; `e` itself stays interruptible.
    return Effect.uninterruptibleMask((restore) => Effect.suspend(() => {
      const m = this.#marks.get(key);
      if ((m !== undefined && (m.readers > 0 || m.archiving !== undefined)) || !ready()) return Effect.succeed(undefined);
      let end!: () => void;
      const done = new Promise<void>((r) => (end = r));
      this.#marks.set(key, { readers: 0, archiving: { done, end } });
      return Effect.ensuring(
        restore(e),
        Effect.sync(() => {
          const now = this.#marks.get(key);
          if (now !== undefined) {
            delete now.archiving;
            if (now.readers <= 0) this.#marks.delete(key);
          }
          end();
        }),
      );
    }));
  }

  /** Whether anything holds the source (tests). */
  held(projectId: string, source: string): boolean {
    return this.#marks.has(this.#key(projectId, source));
  }
}
