// `ops.subscribe` over the registry's hubs and engine calls: the backlog from the op log, then
// live commits and imports, every rev exactly once and in order, ended by the hub's endings.
//
// Bounded batches (owner decision D6, readiness audit NODE-2): records go out in batches of at
// most `BATCH_RECORDS` records and `BATCH_CHARS` characters of JSON, each batch one RPC chunk
// (one `Chunk` message and one client `Ack`), and the log is read a page of `PAGE_RECORDS` at a
// time, for the backlog and for gap fills alike: never the whole log at once.
import type { CommittedTx } from "@finisher/core-types";
import type { ErrorDetails, FinError, Generation } from "@finisher/contracts";
import { Effect, PubSub, Stream } from "effect";
import type { Engine } from "@finisher/fin-node";
import { retryBusy } from "./busy-retry.ts";
import { finError } from "./errors.ts";
import { type Ending, follower, gapless, type Hubs, type Stamped } from "./hubs.ts";

/** The most records one batch (one RPC chunk) holds. */
export const BATCH_RECORDS = 256;
/**
 * The most JSON characters of records one batch holds (a lone larger record goes alone). At
 * most 3 UTF-8 bytes a character, a batch stays far below the 16 MiB `MAX_FRAME` with the
 * chunk's envelope.
 */
export const BATCH_CHARS = 1 << 20;
/** How long a page read at a new generation waits for the hub's rewind marker, and how often (#320 review). */
const RECONCILE_MS = 250;
const RECONCILE_TRIES = 3;
/** Hub batches a gap recovery takes before it reads the log anyway (#347 review). */
const RECOVER_ROUNDS = 4;
/** The most records one read of the log answers (`opsSinceAt`'s `limit`). */
export const PAGE_RECORDS = BATCH_RECORDS;

/** A rewound history, as the op stream reports it to a subscriber that saw it. */
export function historyRewound(details: ErrorDetails["HISTORY_REWOUND"]): FinError {
  const branch = String(details.branch);
  const message =
    details.reason === undefined
      ? `the history of ${branch} from rev ${String(details.rev)} on was set aside`
      : details.reason === "GENERATION"
        ? `the history of ${branch} was rewound or rebuilt since the caller read it`
        : `the project database was rebuilt (${String(details.reason)}); revs read before may hold something else`;
  return finError("HISTORY_REWOUND", message, details, `read ${branch} again (snapshot.get) and subscribe from that rev`);
}

/**
 * A generation as `HISTORY_REWOUND` names it, the shape fin-store's own refusal has: the rewind
 * count `generation` (left out while unpinned after a rebuild) and the database's `incarnation`;
 * with `expected`, the subscriber's as `expected` and `expectedIncarnation`.
 */
export function rewoundAt(now: Known, expected?: Known): ErrorDetails["HISTORY_REWOUND"] {
  return {
    ...(now.n === undefined ? {} : { generation: now.n }),
    incarnation: now.incarnation,
    ...(expected?.n === undefined ? {} : { expected: expected.n }),
    ...(expected === undefined ? {} : { expectedIncarnation: expected.incarnation }),
  };
}

/**
 * Ends the streams of an evicted engine (its clients reconnect, which reopens it) or of a closed
 * project (`project.close`, or a moved project that did not reopen): subscribing again reopens it
 * at once, so the fix says to do that only to work on it again (NODE-9).
 */
export function engineEvicted(projectId: string, reason: "evicted" | "closed" = "evicted"): FinError {
  return reason === "closed"
    ? finError(
        "ENGINE_CLOSED",
        "the project was closed",
        { projectId, reason },
        "subscribing again reopens the project: do it only to work on it again (project.open, then snapshot.get and ops.subscribe)",
      )
    : finError("ENGINE_CLOSED", "the project's engine stopped; its history may have changed since", { projectId, reason }, "read the project again and subscribe again (that reopens it)");
}

type Read<T> = { generation: Generation; items: T[] };

/**
 * What a stream carries (#320): op records as the log holds them (`ops.subscribe`), or another
 * element read from the log page by page (`patches.subscribe`). `live`: a live hub record goes
 * out as it is; otherwise it only says how far to read, and the page read supplies it, so every
 * element passes the same generation check, order and endings.
 */
export interface StreamSource<T extends { readonly rev: number }> {
  /** One page after `after`: its JSON (`key` holds the elements) and the generation it was read at. */
  /** `want` (#346): the generation the subscriber accounts for and the rev it needs, for a source that shares or caps its reads; op records ignore it. */
  readonly page: (engine: Engine, branch: string, after: number, want?: { readonly generation?: Known | undefined; readonly to?: number | undefined }) => Promise<string>;
  readonly key: string;
  readonly live: boolean;
}

