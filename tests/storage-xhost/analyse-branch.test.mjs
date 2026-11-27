// Self-test of the per-branch analysis (U2 stage 3 Task 14) on synthetic rounds: each node
// reports the lease of one branch (`leaseBranch`), epochs are per branch, and a double holder is
// two servers on one branch. Run: node --test tests/storage-xhost/*.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { analyseRound } from "./analyse.mjs";

const S = 1e9;

/** A process of `server` on `host` reporting branch `br`'s lease, events at seconds `t`. */
function proc(label, role, server, br, evs, host = "h1") {
  const events = [
    { ev: "start", t: 0 },
    { ev: "opened", t: 0.1, deviceHash: `dev-${server}` },
    ...evs,
    { ev: "end", t: evs.at(-1)?.t ?? 0, ok: true },
  ].map((e) => ({ label, server, ...(e.lease !== undefined ? { leaseBranch: br } : {}), ...e, mono: e.t * S, wall: e.t * S }));
  return { id: `${label}:${role}`, label, role, host, server, events };
}
const held = (t, epoch, extra = {}) => ({ t, ev: "lease", lease: "held", epoch, ...extra });
const alive = (t, epoch) => ({ t, ev: "alive", lease: "held", epoch });
const commit = (t, br, txId, seq, epoch, ids = []) => ({ t, ev: "commit", ok: true, branch: br, txId, seq, txHash: `h-${txId}`, rowEpoch: epoch, lease: "held", epoch, ids });
const refused = (t, br, reason) => ({ t, ev: "commit", ok: false, branch: br, code: "PROJECT_READ_ONLY", reason, lease: "heldElsewhere", epoch: 1 });
const created = (branches) => ({ id: "create:create", label: "create", role: "create", host: "h1", server: "C", events: [{ ev: "branches", mono: 0, wall: 0, label: "create", branches }] });

function verify(rows, segments, branches = {}) {
  return {
    id: "verify:verify", label: "verify", role: "verify", host: "h1", server: "V",
    events: [
      { ev: "verify", ok: true, checks: [] },
      { ev: "chain", rows: [], all: rows.map(([br, seq, txId, epoch]) => [seq, txId, `h-${txId}`, epoch, true, "x", br]), quarantine: [] },
      { ev: "folder", lease: { claims: branches.main?.claims ?? [], branches }, scan: { segments } },
    ].map((e) => ({ label: "verify", server: "V", mono: 200 * S, wall: 200 * S, ...e })),
  };
}
const seg = (br, epoch, writer, recs) => ({ branch: br, epoch, writer, records: recs.map(([seq, txId]) => [seq, txId, `h-${txId}`]) });

/** Two servers holding branches `bx` and `by` at once, each at its branch's epoch 1. */
function two() {
  const a = proc("a", "holder", "A", "bx", [held(1, 1), commit(2, "bx", "a1", 1, 1, ["i1"]), alive(9, 1), { t: 10, ev: "final", txStatus: {}, accepted: 1 }]);
  const b = proc("b", "holder", "B", "by", [held(1, 1), commit(2, "by", "b1", 1, 1, ["i2"]), alive(9, 1), { t: 10, ev: "final", txStatus: {}, accepted: 1 }]);
  const v = verify(
    [["bx", 1, "a1", 1], ["by", 1, "b1", 1]],
    [seg("bx", 1, "dev-A", [[1, "a1"]]), seg("by", 1, "dev-B", [[1, "b1"]])],
    { bx: { claims: [{ epoch: 1, owner: "dev-A" }] }, by: { claims: [{ epoch: 1, owner: "dev-B" }] } },
  );
  return [created({ x: "bx", y: "by" }), a, b, v];
}

test("two servers holding different branches at one epoch are not double holders", () => {
  const r = analyseRound(two(), { scenario: "branch-two" });
  assert.equal(r.counts.doubleHolders, 0, JSON.stringify(r.detail.doubles.concat(r.detail.epochReuse)));
  assert.equal(r.counts.idReuse, 0);
  assert.equal(r.counts.branchTwoLeaseHeld, 0);
  assert.equal(r.critical, false);
  assert.deepEqual(Object.keys(r.perBranch).sort(), ["x", "y"]);
});

