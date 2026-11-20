// `project.create` without a folder (arch D50, #318; owner decision 2026-11-20): the project
// goes into the first of `server.projectRoots` (created if missing; no setting of its own), in
// a folder named after the project, made safe on every platform and de-duplicated with
// " 2" … " 99". A folder that already holds a project is tried (a retry with the same `idemKey`
// gets the project it made; another is `PROJECT_EXISTS`, and the next name is tried); a folder
// that exists without one, a file or a link is someone's own and never used. Chosen after
// authorisation, by the handler: the caller named no path, so the chain checked none. An
// unreadable settings file means the default roots, as for a device's roots (`readServerSettings`).
import { lstatSync, mkdirSync, realpathSync } from "node:fs";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect, Semaphore } from "effect";
import { finError } from "./errors.ts";
import { requireAbsolute } from "./paths.ts";
import { defaultProjectRoots, readServerSettings } from "./net/server-settings.ts";

/** The most characters a folder name made from a project name keeps, and its UTF-8 bytes (room left for " 99" in ext4's 255). */
const NAME_MAX = 100;
const NAME_BYTES = 240;
const COPIES_MAX = 99;
/** Stems Windows reserves for devices, whatever follows the first dot (superscript digits too). */
const RESERVED = /^(con|prn|aux|nul|conin\$|conout\$|com[0-9\u00b9\u00b2\u00b3]|lpt[0-9\u00b9\u00b2\u00b3])$/i;

/** `s` cut at a code point to `NAME_MAX` characters and `NAME_BYTES` UTF-8 bytes. */
function clip(s: string): string {
  let out = "";
  let bytes = 0;
  for (const c of s) {
    const b = Buffer.byteLength(c);
    if (out.length + c.length > NAME_MAX || bytes + b > NAME_BYTES) break;
    out += c;
    bytes += b;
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

/** What is at `path`, not following a link: nothing, a project's folder, or anything else (a link, a file, someone's folder). */
function entry(path: string): "none" | "project" | "taken" {
  try {
    const st = lstatSync(path);
    if (!st.isDirectory()) return "taken";
    return lstatSync(join(path, "finisher.project.json"), { throwIfNoEntry: false })?.isFile() === true ? "project" : "taken";
  } catch (e) {
    return (e as NodeJS.ErrnoException).code === "ENOENT" ? "none" : "taken";
  }
}

export function placeProject(roots: ReadonlyArray<string>, name: string, rate: string, idemKey: string | undefined, create: Create): Effect.Effect<{ projectId: string; rev: number }, FinError> {
  return placing.withPermits(1)(
    Effect.gen(function* () {
      const configured = roots[0];
      if (configured === undefined) return yield* Effect.fail(finError("PROJECT_DIR_UNWRITABLE", "this server has no project folder to create a project in", { root: null }, "Set server.projectRoots in the Finisher server's settings, or create the project in a folder you name."));
      // Made if missing, then used as its real path: the folder a device's roots check is the one used.
      const root = yield* Effect.try({
        try: () => {
          mkdirSync(configured, { recursive: true });
          const real = realpathSync(configured);
          if (!lstatSync(real).isDirectory()) throw new Error("not a folder");
          return real;
        },
        catch: (e) => unusable(configured, e),
      });
      const base = safeFolderName(name);
      for (let n = 1; n <= COPIES_MAX; n++) {
        const dir = join(root, n === 1 ? base : `${base} ${n}`);
        // A link, a file or someone's own folder is never a place for a project; a project's is
        // tried (a retry with the same key gets the project it made).
        const at = entry(dir);
        if (at === "taken") continue;
        const made = yield* Effect.result(create(dir, name, rate, idemKey));
        if (made._tag === "Success") return made.success;
        if (made.failure.code !== "PROJECT_EXISTS") return yield* Effect.fail(made.failure);
      }
      return yield* Effect.fail(finError("PROJECT_EXISTS", `every folder for "${base}" in ${root} is taken`, { root, name: base }, "Name the project differently, or create it in a folder you name."));
    }),
  );
}

/** `project.create`: in the folder it names (absolute and normalised, or `INVALID_PATH`), or placed in the server's project folder. */
export function createProject(serverData: string | undefined, req: { dir?: string | undefined; name: string; rate: string; idemKey?: string | undefined }, create: Create) {
  if (req.dir !== undefined) return Effect.flatMap(requireAbsolute("dir", req.dir), (d) => create(d, req.name, req.rate, req.idemKey));
  const roots = serverData === undefined ? defaultProjectRoots() : readServerSettings(serverData).projectRoots;
  return placeProject(roots, req.name, req.rate, req.idemKey, create);
}
