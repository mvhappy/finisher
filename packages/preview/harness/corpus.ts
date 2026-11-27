// The compositor corpus for the browser parity suites (6F Task 21, `specs/t1.spec.ts`): the cases
// `fin-compositor`'s `corpus_json` example exports (`tests/common`: the 6A corpus, the picture
// cases, every eval corpus project's frames through the 6D corpus provider, the transition ends),
// each with the pictures its native provider answered while the native CPU reference rendered it,
// and the native reference's BLAKE3. Generated at run time (nothing is committed) into this
// checkout's preview target and served beside the page at `parity-corpus/`; the parity build of
// `fin-wasm` (`scripts/build-wasm.mjs --parity`, never in `dist/`) at `parity-wasm/`.
//
// The committed T0 hashes are read from the repository, not from the export: `golden/t0.json`
// (the 6A corpus) and `golden/pictures.json` (the picture cases). Test tooling, never shipped.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { Page, Route } from "@playwright/test";
import { buildParity, parityDir } from "../../../scripts/build-wasm.mjs";
import { checkoutTarget } from "../../../scripts/fetch-electron-ffmpeg.mjs";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
export const CORPUS_OUT = join(checkoutTarget(), "parity-corpus");

/** What `corpus_json` groups its cases by. */
export type Group = "6a" | "pictures" | "layers" | "ends";

export interface Case {
  readonly group: Group;
  readonly name: string;
  readonly out: readonly [number, number];
  readonly start: "opaqueBlack" | "transparent";
  readonly plan: unknown;
  /** `ends`: the side the plan must equal bit for bit (`A′` at progress 0, `B′` at 1). */
  readonly side: unknown | null;
  /** The recorded answers by key (`fin-wasm` `core::parity`). */
  readonly pictures: Record<string, unknown>;
  /** The native reference's BLAKE3 of the output. */
  readonly native: string;
  /** The native reference's skips: `[item, code, reason]`. */
  readonly skipped: ReadonlyArray<readonly [string, string, string]>;
}

export interface Corpus {
  readonly renderVersion: number;
  readonly cases: readonly Case[];
}

let made: Corpus | undefined;
/** The exported corpus, made once per run (a cold build of the example can outlast a test: build it first). */
export function corpus(): Corpus {
  if (made !== undefined) return made;
  rmSync(CORPUS_OUT, { recursive: true, force: true });
  execFileSync("cargo", ["run", "-q", "--release", "-p", "fin-compositor", "--example", "corpus_json", "--", CORPUS_OUT], { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 1_200_000 });
  made = JSON.parse(readFileSync(join(CORPUS_OUT, "corpus.json"), "utf8")) as Corpus;
  return made;
}

let built = false;
/** The parity build of `fin-wasm` (cargo makes it only when it is stale), once per run. */
export function parity(): string {
  if (!built) {
    buildParity();
    built = true;
  }
  return parityDir();
}

/** The committed T0 hashes by case name, with the golden file each came from. */
export function committedT0(): Map<string, { hash: string; golden: string }> {
  const out = new Map<string, { hash: string; golden: string }>();
  for (const golden of ["t0.json", "pictures.json"]) {
    const doc = JSON.parse(readFileSync(join(repo, "crates/fin-compositor/tests/golden", golden), "utf8")) as { hashes: Record<string, string> };
    for (const [name, hash] of Object.entries(doc.hashes)) out.set(name, { hash, golden });
  }
  return out;
}

const serve = (dir: string) => async (route: Route) => {
  const path = join(dir, basename(new URL(route.request().url()).pathname));
  if (!existsSync(path)) return route.fulfill({ status: 404 });
  const type = path.endsWith(".js") ? "text/javascript" : path.endsWith(".wasm") ? "application/wasm" : path.endsWith(".json") ? "application/json" : "application/octet-stream";
  return route.fulfill({ status: 200, headers: { "Content-Type": type, "Cross-Origin-Resource-Policy": "same-origin" }, body: readFileSync(path) });
};

/** Serves the corpus at `parity-corpus/` and the parity build at `parity-wasm/` beside the page. */
export async function serveParity(page: Page): Promise<void> {
  await page.route("**/harness/parity-corpus/**", serve(CORPUS_OUT));
  await page.route("**/harness/parity-wasm/**", serve(parity()));
}
