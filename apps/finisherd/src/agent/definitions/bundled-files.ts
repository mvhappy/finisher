// Where the bundled packs' agent content files are (8J Tasks 9 to 11): each pack folder under a
// bundled root that holds a `finisher-plugin.json` listing `contributes.prompts` (or `roles`,
// `skills`). A symbolic link anywhere in them is refused (`refuseBundledLinks`). Node-only imports
// and no runtime-only syntax, so `scripts/bundle-native-plugins.mjs` loads this file too (the
// assembly refuses a duplicate local name).
import { existsSync, readdirSync, readFileSync, realpathSync } from "node:fs";
import { isAbsolute, join, relative } from "node:path";

/** The agent content kinds a bundled pack lists, by their `contributes` key. */
export type BundledKind = "prompts" | "roles" | "skills";

/** One agent content file of a bundled pack. */
export interface BundledFile {
  /** The pack's id from its manifest. */
  readonly pack: string;
  /** The pack's folder name under the root. */
  readonly folder: string;
  /** The path the manifest lists. */
  readonly file: string;
  readonly text: string;
}

const MANIFEST = "finisher-plugin.json";

/** `path`'s real location, refused when it leaves `base` (a link that escapes the pack). */
function within(base: string, path: string, what: string): string {
  let real: string;
  try {
    real = realpathSync(path);
  } catch (e) {
    throw new Error(`${what} cannot be read: ${(e as Error).message}`);
  }
  const rel = relative(base, real);
  if (rel === ".." || rel.startsWith("../") || rel.startsWith("..\\") || isAbsolute(rel)) throw new Error(`${what} is outside the pack`);
  return real;
}

/**
 * Refuses a symbolic link anywhere in the bundled packs under `root`: a pack folder, a manifest, a
 * prompt file or anything else the assembly copies (`lstat`, never followed). Bundled packs are
 * the app's own tracked files and need none, and a copy would point a link back into the source
 * tree. The bundle's own root is resolved, not refused. Throws naming the path under the root.
 */
export function refuseBundledLinks(bundleRoot: string): void {
  // The root itself is configuration (`FIN_BUNDLED_PLUGINS_DIR`, an install's resources folder a
  // package may link): resolved once, never refused. Everything beneath it is pack content.
  const root = realpathSync(bundleRoot);
  const walk = (dir: string): void => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, e.name);
      if (e.isSymbolicLink()) throw new Error(`bundled pack ${relative(root, path).split("\\").join("/")} is a symbolic link: bundled packs hold none`);
      if (e.isDirectory()) walk(path);
    }
  };
  walk(root);
}

/**
 * `fin_plugin_api::validate::is_package_path`, as install validation checks a listed file: a
 * relative `/`-separated path with no empty, `.` or `..` component, no `\\`, NUL or control
 * character, and no drive letter; at most 1,024 bytes. Checked on the entry as written, before
 * any join could normalise it.
 */
export function isPackagePath(p: unknown): p is string {
  if (typeof p !== "string" || p === "" || Buffer.byteLength(p) > 1024 || p.startsWith("/") || p.includes("\\")) return false;
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f-\u009f]/.test(p)) return false;
  const parts = p.split("/");
  if (Buffer.byteLength(parts[0]!) === 2 && parts[0]!.endsWith(":")) return false;
  return parts.every((c) => c !== "" && c !== "." && c !== "..");
}

/** The folders of `root` that hold a bundled pack's manifest, sorted. */
export function bundledPacks(bundleRoot: string): string[] {
  const root = realpathSync(bundleRoot);
  return readdirSync(root, { withFileTypes: true })
    .filter((e) => e.isDirectory() && existsSync(join(root, e.name, MANIFEST)))
    .map((e) => e.name)
    .sort();
}

/** Every `kind` file the bundled packs under `root` list, in pack then manifest order; a bad manifest or file throws, naming it. */
export function bundledFiles(bundleRoot: string, kind: BundledKind): BundledFile[] {
  const root = realpathSync(bundleRoot);
  refuseBundledLinks(root);
  const out: BundledFile[] = [];
  for (const folder of bundledPacks(root)) {
    const dir = join(root, folder);
    const manifest = join(dir, MANIFEST);
    const base = realpathSync(dir);
    const at = `bundled pack ${folder}`;
    const realManifest = within(base, manifest, `${at}: ${MANIFEST}`);
    let m: { id?: unknown; contributes?: Partial<Record<BundledKind, unknown>> };
    try {
      m = JSON.parse(readFileSync(realManifest, "utf8")) as typeof m;
    } catch (e) {
      throw new Error(`${at}: ${MANIFEST} is not valid JSON: ${(e as Error).message}`);
    }
    const files = m?.contributes?.[kind];
    if (typeof m?.id !== "string" || !Array.isArray(files)) continue;
    for (const f of files) {
      if (!isPackagePath(f)) throw new Error(`${at}: ${JSON.stringify(f)} is not a package path (relative, \`/\`-separated, no empty, \`.\` or \`..\` part)`);
      const real = within(base, join(dir, ...f.split("/")), `${at}: ${f}`);
      out.push({ pack: m.id, folder, file: f, text: readFileSync(real, "utf8") });
    }
  }
  return out;
}
