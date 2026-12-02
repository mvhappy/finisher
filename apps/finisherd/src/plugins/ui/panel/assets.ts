// Panel asset serving (first-class spec §5.8; plan 8K Task 16, Decided here 3): `finisherd`
// serves an installed package's panel files at `/<host>/<path>` on a listener of their own, where
// `<host>` is the package's panel origin host (`<hash>.<name>.<publisher>`, the tree hash in
// lowercase base32), so the URL carries the package hash and each package and version is its own
// origin once the shell maps it to `fin-panel://<host>/<path>` (passing the headers through). A
// path on the app's origin would let a panel navigate to app pages and still match `frame-src`.
// Served: only regular files inside the package folder of the version installed now (an older
// hash is not found, so nothing crosses versions), by a plain path (no `.`/`..` segment, encoded
// separator or backslash), through no symbolic link, with an extension of the closed media-type
// table (the decoded path checked, in any case), never under the host's reserved prefix (`/_finisher/`: the host stylesheet
// `/_finisher/base/v1.css` is 404 until sub-project 9 ships it). Every answer, a refusal included,
// carries the panel headers.
import { constants, type Stats } from "node:fs";
import { type FileHandle, lstat, open } from "node:fs/promises";
import { join } from "node:path";
import type { Readable } from "node:stream";
import { PANEL_TABLES, type PanelPackage, panelHost, plainPath } from "@finisher/contracts/panel";
import { mediaTypeOf, PANEL_HEADERS } from "./headers.ts";

/** An installed package whose panel files may be served: its absolute folder. */
export interface ServedPackage extends PanelPackage {
  readonly dir: string;
}

/** The packages served now, by panel origin host. */
export interface PanelPackages {
  byHost(host: string): ServedPackage | undefined;
}

/** The installed packages `list` names now (re-read on every request, so an update ends the old hash). */
export function panelPackages(list: () => Iterable<ServedPackage>): PanelPackages {
  return {
    byHost(host) {
      for (const p of list()) if (panelHost(p) === host) return p;
      return undefined;
    },
  };
}

export interface PanelAnswer {
  readonly status: 200 | 404 | 405;
  readonly headers: Readonly<Record<string, string>>;
  /** The file's bytes, streamed (a `GET` answered `200` only). */
  readonly body?: Readable;
}

const refused = (status: 404 | 405): PanelAnswer => ({
  status,
  headers: { ...PANEL_HEADERS, "Content-Type": "text/plain; charset=utf-8", "Content-Length": "0", ...(status === 405 ? { Allow: "GET, HEAD" } : {}) },
});

const sameFile = (a: Stats, b: Stats) => a.dev === b.dev && a.ino === b.ino;

/**
 * The package file `rel` (`/`-separated) inside `dir`, opened through no link: the folder itself
 * must not be a link, the file is opened without following a final link, and then every
 * component of the path is checked to be no link, the last one being the very file opened (same
 * device and inode), so a tree changed between the checks and the open is refused.
 */
async function openPackageFile(dir: string, rel: string): Promise<FileHandle | undefined> {
  const top = await lstat(dir).catch(() => undefined);
  if (top === undefined || !top.isDirectory()) return undefined;
  const fh = await open(join(dir, ...rel.split("/")), constants.O_RDONLY | constants.O_NOFOLLOW).catch(() => undefined);
  if (fh === undefined) return undefined;
  try {
    let at = dir;
    let last: Stats | undefined;
    for (const part of rel.split("/")) {
      at = join(at, part);
      last = await lstat(at).catch(() => undefined);
      if (last === undefined || last.isSymbolicLink()) throw new Error("link");
    }
    const st = await fh.stat();
    const again = await lstat(dir).catch(() => undefined);
    if (last === undefined || !st.isFile() || !sameFile(st, last) || again === undefined || !sameFile(again, top)) throw new Error("moved");
    return fh;
  } catch {
    await fh.close();
    return undefined;
  }
}

/** Whether a decoded package path is under the host's reserved prefix, in any case. */
const reserved = (rel: string) => `/${rel}`.toLowerCase().startsWith(PANEL_TABLES.hostReservedPrefix.toLowerCase());

/**
 * The answer to a `method` request for `pathname` (the request target's path, before any query):
 * `/<host>/<path>`.
 */
export async function servePanelAsset(packages: PanelPackages, method: string, pathname: string): Promise<PanelAnswer> {
  if (method !== "GET" && method !== "HEAD") return refused(405);
  if (!pathname.startsWith("/")) return refused(404);
  const slash = pathname.indexOf("/", 1);
  if (slash < 0) return refused(404);
  const host = pathname.slice(1, slash);
  const path = pathname.slice(slash);
  if (!plainPath(path) || path.endsWith("/") || path.includes("//")) return refused(404);
  let rel: string;
  try {
    rel = decodeURIComponent(path.slice(1));
  } catch {
    return refused(404);
  }
  // The decoded path decides the file, so every rule reads it (an encoded `_` must not reach the
  // reserved prefix; a case-insensitive file system must not either).
  if (rel.split("/").some((s) => s === "" || s === "." || s === ".." || s.includes("\\") || s.includes("\0")) || reserved(rel)) return refused(404);
  const type = mediaTypeOf(rel);
  const pkg = packages.byHost(host);
  if (type === undefined || pkg === undefined) return refused(404);
  const fh = await openPackageFile(pkg.dir, rel);
  if (fh === undefined) return refused(404);
  const st = await fh.stat();
  const headers = { ...PANEL_HEADERS, "Content-Type": type, "Content-Length": String(st.size) };
  if (method === "HEAD") {
    await fh.close();
    return { status: 200, headers };
  }
  return { status: 200, headers, body: fh.createReadStream({ autoClose: true }) };
}
