// Per-branch checks of the cross-host harness (U2 stage 3 Task 14; see README.md): each node
// of a `branch-*` scenario reports one branch's lease (`leaseBranch`, a branch id). The common
// checks in analyse.mjs key hold windows, epochs, stale writes and id reuse by branch; these add
// what is particular to two rows: `branch-two` (two servers on different branches never meet
// `LEASE_HELD`) and `branch-deleted` (a holder whose record is deleted loses the lease).

/** The branch an event's lease is of (`leaseBranch`; `main` in older logs). */
export const leaseBranch = (e) => e.leaseBranch ?? "main";
/** The branch of a commit or an applied record. */
export const txBranch = (e) => e.branch ?? "main";

/** Branch id → display name, from the creator's `branches` event (`{name: id}`). */
export function branchNames(procs) {
  const names = { main: "main" };
  for (const p of procs) for (const e of p.events) if (e.ev === "branches") for (const [n, id] of Object.entries(e.branches ?? {})) names[id] = n;
  return names;
}

/** `{counts, critical, problems}` of the row `scenario`; empty for any other. */
export function branchChecks(procs, scenario) {
  const out = { counts: {}, critical: false, problems: [] };
  const writers = procs.filter((p) => ["holder", "contender"].includes(p.role));
  if (scenario === "branch-two") {
    const held = writers.flatMap((p) => p.events.filter((e) => e.ev === "commit" && !e.ok && e.reason === "LEASE_HELD").map((e) => ({ by: p.label, branch: txBranch(e) })));
    out.counts.branchTwoLeaseHeld = held.length;
    if (held.length) {
      out.critical = true;
      out.problems.push(`branch-two: ${held.length} writes refused LEASE_HELD between servers on different branches (first: ${JSON.stringify(held[0])})`);
    }
    const idle = writers.filter((p) => !p.events.some((e) => e.ev === "commit" && e.ok));
    if (idle.length) out.problems.push(`branch-two: ${idle.map((p) => p.label).join(", ")} accepted no write`);
  }
  if (scenario === "branch-deleted") {
    let kept = 0, lost = 0, taken = 0;
    for (const p of writers) {
      const i = p.events.findIndex((e) => e.ev === "recordDeleted");
      if (i < 0) continue;
      const br = leaseBranch(p.events[i]);
      const after = p.events.slice(i + 1).find((e) => e.lease !== undefined && e.lease !== "held" && leaseBranch(e) === br);
      // Another server took the branch after the deletion (by wall clock: information only).
      const del = p.events[i];
      if (writers.some((q) => q.server !== p.server && q.events.some((e) => e.ev === "lease" && e.lease === "held" && leaseBranch(e) === br && e.wall > del.wall))) taken++;
      if (after) lost++;
      else {
        kept++;
        out.problems.push(`branch-deleted: ${p.label} still held ${br} after its record was deleted`);
      }
    }
    if (!kept && !lost) out.problems.push("branch-deleted: no holder deleted its record");
    Object.assign(out.counts, { deletedHolderLost: lost, deletedHolderKept: kept, deletedTakenOver: taken });
    out.critical = kept > 0;
  }
  return out;
}
