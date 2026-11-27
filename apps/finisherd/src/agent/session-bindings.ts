// Session bindings (U2 stage 3 Task 11; spec 4 §4.9.3 "Bound sessions", sub-project 7 §5.1):
// each live writer session holds a binding of its root branch, which keeps the branch's lease
// from its idle release (several writer sessions on one root each hold one, arch D42). Bound at
// `openSession`, and again at the session's next transition when it holds none (a resume, or
// a session idle across a restart); an interrupt or an end (a delete ends first) lets go of it.
// In memory only: a finisherd restart keeps none. A failure to bind never fails the session.
import type { FinError, Session } from "@finisher/contracts";
import { Effect } from "effect";

/** What binds a branch (the project registry's `bind`). */
export interface BranchBinder {
  bind(projectId: string, branch: string): Effect.Effect<{ release(): void }, FinError>;
}

/** A binding held, or the attempt making one (its own token: an older attempt never answers for a newer one). */
type Held = { release(): void } | { readonly pending: true };

export class SessionBindings {
  readonly #held = new Map<string, Held>();
  readonly binder: BranchBinder | undefined;
  readonly log: (message: string) => void;

  constructor(binder: BranchBinder | undefined, log: (message: string) => void = (m) => void process.stderr.write(`finisherd: warning: ${m}\n`)) {
    this.binder = binder;
    this.log = log;
  }

  /** Binds `s`'s root branch, once while it is bound; a session with no root (`plan`) binds nothing. */
  async bind(s: Session): Promise<void> {
    const root = s.rootBranch;
    if (this.binder === undefined || root === undefined || this.#held.has(s.id)) return;
    const mine = { pending: true } as const;
    this.#held.set(s.id, mine);
    const got = await Effect.runPromise(
      Effect.catch(this.binder.bind(s.projectId, root), (e) =>
        Effect.sync(() => {
          this.log(`session ${s.id} could not bind its branch ${root}: ${e.code}`);
          return undefined;
        }),
      ),
    ).catch(() => undefined);
    // Let go of while it was binding (an interrupt, an end; maybe bound again since, by
    // another attempt): released at once, and the newer attempt's entry left alone.
    if (this.#held.get(s.id) !== mine) return got?.release();
    if (got === undefined) this.#held.delete(s.id);
    else this.#held.set(s.id, got);
  }

  /** Lets go of `sessionId`'s binding, if it holds one (or one is being made). */
  release(sessionId: string): void {
    const h = this.#held.get(sessionId);
    this.#held.delete(sessionId);
    if (h !== undefined && !("pending" in h)) h.release();
  }

  /** Whether `sessionId` holds a binding (or one is being made). */
  bound(sessionId: string): boolean {
    return this.#held.has(sessionId);
  }
}
