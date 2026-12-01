// A trusted project's hooks read off the event loop (#781; as `rule-layers.ts` reads the rule
// files, #530): the project folder may be on a mount that stops answering (a NAS, an SMB or
// FUSE share), and a hook dispatch must then cost a path worker thread its deadline, never block
// finisherd's event loop.
//
// - **In the path worker** (`agent/path-worker.ts`): first the hooks file (`readHead`: the
//   engine keys its index by what it finds, so an unchanged file costs that one job), then, only
//   when the index is resolved again, the project files its hooks name and the real paths
//   `config.ts` checks (`readRest`), one job after the other (a dead mount costs one thread, not
//   one per job). Each job runs on the worker's traced file system and avoids its stuck places:
//   once one thread is stuck on the project's mount, every later read there is late at once.
// - **Kept by stat key** (`file-cache.ts` `prefetchFiles`): a file's bytes cross only when its
//   key changed; `config.ts` then parses them from the snapshot (`withFiles`), never from the
//   disk, and takes the real paths it checks from the snapshot too (`realPath`).
// - **Late** (a job past its bound, a stuck place, a worker that failed): `HookFiles.late`, which
//   `config.ts` resolves as the project's `project.late` hooks (fail closed: `engine.ts`).
import { type FileSnapshot, type FileWanted, prefetchFiles, withSnapshot } from "../agent/file-cache.ts";
import type { FileGot } from "../agent/path-files.ts";
import { LATE, type RealPath } from "../agent/path-job.ts";
import type { PathWorker } from "../agent/path-worker.ts";
import { realPathNative } from "../real-path.ts";

/** A project's hooks file as read in the path worker: the key the engine indexes by, whether it is too recent to keep, whether it was late. */
export interface HooksHead {
  readonly dir: string;
  readonly path: string;
  readonly snapshot: FileSnapshot;
  /** The file's stat key, `absent`, or its error. */
  readonly key: string;
  readonly racy: boolean;
  readonly late: boolean;
}

/** The hooks file, the project files its hooks name and the real paths they are checked by, read in the path worker. */
export interface HookFiles {
  readonly dir: string;
  readonly snapshot: FileSnapshot;
  readonly reals: ReadonlyMap<string, RealPath>;
  readonly late: boolean;
}

/** Nothing read: late (a trusted project whose files could not be asked for, or changed while they were). */
export const LATE_FILES: HookFiles = Object.freeze({ dir: "", snapshot: { files: new Map(), late: true }, reals: new Map(), late: true });

function keyOf(got: FileGot | undefined): string {
  if (got === undefined) return "late";
  if ("absent" in got) return "absent";
  if ("key" in got) return got.key;
  return "notRegular" in got ? "error:notRegular" : `error:${got.error}`;
}

/** The hooks file at `path` (its cache slot `slot`), read in `worker` within `ms`. */
export async function readHead(dir: string, path: string, slot: string, worker: PathWorker, ms: number): Promise<HooksHead> {
  const snapshot = await prefetchFiles([{ path, slot }], worker, ms);
  const got = snapshot.files.get(path);
  return { dir, path, snapshot, key: snapshot.late ? "late" : keyOf(got), racy: got !== undefined && "key" in got && got.racy, late: snapshot.late };
}

/** `head` with the files its hooks name (`wanted`) and the real paths of `reals`, one job after the other (module docs). */
export async function readRest(head: HooksHead, wanted: readonly FileWanted[], reals: readonly string[], worker: PathWorker, ms: number): Promise<HookFiles> {
  const late = (snapshot: FileSnapshot): HookFiles => ({ dir: head.dir, snapshot, reals: new Map(), late: true });
  if (head.late) return late(head.snapshot);
  const rest = await prefetchFiles(wanted, worker, ms);
  const snapshot: FileSnapshot = {
    files: new Map([...head.snapshot.files, ...rest.files]),
    late: rest.late,
    held: new Map([...(head.snapshot.held ?? []), ...(rest.held ?? [])]),
    ...(head.snapshot.takenAt === undefined ? {} : { takenAt: head.snapshot.takenAt }),
  };
  if (rest.late) return late(snapshot);
  if (reals.length === 0) return { dir: head.dir, snapshot, reals: new Map(), late: false };
  const answer = await worker.run({ workspace: "", platform: process.platform, realpaths: reals }, process.platform, undefined, ms);
  const got = answer === LATE ? undefined : answer.realpaths;
  if (got === undefined || got.length !== reals.length) return late(snapshot);
  return { dir: head.dir, snapshot, reals: new Map(reals.map((p, i) => [p, got[i]!])), late: false };
}

/** The real paths `realPath` answers from now (`withFiles`). */
let reals: ReadonlyMap<string, RealPath> | undefined;

/** Runs `f` with `files`' snapshot and real paths in place of the disk's (module docs); none: as ever. */
export function withFiles<T>(files: HookFiles | undefined, f: () => T): T {
  const before = reals;
  reals = files?.reals;
  try {
    return withSnapshot(files?.snapshot, f);
  } finally {
    reals = before;
  }
}

/** `p`'s real path: from the snapshot while one is in force (never the disk; one it lacks cannot be resolved), else the native real path (the path worker's spelling, #228). Throws when it cannot be resolved. */
export function realPath(p: string): string {
  if (reals === undefined) return realPathNative(p);
  const r = reals.get(p);
  if (r !== undefined && "real" in r) return r.real;
  throw Object.assign(new Error(`${p} cannot be resolved`), { code: r !== undefined && "missing" in r ? "ENOENT" : "EUNRESOLVED" });
}
