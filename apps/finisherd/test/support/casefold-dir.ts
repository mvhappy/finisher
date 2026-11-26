// A stand-in for a Linux case-insensitive folder (ext4/f2fs `casefold`, `chattr +F`; spec §8.6.7
// R5): below `dir`, a name matches an entry whose NFC lower-cased form is the same, so every case
// variant of a path names the same entry, with that entry's identity (`dev`+`ino`). `realpath`
// keeps the spelling as written, as glibc's userspace walk does on such a folder (it reads links,
// never the stored names). Every call is answered for the stored name on the real file system.
// Test-only; the guard never sees the mapping, and on Linux it folds no case (`foldFor`).
import type { PathEnv } from "../../src/agent/cli-kernel.ts";

export function casefoldDir(env: PathEnv, dir: string): PathEnv {
  const { path } = env;
  const fold = (x: string) => x.normalize("NFC").toLowerCase();
  const under = (p: string) => {
    const rel = path.relative(dir, p);
    return rel !== "" && !rel.startsWith("..") && !path.isAbsolute(rel);
  };
  const exists = (p: string) => {
    try {
      env.lstat(p);
      return true;
    } catch {
      return false;
    }
  };
  /** `p` with each component below `dir` replaced by the stored name it folds to, where one does. */
  const map = (p: string) => {
    const abs = path.resolve(p);
    if (!under(abs)) return p;
    let cur = dir;
    for (const c of path.relative(dir, abs).split(path.sep)) {
      const exact = path.join(cur, c);
      if (exists(exact)) {
        cur = exact;
        continue;
      }
      const entries = env.readdir(cur);
      const hit = entries === null ? undefined : [...entries].find((e) => fold(e.name) === fold(c));
      cur = path.join(cur, hit === undefined ? c : hit.name);
    }
    return cur;
  };
  return {
    ...env,
    realpath: (p) => {
      const m = map(p);
      const r = env.realpath(m);
      return r === m && m !== p ? path.resolve(p) : r;
    },
    lstat: (p) => env.lstat(map(p)),
    readlink: (p) => env.readlink(map(p)),
    fileId: (p) => env.fileId(map(p)),
    readdir: (p) => env.readdir(map(p)),
    // The off-loop answers would not be mapped: the synchronous ones answer instead.
    realpathAsync: undefined,
    lstatAsync: undefined,
  };
}
