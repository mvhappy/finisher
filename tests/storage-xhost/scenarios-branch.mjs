// The per-branch rows of the cross-host harness (U2 stage 3 Task 14; spec 4 §3.13 items 2, 4,
// 5, 7 and 18 per branch, §4.9.6). See README.md, "Per-branch rows". Every node writes and
// reports one branch (`xhost --branch`); the creator makes branches `x` and `y` off `main`
// (`create --branches x,y`), so no row touches `main`'s lease.

export const BRANCH_SCENARIOS = [
  "branch-race",
  "branch-race-stale",
  "branch-stall",
  "branch-stall-short",
  "branch-stall-check",
  "branch-stall-sigstop",
  "branch-skew",
  "branch-follow",
  "branch-deleted",
  "branch-two",
];

/**
 * The processes of one round of a `branch-*` scenario. `ctx`: the nodes `a`, `b`, `c` (the
 * follower's node: the third, else `b`), `d(node, sub)` (a server-data path), `P(node)` (the
 * round's project folder as that node sees it), `base(node, data, label, secs)` (the common
 * node arguments) and the options `o`.
 */
export function planBranch(scenario, { a, b, c, d, P, base, o }) {
  const create = (free = true) => ({ node: a, args: ["create", "--data", d(a, "creator"), "--dir", P(a), "--label", "create", "--branches", "x,y", ...(free ? ["--free"] : ["--stop"])] });
  const on = (br = "x") => ["--branch", br];
  const stallAt = o["stall-at-ms"] ?? 10_000;
  const stallFor = Number(o["stall-for-ms"] ?? 90_000);
  // A holder `a`, a contender `b` (3 s later) and a passive follower `f`, all on branch x; the
  // holder stalls at `--stall-at-ms` (10 s) for `stallFor` in `mode`.
  const stall = (stallFor, mode, secs) => ({
    create: create(),
    procs: [
      { node: a, role: "holder", args: ["holder", ...base(a, "a", "a", secs), ...on(), "--commit-every-ms", 300, ...(mode === "sigstop" ? [] : ["--stall-at-ms", stallAt, "--stall-for-ms", stallFor, "--stall-mode", mode])], delayMs: 0, sigstop: mode === "sigstop" ? { atMs: stallAt, forMs: stallFor } : null },
      { node: b, role: "contender", args: ["contender", ...base(b, "b", "b", secs - 3), ...on(), "--commit-every-ms", 300], delayMs: 3000 },
      { node: c, role: "follower", args: ["follower", ...base(c, "f", "f", secs - 4), ...on()], delayMs: 4000 },
    ],
  });
  const secsOf = (dflt) => Number(o.secs ?? dflt);
  switch (scenario) {
    case "branch-race":
    case "branch-race-stale": {
      // Two holders race for branch x: on a fresh project (`branch-race`), or for the
      // creator's lease of x left to go stale (`branch-race-stale`: `create --stop`). `--skew-ms K` on racer a,
      // `--b-delay-ms D` delays racer b (item 7: b = the Windows node).
      const secs = secsOf(scenario === "branch-race" ? 20 : 110);
      const skew = o["skew-ms"] === undefined ? [] : ["--skew-ms", Number(o["skew-ms"])];
      return {
        create: create(scenario === "branch-race"),
        procs: [
          { node: a, role: "holder", args: ["holder", ...base(a, "a", "a", secs), ...on(), "--commit-every-ms", 300, ...skew], delayMs: 0 },
          { node: b, role: "holder", args: ["holder", ...base(b, "b", "b", secs), ...on(), "--commit-every-ms", 300], delayMs: Number(o["b-delay-ms"] ?? 0) },
        ],
      };
    }
    case "branch-stall":
      return stall(stallFor, o["stall-mode"] ?? "freeze", secsOf(Math.round(stallFor / 1000) + 60));
    case "branch-stall-short":
      return stall(Number(o["stall-for-ms"] ?? 30_000), o["stall-mode"] ?? "freeze", secsOf(75));
    case "branch-stall-check":
      return stall(stallFor, "check", secsOf(Math.round(stallFor / 1000) + 60));
    case "branch-stall-sigstop":
      if (a.os === "windows") throw new Error("branch-stall-sigstop needs a POSIX holder node");
      return stall(stallFor, "sigstop", secsOf(Math.round(stallFor / 1000) + 60));
    case "branch-skew": {
      const p = stall(stallFor, "freeze", secsOf(Math.round(stallFor / 1000) + 60));
      p.procs[0].args.push("--skew-ms", Number(o["skew-ms"] ?? -60_000));
      return p;
    }
    case "branch-follow": {
      const secs = secsOf(70);
      return {
        create: create(),
        procs: [
          { node: a, role: "holder", args: ["holder", ...base(a, "a", "a", secs), ...on(), "--commit-every-ms", o["commit-every-ms"] ?? 1000], delayMs: 0 },
          { node: b, role: "follower", args: ["follower", ...base(b, "f", "f", secs - 2), ...on()], delayMs: 2000 },
        ],
      };
    }
    case "branch-deleted": {
      // Item 18: holder a's record of x is deleted under it at `--delete-at-ms` (10 s); a
      // loses the lease at its next beat, contender b (3 s later) waits for a's claim to go
      // stale and takes x over; follower f follows x.
      const secs = secsOf(100);
      const p = stall(0, "freeze", secs);
      p.procs[0].args = ["holder", ...base(a, "a", "a", secs), ...on(), "--commit-every-ms", 300, "--delete-record-at-ms", o["delete-at-ms"] ?? 10_000];
      return p;
    }
    case "branch-two": {
      // Two servers write different branches at once (x on a, y on b), from one instant; a
      // follower on c (else b) follows x. No write may meet LEASE_HELD.
      const secs = secsOf(30);
      return {
        create: create(),
        procs: [
          { node: a, role: "holder", args: ["holder", ...base(a, "a", "a", secs), ...on("x"), "--commit-every-ms", 300], delayMs: 0 },
          { node: b, role: "holder", args: ["holder", ...base(b, "b", "b", secs), ...on("y"), "--commit-every-ms", 300], delayMs: 0 },
          { node: c, role: "follower", args: ["follower", ...base(c, "f", "f", secs + 5), ...on("x")], delayMs: 0 },
        ],
      };
    }
    default:
      throw new Error(`unknown scenario ${scenario}`);
  }
}
