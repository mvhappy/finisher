// A `plugin.file` job's input, outputs and answer (8L Tasks 4, 6; `crates/fin-node/src/plugin_files/`); types
// in `plugin-files.d.ts`.
import { call, native, sync } from "./native.js";

/** The run's input of `path` beneath `root`; see `plugin-files.d.ts`. */
export async function pluginFileMeasure(root, path, accepts) {
  return JSON.parse(await call(native.pluginFileMeasure(root, path, [...accepts])));
}

/** `path` beneath `root` copied into `inDir` as `input` declares it; see `plugin-files.d.ts`. */
export async function pluginFileStage(root, path, inDir, input, accepts) {
  await call(native.pluginFileStage(root, path, inDir, JSON.stringify(input), [...accepts]));
}

/** An export's declared outputs held to its `out/`; see `plugin-files.d.ts`. */
export async function pluginFileOutputs(outDir, files, produces, placed = []) {
  return JSON.parse(await call(native.pluginFileOutputs(outDir, JSON.stringify(files), [...produces], [...placed])));
}

/** Whether `path` is, by fin-shm's rule 1, exactly `bytes` with BLAKE3 `blake3`; see `plugin-files.d.ts`. */
export async function pluginFileMatches(path, bytes, blake3) {
  return JSON.parse(await call(native.pluginFileMatches(path, bytes, blake3)));
}

/** A confined, no-replace move answering the moved file's identity; see `plugin-files.d.ts`. */
export async function pluginFileMove(from, to, cap, options, cancel) {
  return JSON.parse(await call(sync(() => native.pluginFileMove(from, to, cap, options, cancel ?? null))));
}

/** `path` removed if it is still the file of identity `id`; see `plugin-files.d.ts`. */
export async function pluginFileRemove(root, rootId, path, id) {
  return JSON.parse(await call(sync(() => native.pluginFileRemove(root, rootId, path, id))));
}

/** The sweep's removal of `.<name>.fin-shm-<pid>-<n>.tmp` in `dir`, walked without links; see `plugin-files.d.ts`. */
export async function pluginFileSweep(dir, name, pid) {
  return JSON.parse(await call(native.pluginFileSweep(dir, name, pid)));
}

/** A `plugin.file` job's answer decoded and checked against its run; see `plugin-files.d.ts`. */
export function pluginFileResultCheck(result, run, produces) {
  return JSON.parse(sync(() => native.pluginFileResultCheck(JSON.stringify(result ?? null), JSON.stringify(run), [...produces])));
}
