// A `plugin.file` job's input and answer (8L Task 4; `crates/fin-node/src/plugin_files/`); types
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

/** A `plugin.file` job's answer decoded and checked against its run; see `plugin-files.d.ts`. */
export function pluginFileResultCheck(result, run, produces) {
  return JSON.parse(sync(() => native.pluginFileResultCheck(JSON.stringify(result ?? null), JSON.stringify(run), [...produces])));
}
