// Assembles the bundled plugins with their native executables (8C Task 21, Decision 18):
//   node scripts/bundle-native-plugins.mjs --out <dir> [--exec <fin-analyze>] [--platform <p>]
// copies every package of `resources/plugins/bundled/` into `<dir>/<name>/`; a package whose
// runtime is `native` gets this platform's executable at the path its manifest names
// (`bin/<platform>/fin-analyze[.exe]`) and its manifest narrowed to that one platform (the
// validator wants every platform a manifest names inside its package; as
// `scripts/e2e/plugin-code-lib.mjs` stages the Rust example). Without `--exec` it builds
// `fin-analyze` first (`cargo build --release -p fin-analyze`, in `$CARGO_TARGET_DIR`). Build
// `fin-node` with `FIN_BUNDLED_NATIVE_DIR=<dir>` so its compiled-in hashes cover the executables,
// and point the server at it with `FIN_BUNDLED_PLUGINS_DIR=<dir>`. `<dir>` must be new or empty.
// The assembly refuses a bundle in which two prompts, or two roles, share a local name (the host's
// own files and every pack's `contributes.prompts` or `contributes.roles`, fc §4.4 step 5), with
// the rule the server's start applies, and any symbolic link in a bundled package (a copy would
// point it back into the source tree).
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
// Node strips these files' types; they import nothing of the server (8J Task 10).
import { duplicateBundleName } from "../apps/finisherd/src/agent/definitions/bundle-names.ts";
import { bundledFiles, refuseBundledLinks } from "../apps/finisherd/src/agent/definitions/bundled-files.ts";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const MANIFEST = "finisher-plugin.json";
/** The one native executable the bundled packages may name (pl §8.1). */
export const EXECUTABLE = "fin-analyze";

/** A Node `process.platform`/`process.arch` pair as manifests name it, or undefined. */
export function platformOf(platform = process.platform, arch = process.arch) {
  const os = { darwin: "darwin", linux: "linux", win32: "win32" }[platform];
  const cpu = { arm64: "arm64", x64: "x64" }[arch];
  return os && cpu ? `${os}-${cpu}` : undefined;
}

const readJson = (p) => JSON.parse(readFileSync(p, "utf8"));
const isNative = (m) => m?.runtime?.type === "native";

/** `manifest` narrowed to `platform`: its `platforms` and `runtime.exec` name that one only. */
export function narrow(manifest, platform) {
  const rel = manifest.runtime?.exec?.[platform];
  if (!manifest.platforms?.includes(platform) || typeof rel !== "string") throw new Error(`${manifest.id} does not list ${platform}`);
  return { ...manifest, platforms: [platform], runtime: { type: "native", exec: { [platform]: rel } } };
}

/** The manifest bytes the assembly writes (the gate compares them byte for byte). */
export const manifestText = (m) => `${JSON.stringify(m, null, 2)}\n`;

/** The package folders of `bundled`, sorted: `[{name, dir, manifest}]`. */
export function packages(bundled) {
  return readdirSync(bundled, { withFileTypes: true })
    .filter((e) => e.isDirectory())
    .map((e) => e.name)
    .sort()
    .map((name) => ({ name, dir: join(bundled, name), manifest: readJson(join(bundled, name, MANIFEST)) }));
}

const AGENT = join(ROOT, "apps", "finisherd", "src", "agent");
/** The host's own bundled prompts (`agent/prompts`) and roles (`agent/roles`): a file is named for its definition. */
const HOST_PROMPTS = join(AGENT, "prompts");
const HOST_ROLES = join(AGENT, "roles");

/** Each kind the check covers: its `contributes` key, its word, and the local name of one of its files. */
const KINDS = [
  { kind: "prompts", what: "saved prompt", nameOf: (text) => JSON.parse(text).name },
  { kind: "roles", what: "role", nameOf: (text) => JSON.parse(text).name },
];

/** The host's names of one kind: each `.json` file in `dir`, named for its definition. */
const hostNames = (dir) =>
  existsSync(dir)
    ? readdirSync(dir)
        .filter((n) => n.endsWith(".json"))
        .sort()
        .map((n) => ({ name: n.slice(0, -5), id: `host:${n.slice(0, -5)}` }))
    : [];