/** `ops.subscribe`'s: the log's records, live ones as they come. */
export const OPS_SOURCE: StreamSource<CommittedTx> = { page: (e, branch, after) => e.opsSinceAt(branch, after, PAGE_RECORDS), key: "ops", live: true };

/**
 * The generation a subscriber accounts for; `n` absent: a rebuild it passed, until its next log
 * read pins it (#347): nothing is sent in between, so a later rewind is checked again.
 */
export type Known = { readonly incarnation: string; readonly n?: number | undefined };

const sameAs = (g: Generation, known: Known): boolean => g.incarnation === known.incarnation && (known.n === undefined || g.n === known.n);
/** A live record's generation is one the subscriber accounts for: the same incarnation, no rewind past `known`. */
const covered = (g: Generation, known: Known): boolean => g.incarnation === known.incarnation && (known.n === undefined || g.n <= known.n);

export interface OpStreamDeps {
  readonly hubs: Hubs;
  readonly resolveBranch: (projectId: string, branch: string) => Effect.Effect<string, FinError>;
  /** An engine call; re-resolves the engine each time and reopens a project that is not open (the subscribe's first read). */
  readonly on: <A>(projectId: string, f: (engine: Engine) => Promise<string>) => Effect.Effect<A, FinError>;
  /**
   * An engine call on the engine open now; never reopens the project (NODE-9: a subscriber's
   * later reads must not reopen a project closed under it). `ENGINE_CLOSED` when none is open.
   */
  readonly onOpen: <A>(projectId: string, f: (engine: Engine) => Promise<string>) => Effect.Effect<A, FinError>;
  /** Called once the stream let go of its channel (the engine's idle clock restarts). */
  readonly released: () => void;
}

/** The first records of `out` that fit one batch (at least one), taken out of it. */
export function takeBatch<T>(out: T[]): [T, ...T[]] {
  let n = 0;
  let chars = 0;
  while (n < out.length && n < BATCH_RECORDS) {
    const size = JSON.stringify(out[n]).length;
    if (n > 0 && chars + size > BATCH_CHARS) break;
    chars += size;
    n += 1;
  }
  return out.splice(0, n) as [T, ...T[]];
}

