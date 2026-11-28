// The registry's session bindings (U2 stage 3 Task 11; spec 4 §4.9.3 "Bound sessions"): each
// binding a session holds on a branch of a project, and its engine `Binding` on the engine open
// now. A bound project is not idle-closed. A record outlives its engine: when the project
// reopens (an eviction, `project.close`, a move) each record binds again on the new engine. A
// binding acquires no lease (fin-store `Store::bind`). In memory only: a restart keeps none.
import type { Binding } from "@finisher/fin-node";
import { isBusy } from "./busy-retry.ts";
import { type OpenProject, pastOwnLong } from "./open-project.ts";

/** How long a bind that met a client's long call (`ENGINE_BUSY`) waits before it tries again. */
export const BIND_BUSY_RETRY_MS = 1_000;

interface Entry {
  readonly branch: string;
  /** The engine binding, on the project's engine open now. */
  native?: Binding | undefined;
  released: boolean;
}

export class ProjectBindings {
  readonly #byProject = new Map<string, Set<Entry>>();

  /** Whether `p` is the project's engine open now (not closed, evicted or moved away). */
  readonly live: (p: OpenProject) => boolean;
  /** The project's last binding of a session went (its idle clock starts). */
  readonly released: (projectId: string) => void;
  readonly log: (message: string) => void;

  constructor(live: (p: OpenProject) => boolean, released: (projectId: string) => void, log: (message: string) => void = (m) => void process.stderr.write(`finisherd: warning: ${m}\n`)) {
    this.live = live;
    this.released = released;
    this.log = log;
  }

  /** Whether any session binds a branch of `projectId`. */
  holds(projectId: string): boolean {
    return (this.#byProject.get(projectId)?.size ?? 0) > 0;
  }

  /**
   * A binding of `branch` on `p` (open now): resolved once its engine binding is made, or once
   * it waits for a client's long call or a reopen. A branch the engine cannot bind
   * (`BRANCH_NOT_FOUND`, …) rejects and leaves no record.
   *
   * `release()` ends an engine binding it holds at once. A bind still on its way (a retry after
   * a long call, a rebind on a reopened engine) cannot be called back: the engine makes the
   * binding on the libuv pool before the call returns it, so the branch reads bound meanwhile,
   * and that binding is released when its call returns (`#attach`). By design, not a leak.
   */
  async add(p: OpenProject, branch: string): Promise<{ release(): void }> {
    const projectId = p.engine.projectId;
    const e: Entry = { branch, released: false };
    let set = this.#byProject.get(projectId);
    if (set === undefined) this.#byProject.set(projectId, (set = new Set()));
    set.add(e);
    const release = (): void => {
      if (e.released) return;
      e.released = true;
      e.native?.release();
      e.native = undefined;
      const s = this.#byProject.get(projectId);
      s?.delete(e);
      if (s?.size === 0) this.#byProject.delete(projectId);
      this.released(projectId);
    };
    try {
      await this.#attach(p, e);
    } catch (err) {
      release();
      throw err;
    }
    return { release };
  }

  /** `p` is registered (opened or reopened): every record of its project binds on it. */
  attachAll(p: OpenProject): void {
    for (const e of this.#byProject.get(p.engine.projectId) ?? []) {
      void this.#attach(p, e).catch((err: unknown) => this.log(`a session's binding of ${e.branch} was not restored: ${String((err as { code?: unknown })?.code ?? err)}`));
    }
  }

  /** `p`'s engine goes (closed, evicted, moved): its engine bindings go with it; the records stay. */
  detach(p: OpenProject): void {
    for (const e of this.#byProject.get(p.engine.projectId) ?? []) {
      e.native?.release();
      e.native = undefined;
    }
  }

  /**
   * Binds `e` on `p`'s engine, after the registry's own long call (`pastOwnLong`); a client's
   * long call is waited out (a retry every `BIND_BUSY_RETRY_MS`, in the background); a closed
   * engine is left to the reopen (`attachAll`). Any other refusal rejects.
   */
  async #attach(p: OpenProject, e: Entry): Promise<void> {
    if (e.released || !this.live(p)) return;
    try {
      const b = await pastOwnLong(p, () => p.engine.bind(e.branch));
      if (e.released || !this.live(p) || e.native !== undefined) b.release();
      else e.native = b;
    } catch (err) {
      const code = (err as { code?: unknown } | null)?.code;
      if (code === "ENGINE_CLOSED") return;
      if (!isBusy(err)) throw err;
      const retry = setTimeout(() => void this.#attach(p, e).catch((x: unknown) => this.log(`a session's binding of ${e.branch} failed: ${String((x as { code?: unknown })?.code ?? x)}`)), BIND_BUSY_RETRY_MS);
      retry.unref();
    }
  }
}
