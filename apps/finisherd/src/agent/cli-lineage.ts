// Does a process descend from a live agent session's CLI process? (Plan 7D/7E auto modes, Task
// AM-Q6; AM-16, owner 2026-11-18.) While `READY` is empty an agent's command (Codex's, Claude
// Code's `Bash`: both the CLI's children) can read `<server-data>/auth/console.key` and prove the
// human `console` principal; the chain then refuses a human-only call, and the ticket mint, to a
// connection whose peer process this module matches (`chain/authorize.ts`), whatever key it
// proved.
//
// The walk: from the peer (the process that connected: Unix socket peer credentials, the pipe's
// client pid) up its parents, at most `MAX_WALK` steps, until a pid that matches a live
// `provider.pid` record **with its recorded start time** (`processStart`, the orphan sweep's
// rule), or pid 1, or a parent that started after its child (a recycled pid: the walk stops, no
// match). On Linux, where a session's processes get a PID namespace of their own, a peer in that
// namespace matches too (it catches a daemon re-parented out of the tree). The peer itself is
// matched as well: a CLI process is its own descendant here.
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

/** A session's CLI process that `pid` descends from (or is), by one parent walk. */
export function agentMatchOf(pid: number, deps: LineageDeps): AgentMatch | undefined {
  const records = deps.records().filter((r): r is AgentMatch => r.start !== null);
  if (records.length === 0) return undefined;
  const byPid = new Map<number, AgentMatch[]>();
  for (const r of records) byPid.set(r.pid, [...(byPid.get(r.pid) ?? []), r]);
  /** A record of `p` whose process is still the recorded one. */
  const recordOf = (p: number): AgentMatch | undefined => {
    const candidates = byPid.get(p);
    if (candidates === undefined) return undefined;
    const start = deps.startOf(p);
    return candidates.find((r) => r.start === start);
  };
  const seen = new Set<number>();
  let current = pid;
  let childStart: bigint | undefined;
  for (let step = 0; step < MAX_WALK && current > 0 && !seen.has(current); step++) {
    seen.add(current);
    const facts = deps.info(current);
    if (facts === undefined) break;
    // A parent that started after its child is not its parent: the pid was recycled.
    if (childStart !== undefined && facts.start > childStart) break;
    const found = recordOf(current);
    if (found !== undefined) return found;
    if (current === 1) break;
    childStart = facts.start;
    current = facts.ppid;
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

/** The session whose CLI process `pid` descends from (`agentMatchOf`). */
export const agentProcessOf = (pid: number, deps: LineageDeps): string | undefined => agentMatchOf(pid, deps)?.session;

/** What `Connections` asks (`connections.ts`): a walk, and whether a match still holds. */
export interface Lineage {
  match(pid: number): AgentMatch | undefined;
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

/** The lineage of the sessions under `agentsRoot`, over the real process table. */
export function cliLineage(agentsRoot: string, deps: LineageDeps = lineageDeps(agentsRoot)): Lineage {
  return {
    match: (pid) => agentMatchOf(pid, deps),
    lives: (m) => recordLives(agentsRoot, m) && deps.startOf(m.pid) === m.start,
  };
}