test("a crafted double holder on one branch is counted on that branch only", () => {
  const [c, a, , v] = two();
  // B holds x at epoch 2 from 5 s while A still believes it holds x at epoch 1 until 9 s.
  const b = proc("b", "contender", "B", "bx", [held(5, 2, { previous: { record: "dev-A" } }), alive(8, 2), { t: 10, ev: "final", txStatus: {}, accepted: 0 }]);
  const r = analyseRound([c, a, b, v]);
  assert.equal(r.counts.doubleHolders, 1);
  assert.equal(r.perBranch.x.doubleHolders, 1);
  assert.equal(r.perBranch.x.unsafeTakeovers, 1, "4 s after A's last stamp");
  assert.equal(r.critical, true);
});

test("one branch's epoch used by two servers is a double holder from folder evidence alone", () => {
  const [c, a, b] = two();
  const v = verify([["bx", 1, "a1", 1]], [seg("bx", 1, "dev-A", [[1, "a1"]]), seg("bx", 1, "dev-B", [[2, "b9"]])]);
  const r = analyseRound([c, a, b, v]);
  assert.ok(r.detail.epochReuse.some((x) => x.branch === "bx" && x.epoch === 1));
  assert.equal(r.perBranch.x.doubleHolders, 1);
  assert.equal(r.perBranch.y.doubleHolders, 0);
});

test("a takeover's previous holder named by device hash is mapped to its server", () => {
  const [c, a, , v] = two();
  const b = proc("b", "contender", "B", "bx", [held(60, 2, { previous: { record: "dev-A" } })]);
  const r = analyseRound([c, a, b, v]);
  assert.equal(r.detail.takeovers.length, 1);
  assert.equal(r.detail.takeovers[0].gapMs, 59000, "after A's acquisition at 1 s, its last stamp");
});

test("stale writes, lost writes and id reuse are per branch", () => {
  const [c, a, b, v] = two();
  // A commits on x at epoch 1 after B's commit on y at epoch 2: not stale (another branch).
  b.events.splice(4, 0, { ...b.events[3], txId: "b2", seq: 2, txHash: "h-b2", rowEpoch: 2, epoch: 2, ids: [], mono: 3 * S, wall: 3 * S });
  a.events.splice(4, 0, { ...a.events[3], txId: "a2", seq: 2, txHash: "h-a2", rowEpoch: 1, ids: [], mono: 4 * S, wall: 4 * S });
  const r = analyseRound([c, a, b, v]);
  assert.equal(r.counts.staleAcceptedAfterNewerEpoch, 0);
  assert.equal(r.counts.seqCollisions, 0, "seq 1 on x and on y");
  // a2 and b2 are not on the verifier's rows: lost, each on its branch.
  assert.equal(r.perBranch.x.lostAcked, 1);
  assert.equal(r.perBranch.y.lostAcked, 1);
});

test("branch-two: a LEASE_HELD between the two servers is critical", () => {
  const [c, a, b, v] = two();
  b.events.splice(4, 0, refused(3, "by", "LEASE_HELD"));
  b.events[4] = { ...b.events[4], mono: 3 * S, wall: 3 * S, label: "b", server: "B", leaseBranch: "by" };
  const r = analyseRound([c, a, b, v], { scenario: "branch-two" });
  assert.equal(r.counts.branchTwoLeaseHeld, 1);
  assert.equal(r.critical, true);
  // The same refusal elsewhere is a contender's ordinary wait.
  assert.equal(analyseRound([c, a, b, v], { scenario: "branch-race" }).critical, false);
});

test("branch-deleted: the holder must lose the lease after its record is deleted", () => {
  const [c, a, , v] = two();
  a.events.splice(4, 0, { t: 5, ev: "recordDeleted", lease: "held", epoch: 1, mono: 5 * S, wall: 5 * S, label: "a", server: "A", leaseBranch: "bx" });
  const r = analyseRound([c, a, v], { scenario: "branch-deleted" });
  assert.equal(r.counts.deletedHolderKept, 1);
  assert.equal(r.critical, true);
  a.events.splice(5, 0, { t: 6, ev: "lease", lease: "lost", epoch: null, mono: 6 * S, wall: 6 * S, label: "a", server: "A", leaseBranch: "bx" });
  a.events.find((e) => e.ev === "alive").lease = "lost";
  const ok = analyseRound([c, a, v], { scenario: "branch-deleted" });
  assert.equal(ok.counts.deletedHolderKept, 0);
  assert.equal(ok.counts.deletedHolderLost, 1);
});

