// Does a process descend from a live agent session's CLI process? (Plan 7D/7E auto modes, Task
// AM-Q6; AM-16, owner 2026-11-18.) While `READY` is empty an agent's command (Codex's, Claude
// Code's `Bash`: both the CLI's children) can read `<server-data>/auth/console.key` and prove the
// human `console` principal; the chain then refuses a human-only call, and the ticket mint, to a
// connection whose peer process this module matches (`chain/authorize.ts`), whatever key it
// proved.
//
// The walk: from the peer (the process that connected: Unix socket peer credentials, the pipe's
// client pid; still the process the server accepted, by the start pinned then) up its parents,
// at most `MAX_WALK` steps, until a pid that matches a live `provider.pid` record **with its
// recorded start time** (`processStart`, the orphan sweep's rule), or pid 1, or a parent that
// started after its child (a recycled pid: the walk stops, no match), or a parent gone with its
// child not re-parented. While any record's process lives, a peer the walk cannot clear (gone,
// a walk that runs out) is refused as an agent's (`Unverified`, review of AM-Q6). On Linux,
// where a session's processes get a PID namespace of their own, a peer in that namespace
// matches too (it catches a daemon re-parented out of the tree). The peer itself is matched as
// well: a CLI process is its own descendant here.
//
// Residuals (spec §7.3, plan risk R8): under `direct` a process that leaves the tree (`( cmd &
// )`, `setsid` with a parent that exits, a double fork) is re-parented to init or the nearest
// subreaper and escapes the walk; only the Linux launcher (a child subreaper, the recorded
// process) keeps its orphans in the tree. The owner of a loopback TCP connection is not resolved.
import { readlinkSync } from "node:fs";
import { processInfo } from "@finisher/fin-node";
import { processStart } from "../sandbox/process-start.ts";
import { liveRecords, type LiveRecord, recordLives } from "./provider-pid.ts";

/** The most parents one walk reads. */
export const MAX_WALK = 64;

/** A session's recorded CLI process that a peer descends from. */
export interface AgentMatch {
  readonly session: string;
  readonly pid: number;
  readonly start: string;
}

/** What the walk reads (a fake process table in tests). */
export interface LineageDeps {
  /** Every live session's recorded CLI processes (`provider.pid`). */
  readonly records: () => ReadonlyArray<LiveRecord>;
  /** A running process's parent and start (comparable within one OS); `undefined` when gone. */
  readonly info: (pid: number) => { readonly ppid: number; readonly start: bigint } | undefined;
  /** `processStart`: the format the records keep. */
  readonly startOf: (pid: number) => string | null;
  /** Linux: the PID namespace a process runs in. */
  readonly pidNs?: (pid: number) => string | undefined;
  /** Linux: the PID namespace a recorded process's children get. */
  readonly childNs?: (pid: number) => string | undefined;
  /** Linux: `finisherd`'s own PID namespace (never a session's). */
  readonly ownNs?: string | undefined;
}

/**
 * Why a peer is not cleared while any session's record lives (review of AM-Q6): the process that
 * connected is gone, or is not the one the server accepted (`peerGone`: it may have handed its
 * socket on and exited); its walk ran out of steps or met a loop (`walkTooDeep`); a local
 * connection has no peer at all (`noPeer`, `connections.ts`); the peer runs outside
 * `finisherd`'s PID namespace, so the kernel reports pid 0 for it (`otherNamespace`: another
 * container; `transport.ts`, #252). Each is refused as an agent's.
 */
export type Unverified = "peerGone" | "walkTooDeep" | "noPeer" | "otherNamespace";

/** A peer the walk cannot clear (`Unverified`). */
export interface UnverifiedPeer {
  readonly unverified: Unverified;
}

/** What one walk finds: the session whose CLI process the peer descends from, or why it cannot tell. */
export type AgentVerdict = AgentMatch | UnverifiedPeer;

/**
 * The session whose CLI process `pid` descends from (or is), by one parent walk, while any
 * session's record lives. `pinned`: the peer's start when the server accepted its connection
 * (`deps.info`'s unit); `null` when none could be read then; `undefined` skips the check.
 *
 * `deps.records()` still lists a record whose process has died until the orphan sweep removes
 * it, and reading every record's start up front would cost a `ps` per record on macOS: a dead
 * record only costs a walk that cannot match it, and before a peer is refused as unverified
 * the records' starts are read once, so dead records alone refuse nothing (#252).
 */
