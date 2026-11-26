// Mounts and name folding, shared by the agent's path worker (#530, `agent/path-worker.ts`) and the
// media limiter for originals (#218, `media/original-fs.ts`): how a platform folds names
// (`foldFor`), whether a path is at or under a place (`under`), the mount a stuck place lies on
// (`mountOf`), and this host's mount table (`hostMountPoints`: Linux's `/proc/self/mountinfo`,
// darwin's from fin-node once `agent/cli-home.ts` sets it, none on Windows, which needs none).
// fin-node-free.
import { readFileSync } from "node:fs";
import { posix, win32 } from "node:path";

/** What `under` needs of a platform: how it folds names and its separator. */
export interface PlatformSep {
  readonly platform: NodeJS.Platform;
  readonly path: { readonly sep: string };
}

/**
 * How `platform` compares names and paths: Windows by case, darwin by case and Unicode form, and
 * on darwin a leading `/System/Volumes/Data` folded away (owner, 2026-11-16; Mac run at f5d0799d):
 * the data volume's firmlinks (`/Users`, `/private`, `/Volumes`, `/opt`, …) name the same folders
 * there, so both sides of every comparison fold alike. Folding only merges spellings.
 */
export const foldFor = (platform: NodeJS.Platform): ((x: string) => string) =>
  platform === "darwin"
    ? (x) => {
        const f = x.normalize("NFC").toLowerCase();
        return /^\/system\/volumes\/data(\/|$)/.test(f) ? f.slice("/system/volumes/data".length) || "/" : f;
      }
    : platform === "win32"
      ? (x) => x.toLowerCase()
      : (x) => x;

/**
 * The mount a stuck place lies on (#530 review), which the other threads then avoid, so one dead
 * mount costs one thread, not one per file on it. Where that mount is the system's own root, the
 * place itself is kept instead, so a call stuck there (a slow root disk, a link from it to a dead
 * share) never makes every path late:
 *
 * - **Windows:** a UNC share (`\\server\share\`, verbatim `\\?\UNC\…` too) or a drive other
 *   than the system drive (`systemDrive`, `%SystemDrive%`): its root; on the system drive, the place.
 * - **Elsewhere:** the longest mount point of `mounts` holding it (Linux's `/proc/self/mountinfo`,
 *   darwin's table where finisherd has one), compared and chosen as the platform folds names, never
 *   one that folds to `/` (the root, and on darwin `/System/Volumes/Data`, the root's data volume):
 *   with none, or no table, the place.
 */
export function mountOf(place: string, platform: NodeJS.Platform, mounts: readonly string[] | undefined, systemDrive = process.env.SystemDrive ?? "C:"): string {
  if (platform === "win32") {
    const p = winForm(place);
    const root = win32.parse(p).root;
    if (root === "") return p;
    // A UNC share (`\\server\share\`): its root.
    if (root.startsWith("\\\\")) return root;
    if (!/^[A-Za-z]:/.test(root)) return p;
    return root.slice(0, 2).toLowerCase() === systemDrive.slice(0, 2).toLowerCase() ? p : root;
  }
  const env: PlatformSep = { platform, path: posix };
  const fold = foldFor(platform);
  let best: { readonly m: string; readonly len: number } | undefined;
  for (const m of mounts ?? []) {
    const f = fold(m);
    if (f === "/" || !under(place, m, env)) continue;
    if (best === undefined || f.length > best.len) best = { m, len: f.length };
  }
  return best?.m ?? place;
}

/** A Windows path in its plain form: `\` separators, `\\?\UNC\server\share` as `\\server\share`, `\\?\C:\` as `C:\`. */
export function winForm(p: string): string {
  const b = p.replaceAll("/", "\\");
  if (/^\\\\[?.]\\UNC\\/i.test(b)) return `\\\\${b.slice(8)}`;
  if (/^\\\\[?.]\\[A-Za-z]:/.test(b)) return b.slice(4);
  return b;
}

/** Whether `p` is `place` or under it, as `platform` folds names (on Windows in their plain forms, `winForm`). */
export function under(p: string, place: string, env: PlatformSep): boolean {
  const fold = foldFor(env.platform);
  const win = env.platform === "win32";
  const a = fold(win ? winForm(p) : p);
  const b = fold(win ? winForm(place) : place);
  return a === b || a.startsWith(b.endsWith(env.path.sep) ? b : b + env.path.sep);
}

/** The mount points of a `/proc/<pid>/mountinfo` text (field 5, octal escapes decoded). */
export function mountPointsOf(text: string): string[] {
  const out: string[] = [];
  for (const line of text.split("\n")) {
    const at = line.split(" ")[4];
    if (at !== undefined && at !== "") out.push(at.replace(/\\([0-7]{3})/g, (_, o: string) => String.fromCharCode(Number.parseInt(o, 8))));
  }
  return out;
}

// darwin's mount table, from fin-node (`cli-home.ts` sets it), so the guard's modules and their
// tests load without fin-node; unset, a darwin search uses the bounded folder scan.
let darwinMounts: (() => readonly string[]) | undefined;
/** darwin's table where production set one (read at each check). */
export const darwinMountTable = (): (() => readonly string[]) | undefined => darwinMounts;
/** Sets where a darwin host reads its mount table (`cli-home.ts`: fin-node's `mountPoints`). */
export function setHostMountTable(table: (() => readonly string[]) | undefined): void {
  darwinMounts = table;
}

/** Linux's mount table of this process, read afresh each call (throws where it cannot be read). */
export const linuxMountTable = (): string[] => mountPointsOf(readFileSync("/proc/self/mountinfo", "utf8"));

/** This host's mount points as `platform` sees them, or undefined where there is no table (or it cannot be read). */
export function hostMountPoints(platform: NodeJS.Platform = process.platform): readonly string[] | undefined {
  if (platform !== process.platform) return undefined;
  try {
    return platform === "linux" ? linuxMountTable() : platform === "darwin" ? darwinMounts?.() : undefined;
  } catch {
    return undefined;
  }
}