/** See `ProjectRegistryShape.subscribe`; `source` (#320): what the stream carries, op records by default. */
export function opStream<T extends { readonly rev: number } = CommittedTx>(
  { hubs, resolveBranch, on, onOpen, released }: OpStreamDeps,
  projectId: string,
  requested: string,
  fromRev: number,
  generation: Generation | undefined,
  source: StreamSource<T> = OPS_SOURCE as unknown as StreamSource<T>,
): Stream.Stream<T, FinError> {
  return Stream.unwrap(
    Effect.gen(function* () {
      // Hubs are keyed by id: a name, or `<name>#<id>`, resolves before anything else.
      const branch = yield* resolveBranch(projectId, requested);
      const channel = yield* Effect.acquireRelease(
        Effect.sync(() => hubs.acquireOps(projectId, branch)),
        () =>
          Effect.sync(() => {
            hubs.releaseOps(projectId, branch);
            released();
          }),
      );
      // The generation this subscriber accounts for: the backlog's, then each ending's it
      // passes without being ended (a rewind of revs it never reported).
      let known: Known = { incarnation: "" };
      // Before subscribing: an ending published from now on is seen, as its marker or
      // through the `seq` of any later item. One whose engine event lands after the
      // backlog below was read at its new generation is skipped (`check` gets that
      // generation): the subscriber already reads the new history.
      const check = follower(channel, branch, (e: Ending) => {
        if (e.produces !== undefined) known = e.produces;
      });
      // Subscribe before reading the backlog: a commit landing in between is then
      // both in the backlog and on the hub, and the rev filter below drops the copy.
      const live = yield* PubSub.subscribe(channel.pubsub);
      // Publication numbers since subscribing (no yield in between): an item that shows a gap means
      // the sliding hub dropped some, maybe a commit's only notice (#347): the head is read then.
      const lost = gapless(channel);
      let behind = false;
      /** After a gap: the head to read the log up to once the hub is drained. */
      let recoverTo: number | undefined;
      let recoverRounds = 0;
      // The head is read before the backlog; a rewind landing in between is caught by the
      // generation check below. This first read may reopen the project; every later one is on
      // the engine open now (`onOpen`, NODE-9), and every one re-resolves it.
      // Every read retries a brief ENGINE_BUSY (a long call has the store; NODE-3 review).
      const head = yield* retryBusy(on<number>(projectId, async (e) => String(await e.head(branch))));
      const page = (after: number, expect: Known | undefined, to: number | undefined): Effect.Effect<Read<T>, FinError> =>
        Effect.map(retryBusy(onOpen<Record<string, unknown>>(projectId, (e) => source.page(e, branch, after, { generation: expect, to }))), (r) => ({ generation: r.generation as Generation, items: r[source.key] as T[] }));
      const first = yield* page(fromRev, generation, undefined);
      if (generation !== undefined && !sameAs(first.generation, generation)) {
        return yield* Effect.fail(
          historyRewound({ branch, rev: 0, reason: "GENERATION", ...rewoundAt(first.generation, generation) }),
        );
      }
      if (fromRev > head) {
        return yield* Effect.fail(
          finError(
            "BASE_REV_AHEAD",
            `fromRev ${fromRev} is ahead of the head of ${branch} (rev ${head})`,
            { branch, fromRev, head },
            `subscribe from a rev at most ${head} (snapshot.get reports the head)`,
          ),
        );
      }
      known = first.generation;
      let last = fromRev;
      /** Records read, not sent yet. */
      const out: T[] = [];
      /** Live items taken from the hub, not looked at yet. */
      let inbox: Stamped<CommittedTx>[] = [];
      /** Revs up to this one are read from the log before any further live item: the backlog, then each gap. */
      let fillTo: number | undefined = head > fromRev ? head : undefined;
      /** How the stream ends, once the records read before it have gone out. */
      let ending: FinError | undefined;

      /** `read`'s records above `last` up to `fillTo`; a read at another generation is the ending. */
      const take = (read: Read<T>): FinError | undefined => {
        // After a rebuild (`n` absent) the first read of the same incarnation pins the generation (#347).
        if (known.n === undefined && sameAs(read.generation, known)) known = read.generation;
        if (!sameAs(read.generation, known)) {
          // A log rewound or rebuilt since this subscriber's view holds other history: the
          // stream ends before any of it (its own ending may not have reached the hub yet).
          fillTo = undefined;
          return historyRewound({ branch, rev: 0, reason: "GENERATION", ...rewoundAt(read.generation, known) });
        }
        const to = fillTo ?? last;
        let got = 0;
        for (const m of read.items) {
          if (m.rev <= last || m.rev > to) continue;
          out.push(m);
          last = m.rev;
          got += 1;
        }
        // Done, or the log holds no more of it.
        if (got === 0 || last >= to) fillTo = undefined;
        return undefined;
      };

      /** One live item: an ending ends the stream; the next rev is kept; a gap is filled from the log. */
      const look = (item: Stamped<CommittedTx>): FinError | undefined => {
        const ended = check(item, last, known);
        if (ended !== undefined) return ended;
        if (lost(item)) behind = true;
        const c = item.value;
        if (c === undefined || c.rev <= last) return undefined;
        // Unpinned after a rebuild (#347): never sent from the hub; the log read pins the generation.
        if (known.n === undefined) {
          fillTo = Math.max(fillTo ?? 0, c.rev);
          return undefined;
        }
        if (item.generation !== undefined && !sameAs(item.generation, known)) {
          // NODE-6: a record written at a generation this subscriber has not seen the ending
          // for (a write's answer can reach the loop before the rewind event that preceded it).
          if (!covered(item.generation, known)) {
            return historyRewound({ branch, rev: 0, reason: "GENERATION", ...rewoundAt(item.generation, known) });
          }
          // A record of the history before a rewind this subscriber passed (written before it,
          // delivered after): its rev holds something else now, so the log supplies it.
          fillTo = Math.max(fillTo ?? 0, c.rev);
          return undefined;
        }
        if (c.rev === last + 1 && source.live) {
          out.push(c as unknown as T);
          last = c.rev;
          return undefined;
        }
        // A gap: the sliding hub dropped items for this slow subscriber (or the source reads
        // every element from the log). Filled from the log; a notice met while a read is
        // reconciled never lowers how far to read (#320 review).
        fillTo = Math.max(fillTo ?? 0, c.rev);
        return undefined;
      };

      /** Characters of the elements held: a source read from the log only stops reading at a batch's worth (#320 review). */
      const held = () => (source.live ? 0 : out.reduce((n, m) => n + JSON.stringify(m).length, 0));

      // A page of another generation than `known` (a source read from the log only, #320 review):
      // the rewind behind it may still be on the hub, past every rev reported. The page is held,
      // the hub's items go through `look` as any others (its markers move `known`, waiting up to
      // `RECONCILE_MS` for one); once they account for the page's generation it goes out, before
      // any later item (an ending among them included); otherwise it is read again, at most
      // `RECONCILE_TRIES` times, then the generation check ends the stream. A patch subscriber
      // never sends a patch of a history it has not accounted for; as it reports revs later
      // than an op subscriber, a rewind of revs it has not reported yet does not end it.
      let stale: Read<T> | undefined;
      /** When the held page's wait for the hub ends: one budget per held page, whatever wakes it (#320 review). */
      let staleUntil = 0;
      let mismatches = 0;
      ending = take(first);
      const next: Effect.Effect<[T, ...T[]], FinError> = Effect.gen(function* () {
        for (;;) {
          if (ending !== undefined) return out.length > 0 ? takeBatch(out) : yield* Effect.fail(ending);
          if (out.length >= BATCH_RECORDS || (out.length > 0 && held() >= BATCH_CHARS)) return takeBatch(out);
          if (fillTo !== undefined && stale === undefined) {
            const read = yield* Effect.result(page(last, known, fillTo));
            if (read._tag === "Success" && !source.live && !sameAs(read.success.generation, known) && mismatches < RECONCILE_TRIES) {
              mismatches += 1;
              stale = read.success;
              staleUntil = Date.now() + RECONCILE_MS;
              continue;
            }
            mismatches = 0;
            ending = read._tag === "Success" ? take(read.success) : read.failure;
            continue;
          }
          // The hub dropped items (#347): read the head on the engine open now (never reopening, NODE-9), and the log up to it.
          if (behind && inbox.length === 0 && stale === undefined) {
            behind = false;
            const h = yield* Effect.result(retryBusy(onOpen<number>(projectId, async (e) => String(await e.head(branch)))));
            if (h._tag === "Failure") ending = h.failure;
            // The log up to it is read once the hub is drained: what reached the hub meanwhile (a
            // rewind's marker, records that cover it) goes first (#347 review).
            else if (h.success > last) recoverTo = Math.max(recoverTo ?? 0, h.success);
            continue;
          }
          if (inbox.length === 0) {
            if (stale !== undefined) {
              // The budget holds whether or not the hub keeps sending (#320 review): then read again.
              if (Date.now() >= staleUntil) {
                stale = undefined;
                continue;
              }
              const now = yield* PubSub.takeUpTo(live, BATCH_RECORDS);
              const left = staleUntil - Date.now();
              const one = now.length > 0 || left <= 0 ? undefined : yield* Effect.timeoutOption(PubSub.take(live), left);
              inbox = now.length > 0 ? [...now] : one?._tag === "Some" ? [one.value] : [];
              if (inbox.length === 0) stale = undefined;
              continue;
            }
            if (recoverTo !== undefined) {
              const now = yield* PubSub.takeUpTo(live, BATCH_RECORDS);
              // At most `RECOVER_ROUNDS` batches first, so a steady flow of old notices cannot hold the read off; later ones wait in order.
              if (now.length > 0) inbox = [...now];
              if (now.length === 0 || ++recoverRounds > RECOVER_ROUNDS) {
                if (recoverTo > last) fillTo = recoverTo;
                recoverTo = undefined;
                recoverRounds = 0;
                continue;
              }
            }
            // With records in hand, only what the hub holds now joins them; else wait for one.
            const more = inbox.length > 0 ? inbox : out.length > 0 ? yield* PubSub.takeUpTo(live, BATCH_RECORDS) : yield* PubSub.takeAll(live);
            if (more.length === 0) return takeBatch(out);
            inbox = [...more];
          }
          while (inbox.length > 0 && (fillTo === undefined || stale !== undefined) && ending === undefined && out.length < BATCH_RECORDS) {
            if (stale !== undefined && Date.now() >= staleUntil) {
              stale = undefined;
              break;
            }
            const before = known;
            ending = look(inbox.shift()!);
            // The hub moved past the held page's generation (a later rewind): it is read again now.
            if (stale !== undefined && known !== before && !sameAs(stale.generation, known)) {
              stale = undefined;
              continue;
            }
            if (stale !== undefined && ending === undefined && sameAs(stale.generation, known)) {
              // Its marker came: the held page goes out before the items after it; a rev the hub
              // named while it was held, past the page, is still read.
              const want = fillTo;
              mismatches = 0;
              ending = take(stale);
              stale = undefined;
              if (ending === undefined && want !== undefined && last < want) fillTo = want;
            }
          }
        }
      });
      const batches = Stream.fromEffectRepeat(next);
      return Stream.flattenArray(batches);
    }),
  );
}
