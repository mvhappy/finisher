// An installed pack's files read through no link (the nightly audit; as the panel files are,
// `plugins/ui/panel/assets.ts`): the pack's facts (`wiring.ts`) are read from its store folder (a
// developer plugin's own folder), whose files the native validator and `templateNames` open by path.
//
// - `referencedTree`: what the validator reads, `lstat`ed: the folder, its manifest and every
//   package path the manifest's `messages` and `contributes` name that is there (a folder whole).
//   A link, or anything but a file or a folder, refuses the pack; a path that is not there is the
//   validator's to report. Only those: a developer's folder may hold links it never reads (a
//   `node_modules`), and a large checkout is not walked. Its answer (each entry's path and
//   identity) is taken before the validator runs and compared after, so a swap is refused too.
// - `readPackageFile`: one package path, each component spelled exactly as its folder lists it
//   (an alias a file system resolves, another case or a short name, is refused) and no link,
//   checked before the open and after it; the open follows no final link and never blocks, and
//   the opened file must be the one checked.
//
// Identities are `dev:ino` read as bigints (`agent/path-identity.ts`): a volume with no file id
// (0 or all ones) refuses, as two files could not be told apart. Every refusal is
// `PLUGIN_MANIFEST_INVALID` and names the package path.
//
// Node has no `openat`: a component swapped and swapped back between two checks is not seen. That
// needs write access to the installed store, whose files are the user's own, the residual the
// panel files accept (fc §5.8, pl §24.4).

import { type BigIntStats, closeSync, constants, fstatSync, lstatSync, openSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { isPackagePath } from "../agent/definitions/bundled-files.ts";
import { CONFIG_FILE_MAX } from "../agent/file-cache.ts";
import { identity } from "../agent/path-identity.ts";

const MANIFEST_FILE = "finisher-plugin.json";

/** A refusal as the pack's problem reports it (`sources.ts`). */
const refused = (message: string) => Object.assign(new Error(message), { code: "PLUGIN_MANIFEST_INVALID" });

const lstat = (path: string): BigIntStats | undefined => {
  try {
    return lstatSync(path, { bigint: true });
  } catch (e) {
    if ((e as { code?: unknown }).code === "ENOENT" || (e as { code?: unknown }).code === "ENOTDIR") return undefined;
    throw refused(`${path}: ${(e as Error).message}`);
  }
};

/** The entry at `path`, which a check before found there. */
const still = (path: string, what: string): BigIntStats => lstat(path) ?? (() => { throw refused(`${what} changed while read`); })();

function idOf(st: BigIntStats, what: string): string {
  const id = identity(st);
  if (id === undefined) throw refused(`${what} has no file identity`);
  return id;
}

/** `st` at `what`: a file or a folder and no link, else refused. */
function plain(st: BigIntStats, what: string): BigIntStats {
  if (st.isSymbolicLink()) throw refused(`${what} is a link`);
  if (!st.isDirectory() && !st.isFile()) throw refused(`${what} is not a file or a folder`);
  return st;
}

/** The pack folder itself: there, a folder and no link. */
function top(dir: string): BigIntStats {
  const st = lstat(dir);
  if (st === undefined) throw refused("the pack folder is not there");
  if (plain(st, "the pack folder").isDirectory()) return st;
  throw refused("the pack folder is not a folder");
}

/** Every entry of the folder `path` (package path `rel`) and below, as `rel dev:ino` lines. */
function tree(path: string, rel: string, out: string[]) {
  const st = plain(still(path, rel), rel);
  out.push(`${rel}\0${idOf(st, rel)}`);
  if (st.isDirectory()) for (const name of readdirSync(path).sort()) tree(join(path, name), `${rel}/${name}`, out);
}

/** Strings a manifest names under `messages` and `contributes` (where its files are named). */
function named(m: unknown): Set<string> {
  const out = new Set<string>();
  const visit = (v: unknown) => {
    if (typeof v === "string") out.add(v.replace(/\/+$/, ""));
    else if (Array.isArray(v)) v.forEach(visit);
    else if (v !== null && typeof v === "object") Object.values(v).forEach(visit);
  };
  const o = (m ?? {}) as { messages?: unknown; contributes?: unknown };
  visit(o.messages);
  visit(o.contributes);
  return out;
}

/** What the validator reads in `dir` (see above), none a link, as lines; throws at a link. */
export function referencedTree(dir: string): string {
  const out = [`\0${idOf(top(dir), "the pack folder")}`];
  // No manifest, or one that is not JSON: the validator reports it. A linked one is refused.
  if (lstat(join(dir, MANIFEST_FILE)) === undefined) return out.join("\n");
  const bytes = readPackageFile(dir, MANIFEST_FILE);
  let manifest: unknown;
  try {
    manifest = JSON.parse(bytes.toString("utf8"));
  } catch {
    return out.join("\n");
  }
  out.push(`${MANIFEST_FILE}\0read`);
  for (const rel of [...named(manifest)].filter(isPackagePath).sort()) {
    let at = dir;
    const parts = rel.split("/");
    for (const [i, part] of parts.entries()) {
      at = join(at, part);
      const what = parts.slice(0, i + 1).join("/");
      const st = lstat(at);
      if (st === undefined) {
        out.push(`${what}\0missing`);
        break;
      }
      if (i === parts.length - 1) tree(at, what, out);
      else if (!plain(st, what).isDirectory()) break;
      else out.push(`${what}\0${idOf(st, what)}`);
    }
  }
  return out.join("\n");
}

/** `dir` and each component of `rel` by `lstat`, each spelled as its folder lists it and none a link. */
function walk(dir: string, rel: string): string[] {
  const out = [idOf(top(dir), "the pack folder")];
  let at = dir;
  const parts = rel.split("/");
  parts.forEach((part, i) => {
    if (!readdirSync(at).includes(part)) throw refused(`${rel}: no entry ${JSON.stringify(part)}`);
    at = join(at, part);
    const what = `${rel}: ${parts.slice(0, i + 1).join("/")}`;
    const st = plain(still(at, what), what);
    if (i < parts.length - 1 ? !st.isDirectory() : !st.isFile()) throw refused(`${what} is not a ${i < parts.length - 1 ? "folder" : "file"}`);
    out.push(idOf(st, what));
  });
  return out;
}

/** The package file `rel` inside `dir`, read through no link (see above); throws otherwise. */
export function readPackageFile(dir: string, rel: string, max = CONFIG_FILE_MAX): Buffer {
  if (!isPackagePath(rel)) throw refused(`${JSON.stringify(rel)} is not a package path`);
  const before = walk(dir, rel);
  let fd: number;
  try {
    fd = openSync(join(dir, ...rel.split("/")), constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
  } catch (e) {
    throw refused(`${rel}: ${(e as Error).message}`);
  }
  try {
    const st = fstatSync(fd, { bigint: true });
    if (!st.isFile() || idOf(st, rel) !== before[before.length - 1]) throw refused(`${rel}: changed while opened`);
    if (st.size > BigInt(max)) throw refused(`${rel}: larger than ${max} bytes`);
    const bytes = readFileSync(fd);
    if (bytes.length > max) throw refused(`${rel}: larger than ${max} bytes`);
    const after = walk(dir, rel);
    if (after.length !== before.length || after.some((a, i) => a !== before[i])) throw refused(`${rel}: a folder on the way changed while read`);
    return bytes;
  } finally {
    closeSync(fd);
  }
}
