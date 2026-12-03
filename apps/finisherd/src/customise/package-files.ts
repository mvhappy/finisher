// An installed pack's files read through no link (the nightly audit; as the panel files are,
// `plugins/ui/panel/assets.ts`): the pack's facts (`wiring.ts`) are read from its store folder,
// whose files the native validator and `templateNames` open by path.
//
// - `linkFreeTree`: every entry of the folder, the folder itself included, `lstat`ed: a link, or
//   anything but a file or a folder, refuses the whole pack. Its answer (each entry's path, device
//   and inode) is taken before the validator reads the folder and compared after, so a folder
//   swapped while read is refused too.
// - `readPackageFile`: one package path, each component spelled exactly as its folder lists it
//   (an alias a file system resolves, another case or a short name, is refused) and no link,
//   checked before the open and after it; the open follows no final link and never blocks, and
//   the opened file must be the one checked (device and inode).
//
// Node has no `openat`: a component swapped and swapped back between two checks is not seen. That
// needs write access to the installed store, whose files are the user's own, the residual the
// panel files accept (fc §5.8, pl §24.4).

import { closeSync, constants, fstatSync, lstatSync, openSync, readdirSync, readFileSync, type Stats } from "node:fs";
import { join } from "node:path";
import { isPackagePath } from "../agent/definitions/bundled-files.ts";
import { CONFIG_FILE_MAX } from "../agent/file-cache.ts";

const id = (st: Stats) => `${st.dev}:${st.ino}`;

/** Every entry under `dir` (and `dir`), none a link, as `path dev:ino` lines; throws at a link. */
export function linkFreeTree(dir: string): string {
  const out: string[] = [];
  const visit = (path: string, rel: string) => {
    const st = lstatSync(path);
    const what = rel === "" ? "the pack folder" : rel;
    if (st.isSymbolicLink()) throw new Error(`${what} is a link`);
    if (!st.isDirectory() && !st.isFile()) throw new Error(`${what} is not a file or a folder`);
    out.push(`${rel}\0${id(st)}`);
    if (st.isDirectory()) for (const name of readdirSync(path).sort()) visit(join(path, name), rel === "" ? name : `${rel}/${name}`);
  };
  visit(dir, "");
  return out.join("\n");
}

/** `dir` and each component of `rel` by `lstat`, each spelled as its folder lists it and none a link. */
function walk(dir: string, rel: string): Stats[] {
  const top = lstatSync(dir);
  if (top.isSymbolicLink() || !top.isDirectory()) throw new Error("the pack folder is a link or not a folder");
  const out: Stats[] = [top];
  let at = dir;
  const parts = rel.split("/");
  parts.forEach((part, i) => {
    if (!readdirSync(at).includes(part)) throw new Error(`${rel}: no entry ${JSON.stringify(part)}`);
    at = join(at, part);
    const st = lstatSync(at);
    if (st.isSymbolicLink()) throw new Error(`${rel}: ${parts.slice(0, i + 1).join("/")} is a link`);
    if (i < parts.length - 1 ? !st.isDirectory() : !st.isFile()) throw new Error(`${rel}: ${parts.slice(0, i + 1).join("/")} is not a ${i < parts.length - 1 ? "folder" : "file"}`);
    out.push(st);
  });
  return out;
}

/** The package file `rel` inside `dir`, read through no link (see above); throws otherwise. */
export function readPackageFile(dir: string, rel: string, max = CONFIG_FILE_MAX): Buffer {
  if (!isPackagePath(rel)) throw new Error(`${JSON.stringify(rel)} is not a package path`);
  const before = walk(dir, rel);
  const fd = openSync(join(dir, ...rel.split("/")), constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
  try {
    const st = fstatSync(fd);
    if (!st.isFile() || id(st) !== id(before[before.length - 1]!)) throw new Error(`${rel}: changed while opened`);
    if (st.size > max) throw new Error(`${rel}: larger than ${max} bytes`);
    const bytes = readFileSync(fd);
    if (bytes.length > max) throw new Error(`${rel}: larger than ${max} bytes`);
    const after = walk(dir, rel);
    if (after.length !== before.length || after.some((a, i) => id(a) !== id(before[i]!))) throw new Error(`${rel}: a folder on the way changed while read`);
    return bytes;
  } finally {
    closeSync(fd);
  }
}
