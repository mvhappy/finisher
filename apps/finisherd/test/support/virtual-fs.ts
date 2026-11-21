// A small virtual file system for the CLI-home guard's Windows and macOS branches on any host
// (review 7D-3 S2): directories, files and links (a junction is a link to a directory) under one
// OS's path functions, compared case-insensitively where that OS's file system is (Windows,
// macOS; macOS also across Unicode forms), as `fs.realpathSync.native` and `fs.lstatSync` would
// answer there: canonical names back, `ENOENT` for a missing component, `ELOOP` past 40 links.
import { type PlatformPath, posix, win32 } from "node:path";
import type { PathEnv } from "../../src/agent/cli-paths.ts";

type Entry = { readonly path: string; readonly kind: "dir" | "file" } | { readonly path: string; readonly kind: "link"; readonly target: string };

const err = (code: string): Error => Object.assign(new Error(code), { code });

/**
 * A `PathEnv` for `platform` holding `entries` (absolute paths in that OS's spelling: `"dir"`,
 * `"file"`, or `{ link: <absolute target> }`); every parent of an entry is a directory.
 */
export function virtualFs(platform: "win32" | "darwin" | "linux", entries: Record<string, "dir" | "file" | { link: string }>): PathEnv {
  const path: PlatformPath = platform === "win32" ? win32 : posix;
  const fold = platform === "win32" ? (x: string) => x.toLowerCase() : platform === "darwin" ? (x: string) => x.normalize("NFC").toLowerCase() : (x: string) => x;
  const map = new Map<string, Entry>();
  const add = (p: string, e: Entry) => map.set(fold(path.normalize(p)), e);
  for (const [p, v] of Object.entries(entries)) {
    let up = path.dirname(p);
    while (up !== path.dirname(up)) {
      if (!map.has(fold(up))) add(up, { path: up, kind: "dir" });
      up = path.dirname(up);
    }
    add(p, typeof v === "string" ? { path: path.normalize(p), kind: v } : { path: path.normalize(p), kind: "link", target: v.link });
  }
  const resolve = (p: string, hops: number): string => {
    if (hops > 40) throw err("ELOOP");
    const n = path.normalize(p);
    const root = path.parse(n).root;
    let cur = root;
    const parts = n.slice(root.length).split(/[\\/]+/).filter((c) => c !== "");
    for (let i = 0; i < parts.length; i++) {
      const next = path.join(cur, parts[i]!);
      const e = map.get(fold(next));
      if (e === undefined) throw err("ENOENT");
      if (e.kind === "link") return resolve(path.join(path.resolve(cur, e.target), ...parts.slice(i + 1)), hops + 1);
      if (e.kind === "file" && i < parts.length - 1) throw err("ENOTDIR");
      cur = e.path;
    }
    return cur;
  };
  return {
    platform,
    path,
    realpath: (p) => resolve(p, 0),
    readlink: (p) => {
      const n = path.normalize(p);
      const e = map.get(fold(path.join(resolve(path.dirname(n), 0), path.basename(n))));
      if (e === undefined) throw err("ENOENT");
      if (e.kind !== "link") throw err("EINVAL");
      return e.target;
    },
    lstat: (p) => {
      const n = path.normalize(p);
      const parent = resolve(path.dirname(n), 0);
      const e = map.get(fold(path.join(parent, path.basename(n))));
      if (e === undefined) throw err("ENOENT");
      return { isSymbolicLink: () => e.kind === "link" };
    },
    // No hardlinks are modelled here (the platform-stub tests do not exercise aliases).
    fileId: () => null,
    readdir: (p) => {
      const n = path.normalize(p);
      const base = fold(n.endsWith(path.sep) ? n : `${n}${path.sep}`);
      const out: { name: string; isDir: boolean; isSymbolicLink: boolean }[] = [];
      for (const [k, e] of map) if (k.startsWith(base) && !fold(k.slice(base.length)).includes(path.sep)) out.push({ name: path.basename(e.path), isDir: e.kind === "dir", isSymbolicLink: e.kind === "link" });
      return out;
    },
  };
}
