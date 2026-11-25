// A path worker entry for tests (#530): the real protocol and jobs (`path-worker-serve.ts`) on
// this host's file system, except that a mount does not answer: any call on a path at or under
// one of `workerData.dead` first leaves `<workerData.fifo>.entered` and then opens that FIFO for
// reading, a real syscall that blocks until a writer opens it (as an offline NFS server's `stat`).
import { closeSync, openSync, writeFileSync } from "node:fs";
import { parentPort, workerData } from "node:worker_threads";
import { hostEnv, type PathEnv } from "../../src/agent/cli-kernel.ts";
import { serve, under } from "../../src/agent/path-worker-serve.ts";

const { dead, fifo } = workerData as { readonly dead: readonly string[]; readonly fifo: string };

function hung(base: PathEnv): PathEnv {
  const wait = <T>(f: (p: string) => T) => (p: string): T => {
    if (dead.some((d) => under(p, d, base))) {
      writeFileSync(`${fifo}.entered`, p);
      closeSync(openSync(fifo, "r"));
    }
    return f(p);
  };
  return {
    platform: base.platform,
    path: base.path,
    mounts: base.mounts,
    realpath: wait((p) => base.realpath(p)),
    lstat: wait((p) => base.lstat(p)),
    readlink: wait((p) => base.readlink(p)),
    fileId: wait((p) => base.fileId(p)),
    readdir: wait((p) => base.readdir(p)),
  };
}

serve(parentPort!, (platform) => hung(hostEnv(platform)));
