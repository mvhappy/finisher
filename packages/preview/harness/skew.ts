// The skew rows' servers and served folders (#317, arch D49, D39): the runner's side of
// `specs/skew.spec.ts`. Each row starts its own `finisherd` (`startHarness`):
//
// - S1 serves a composed folder: this tree's `dist/` with the pinned previous client's
//   production modules beside it in `n-1/` (`third_party/skew-client.json`, built by
//   `scripts/build-skew-client.mjs` under `<CARGO_TARGET_DIR>/skew-client/<commit>/`). The page
//   is this tree's; it runs the old session and wasm modules over the current wire client.
//   Composed by copy: the harness route serves nothing a link resolves out of its folder.
// - S2 and S3 load fin-node one synthetic model step ahead (`scripts/build-skew-next.mjs --class
//   additive|breaking`, `<CARGO_TARGET_DIR>/skew-next/<class>/addon`, `FIN_NODE_BINARY_DIR`).
// - S4 is this tree's server.
// - S5 and S6 (#720) are the other direction: this tree's server, and the client one synthetic
//   step ahead in `n+1/` (this tree's `dist/` with the WASM client `build-skew-next.mjs` built with
//   the class's feature, `<CARGO_TARGET_DIR>/skew-next/<class>/client/wasm/`, in its `wasm/`).
//
// Nothing here builds: a missing build fails with the command that makes it (a cold build is
// longer than a test's timeout). `edits` gives the edit shapes of `skew-edits.json`.
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, readdirSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { PACKAGE_DIST, type Started, startHarness } from "./fixtures.ts";
import { removeRunDirs } from "./run-env.ts";

export type StepClass = "additive" | "breaking";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
/** The folder of the served directory that holds the previous client's modules. */
export const PREVIOUS = "n-1/";
/** The folder of the served directory that holds the client one model step ahead (#720). */
export const AHEAD = "n+1/";

/** `CARGO_TARGET_DIR`, where every skew build lives; required. */
function targetDir(env = process.env): string {
  if (!env.CARGO_TARGET_DIR) throw new Error("the skew rows need CARGO_TARGET_DIR: their builds live under it (skew-next/, skew-client/)");
  return resolve(env.CARGO_TARGET_DIR);
}

/** The fin-node build one synthetic step ahead, of class `cls`. */
export function skewNextAddon(cls: StepClass, env = process.env): string {
  const dir = join(targetDir(env), "skew-next", cls, "addon");
  const built = existsSync(dir) && readdirSync(dir).some((f) => f.endsWith(".node")) && existsSync(join(dir, process.platform === "win32" ? "fin-workers.exe" : "fin-workers"));
  if (!built) throw new Error(`${dir} has no ${cls} skew-next build: run \`node scripts/build-skew-next.mjs --class ${cls}\` with this CARGO_TARGET_DIR`);
  return dir;
}

/** The WASM client one synthetic step ahead, of class `cls` (`build-skew-next.mjs`'s `client/`). */
export function skewNextClient(cls: StepClass, env = process.env): string {
  const dir = join(targetDir(env), "skew-next", cls, "client");
  const built = ["fin_wasm.js", "fin_wasm_bg.wasm"].every((f) => existsSync(join(dir, "wasm", f)));
  if (!built) throw new Error(`${dir} has no ${cls} client one step ahead: run \`node scripts/build-skew-next.mjs --class ${cls}\` with this CARGO_TARGET_DIR`);
  return dir;
}

export interface Pin {
  readonly commit: string | null;
  readonly schemaVersion: number;
  readonly firstClientSchema: number;
}

export const readPin = (): Pin => JSON.parse(readFileSync(join(repo, "third_party/skew-client.json"), "utf8")) as Pin;

/** The pinned previous client's `dist/`, built and re-checked (seam, hash) by its script. */
export function previousClientDist(env = process.env): string {
  const pin = readPin();
  if (pin.commit === null) throw new Error(`third_party/skew-client.json pins no previous client (the tree is at firstClientSchema ${pin.firstClientSchema}); S1 needs one`);
  const out = join(targetDir(env), "skew-client", pin.commit);
  if (!existsSync(join(out, "built.json"))) throw new Error(`the previous client ${pin.commit.slice(0, 12)} is not built: run \`node scripts/build-skew-client.mjs\` with this CARGO_TARGET_DIR`);
  // A second run of the script only re-checks the cached build (its seam and its hash).
  const r = spawnSync(process.execPath, [join(repo, "scripts/build-skew-client.mjs")], { cwd: repo, env, encoding: "utf8", timeout: 120_000 });
  if (r.status !== 0) throw new Error(`build-skew-client.mjs refused the cached build: ${r.stdout}${r.stderr}`);
  return join(out, "src", "packages", "preview", "dist");
}

