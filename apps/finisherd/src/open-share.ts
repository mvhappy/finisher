// One open per folder at a time for the ProjectRegistry (`projects.ts`), so concurrent calls
// share one engine. Each open carries the project its caller expects there (`expectId`): a
// caller with the same expectation joins it, and one with another waits it out and then opens
// for itself, so another caller's refusal (which names that caller's project) never reaches it
// (review of #318). A caller that joined checks its own expectation against what was opened.

interface Opened {
  readonly engine: { readonly projectId: string };
}

export class OpenShare<P extends Opened> {
  readonly #open = new Map<string, { readonly done: Promise<P>; readonly expected: string | undefined }>();

  /** `again`: this caller's whole open from the top (it re-checks shutdown and engines open now), after another expectation's open failed. */
  run(dir: string, expected: string | undefined, start: () => Promise<P>, changed: (dir: string, projectId: string) => unknown, again: () => Promise<P>): Promise<P> {
    const check = (p: P): P => {
      if (expected !== undefined && p.engine.projectId !== expected) throw changed(dir, expected);
      return p;
    };
    const current = this.#open.get(dir);
    if (current !== undefined && current.expected !== expected) {
      return current.done.then(check, again);
    }
    if (current !== undefined) return current.done.then(check);
    const done = start().finally(() => {
      if (this.#open.get(dir)?.done === done) this.#open.delete(dir);
    });
    this.#open.set(dir, { done, expected });
    return done.then(check);
  }
}
