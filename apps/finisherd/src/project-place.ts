// `project.create` without a folder (arch D50, #318; owner decision 2026-11-20): the project
// goes into the first of `server.projectRoots` (created if missing; no setting of its own), in
// a folder named after the project, made safe on every platform and de-duplicated with
// " 2" … " 99". A folder that already holds a project is tried (a retry with the same `idemKey`
// gets the project it made; another is `PROJECT_EXISTS`, and the next name is tried); a folder
// that exists without one is someone's own and never used. Chosen after authorisation, by the
// handler: the caller named no path, so the chain checked none.
import { existsSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "./errors.ts";
import { requireAbsolute } from "./paths.ts";
import { defaultProjectRoots, readServerSettings } from "./net/server-settings.ts";

/** The most characters a folder name made from a project name keeps. */
const NAME_MAX = 100;
const COPIES_MAX = 99;
/** Names Windows reserves for devices, whatever their extension. */
const RESERVED = /^(con|prn|aux|nul|com[0-9]|lpt[0-9])(\..*)?$/i;

/** `name` as a folder name every platform takes: no separators, reserved characters or names, no trailing dots or spaces. */
export function safeFolderName(name: string): string {
  let s = name
    .replace(/[\u0000-\u001f\u007f]+/g, " ")
    .replace(/[<>:"/\\|?*]/g, "-")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, NAME_MAX)
    .replace(/[. ]+$/, "");
  if (s === "" || /^\.+$/.test(s)) s = "Project";
  if (RESERVED.test(s)) s = `${s} project`.slice(0, NAME_MAX);
  return s;
}

type Create = (dir: string, name: string, rate: string, idemKey?: string) => Effect.Effect<{ projectId: string; rev: number }, FinError>;

export function placeProject(roots: ReadonlyArray<string>, name: string, rate: string, idemKey: string | undefined, create: Create): Effect.Effect<{ projectId: string; rev: number }, FinError> {
  return Effect.gen(function* () {
    const root = roots[0];
    if (root === undefined) {
      return yield* Effect.fail(finError("PROJECT_ROOT_UNAVAILABLE", "this server has no project folder to create a project in", {}, "Set server.projectRoots in the Finisher server's settings, or create the project in a folder you name."));
    }
    yield* Effect.try({
      try: () => mkdirSync(root, { recursive: true }),
      catch: (e) => finError("PROJECT_ROOT_UNAVAILABLE", `the project folder ${root} cannot be made`, { root, error: String(e) }, "Check server.projectRoots, or create the project in a folder you name."),
    });
    const base = safeFolderName(name);
    for (let n = 1; n <= COPIES_MAX; n++) {
      const dir = join(root, n === 1 ? base : `${base} ${n}`);
      // Someone's own folder: never a place for a project.
      if (existsSync(dir) && !existsSync(join(dir, "finisher.project.json"))) continue;
      const made = yield* Effect.result(create(dir, name, rate, idemKey));
      if (made._tag === "Success") return made.success;
      if (made.failure.code !== "PROJECT_EXISTS") return yield* Effect.fail(made.failure);
    }
    return yield* Effect.fail(finError("PROJECT_EXISTS", `every folder for "${base}" in ${root} is taken`, { root, name: base }, "Name the project differently, or create it in a folder you name."));
  });
}

/** `project.create`: in the folder it names (absolute and normalised, or `INVALID_PATH`), or placed in the server's project folder. */
export function createProject(serverData: string | undefined, req: { dir?: string | undefined; name: string; rate: string; idemKey?: string | undefined }, create: Create) {
  if (req.dir !== undefined) return Effect.flatMap(requireAbsolute("dir", req.dir), (d) => create(d, req.name, req.rate, req.idemKey));
  const roots = serverData === undefined ? defaultProjectRoots() : readServerSettings(serverData).projectRoots;
  return placeProject(roots, req.name, req.rate, req.idemKey, create);
}
