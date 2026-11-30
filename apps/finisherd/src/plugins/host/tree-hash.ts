// An installed plugin's tree hash, as the plugin store records it at install (#980 review): the
// hook layer checks a manifest against it before an advisory handler lapses (`hooks.ts`).
//
// The format is `fin_registry::package::tree_hash` (crates/fin-registry/src/package/tree.rs):
// BLAKE3 over `finisher-tree-v1\n`, then for every regular file under the root by its `/`-joined
// relative path, sorted by its UTF-8 bytes, `path \0 class \0 sha256-hex \n`, the class `x` for a
// file with the owner-execute bit (never on Windows) and `f` otherwise. A symbolic link, a special
// file or a name that is not UTF-8 is no tree (`undefined`), as is any read error.
// `treeOf` also keeps one file's bytes, the very bytes its hash line covers, so a caller parses
// what was verified and never a second read (#980 review).
// `plugins-tree-hash.test.ts` checks it against the native one.
import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { lstat, readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { blake3Hex } from "@finisher/fin-node";

const DOMAIN = "finisher-tree-v1\n";

/** A package tree's hash, and the bytes of the file `treeOf` was asked to keep (absent: no such regular file). */
export interface PackageTree {
  readonly hash: string;
  readonly kept?: Buffer;
}

async function sha256Of(path: string): Promise<string> {
  const h = createHash("sha256");
  for await (const chunk of createReadStream(path)) h.update(chunk as Buffer);
  return h.digest("hex");
}

/** The tree under `root` and the bytes of `keep` (a `/`-joined relative path) as hashed; `undefined` when it is no package tree. */
export async function treeOf(root: string, keep?: string): Promise<PackageTree | undefined> {
  const records: Array<{ readonly rel: Buffer; readonly line: Buffer }> = [];
  const exec = process.platform !== "win32";
  let kept: Buffer | undefined;
  try {
    const stack: Array<readonly [string, string]> = [[root, ""]];
    for (let next = stack.pop(); next !== undefined; next = stack.pop()) {
      const [dir, prefix] = next;
      for (const name of await readdir(dir, { encoding: "buffer" })) {
        const text = name.toString("utf8");
        if (!Buffer.from(text, "utf8").equals(name)) return undefined;
        const rel = prefix === "" ? text : `${prefix}/${text}`;
        const path = join(dir, text);
        const st = await lstat(path);
        if (st.isDirectory()) stack.push([path, rel]);
        else if (st.isFile()) {
          const cls = exec && (st.mode & 0o100) !== 0 ? "x" : "f";
          const relBytes = Buffer.from(rel, "utf8");
          let sha: string;
          if (rel === keep) {
            kept = await readFile(path);
            sha = createHash("sha256").update(kept).digest("hex");
          } else sha = await sha256Of(path);
          records.push({ rel: relBytes, line: Buffer.concat([relBytes, Buffer.from(`\0${cls}\0${sha}\n`, "utf8")]) });
        } else return undefined;
      }
    }
  } catch {
    return undefined;
  }
  records.sort((a, b) => Buffer.compare(a.rel, b.rel));
  const hash = blake3Hex(Buffer.concat([Buffer.from(DOMAIN, "utf8"), ...records.map((r) => r.line)]));
  return kept === undefined ? { hash } : { hash, kept };
}

/** The tree hash of the files under `root`; `undefined` when it cannot be read as a package tree. */
export async function treeHashOf(root: string): Promise<string | undefined> {
  return (await treeOf(root))?.hash;
}
