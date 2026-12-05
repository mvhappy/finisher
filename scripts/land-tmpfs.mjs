// /dev/shm for the land check's tests: on a disk their temp dirs' fsyncs (SQLite journals, WAL
// commits) can make a test step several times slower, and they stall every other job on the host.
// scripts/tmpfs-test-runner.sh moves the Rust tests' temp dirs there; scripts/land-vitest.mjs does
// the same for vitest's; scripts/land-rust-tests.mjs warns when the runner cannot.
import { accessSync, constants, statfsSync } from "node:fs";

export const SHM = "/dev/shm";
const TMPFS_MAGIC = 0x01021994;

/**
 * /dev/shm as the tests could use it: null when there is none to use (not Linux, missing, or not a
 * tmpfs), else `{ writable: false }` or `{ writable: true, freeMiB }` (what a non-root process may
 * still write, as `df` counts it).
 */
export function shmRoom({ platform = process.platform, statfs = statfsSync, writable = (p) => accessSync(p, constants.W_OK) } = {}) {
  if (platform !== "linux") return null;
  let st;
  try {
    st = statfs(SHM);
  } catch {
    return null;
  }
  if (st.type !== TMPFS_MAGIC) return null;
  try {
    writable(SHM);
  } catch {
    return { writable: false };
  }
  return { writable: true, freeMiB: Math.floor((Number(st.bavail) * Number(st.bsize)) / 1048576) };
}

/** What a test step's log says when its tests' temp dirs stay on the disk: `<step>: WARNING: …`. */
export function diskWarning(step, room, floorMiB, floorOwner) {
  const slower = "the tests' temp dirs go to the disk, where their fsyncs can make this step several times slower";
  if (!room.writable) return `${step}: WARNING: ${SHM} is not writable: ${slower}`;
  return `${step}: WARNING: ${SHM} has ${room.freeMiB} MiB free, under ${floorOwner}'s ${floorMiB} MiB: ${slower} (stale .tmp* dirs in ${SHM} are the usual cause)`;
}
