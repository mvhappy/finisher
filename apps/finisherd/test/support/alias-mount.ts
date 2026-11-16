// A stand-in for a bind mount or a macOS firmlink (the alias class, owner 2026-11-16): `at` is
// another spelling of the folder `to`, with `to`'s identity, and `realpath` does not cross it (as
// the kernel's path of a mount point is the mount's own). Every call below `at` is answered for
// the same place below `to` on the real file system. Test-only; the guard never sees the mapping.
import type { PathEnv } from "../../src/agent/cli-kernel.ts";

export function aliasMount(env: PathEnv, at: string, to: string): PathEnv {
  const { path } = env;
  const under = (p: string, dir: string) => {
    const rel = path.relative(dir, p);
    return rel === "" || (!rel.startsWith("..") && !path.isAbsolute(rel));
  };
  const map = (p: string) => (under(path.resolve(p), at) ? path.join(to, path.relative(at, path.resolve(p))) : p);
  const realTo = env.realpath(to);
  return {
    ...env,
    realpath: (p) => {
      if (!under(path.resolve(p), at)) return env.realpath(p);
      const r = env.realpath(map(p));
      return under(r, realTo) ? path.join(at, path.relative(realTo, r)) : r;
    },
    lstat: (p) => env.lstat(map(p)),
    readlink: (p) => env.readlink(map(p)),
    fileId: (p) => env.fileId(map(p)),
    readdir: (p) => env.readdir(map(p)),
    // A mount is in the mount table (Linux `/proc/self/mountinfo`), as a bind mount would be.
    mounts: () => [...(env.mounts?.() ?? []), at],
  };
}