/**
 * Whether the client build in `dist` reads a value one model step newer (the tolerant client
 * read, which lands with `Session.writable()` in its wasm bindings, #317): a pinned build from
 * before it refuses an additive step's data as it would a breaking one's.
 */
export function readsNewerModels(dist: string): boolean {
  return /\bwritable\(\)\s*\{/.test(readFileSync(join(dist, "wasm", "fin_wasm.js"), "utf8"));
}

/**
 * A folder served at `/harness/`: this tree's `dist/` with `previous` (a client's `dist/`) copied
 * into `n-1/`, and with `ahead` (a client one step ahead, `skewNextClient`) as `n+1/`: this tree's
 * `dist/` again, its `wasm/` replaced by the ahead build's.
 */
export function composeDist(o: { previous?: string; ahead?: string }): { dir: string; remove(): void } {
  const dir = mkdtempSync(join(process.env.FIN_PREVIEW_TARGET ?? tmpdir(), "fin-skew-dist-"));
  try {
    cpSync(PACKAGE_DIST, dir, { recursive: true });
    if (o.previous !== undefined) cpSync(o.previous, join(dir, PREVIOUS), { recursive: true });
    if (o.ahead !== undefined) {
      cpSync(PACKAGE_DIST, join(dir, AHEAD), { recursive: true });
      cpSync(join(o.ahead, "wasm"), join(dir, AHEAD, "wasm"), { recursive: true });
    }
  } catch (e) {
    removeRunDirs([dir]);
    throw e;
  }
  return { dir, remove: () => removeRunDirs([dir]) };
}

/** The real last model step's class: additive when the floor (`x-minReaderSchema`) is below the version. */
export function lastStepClass(): { cls: StepClass; version: number; floor: number } {
  const schema = JSON.parse(readFileSync(join(repo, "packages/core-types/schema/fin-core.schema.json"), "utf8")) as Record<string, unknown>;
  const floor = Number(schema["x-minReaderSchema"]);
  const version = Number(schema["x-schemaVersion"]);
  if (!Number.isInteger(floor) || !Number.isInteger(version)) throw new Error("fin-core.schema.json lacks x-schemaVersion or x-minReaderSchema");
  return { cls: floor < version ? "additive" : "breaking", version, floor };
}

interface EditFile {
  readonly bySchema: Record<string, { plain: unknown[]; new: unknown[] | null }>;
}

/** The `kind` edit of model `version` (`skew-edits.json`), `{timeline}` filled in. */
export function edits(version: number, kind: "plain" | "new", timeline: string): unknown[] {
  const file = JSON.parse(readFileSync(join(dirname(fileURLToPath(import.meta.url)), "skew-edits.json"), "utf8")) as EditFile;
  const ops = file.bySchema[String(version)]?.[kind];
  if (ops === undefined || ops === null) throw new Error(`skew-edits.json has no ${kind} edit for model ${version}`);
  return JSON.parse(JSON.stringify(ops).replaceAll('"{timeline}"', JSON.stringify(timeline))) as unknown[];
}

/**
 * A server for a row: `cls` loads the skew-next build of that class; `previous` serves the composed
 * folder with `n-1/`; `ahead` (this tree's server) serves it with the client of that class in `n+1/`.
 */
export async function startSkew(o: { cls?: StepClass; previous?: string; ahead?: StepClass }): Promise<Started> {
  const ahead = o.ahead === undefined ? undefined : skewNextClient(o.ahead);
  const composed = o.previous === undefined && ahead === undefined ? undefined : composeDist({ ...(o.previous === undefined ? {} : { previous: o.previous }), ...(ahead === undefined ? {} : { ahead }) });
  try {
    const started = await startHarness({
      ...(composed === undefined ? {} : { dist: composed.dir }),
      // The skew-next build is reused across landings (land-skew-cache), so it is built from older Rust sources.
      ...(o.cls === undefined ? {} : { binaryDir: skewNextAddon(o.cls), otherSources: true }),
    });
    return {
      ...started,
      async stop() {
        try {
          await started.stop();
        } finally {
          composed?.remove();
        }
      },
    };
  } catch (e) {
    composed?.remove();
    throw e;
  }
}