test("re-taking a record its holder released on a clean close is not a takeover", () => {
  const [c, a, , v] = two();
  a.events.splice(5, 0, { t: 9.5, ev: "closed", mono: 9.5 * S, wall: 9.5 * S, label: "a", server: "A", lease: "held", epoch: 1, leaseBranch: "bx", released: ["bx"] });
  const b = proc("b", "contender", "B", "bx", [held(10, 2, { previous: { record: "dev-A" } })]);
  const r = analyseRound([c, a, b, v]);
  assert.equal(r.counts.unsafeTakeovers, 0);
  assert.equal(r.counts.takeovers, 0);
  assert.equal(r.counts.releasedRetakes, 1);
});

/** A's process closing at `t`, logging `released`, on host `host`. */
const closedAt = (t, released) => ({ t, ev: "closed", mono: t * S, wall: t * S, label: "a", server: "A", lease: "held", epoch: 1, leaseBranch: "bx", released });

test("a close that did not log the record released is no release", () => {
  const [c, a, , v] = two();
  a.events.splice(5, 0, closedAt(9.5, []));
  const b = proc("b", "contender", "B", "bx", [held(10, 2, { previous: { record: "dev-A" } })]);
  const r = analyseRound([c, a, b, v]);
  assert.equal(r.counts.releasedRetakes, 0);
  assert.equal(r.counts.unsafeTakeovers, 1, "9 s after A's last stamp");
});

test("a gain more than the tolerance before the release is judged as a takeover", () => {
  const [c, a, , v] = two();
  a.events.splice(5, 0, closedAt(9.5, [{ branch: "bx", atMs: 9400 }]));
  // B on another host gains at 8 s by share time: 1.4 s before A's release write.
  const b = proc("b", "contender", "B", "bx", [held(8, 2, { previous: { record: "dev-A" } })], "h2");
  const r = analyseRound([c, a, b, v], { tolMs: 1000 });
  assert.equal(r.counts.releasedRetakes + r.counts.releaseSuspects, 0);
  assert.equal(r.counts.unsafeTakeovers, 1);
});

test("a re-take 0.5 s after the release across hosts is a release suspect, not critical", () => {
  const [c, a, , v] = two();
  // A's release write landed at 9.0 s (share time); its `closed` came later, at 9.6 s.
  a.events.splice(5, 0, closedAt(9.6, [{ branch: "bx", atMs: 9000 }]));
  const b = proc("b", "contender", "B", "bx", [held(9.5, 2, { previous: { record: "dev-A" } })], "h2");
  const r = analyseRound([c, a, b, v], { tolMs: 1000 });
  assert.equal(r.counts.releaseSuspects, 1);
  assert.equal(r.counts.unsafeTakeovers, 0);
  assert.equal(r.critical, false);
  // 1.5 s after it: a re-take.
  b.events.find((x) => x.ev === "lease").wall = 10.5 * S;
  assert.equal(analyseRound([c, a, b, v], { tolMs: 1000 }).counts.releasedRetakes, 1);
});

test("a gain that read the record released is a re-take, whatever the closer logged", () => {
  const [c, a, , v] = two();
  const b = proc("b", "contender", "B", "bx", [held(9.2, 2, { previous: { record: "dev-A", released: true } })], "h2");
  const r = analyseRound([c, a, b, v], { tolMs: 1000 });
  assert.equal(r.counts.releasedRetakes, 1);
  assert.equal(r.critical, false);
});

test("a takeover of a record still held is critical", () => {
  const [c, a, , v] = two();
  const b = proc("b", "contender", "B", "bx", [held(9.5, 2, { previous: { record: "dev-A", released: false } })], "h2");
  const r = analyseRound([c, a, b, v], { tolMs: 1000 });
  assert.equal(r.counts.unsafeTakeovers, 1);
  assert.equal(r.critical, true);
});

