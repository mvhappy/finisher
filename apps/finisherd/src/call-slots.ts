// Open long-lived calls per principal (`kind:id`), bounded: `jobs.wait` with `jobs.watch`
// (`JOB_CALLS_MAX`, 5C-2 review M1) and `models.watch` (`MODEL_WATCHES_MAX`, #12) each keep one
// `CallSlots`. A slot is taken when the call starts and given back when its scope closes, which
// covers every end: the call's own, a failure, an interrupt and a dropped connection.
import { type FinError, JOB_CALLS_MAX, type Principal } from "@finisher/contracts";
import { Effect, type Scope } from "effect";
import { finError } from "./errors.ts";

export class CallSlots {
  readonly #open = new Map<string, number>();
  readonly #max: number;
  readonly #calls: string;

  /** `calls` names what is counted, in `TOO_MANY_WATCHES`' message. */
  constructor(max: number = JOB_CALLS_MAX, calls = "jobs.wait and jobs.watch calls") {
    this.#max = max;
    this.#calls = calls;
  }

  /** One slot of `p`'s, given back when the scope closes; `TOO_MANY_WATCHES` when it has none left. */
  hold(p: Principal): Effect.Effect<void, FinError, Scope.Scope> {
    const key = `${p.kind}:${p.id}`;
    const take = Effect.suspend(() => {
      const n = this.#open.get(key) ?? 0;
      if (n >= this.#max) {
        return Effect.fail(finError("TOO_MANY_WATCHES", `this ${p.kind} already has ${this.#max} ${this.#calls} open`, { limit: this.#max }, "end one of them, then retry"));
      }
      this.#open.set(key, n + 1);
      return Effect.void;
    });
    const give = Effect.sync(() => {
      const n = (this.#open.get(key) ?? 1) - 1;
      if (n > 0) this.#open.set(key, n);
      else this.#open.delete(key);
    });
    return Effect.acquireRelease(take, () => give);
  }

  /** Open calls of `p` (tests). */
  open(p: Principal): number {
    return this.#open.get(`${p.kind}:${p.id}`) ?? 0;
  }
}
