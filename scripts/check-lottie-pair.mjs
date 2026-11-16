// The Lottie pair lock (6F Decision 21). `third_party/lottie-pair.json` records the two Lottie
// renderers measured against each other:
//   {native: {tag, commit}, dotlottieWeb: {version, thorvgCommit, dotlottieRsCommit},
//    measured: {minPsnrDb, frames, date, corpusVersion}}
// and the client switch is data, `packages/preview/src/lottie/client.json` `{enabled: boolean}`.
// The gate fails when
// - the client switch file is missing or its `enabled` is not a boolean;
// - client Lottie is enabled and the lock is missing (a missing lock passes only while `enabled` is false);
// - the lock exists and is incomplete (`native.tag`, `native.commit`, an exact `dotlottieWeb.version`
//   `x.y.z`, `measured.corpusVersion`);
// - the lock exists and `third_party/native.json` has no thorvg entry, or its `tag` or `commit`
//   differs from `native` of the lock;
// - the lock exists and `@lottiefiles/dotlottie-web` is not declared in `packages/preview/package.json`
//   (`dependencies`, `devDependencies`, `optionalDependencies`, `peerDependencies`), or any declaration
//   is not exactly the locked `x.y.z`, or `pnpm-lock.yaml`'s `packages/preview` importer resolves
//   another version (so `pnpm.overrides` cannot move it);
// - the lock exists and `crates/fin-graphics/src/lottie/t2.rs` is missing or does not hold exactly one
//   exactly one `pub const T2_CORPUS_VERSION: u32 = <n>;` line and no other mention outside `//` comments equal to the measured one.
// So neither side, nor the corpus, moves without a new T2 run. With a lock every one of them must
// exist: a missing file fails loudly rather than passing as "nothing moved".
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

/** The files the gate reads, relative to the repository root (injectable for tests through `root`). */
export const PATHS = {
  lock: "third_party/lottie-pair.json",
  client: "packages/preview/src/lottie/client.json",
  native: "third_party/native.json",
  preview: "packages/preview/package.json",
  pnpmLock: "pnpm-lock.yaml",
  corpus: "crates/fin-graphics/src/lottie/t2.rs",
};
const DOTLOTTIE = "@lottiefiles/dotlottie-web";
const DEPENDENCY_FIELDS = ["dependencies", "devDependencies", "optionalDependencies", "peerDependencies"];
const EXACT = /^\d+\.\d+\.\d+$/;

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

// The corpus version is read without parsing Rust, so the file's form is fixed and anything else
// fails closed: exactly one line `pub const T2_CORPUS_VERSION: u32 = <n>;` at a line start, and the
// name nowhere else except in `//` line comments (a stale value noted there is fine). A mention in a
// block comment, a string (raw or not), an indented or `pub(crate)` declaration, or a `cfg(test)`
// module is a second, unaccounted mention: the gate fails rather than guess which one is live.
const DECLARATION = /^pub const T2_CORPUS_VERSION: u32 = (\d+);\s*$/;