test("a later process of the same server holding the branch again is no release", () => {
  const [c, a, , v] = two();
  a.events.splice(5, 0, closedAt(9.5, ["bx"]));
  // A's next process (same server) takes x again at 20 s and stops beating; B gains at 30 s.
  const a2 = proc("a2", "holder", "A", "bx", [held(20, 3)]);
  const b = proc("b", "contender", "B", "bx", [held(30, 4, { previous: { record: "dev-A" } })]);
  const r = analyseRound([c, a, a2, b, v]);
  assert.equal(r.counts.releasedRetakes, 0);
  assert.equal(r.counts.unsafeTakeovers, 1, "10 s after A's second process took x");
});

test("branch-deleted: the contender's gain is judged against the claim's owner", () => {
  const [c, a, , v] = two();
  // No record (deleted): the newest claim below the new epoch is A's.
  const b = proc("b", "contender", "B", "bx", [held(12, 2, { previous: { record: null, claims: [[1, "dev-A"]] } })]);
  const r = analyseRound([c, a, b, v], { scenario: "branch-deleted" });
  assert.equal(r.detail.takeovers.length, 1);
  assert.equal(r.detail.takeovers[0].from, "A");
  assert.equal(r.counts.unsafeTakeovers, 1, "11 s after A's gain");
});

test("branch-deleted: a loss later than one beat, or a write at the old epoch after it, is critical", () => {
  const ev = (t, e) => ({ mono: t * S, wall: t * S, label: "a", server: "A", leaseBranch: "bx", ...e });
  const mk = (extra) => {
    const [c, a, , v] = two();
    a.events.splice(4, 0, ev(5, { ev: "recordDeleted", lease: "held", epoch: 1 }), ...extra);
    a.events.find((e) => e.ev === "alive").lease = "lost";
    return analyseRound([c, a, v], { scenario: "branch-deleted" });
  };
  const late = mk([ev(12, { ev: "lease", lease: "lost", epoch: null })]);
  assert.equal(late.counts.deletedHolderKept, 1, "7 s > one beat (5 s) + 1 s");
  assert.equal(late.critical, true);
  const stale = mk([ev(6, { ev: "lease", lease: "lost", epoch: null }), ev(7, { ev: "commit", ok: true, branch: "bx", txId: "a9", seq: 2, txHash: "h-a9", rowEpoch: 1, lease: "lost", epoch: null, ids: [] })]);
  assert.equal(stale.counts.deletedHolderLost, 1);
  assert.equal(stale.counts.deletedStaleCommits, 1);
  assert.equal(stale.critical, true);
});

test("a new-log gain that read the record held is a takeover even within the tolerance of a release", () => {
  const [c, a, , v] = two();
  a.events.splice(5, 0, closedAt(9.6, [{ branch: "bx", atMs: 9000 }]));
  const b = proc("b", "contender", "B", "bx", [held(9.5, 2, { previous: { record: "dev-A", released: false } })], "h2");
  const r = analyseRound([c, a, b, v], { tolMs: 1000 });
  assert.equal(r.counts.releaseSuspects, 0);
  assert.equal(r.counts.unsafeTakeovers, 1);
});

test("on one host the release instant is judged within half the closer's clock round trip", () => {
  const [c, a, , v] = two();
  // A's clock samples took up to 4 ms: 2 ms either side of its release write is unsure.
  a.events.splice(2, 0, { t: 0.2, ev: "clock", mono: 0.2 * S, wall: 0.2 * S, label: "a", server: "A", offsetNs: 0, rttNs: 4e6 });
  a.events.splice(6, 0, closedAt(9.6, [{ branch: "bx", atMs: 9000 }]));
  const b = proc("b", "contender", "B", "bx", [held(9.001, 2, { previous: { record: "dev-A" } })]);
  const r = analyseRound([c, a, b, v]);
  assert.equal(r.counts.releaseSuspects, 1, "1 ms after the release: within 2 ms");
  b.events.find((x) => x.ev === "lease").wall = 9.003 * S;
  assert.equal(analyseRound([c, a, b, v]).counts.releasedRetakes, 1, "3 ms after it");
});
