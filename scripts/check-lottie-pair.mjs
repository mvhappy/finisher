// The Lottie pair lock (6F Decision 21). `third_party/lottie-pair.json` records the two Lottie
// renderers measured against each other:
//   {native: {tag, commit}, dotlottieWeb: {version, thorvgCommit, dotlottieRsCommit},
//    measured: {minPsnrDb, frames, date, corpusVersion}}
// and the client switch is data, `packages/preview/src/lottie/client.json` `{enabled}`. The gate
// fails when
// - client Lottie is enabled and the lock is missing (a missing lock passes only while `enabled` is false);
// - the lock exists and `third_party/native.json`'s thorvg entry (`tag`), `packages/preview/package.json`'s
//   `@lottiefiles/dotlottie-web` version or `T2_CORPUS_VERSION` (`crates/fin-graphics/src/lottie/t2.rs`)
//   differs from what it measured.
// So neither side, nor the corpus, moves without a new T2 run. A thing that is absent (no thorvg
// entry yet, no dependency, no T2 file) is not a move: it is compared once it exists.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

/** The files the gate reads, relative to the repository root (injectable for tests through `root`). */
export const PATHS = {
  lock: "third_party/lottie-pair.json",
  client: "packages/preview/src/lottie/client.json",
  native: "third_party/native.json",
  preview: "packages/preview/package.json",
  corpus: "crates/fin-graphics/src/lottie/t2.rs",
};
const DOTLOTTIE = "@lottiefiles/dotlottie-web";

const read = (root, rel) => (existsSync(join(root, rel)) ? readFileSync(join(root, rel), "utf8") : null);
const json = (root, rel) => {
  const text = read(root, rel);
  if (text === null) return null;
  try {
    return JSON.parse(text);
  } catch (e) {
    throw new Error(`${rel} is not valid JSON: ${e.message}`);
  }
};

/** `T2_CORPUS_VERSION`'s value in Rust source, as a string, or null. */
export function corpusVersion(source) {
  const m = source?.match(/\bT2_CORPUS_VERSION\s*:[^=;]+=\s*"?([^";\s]+)"?\s*;/);
  return m ? m[1] : null;
}

export function check(root, paths = PATHS) {
  const out = [];
  const fail = (msg) => out.push(`LOTTIE_PAIR: ${msg}`);
  let enabled;
  let lock;
  let native;
  let preview;
  try {
    enabled = json(root, paths.client)?.enabled === true;
    lock = json(root, paths.lock);
    native = json(root, paths.native);
    preview = json(root, paths.preview);
  } catch (e) {
    return [`LOTTIE_PAIR: ${e.message}`];
  }
  if (lock === null) {
    if (enabled) fail(`client Lottie is enabled (${paths.client}) but ${paths.lock} does not exist: measure the pair (T2), write the lock, then enable`);
    return out;
  }
  const missing = [];
  if (!lock.native?.tag) missing.push("native.tag");
  if (!lock.dotlottieWeb?.version) missing.push("dotlottieWeb.version");
  if (lock.measured?.corpusVersion === undefined) missing.push("measured.corpusVersion");
  if (missing.length) {
    fail(`${paths.lock} lacks ${missing.join(", ")}`);
    return out;
  }
  const thorvg = (native?.libraries ?? []).find((l) => /thorvg/i.test(l.name ?? "") || l.package === "fin-thorvg-sys");
  if (thorvg && thorvg.tag !== lock.native.tag)
    fail(`${paths.native}'s thorvg is ${thorvg.tag}, the lock pins ${lock.native.tag}: re-run T2 and rewrite ${paths.lock}`);
  const version = preview?.dependencies?.[DOTLOTTIE] ?? preview?.devDependencies?.[DOTLOTTIE];
  if (version !== undefined && version !== lock.dotlottieWeb.version)
    fail(`${DOTLOTTIE} is ${version}, the lock pins ${lock.dotlottieWeb.version}: re-run T2 and rewrite ${paths.lock}`);
  const corpus = corpusVersion(read(root, paths.corpus));
  if (corpus !== null && corpus !== String(lock.measured.corpusVersion))
    fail(`T2_CORPUS_VERSION is ${corpus}, the lock measured ${lock.measured.corpusVersion}: re-run T2 and rewrite ${paths.lock}`);
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(check(rootArg()));
