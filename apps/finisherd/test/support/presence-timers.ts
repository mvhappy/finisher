// A presence clock whose timers fire only when the test moves time (`presence.test.ts`,
// `agent-presence.test.ts`).
import type { PresenceTimers } from "../../src/presence.ts";

/** A clock whose timers fire only when the test moves time. */
export class FakeTimers implements PresenceTimers {
  t = 1_000;
  #next = 1;
  readonly #timers = new Map<number, { at: number; f: () => void }>();
  now = () => this.t;
  set = (f: () => void, ms: number) => {
    const id = this.#next++;
    this.#timers.set(id, { at: this.t + ms, f });
    return id;
  };
  clear = (h: unknown) => void this.#timers.delete(h as number);
  advance(ms: number) {
    const end = this.t + ms;
    for (;;) {
      const due = [...this.#timers.entries()].filter(([, v]) => v.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
      if (due === undefined) break;
      this.#timers.delete(due[0]);
      this.t = due[1].at;
      due[1].f();
    }
    this.t = end;
  }
}