export function agentMatchOf(pid: number, deps: LineageDeps, pinned?: bigint | null): AgentVerdict | undefined {
  const records = deps.records().filter((r): r is AgentMatch => r.start !== null);
  if (records.length === 0) return undefined;
  const byPid = new Map<number, AgentMatch[]>();
  for (const r of records) byPid.set(r.pid, [...(byPid.get(r.pid) ?? []), r]);
  const starts = new Map<number, string | null>();
  const startOf = (p: number): string | null => {
    if (!starts.has(p)) starts.set(p, deps.startOf(p));
    return starts.get(p) ?? null;
  };
  /** A record of `p` whose process is still the recorded one. */
  const recordOf = (p: number): AgentMatch | undefined => {
    const candidates = byPid.get(p);
    if (candidates === undefined) return undefined;
    const start = startOf(p);
    return candidates.find((r) => r.start === start);
  };
  /** A peer the walk cannot clear: refused only while some record's process is the recorded one. */
  const unverified = (why: Unverified): UnverifiedPeer | undefined => (records.some((r) => recordOf(r.pid) === r) ? { unverified: why } : undefined);
  // The process that connected must still be the one the server accepted (review B1).
  let facts = deps.info(pid);
  if (facts === undefined || pinned === null || (pinned !== undefined && facts.start !== pinned)) return unverified("peerGone");
  const seen = new Set<number>([pid]);
  let current = pid;
  for (let examined = 1; ; examined++) {
    const found = recordOf(current);
    if (found !== undefined) return found;
    if (current === 1 || facts.ppid <= 0) break;
    // The bound caps the cost; a walk that reaches it is not cleared (review B2).
    if (examined >= MAX_WALK) return namespaceMatch(pid, records, recordOf, deps) ?? unverified("walkTooDeep");
    const child = { pid: current, start: facts.start };
    let parent = facts.ppid;
    let next = deps.info(parent);
    if (next === undefined) {
      // The parent ended during the walk and its child was re-parented (to init, or to a
      // subreaper such as the Linux launcher): read the child once more and follow its new
      // parent (review should-fix 1). Not re-parented (yet): the walk ends here.
      const again = deps.info(child.pid);
      if (again === undefined || again.start !== child.start || again.ppid === parent || again.ppid <= 0) break;
      parent = again.ppid;
      next = deps.info(parent);
      if (next === undefined) break;
    }
    // A parent that started after its child is not its parent: the pid was recycled.
    if (next.start > child.start) break;
    if (seen.has(parent)) return namespaceMatch(pid, records, recordOf, deps) ?? unverified("walkTooDeep");
    seen.add(parent);
    current = parent;
    facts = next;
  }
  return namespaceMatch(pid, records, recordOf, deps);
}

/** A peer in a session's own PID namespace (Linux), never `finisherd`'s namespace. */
function namespaceMatch(pid: number, records: readonly AgentMatch[], recordOf: (p: number) => AgentMatch | undefined, deps: LineageDeps): AgentMatch | undefined {
  if (deps.pidNs === undefined || deps.childNs === undefined || deps.ownNs === undefined) return undefined;
  const ns = deps.pidNs(pid);
  if (ns === undefined || ns === deps.ownNs) return undefined;
  for (const r of records) {
    if (deps.childNs(r.pid) === ns && recordOf(r.pid) === r) return r;
  }
  return undefined;
}

/** The session whose CLI process `pid` descends from (`agentMatchOf`); none for a peer it cannot clear. */
export function agentProcessOf(pid: number, deps: LineageDeps): string | undefined {
  const v = agentMatchOf(pid, deps);
  return v !== undefined && "session" in v ? v.session : undefined;
}

/** What `Connections` asks (`connections.ts`): a walk, and whether a match still holds. */
export interface Lineage {
  /** `pinned`: the peer's start pinned at accept (`processStartTime`), `null` if none was read. */
  match(pid: number, pinned?: string | null): AgentVerdict | undefined;
  /** The match's record is still there (the session's CLI process has not ended). */
  lives(m: AgentMatch): boolean;
}

const link = (path: string): string | undefined => {
  try {
    return readlinkSync(path);
  } catch {
    return undefined;
  }
};

/** The real process table's deps for the sessions under `agentsRoot` (`<server-data>/agents`). */
export function lineageDeps(agentsRoot: string, platform: NodeJS.Platform = process.platform): LineageDeps {
  const deps: LineageDeps = {
    records: () => liveRecords(agentsRoot),
    // Windows: each step takes a full Toolhelp snapshot (up to `MAX_WALK` per request); left to
    // stream W1 (#252).
    info: (pid) => {
      const f = processInfo(pid);
      return f === null ? undefined : { ppid: f.ppid, start: BigInt(f.start) };
    },
    startOf: (pid) => processStart(pid, platform),
  };
  if (platform !== "linux") return deps;
  return {
    ...deps,
    pidNs: (pid) => link(`/proc/${pid}/ns/pid`),
    childNs: (pid) => link(`/proc/${pid}/ns/pid_for_children`),
    ownNs: link("/proc/self/ns/pid"),
  };
}

const startOrNull = (s: string): bigint | null => (/^\d+$/.test(s) ? BigInt(s) : null);

/** The lineage of the sessions under `agentsRoot`, over the real process table. */
export function cliLineage(agentsRoot: string, deps: LineageDeps = lineageDeps(agentsRoot)): Lineage {
  return {
    match: (pid, pinned) => agentMatchOf(pid, deps, pinned === undefined || pinned === null ? pinned : startOrNull(pinned)),
    lives: (m) => recordLives(agentsRoot, m) && deps.startOf(m.pid) === m.start,
  };
}
