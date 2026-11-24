// The sandbox markers a session directory keeps for crash recovery (issue #526). A sandbox that
// may start a process without the launcher (`direct`, the O5 CLI) sweeps its marker at close
// (`sandbox/marked-sweep.ts`, #478); a `finisherd` killed with `SIGKILL` never closes it, so its
// escapees (a `setsid`'d command) would run on. So the sandbox records its marker in
// `agents/<id>/sandbox.scope` (beside `provider.pid`, outside the sandbox's write roots; 0600,
// durable: `writePrivateFile`) before its first process, and drops it at a close whose sweep ran
// to its end; and at server start, after `AgentStore.recoverAfterCrash` (whose provider sweep
// kills a session's CLI first, so its end is recorded as `killed`) and before the transports
// listen, `sweepScopeMarkers` sweeps every marker any session directory still holds: a scope
// closed by a crash, whatever the session's status. A host box's (`agents/host-<ulid>/`) is swept
// by `sweepHostSandboxes` right before it removes the directory (earlier at start: residual, its
// marker goes with the directory even when that sweep did not finish).
//
// The file is `{"v":1,"markers":[...]}`: a list, since one session may have several sandboxes
// open (a replaced instance's closes after its successor opened). Only a marker of the exact
// shape (`SCOPE_VALUE`, 32 lowercase hex characters: `randomBytes(16)`) is swept; anything else in
// the file, a file that is not JSON, too large (`MAX_BYTES`), not a regular file (a link is not
// followed), or holds more than `MAX_MARKERS`, sweeps nothing beyond its well-formed markers, and
// what is unreadable is dropped. A marker kills only processes whose environment holds it exactly
// (the sweep's own rules), so a stale one kills nothing unrelated. A marker whose sweep did not
// finish (`incomplete:*`, or a failure) stays for the next start; one that ran (`swept`, `none`)
// or cannot run here (`skipped:notOurNamespace`) is dropped, and the file with the last one.
import { closeSync, constants, fstatSync, openSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { type KeyFs, writePrivateFile } from "../auth/keys.ts";
import { SCOPE_VALUE, type SweepOutcome, sweepMarked } from "../sandbox/marked-sweep.ts";

export const SCOPE_FILE = "sandbox.scope";
/** The largest file read (64 markers fit in about 2.4 KiB). */
export const MAX_BYTES = 16 * 1024;
/** The most markers one directory's file keeps. */
export const MAX_MARKERS = 64;

const fileOf = (dir: string) => join(dir, SCOPE_FILE);

/** The well-formed markers of `dir`'s file, at most `MAX_MARKERS`; `undefined` when there is none. */
export function readMarkers(dir: string): string[] | undefined {
  let fd: number;
  try {
    // Never through a link (`O_NOFOLLOW`; `0` where the OS has none).
    fd = openSync(fileOf(dir), constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
  } catch (e) {
    return (e as NodeJS.ErrnoException).code === "ENOENT" ? undefined : [];
  }
  try {
    const st = fstatSync(fd);
    if (!st.isFile() || st.size > MAX_BYTES) return [];
    const f = JSON.parse(readFileSync(fd, "utf8")) as { v?: unknown; markers?: unknown };
    if (f?.v !== 1 || !Array.isArray(f.markers)) return [];
    const ok = f.markers.filter((m): m is string => typeof m === "string" && SCOPE_VALUE.test(m));
    return [...new Set(ok)].slice(0, MAX_MARKERS);
  } catch {
    return [];
  } finally {
    closeSync(fd);
  }
}

/** `dir`'s file holding `markers`, or none when empty (written whole and durably). */
function writeMarkers(dir: string, markers: readonly string[], io?: KeyFs): void {
  if (markers.length === 0) rmSync(fileOf(dir), { force: true });
  else writePrivateFile(fileOf(dir), JSON.stringify({ v: 1, markers }), process.platform, io);
}

/**
 * Records `marker` in `dir` before the sandbox starts anything; throws when it is not a marker,
 * when the directory already holds `MAX_MARKERS`, or when the file cannot be written (the open
 * then fails: no process starts whose marker a crash would lose).
 */
export function recordMarker(dir: string, marker: string, io?: KeyFs): void {
  if (!SCOPE_VALUE.test(marker)) throw new Error("not a sandbox marker");
  const markers = (readMarkers(dir) ?? []).filter((m) => m !== marker);
  if (markers.length >= MAX_MARKERS) throw new Error(`more than ${MAX_MARKERS} open sandbox markers in ${dir}`);
  writeMarkers(dir, [...markers, marker], io);
}

/** Drops `marker` from `dir`'s file (the file with the last one); never throws. */
export function forgetMarker(dir: string, marker: string): void {
  try {
    const markers = readMarkers(dir);
    if (markers !== undefined) writeMarkers(dir, markers.filter((m) => m !== marker));
  } catch {
    // Left for the next start's sweep, which drops it then.
  }
}

/** Whether a sweep that ended so is done with its marker (module docs). */
export const sweepDone = (outcome: SweepOutcome | "failed"): boolean => outcome === "swept" || outcome === "none" || outcome === "skipped:notOurNamespace";

/** One marker's sweep at start. */
export interface ScopeSwept {
  /** The directory's name under `agents/` (a session id, or `host-<ulid>`). */
  readonly dir: string;
  readonly outcome: SweepOutcome | "failed";
  readonly killed: readonly number[];
}

export interface ScopeSweepDeps {
  /** The marked sweep (default `sweepMarked`). */
  readonly sweep?: (marker: string) => Promise<{ readonly outcome: SweepOutcome; readonly killed: readonly number[] }>;
}

/** Sweeps the markers of `agentsRoot/name`, one after the other; keeps those not finished. */
export async function sweepDirMarkers(agentsRoot: string, name: string, deps: ScopeSweepDeps = {}): Promise<ScopeSwept[]> {
  const sweep = deps.sweep ?? ((m: string) => sweepMarked(m));
  const dir = join(agentsRoot, name);
  const markers = readMarkers(dir);
  if (markers === undefined) return [];
  const out: ScopeSwept[] = [];
  const kept: string[] = [];
  for (const m of markers) {
    const r = await sweep(m).catch(() => ({ outcome: "failed" as const, killed: [] }));
    out.push({ dir: name, outcome: r.outcome, killed: r.killed });
    if (!sweepDone(r.outcome)) kept.push(m);
  }
  try {
    writeMarkers(dir, kept);
  } catch {
    // Swept again at the next start.
  }
  return out;
}

/** At server start (module docs): `sweepDirMarkers` of every directory under `agentsRoot`. */
export async function sweepScopeMarkers(agentsRoot: string, deps: ScopeSweepDeps = {}): Promise<ScopeSwept[]> {
  let names: string[];
  try {
    names = readdirSync(agentsRoot, { withFileTypes: true })
      .filter((d) => d.isDirectory())
      .map((d) => d.name);
  } catch {
    return [];
  }
  const out: ScopeSwept[] = [];
  for (const name of names) out.push(...(await sweepDirMarkers(agentsRoot, name, deps)));
  return out;
}
