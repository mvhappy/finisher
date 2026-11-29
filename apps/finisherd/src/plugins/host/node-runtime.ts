// The `node` runtime of code plugins (sp8 spec §3.2; sp8b plan Task 4): finisherd's own Node
// (`process.execPath`) under its permission model, one path per flag. The model is a seat
// belt, not the sandbox (7C's `plugin` profile is, once it is enforced): a plugin reads its
// package and its temp, writes only its temp, and gets no child processes, addons, workers
// or WASI. Under Electron the child runs as plain Node (`ELECTRON_RUN_AS_NODE=1`, for that
// child only).
//
// Sockets: Node 26's permission model refuses sockets (`net.connect` and `listen` give
// `ERR_ACCESS_DENIED`; no `--allow-net` is passed), so a `node` plugin reaches the network only
// through `net.fetch` (the egress broker); under Node 24 it did not, and a plugin could open TCP
// and unix sockets until 7C's `plugin` profile applied. Owner decision 1 accepts plugins running
// unconfined until then; finisherd's local socket still needs the key file, which the child
// cannot read.
import { finError } from "../../errors.ts";

/** Flags a plugin process never gets. */
export const DENIED_NODE_FLAGS = ["--allow-child-process", "--allow-addons", "--allow-worker", "--allow-wasi"] as const;

export interface NodeArgv {
  /** The package directory (read). */
  readonly pluginDir: string;
  /** The bundled `.mjs`, inside `pluginDir`. */
  readonly main: string;
  /** The key's private temp (read and write). */
  readonly tmp: string;
  /**
   * The caller's `pluginData` directory when `fs pluginData` is granted (spec §5.1: the shared
   * per-project one for uniform `person`/`system` rights, else the authority's). Node's flags
   * name it; the sandbox grant for it is 8B Task 16's (7C's mapping accepts it from then on).
   */
  readonly data?: { readonly path: string; readonly write: boolean };
  /** A cold file job's (8C Task 15, `cold.ts`): `in/` and its read-only handles' roots, and `out/`. */
  readonly cold?: { readonly read: ReadonlyArray<string>; readonly write: ReadonlyArray<string> };
}

/**
 * A path as one `--allow-fs-*` value: Node expands `*` in it (a wildcard would widen the grant)
 * and no longer splits on `,` (it warns), so both are refused.
 */
function flagPath(path: string): string {
  if (path.includes("*") || path.includes(",")) {
    throw finError("PLUGIN_RUNTIME_UNAVAILABLE", "a plugin path holds a character Node's permission flags cannot take", { runtime: "node", reason: "pathCharacter" });
  }
  return path;
}

/** The arguments before the engine's `--warm`: the permission flags, then `main`. */
export function nodeArgs(a: NodeArgv): string[] {
  const args = ["--permission", `--allow-fs-read=${flagPath(a.pluginDir)}`];
  if (a.data !== undefined) {
    args.push(`--allow-fs-read=${flagPath(a.data.path)}`);
    if (a.data.write) args.push(`--allow-fs-write=${flagPath(a.data.path)}`);
  }
  for (const r of a.cold?.read ?? []) args.push(`--allow-fs-read=${flagPath(r)}`);
  for (const w of a.cold?.write ?? []) args.push(`--allow-fs-read=${flagPath(w)}`, `--allow-fs-write=${flagPath(w)}`);
  args.push(`--allow-fs-read=${flagPath(a.tmp)}`, `--allow-fs-write=${flagPath(a.tmp)}`, a.main);
  return args;
}

/** What the `node` runtime adds to the child's environment: `ELECTRON_RUN_AS_NODE=1` under Electron only. */
export function nodeRuntimeEnv(versions: NodeJS.ProcessVersions | Readonly<Record<string, string | undefined>> = process.versions): Record<string, string> {
  return (versions as Readonly<Record<string, string | undefined>>)["electron"] === undefined ? {} : { ELECTRON_RUN_AS_NODE: "1" };
}
