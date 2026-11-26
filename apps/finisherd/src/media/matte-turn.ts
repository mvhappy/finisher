// One project's matte work runs one at a time (6D Task 17 review B1, #363): the matte hook's
// lookup, placement and commit (`jobs/kinds/media.matteEncode.ts`), and the orphan sweep at open
// (`matte-sweep.ts`). A replayed hook that reuses an existing orphan (`Engine.placeMatte`,
// `created: false`) leaves its times as they were, so the sweep's age rule does not protect that
// file; the turn does. A promise chain per project, in this process.
import { Effect } from "effect";

const turns = new Map<string, Promise<void>>();

/** `effect` once every earlier turn of `projectId` has ended; the next one waits for it. */
export function matteTurn<A, E>(projectId: string, effect: Effect.Effect<A, E>): Effect.Effect<A, E> {
  return Effect.suspend(() => {
    const before = turns.get(projectId) ?? Promise.resolve();
    let release = (): void => undefined;
    const mine = new Promise<void>((r) => (release = r));
    const tail = before.then(() => mine);
    turns.set(projectId, tail);
    return Effect.promise(() => before).pipe(
      Effect.andThen(effect),
      Effect.ensuring(
        Effect.sync(() => {
          release();
          if (turns.get(projectId) === tail) turns.delete(projectId);
        }),
      ),
    );
  });
}
