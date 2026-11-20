// `project.create` without a folder (arch D50, #318; owner decision 2026-11-20): the project
// goes into the first of `server.projectRoots` (created if missing; no setting of its own), in
// a folder named after the project, made safe on every platform and de-duplicated with
// " 2" … " 99". A folder that already holds a project is tried (a retry with the same `idemKey`
// gets the project it made; another is `PROJECT_EXISTS`, and the next name is tried); a folder
// that exists without one, a file or a link is someone's own and never used; a free name is
// claimed with an exclusive mkdir before the store sees it. Chosen after
// authorisation, by the handler: the caller named no path, so the chain checked none. An
// unreadable settings file means the default roots, as for a device's roots (`readServerSettings`).
import { accessSync, constants, existsSync, lstatSync, mkdirSync, rmdirSync, type Stats } from "node:fs";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect, Semaphore } from "effect";
import { canonicalPath } from "./chain/resolve.ts";
import { finError } from "./errors.ts";
import { requireAbsolute } from "./paths.ts";
import { defaultProjectRoots, readServerSettings } from "./net/server-settings.ts";

/** The most characters a folder name made from a project name keeps, and its UTF-8 bytes (room left for " 99" in ext4's 255). */
const NAME_MAX = 100;
const NAME_BYTES = 240;
const COPIES_MAX = 99;
/** Stems Windows reserves for devices, whatever follows the first dot (superscript digits too). */
const RESERVED = /^(con|prn|aux|nul|conin\$|conout\$|com[0-9\u00b9\u00b2\u00b3]|lpt[0-9\u00b9\u00b2\u00b3])$/i;

/** `s` cut at a code point to `NAME_MAX` characters, `NAME_BYTES` UTF-8 bytes and as many decomposed UTF-16 units (HFS+). */
function clip(s: string): string {
  let out = "";
  let bytes = 0;
  let nfd = 0;
  for (const c of s) {
    const b = Buffer.byteLength(c);
    const d = c.normalize("NFD").length;
    if (out.length + c.length > NAME_MAX || bytes + b > NAME_BYTES || nfd + d > NAME_BYTES) break;
    out += c;
    bytes += b;
    nfd += d;
  }
  return out;
}

