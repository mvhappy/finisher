// One spelling for every path finisherd compares or hands a worker (#228): the native real path,
// `fs.realpathSync.native` (`realpath(3)`; on Windows `GetFinalPathNameByHandleW`, each component
// in its long name and on-disk case, links resolved). It is the spelling `fs/promises.realpath`
// (`chain/canonical.ts`, `media/refresh.ts`), the path worker (`agent/cli-kernel.ts`) and a
// contained worker's fin-shm final-path check give. The JS `realpathSync` keeps each component as
// typed: on Windows an 8.3 name (a hosted runner's `TEMP` is `C:\Users\RUNNER~1\…`) or another
// case survives it, and then compares unequal with all of them (a harness file 404s, a job
// folder is `SHM_REFUSED`, a project's own file is `linkOutside`).
import { realpathSync } from "node:fs";

/** `p`'s native real path (module docs); throws as `realpathSync` does (`ENOENT`, …). */
export function realPathNative(p: string): string {
  return realpathSync.native(p);
}