/** The corpus version of each mention of `T2_CORPUS_VERSION` outside `//` comments (`null` when not the declaration form). */
export function corpusVersions(source) {
  const found = [];
  for (const line of (source ?? "").split("\n")) {
    const decl = DECLARATION.exec(line);
    if (decl !== null) found.push(decl[1]);
    else if (/^\s*\/\//.test(line)) continue;
    else for (const _ of line.matchAll(/T2_CORPUS_VERSION/g)) found.push(null);
  }
  return found;
}

/** The version `pnpm-lock.yaml` resolves `pkg` to in the importer `importer` (peer suffix dropped), or null. */
export function lockedVersion(yaml, importer, pkg) {
  const lines = (yaml ?? "").split("\n");
  const at = lines.findIndex((l) => l === `  ${importer}:`);
  if (at === -1) return null;
  let inPkg = false;
  for (const l of lines.slice(at + 1)) {
    if (/^ {0,2}\S/.test(l)) break; // the next importer (or a top-level key)
    if (/^ {6}\S/.test(l)) inPkg = l.trim().replace(/['"]/g, "").replace(/:$/, "") === pkg;
    const v = inPkg && l.match(/^ {8}version:\s*['"]?([^'"\s(]+)/);
    if (v) return v[1];
  }
  return null;
}

export function check(root, paths = PATHS) {
  const out = [];
  const fail = (msg) => out.push(`LOTTIE_PAIR: ${msg}`);
  const rewrite = `re-run T2 and rewrite ${paths.lock}`;
  let client;
  let lock;
  let native;
  let preview;
  try {
    client = json(root, paths.client);
    lock = json(root, paths.lock);
    native = json(root, paths.native);
    preview = json(root, paths.preview);
  } catch (e) {
    return [`LOTTIE_PAIR: ${e.message}`];
  }
  if (client === null) fail(`${paths.client} does not exist: it holds the client switch {"enabled": boolean}`);
  else if (typeof client.enabled !== "boolean") fail(`${paths.client} needs "enabled" to be a boolean, got ${JSON.stringify(client.enabled)}`);
  const enabled = client?.enabled === true;
  if (lock === null) {
    if (enabled) fail(`client Lottie is enabled (${paths.client}) but ${paths.lock} does not exist: measure the pair (T2), write the lock, then enable`);
    return out;
  }
  const missing = [];
  if (!lock.native?.tag) missing.push("native.tag");
  if (!lock.native?.commit) missing.push("native.commit");
  if (!lock.dotlottieWeb?.version) missing.push("dotlottieWeb.version");
  else if (!EXACT.test(lock.dotlottieWeb.version)) missing.push(`an exact dotlottieWeb.version (x.y.z, got ${lock.dotlottieWeb.version})`);
  if (lock.measured?.corpusVersion === undefined) missing.push("measured.corpusVersion");
  if (missing.length) {
    fail(`${paths.lock} lacks ${missing.join(", ")}`);
    return out;
  }
  // Native side: the thorvg entry must exist and match both tag and commit.
  if (native === null) fail(`${paths.native} does not exist: the lock pins thorvg ${lock.native.tag}`);
  else {
    const thorvg = (native.libraries ?? []).find((l) => /thorvg/i.test(l.name ?? "") || l.package === "fin-thorvg-sys");
    if (!thorvg) fail(`${paths.native} has no thorvg entry, the lock pins ${lock.native.tag}: ${rewrite} (or add the entry)`);
    else {
      if (thorvg.tag !== lock.native.tag) fail(`${paths.native}'s thorvg is ${thorvg.tag}, the lock pins ${lock.native.tag}: ${rewrite}`);
      if (thorvg.commit !== lock.native.commit) fail(`${paths.native}'s thorvg commit is ${thorvg.commit}, the lock pins ${lock.native.commit}: ${rewrite}`);
    }
  }
  // Web side: every declaration, and what pnpm resolved, is the one exact version.
  const want = lock.dotlottieWeb.version;
  const declared = DEPENDENCY_FIELDS.filter((f) => preview?.[f]?.[DOTLOTTIE] !== undefined);
  if (declared.length === 0) fail(`${DOTLOTTIE} is not declared in ${paths.preview}, the lock pins ${want}: ${rewrite}`);
  for (const f of declared) {
    const v = preview[f][DOTLOTTIE];
    if (!EXACT.test(v)) fail(`${DOTLOTTIE} is ${v} in ${f}, not an exact x.y.z (the lock pins ${want})`);
    else if (v !== want) fail(`${DOTLOTTIE} is ${v}, the lock pins ${want}: ${rewrite}`);
  }
  const resolved = lockedVersion(read(root, paths.pnpmLock), dirname(paths.preview), DOTLOTTIE);
  if (resolved === null) fail(`${paths.pnpmLock} does not resolve ${DOTLOTTIE} for ${dirname(paths.preview)}, the lock pins ${want}`);
  else if (resolved !== want) fail(`${paths.pnpmLock} resolves ${DOTLOTTIE} to ${resolved}, the lock pins ${want}: ${rewrite}`);
  // The corpus: exactly one declaration, in the one fixed file.
  const source = read(root, paths.corpus);
  if (source === null) fail(`${paths.corpus} does not exist: it holds T2_CORPUS_VERSION, the lock measured ${lock.measured.corpusVersion}`);
  else {
    const found = corpusVersions(source);
    if (found.length !== 1 || found[0] === null) fail(`${paths.corpus} holds ${found.length} mentions of \`pub const T2_CORPUS_VERSION\` outside \`//\` comments (${found.filter((v) => v === null).length} not in the form \`pub const T2_CORPUS_VERSION: u32 = <n>;\` at a line start); exactly one declaration in that form is required`);
    else if (found[0] !== String(lock.measured.corpusVersion))
      fail(`T2_CORPUS_VERSION is ${found[0]}, the lock measured ${lock.measured.corpusVersion}: ${rewrite}`);
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(check(rootArg()));
