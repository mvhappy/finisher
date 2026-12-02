// Panel asset serving (first-class spec §5.8; plan 8K Task 16, Decided here 3): `finisherd`
// serves an installed package's panel files at `/<host>/<path>` on a listener of their own, where
// `<host>` is the package's panel origin host (`<hash>.<name>.<publisher>`, the tree hash in
// lowercase base32), so the URL carries the package hash and each package and version is its own
// origin once the shell maps it to `fin-panel://<host>/<path>` (passing the headers through). A
// path on the app's origin would let a panel navigate to app pages and still match `frame-src`.
// Served: only regular files inside the package folder of the version installed now (an older
// hash is not found, so nothing crosses versions), by a plain path (no `.`/`..` segment, encoded
// separator or backslash), through no symbolic link, with an extension of the closed media-type
// table, never under the host's reserved prefix (`/_finisher/`: the host stylesheet
// `/_finisher/base/v1.css` is 404 until sub-project 9 ships it). Every answer, a refusal included,
// carries the panel headers.
import { lstat, open, realpath } from "node:fs/promises";
import { isAbsolute, join, relative, sep } from "node:path";
import { PANEL_TABLES, type PanelPackage, panelHost, plainPath } from "@finisher/contracts/panel";
import { mediaTypeOf, PANEL_HEADERS } from "./headers.ts";

/** The largest package file served. */
export const MAX_PANEL_FILE_BYTES = 32 * 1024 * 1024;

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
  readonly body?: Buffer;
}

const refused = (status: 404 | 405): PanelAnswer => ({
  status,
  headers: { ...PANEL_HEADERS, "Content-Type": "text/plain; charset=utf-8", "Content-Length": "0", ...(status === 405 ? { Allow: "GET, HEAD" } : {}) },
});

/** The package file `rel` (`/`-separated) inside `dir`, through no link, or `undefined`. */
async function packageFile(dir: string, rel: string): Promise<string | undefined> {
  let root: string;
  try {
    root = await realpath(dir);
  } catch {
    return undefined;
  }
  let at = root;
  for (const part of rel.split("/")) {
    at = join(at, part);
    const st = await lstat(at).catch(() => undefined);
    if (st === undefined || st.isSymbolicLink()) return undefined;
  }
  const inside = relative(root, at);
  if (inside === "" || inside.startsWith(`..${sep}`) || inside === ".." || isAbsolute(inside)) return undefined;
  return at;
}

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
  if (!plainPath(path) || path.endsWith("/") || path.includes("//") || path.startsWith(PANEL_TABLES.hostReservedPrefix)) return refused(404);
  const type = mediaTypeOf(path);
  const pkg = packages.byHost(host);
  if (type === undefined || pkg === undefined) return refused(404);
  let rel: string;
  try {
    rel = decodeURIComponent(path.slice(1));
  } catch {
    return refused(404);
  }
  if (rel.split("/").some((s) => s === "" || s === "." || s === ".." || s.includes("\\") || s.includes("\0"))) return refused(404);
  const file = await packageFile(pkg.dir, rel);
  if (file === undefined) return refused(404);
  const fh = await open(file, "r").catch(() => undefined);
  if (fh === undefined) return refused(404);
  try {
    const st = await fh.stat();
    if (!st.isFile() || st.size > MAX_PANEL_FILE_BYTES) return refused(404);
    const body = method === "HEAD" ? undefined : await fh.readFile();
    return {
      status: 200,
      headers: { ...PANEL_HEADERS, "Content-Type": type, "Content-Length": String(body?.length ?? st.size) },
      ...(body === undefined ? {} : { body }),
    };
  } finally {
    await fh.close();
  }
}