/**
 * Throws when two definitions of one kind that come with the app share a local name: the host's
 * files (`hosts`, by kind) and the bundled packs'. Each kind has its own names.
 */
export function checkBundleNames(bundled, hosts = {}) {
  const dirs = { prompts: HOST_PROMPTS, roles: HOST_ROLES, ...hosts };
  for (const { kind, what, nameOf } of KINDS) {
    const names = hostNames(dirs[kind]);
    for (const f of bundledFiles(bundled, kind)) {
      let name;
      try {
        name = nameOf(f.text);
      } catch (e) {
        throw new Error(`bundled pack ${f.folder}: ${f.file} cannot be read: ${e.message}`);
      }
      if (typeof name !== "string") throw new Error(`bundled pack ${f.folder}: ${f.file} names no ${what}`);
      names.push({ name, id: `${f.pack}:${name}` });
    }
    const twice = duplicateBundleName(names);
    if (twice !== undefined) throw new Error(`${what} ${twice.name} is defined more than once by what comes with the app (${twice.ids.join(", ")}): a build error`);
  }
}

/** Assembles `bundled` into `out` for `platform` with `exec` (see the header). */
export function assemble({ bundled: bundleRoot, out, exec, platform, hostPrompts, hostRoles }) {
  // The bundle's root is configuration (`FIN_BUNDLED_PLUGINS_DIR`, a linked resources folder): resolved, not refused.
  const bundled = realpathSync(bundleRoot);
  if (existsSync(out) && readdirSync(out).length > 0) throw new Error(`${out} is not empty: assemble into a new folder`);
  // Before any copy or rewrite: a link would be copied pointing back into the source tree, and a
  // manifest rewrite would write through it.
  refuseBundledLinks(bundled);
  checkBundleNames(bundled, { ...(hostPrompts === undefined ? {} : { prompts: hostPrompts }), ...(hostRoles === undefined ? {} : { roles: hostRoles }) });
  const pkgs = packages(bundled);
  if (pkgs.some((p) => isNative(p.manifest)) && !existsSync(exec ?? "")) throw new Error(`no ${EXECUTABLE} at ${exec}`);
  mkdirSync(out, { recursive: true });
  for (const p of pkgs) {
    const dest = join(out, p.name);
    cpSync(p.dir, dest, { recursive: true });
    if (!isNative(p.manifest)) continue;
    const m = narrow(p.manifest, platform);
    const rel = m.runtime.exec[platform];
    if (basename(rel).replace(/\.exe$/, "") !== EXECUTABLE) throw new Error(`${p.manifest.id}: a bundled executable is ${EXECUTABLE}, not ${rel}`);
    writeFileSync(join(dest, MANIFEST), manifestText(m));
    const target = join(dest, ...rel.split("/"));
    mkdirSync(dirname(target), { recursive: true });
    copyFileSync(exec, target);
    if (process.platform !== "win32") chmodSync(target, 0o755);
  }
  return pkgs.map((p) => p.name);
}

function arg(name) {
  const i = process.argv.indexOf(name);
  return i === -1 ? undefined : process.argv[i + 1];
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const out = arg("--out");
  const platform = arg("--platform") ?? platformOf();
  if (out === undefined || platform === undefined) {
    console.error("usage: node scripts/bundle-native-plugins.mjs --out <dir> [--exec <fin-analyze>] [--platform <platform>]");
    process.exit(2);
  }
  let exec = arg("--exec");
  if (exec === undefined) {
    const r = spawnSync("cargo", ["build", "--release", "-p", EXECUTABLE], { cwd: ROOT, stdio: "inherit" });
    if (r.status !== 0) process.exit(r.status ?? 1);
    const target = process.env.CARGO_TARGET_DIR ?? join(ROOT, "target");
    exec = join(target, "release", `${EXECUTABLE}${process.platform === "win32" ? ".exe" : ""}`);
  }
  const names = assemble({ bundled: join(ROOT, "resources", "plugins", "bundled"), out: resolve(out), exec, platform });
  console.log(`assembled ${names.join(", ")} for ${platform}`);
  console.log(`FIN_BUNDLED_NATIVE_DIR=${resolve(out)}`);
}
