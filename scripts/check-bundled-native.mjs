// The bundled executables' release gate (8C Task 21, Decision 18; owner question 4 (a)): a
// release build hashes the assembled bundled folder, executables included, into fin-node's
// compiled-in list. Run on a release build, not in `pnpm gates` (it needs the build):
//   node scripts/check-bundled-native.mjs [--native-dir <dir>] [--artifact <fin-node binary>]… [--platform <p>]
// - `--native-dir` (default `$FIN_BUNDLED_NATIVE_DIR`): the folder `fin-node` was built from
//   must be exactly what `scripts/bundle-native-plugins.mjs` assembles from the repository's
//   `resources/plugins/bundled/` for this platform: every package, each file byte for byte, a
//   native package's manifest narrowed to the platform and its executable (executable, on
//   Unix), nothing else. Unset, missing or different is BUNDLED_NATIVE.
// - `--artifact`: a built fin-node binary must carry the marker
//   `finisher-bundled-executables=verified` (`crates/fin-node/src/bundled_gen.rs`); the
//   `=unverified` marker (a build without the folder) or none is BUNDLED_NATIVE.
// A run that names nothing to check fails: a gate that finds nothing passes nothing.
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { manifestText, narrow, packages, platformOf } from "./bundle-native-plugins.mjs";
import { report, rootArg } from "./walk.mjs";

const MARKER = "finisher-bundled-executables=";
const MANIFEST = "finisher-plugin.json";

/** Every entry under `dir` that is not a folder ("/"-separated), skipping nothing: anything there is
 * hashed and shipped. A link or special file is listed with a `!` prefix (never part of a package). */
function filesOf(dir, prefix = "") {
  const out = new Set();
  for (const e of readdirSync(join(dir, prefix), { withFileTypes: true })) {
    const rel = prefix === "" ? e.name : `${prefix}/${e.name}`;
    if (e.isDirectory()) for (const f of filesOf(dir, rel)) out.add(f);
    else out.add(e.isFile() ? rel : `!${rel}`);
  }
  return out;
}

/** Violations of assembled folder `dir` against the repository's bundled folder `bundled`. */
export function checkAssembled(bundled, dir, platform) {
  const out = [];
  const bad = (why) => out.push(`BUNDLED_NATIVE: ${why}`);
  if (!dir) return [`BUNDLED_NATIVE: no assembled folder: set FIN_BUNDLED_NATIVE_DIR (node scripts/bundle-native-plugins.mjs --out <dir>) for a release build`];
  if (!existsSync(dir) || !statSync(dir).isDirectory()) return [`BUNDLED_NATIVE: ${dir} is not a folder`];
  const pkgs = packages(bundled);
  const names = new Set(pkgs.map((p) => p.name));
  for (const extra of packages(dir).filter((p) => !names.has(p.name))) bad(`${extra.name}: not a package of the repository`);
  for (const p of pkgs) {
    const at = join(dir, p.name);
    if (!existsSync(join(at, MANIFEST))) {
      bad(`${p.name}: missing from ${dir}`);
      continue;
    }
    const native = p.manifest?.runtime?.type === "native";
    let want = readFileSync(join(p.dir, MANIFEST), "utf8");
    let exec;
    if (native) {
      try {
        const m = narrow(p.manifest, platform);
        want = manifestText(m);
        exec = m.runtime.exec[platform];
      } catch (e) {
        bad(`${p.name}: ${e.message}`);
        continue;
      }
    }
    if (readFileSync(join(at, MANIFEST), "utf8") !== want) bad(`${p.name}: ${MANIFEST} is not the repository's${native ? ` narrowed to ${platform}` : ""}`);
    const have = filesOf(at);
    for (const f of filesOf(p.dir)) {
      if (f === MANIFEST) continue;
      if (!have.has(f)) bad(`${p.name}: ${f} is missing`);
      else if (!readFileSync(join(p.dir, f)).equals(readFileSync(join(at, f)))) bad(`${p.name}: ${f} differs from the repository's`);
    }
    const known = filesOf(p.dir);
    for (const f of have) {
      if (f.startsWith("!")) bad(`${p.name}: ${f.slice(1)} is a link or a special file`);
      else if (!known.has(f) && f !== MANIFEST && f !== exec) bad(`${p.name}: ${f} is not part of the package`);
    }
    if (exec !== undefined) {
      if (!have.has(exec)) bad(`${p.name}: no executable at ${exec}`);
      else if (process.platform !== "win32" && (statSync(join(at, exec)).mode & 0o100) === 0) bad(`${p.name}: ${exec} is not executable`);
    }
  }
  return out;
}

/** Violations of one built binary's bytes (`label` names it). */
export function checkArtifact(bytes, label) {
  const verified = bytes.includes(Buffer.from(`${MARKER}verified`));
  const unverified = bytes.includes(Buffer.from(`${MARKER}unverified`));
  if (unverified) return [`BUNDLED_NATIVE: ${label} was built without FIN_BUNDLED_NATIVE_DIR (its bundled executables are unverified)`];
  if (!verified) return [`BUNDLED_NATIVE: ${label} carries no bundled-executables marker (not a fin-node build, or a stripped one)`];
  return [];
}

function args(name) {
  const out = [];
  process.argv.forEach((a, i) => a === name && out.push(process.argv[i + 1]));
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const platform = args("--platform")[0] ?? platformOf();
  const artifacts = args("--artifact");
  const dir = args("--native-dir")[0] ?? process.env.FIN_BUNDLED_NATIVE_DIR;
  const out = [];
  if (dir !== undefined || artifacts.length === 0) out.push(...checkAssembled(join(root, "resources", "plugins", "bundled"), dir || undefined, platform));
  for (const a of artifacts) out.push(...(existsSync(a) ? checkArtifact(readFileSync(a), a) : [`BUNDLED_NATIVE: ${a} does not exist`]));
  report(out);
}
