// The commit hook's first-use runs, coalesced (readiness audit NODE-4): every commit that adds
// items or assets used to read and parse a whole snapshot. Ids gathered per (project, branch)
// run together, one run at a time per key: a burst of commits costs one snapshot, and the ids
// that arrive while a run reads go into the next one.

/** `run(projectId, branch, ids)`, coalesced per `(projectId, branch)`; `add` never waits. */
export function coalesced(run: (projectId: string, branch: string, ids: ReadonlyArray<string>) => Promise<void>) {
  const pending = new Map<string, { readonly projectId: string; readonly branch: string; readonly ids: Set<string> }>();
  const running = new Set<string>();
  const kick = (key: string): void => {
    if (running.has(key)) return;
    const p = pending.get(key);
    if (p === undefined) return;
    pending.delete(key);
    running.add(key);
    void run(p.projectId, p.branch, [...p.ids])
      .catch(() => undefined)
      .finally(() => {
        running.delete(key);
        kick(key);
      });
  };
  return {
    add(projectId: string, branch: string, ids: ReadonlyArray<string>): void {
      if (ids.length === 0) return;
      const key = `${projectId}\u0000${branch}`;
      let p = pending.get(key);
      if (p === undefined) {
        p = { projectId, branch, ids: new Set() };
        pending.set(key, p);
      }
      for (const id of ids) p.ids.add(id);
      queueMicrotask(() => kick(key));
    },
  };
}
