// The commit hook's first-use runs, coalesced (readiness audit NODE-4): every commit that adds
// items or assets used to read and parse a whole snapshot. Ids gathered per (project, branch)
// run together, one run at a time per key: a burst of commits costs one snapshot, and the ids
// that arrive while a run reads go into the next one. A run that still meets `ENGINE_BUSY` after
// its own brief retries (`busy-retry.ts`; a long call has the project) keeps its ids: they join
// the next commit's run or run on their own after `requeueMs`, never dropped. Any other failure
// drops them, as before (a closed or moved project scans whole when it opens again).
import { isBusy } from "../busy-retry.ts";

/** How long ids kept after `ENGINE_BUSY` wait for a run of their own when no commit comes first. */
export const REQUEUE_MS = 2_000;

/** `run(projectId, branch, ids)`, coalesced per `(projectId, branch)`; `add` never waits. */
export function coalesced(run: (projectId: string, branch: string, ids: ReadonlyArray<string>) => Promise<void>, options: { readonly requeueMs?: number } = {}) {
  const requeueMs = options.requeueMs ?? REQUEUE_MS;
  const pending = new Map<string, { readonly projectId: string; readonly branch: string; readonly ids: Set<string> }>();
  const running = new Set<string>();
  const gather = (projectId: string, branch: string, ids: Iterable<string>): string => {
    const key = `${projectId}\u0000${branch}`;
    let p = pending.get(key);
    if (p === undefined) {
      p = { projectId, branch, ids: new Set() };
      pending.set(key, p);
    }
    for (const id of ids) p.ids.add(id);
    return key;
  };
  const kick = (key: string): void => {
    if (running.has(key)) return;
    const p = pending.get(key);
    if (p === undefined) return;
    pending.delete(key);
    running.add(key);
    let requeued = false;
    void run(p.projectId, p.branch, [...p.ids])
      .catch((e: unknown) => {
        if (!isBusy(e)) return;
        gather(p.projectId, p.branch, p.ids);
        requeued = true;
      })
      .finally(() => {
        running.delete(key);
        if (requeued) setTimeout(() => kick(key), requeueMs).unref?.();
        else kick(key);
      });
  };
  return {
    add(projectId: string, branch: string, ids: ReadonlyArray<string>): void {
      if (ids.length === 0) return;
      const key = gather(projectId, branch, ids);
      queueMicrotask(() => kick(key));
    },
  };
}
