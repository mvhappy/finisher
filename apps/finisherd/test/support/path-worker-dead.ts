// A path worker entry for tests (#530): the real protocol and jobs (`path-worker-serve.ts`) on
// this host's file system, except that a mount does not answer: any call on a path at or under
// one of `workerData.dead` first leaves `<workerData.fifo>.entered` and then opens that FIFO for
// reading, a real syscall that blocks until a writer opens it (as an offline NFS server's `stat`).
// `workerData.deadOpen`: a mount that still answers `lstat` (cached attributes) but blocks in the
// caller's own calls (`PathEnv.around`: an open, a read, a write), as a hard NFS mount can.
import { closeSync, openSync, writeFileSync } from "node:fs";
import { parentPort, workerData } from "node:worker_threads";
import { hostEnv, type PathEnv } from "../../src/agent/cli-kernel.ts";
import { serve } from "../../src/agent/path-worker-serve.ts";
import { under } from "../../src/mounts.ts";

const { dead, deadOpen = [], fifo } = workerData as { readonly dead: readonly string[]; readonly deadOpen?: readonly string[]; readonly fifo: string };

function hung(base: PathEnv): PathEnv {
  const block = (p: string, places: readonly string[]) => {
    if (places.some((d) => under(p, d, base))) {
      writeFileSync(`${fifo}.entered`, p);
      closeSync(openSync(fifo, "r"));
    }
  };
  const wait = <T>(f: (p: string) => T) => (p: string): T => {
    block(p, dead);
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
    around: <T>(p: string, f: () => T): T => {
      block(p, [...dead, ...deadOpen]);
      return f();
    },
  };
}

serve(parentPort!, (platform) => hung(hostEnv(platform)));