/** `name` as a folder name every platform takes: no separators, reserved characters or device stems, no trailing dots or spaces, within its length. */
export function safeFolderName(name: string): string {
  let s = clip(
    name
      .normalize("NFC")
      .replace(/[\u0000-\u001f\u007f]+/g, " ")
      .replace(/[<>:"/\\|?*]/g, "-")
      .replace(/\s+/g, " ")
      .trim(),
  ).replace(/[. ]+$/, "");
  if (s === "" || /^\.+$/.test(s)) s = "Project";
  const dot = s.indexOf(".");
  const stem = dot < 0 ? s : s.slice(0, dot);
  if (RESERVED.test(stem.trim())) s = clip(`${stem} project${dot < 0 ? "" : s.slice(dot)}`).replace(/[. ]+$/, "");
  return s;
}

type Create = (dir: string, name: string, rate: string, idemKey?: string) => Effect.Effect<{ projectId: string; rev: number }, FinError>;

/** One placement at a time in this server: a retry then always finds the project file a first create wrote (review of #318). */
const placing = Semaphore.makeUnsafe(1);

const unusable = (root: string, error: unknown) =>
  finError("PROJECT_DIR_UNWRITABLE", `the project folder ${root} cannot be used`, { root, error: String(error) }, "Check server.projectRoots in the Finisher server's settings, or create the project in a folder you name.");

/** What is at `path`, not following a link: nothing, a project's folder, anything else (a link, a file, someone's folder), or an error reading it. */
function entry(path: string): "none" | "project" | "taken" | Error {
  try {
    const st = lstatSync(path);
    if (!st.isDirectory()) return "taken";
    return lstatSync(join(path, "finisher.project.json"), { throwIfNoEntry: false })?.isFile() === true ? "project" : "taken";
  } catch (e) {
    return (e as NodeJS.ErrnoException).code === "ENOENT" ? "none" : (e as Error);
  }
}

/** Makes `dir` as a new, empty folder of this create (never one that is there already, whatever it is): its identity, or `false` when something took the name first. */
function claim(dir: string): Stats | false | Error {
  try {
    mkdirSync(dir);
    return lstatSync(dir);
  } catch (e) {
    return (e as NodeJS.ErrnoException).code === "EEXIST" ? false : (e as Error);
  }
}

/** Removes the folder `claim` made after a failed create, only if it is still that folder and empty. */
function unclaim(dir: string, made: Stats): void {
  try {
    const now = lstatSync(dir);
    if (now.isDirectory() && now.ino === made.ino && now.dev === made.dev) rmdirSync(dir);
  } catch {
    // Gone, replaced or not empty: left as it is.
  }
}

export function placeProject(roots: ReadonlyArray<string>, name: string, rate: string, idemKey: string | undefined, create: Create): Effect.Effect<{ projectId: string; rev: number }, FinError> {
  // Uninterruptible once it holds the permit: a caller gone mid-create leaves the create running
  // (the store's is native), and the next placement must see what it wrote (review of #318).
  return placing.withPermits(1)(
    Effect.uninterruptible(
      Effect.gen(function* () {
        const configured = roots[0];
        if (configured === undefined) return yield* Effect.fail(finError("PROJECT_DIR_UNWRITABLE", "this server has no project folder to create a project in", { root: null }, "Set server.projectRoots in the Finisher server's settings, or create the project in a folder you name."));
        // Made if missing (an existing one, a volume's root among them, is not made again), then
        // used as the path the device-root check resolves (`canonicalPath`); it must be a folder
        // the server can search and write.
        yield* Effect.try({ try: () => existsSync(configured) || mkdirSync(configured, { recursive: true }), catch: (e) => unusable(configured, e) });
        const root = yield* Effect.promise(() => canonicalPath(configured));
        yield* Effect.try({
          try: () => {
            if (!lstatSync(root).isDirectory()) throw new Error("not a folder");
            accessSync(root, constants.W_OK | constants.X_OK);
          },
          catch: (e) => unusable(configured, e),
        });
        const base = safeFolderName(name);
        const dirs = Array.from({ length: COPIES_MAX }, (_, i) => join(root, i === 0 ? base : `${base} ${i + 1}`));
        // A candidate that cannot be read is someone else's: taken.
        const at = dirs.map((d) => {
          const e = entry(d);
          return e instanceof Error ? "taken" : e;
        });
        // A retry (same key) finds the project it made wherever it is, even if a name before it was freed since.
        if (idemKey !== undefined) {
          for (const [i, dir] of dirs.entries()) {
            if (at[i] !== "project") continue;
            const made = yield* Effect.result(create(dir, name, rate, idemKey));
            if (made._tag === "Success") return made.success;
            if (made.failure.code !== "PROJECT_EXISTS") return yield* Effect.fail(made.failure);
          }
        }
        for (const [i, dir] of dirs.entries()) {
          if (at[i] !== "none") continue;
          // Claimed as a new folder of this create: one made or linked there since is not used.
          const claimed = claim(dir);
          if (claimed instanceof Error) return yield* Effect.fail(unusable(configured, claimed));
          if (claimed === false) continue;
          const made = yield* Effect.result(create(dir, name, rate, idemKey));
          if (made._tag === "Success") return made.success;
          unclaim(dir, claimed);
          if (made.failure.code !== "PROJECT_EXISTS") return yield* Effect.fail(made.failure);
        }
        return yield* Effect.fail(finError("PROJECT_EXISTS", `every folder for "${base}" in ${root} is taken`, { root, name: base }, "Name the project differently, or create it in a folder you name."));
      }),
    ),
  );
}

/** `project.create`: in the folder it names (absolute and normalised, or `INVALID_PATH`), or placed in the server's project folder. */
export function createProject(serverData: string | undefined, req: { dir?: string | undefined; name: string; rate: string; idemKey?: string | undefined }, create: Create) {
  if (req.dir !== undefined) return Effect.flatMap(requireAbsolute("dir", req.dir), (d) => create(d, req.name, req.rate, req.idemKey));
  const roots = serverData === undefined ? defaultProjectRoots() : readServerSettings(serverData).projectRoots;
  return placeProject(roots, req.name, req.rate, req.idemKey, create);
}
