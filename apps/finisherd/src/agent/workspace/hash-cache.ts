// The BLAKE3s a long-lived reader of the workspace already took (plan 7G Task 12's review): a
// `workspace.watch` refreshes again and again, and a registered draft (a 2 GiB video) would be
// read whole by every refresh. A file is hashed again only when its identity changed: path,
// device, inode, size, modification and change time (`ctime` moves with any write, and no
// caller can set it back). Kept per scanned folder, to the files the last scan of it listed. As
// git's racy-stamp rule: a hash is not kept for a file stamped within `racyMs` of the scan (a
// coarse kernel clock could stamp a later write with the same time).
import { type TreeFile, workspaceScan } from "@finisher/fin-node";
import type { TrustedRoot } from "../../project-root.ts";

const keyOf = (f: TreeFile): string => [f.path, f.dev, f.ino, f.size, f.mtimeNs, f.ctimeNs].join("\0");

export class HashCache {
  readonly #byDir = new Map<string, Map<string, string>>();

  readonly racyMs: number;

  constructor(racyMs = 1000) {
    this.racyMs = racyMs;
  }

  /**
   * `workspaceScan(root, dir, sizes, max)`, each file of a size in `sizes` with its BLAKE3: from
   * the cache, or read by a second scan that hashes only the files not cached.
   */
  async scan(root: TrustedRoot, dir: string, sizes: readonly number[], max: number): Promise<{ files: TreeFile[]; truncated: boolean }> {
    const expect = { dev: root.dev, ino: root.ino };
    const wanted = new Set(sizes);
    const cached = this.#byDir.get(dir) ?? new Map<string, string>();
    const settled = BigInt(Date.now() - this.racyMs) * 1_000_000n;
    const listed = await workspaceScan(root.real, dir, [], max, expect, { hashPaths: [] });
    const missing = listed.files.filter((f) => wanted.has(f.size) && !cached.has(keyOf(f))).map((f) => f.path);
    // The second listing is the one answered (a file that came between is listed, unhashed, as
    // a draft; its event refreshes again).
    const scan = missing.length === 0 ? listed : await workspaceScan(root.real, dir, [], max, expect, { hashPaths: missing });
    const kept = new Map<string, string>();
    const files = scan.files.map((f): TreeFile => {
      if (!wanted.has(f.size)) return f;
      const key = keyOf(f);
      const blake3 = f.blake3 ?? cached.get(key);
      if (blake3 === undefined) return f;
      if (BigInt(f.mtimeNs) < settled && BigInt(f.ctimeNs) < settled) kept.set(key, blake3);
      return { ...f, blake3 };
    });
    this.#byDir.set(dir, kept);
    return { files, truncated: scan.truncated };
  }
}
