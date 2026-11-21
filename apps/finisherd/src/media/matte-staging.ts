// The matte producers' staging folders (`<server-data>/media/mattes/<producer job>/`, 6D Task 17
// review S4): up to 64 GiB each, so none outlives its use.
// - A matte job's staging goes when the job ends, however it ends (`onDone`): `prepare` already
//   removed it after a successful copy, so this covers a failed prepare, a cancel and a failure
//   before prepare ran.
// - A staging no matte job takes (the producer failed or timed out, the matte submit failed, or
//   it was answered by another job of its key's scope, #351) is `release`d by the RPC: removed once
//   its producer has ended (at once when it has).
// - At start, `sweep` removes every staging no unfinished job names: no RPC survives a restart,
//   so an unfinished producer's staging is released too.
import { readdir, rm } from "node:fs/promises";
import { join } from "node:path";
import type { JobView } from "@finisher/contracts";
import { Effect } from "effect";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_MATTE_ENCODE, MEDIA_TEST_MATTE_PRODUCER, TX_ID, matteStaging } from "../jobs/kinds/media.matteEncode.ts";

export interface MatteStagings {
  /** The staging of `producer` is not taken by any matte job: removed once the producer ended. */
  release(producer: string): void;
  /** Removes every staging no unfinished job names (at start). */
  sweep(): Promise<void>;
  /** Stops listening (tests). */
  close(): void;
}

const UNFINISHED = ["queued", "running", "paused"] as const;

const producerOf = (job: JobView): string | undefined => {
  const p = (job.params as { producer?: unknown } | null)?.producer;
  return typeof p === "string" && TX_ID.test(p) ? p : undefined;
};

export function matteStagings(engine: Pick<JobEngine, "onDone" | "get" | "list">, serverData: string, log: (message: string) => void = () => undefined): MatteStagings {
  const released = new Set<string>();
  const remove = (producer: string): Promise<void> =>
    rm(matteStaging(serverData, producer), { recursive: true, force: true }).catch((e: unknown) => log(`matte staging ${producer} was not removed: ${String(e)}`));
  const stop = engine.onDone((job) => {
    if (job.kind === MEDIA_MATTE_ENCODE) {
      const p = producerOf(job);
      if (p !== undefined) void remove(p);
    } else if (job.kind === MEDIA_TEST_MATTE_PRODUCER && released.delete(job.id)) {
      void remove(job.id);
    }
  });
  const unfinished = (kind: string): JobView[] => {
    const out: JobView[] = [];
    let cursor: string | undefined;
    do {
      const page = engine.list({ kind, state: [...UNFINISHED], limit: 500, ...(cursor === undefined ? {} : { cursor }) });
      out.push(...page.jobs);
      cursor = page.next;
    } while (cursor !== undefined);
    return out;
  };
  return {
    release(producer) {
      if (!TX_ID.test(producer)) return;
      // Marked first: a producer ending now is seen by `onDone` or by the check below.
      released.add(producer);
      const ended = () => {
        if (released.delete(producer)) void remove(producer);
      };
      void Effect.runPromise(engine.get(producer)).then((v) => (v.finishedAt === undefined ? undefined : ended()), ended);
    },
    async sweep() {
      // The unfinished producers first, whether or not a staging exists yet: one that stages
      // after the sweep is still released when it ends (review S5).
      const taken = new Set(unfinished(MEDIA_MATTE_ENCODE).flatMap((j) => producerOf(j) ?? []));
      const keep = new Set(taken);
      for (const p of unfinished(MEDIA_TEST_MATTE_PRODUCER)) {
        keep.add(p.id);
        if (!taken.has(p.id)) released.add(p.id);
      }
      const names = await readdir(join(serverData, "media", "mattes")).catch(() => [] as string[]);
      await Promise.all(names.filter((n) => !keep.has(n)).map(remove));
    },
    close: stop,
  };
}
