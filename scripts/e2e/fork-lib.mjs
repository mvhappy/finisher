// The one fork helper of the e2e scenarios (fc §2.4 gate 1; P0 Task 3): a bundled plugin's tree
// copied under another id (`forkTree`), then published to a throwaway local registry and
// installed and enabled through a plan (`installFork`). Every bundled plugin's fork test uses it.
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { FIN_PLUGIN, ROOT, consoleCall, log, socketCall } from "./lib.mjs";
import { makeRegistry } from "./plugins-lib.mjs";

const PLUGIN_ID = /^@[a-z0-9][a-z0-9-]*\/[a-z0-9][a-z0-9-]*$/;
const MANIFEST = "finisher-plugin.json";

function filesOf(dir, at = "") {
  return readdirSync(join(dir, at), { withFileTypes: true })
    .flatMap((e) => (e.isDirectory() ? filesOf(dir, at === "" ? e.name : `${at}/${e.name}`) : [at === "" ? e.name : `${at}/${e.name}`]))
    .sort();
}

/**
 * Copies the package tree `src` to `dest` (new or empty) as plugin `to`: every text file has
 * `from` (and its unscoped spelling, `finisher/speech` for `@finisher/speech`) replaced by `to`'s,
 * the manifest's `id` included; any other file, and everything under `bin/`, is copied byte for
 * byte (mode kept) and a non-text file must not name `from`. `editManifest(m)` (optional) is
 * called once with the rewritten manifest, after the id is replaced: it edits `m` in place or
 * returns a replacement (the one change besides the id, e.g. a test hook a bundled plugin reads
 * only for itself). Returns `{changed}`: the files rewritten.
 */
export function forkTree(src, dest, { from, to, editManifest }) {
  for (const id of [from, to]) if (!PLUGIN_ID.test(id ?? "")) throw new Error(`${JSON.stringify(id)} is not a plugin id (@scope/name)`);
  if (existsSync(dest) && readdirSync(dest).length > 0) throw new Error(`${dest} is not empty: fork into a new folder`);
  const spellings = [
    [from, to],
    [from.slice(1), to.slice(1)],
  ];
  // Bare `prompt.skills` entries in a bundled role resolve via §4.4 step 5 to the bundled pack;
  // qualify intra-pack bare skills in forked role files so the fork uses its own pack's skills.
  let roleFiles = new Set();
  let packSkills = new Set();
  const manifestPath = join(src, MANIFEST);
  if (existsSync(manifestPath)) {
    try {
      const m = JSON.parse(readFileSync(manifestPath, "utf8"));
      roleFiles = new Set(m?.contributes?.roles ?? []);
      packSkills = new Set((m?.contributes?.skills ?? []).map((p) => p.replace(/^skills\//, "").replace(/\.md$/, "")));
    } catch {}
  }
  const changed = [];
  for (const rel of filesOf(src)) {
    const bytes = readFileSync(join(src, rel));
    const at = join(dest, ...rel.split("/"));
    mkdirSync(join(at, ".."), { recursive: true });
    const text = bytes.includes(0) ? undefined : bytes.toString("utf8");
    const isText = text !== undefined && Buffer.from(text, "utf8").equals(bytes) && !rel.startsWith("bin/");
    let out = bytes;
    if (isText) {
      let t = text;
      for (const [x, y] of spellings) t = t.split(x).join(y);
      if (rel === MANIFEST) {
        let m = JSON.parse(t);
        if (m.id !== to) throw new Error(`${MANIFEST}: the id is not ${from}`);
        if (editManifest !== undefined) {
          m = editManifest(m) ?? m;
          t = `${JSON.stringify(m, null, 2)}\n`;
        }
      } else if (roleFiles.has(rel) && packSkills.size > 0) {
        const role = JSON.parse(t);
        if (Array.isArray(role?.prompt?.skills)) {
          let qualified = false;
          role.prompt.skills = role.prompt.skills.map((s) => {
            if (typeof s === "string" && !s.startsWith("@") && packSkills.has(s)) {
              qualified = true;
              return `${to}:${s}`;
            }
            return s;
          });
          if (qualified) t = `${JSON.stringify(role, null, 2)}\n`;
        }
      }
      out = Buffer.from(t, "utf8");
    } else if (spellings.some(([x]) => bytes.includes(Buffer.from(x, "utf8")))) {
      throw new Error(`${rel} names ${from} and is not text: a fork cannot rewrite it`);
    }
    writeFileSync(at, out);
    chmodSync(at, statSync(join(src, rel)).mode & 0o777);
    if (!out.equals(bytes)) changed.push(rel);
  }
  return { changed };
}

const DEFAULT_IO = {
  makeRegistry,
  person: consoleCall,
  console: (server, tag, payload) => socketCall(server, tag, payload, "console"),
};

/**
 * Forks the tree `src` (plugin `from`) as `to` into `<work>/fork-<to>`, publishes it to a
 * throwaway local registry delegated to `to`'s publisher, adds and refreshes that registry on
 * `server`, plans the install, installs it answering every warning of the plan (the owner
 * accepts `thirdPartyCode`, `copyleft`) and enables it. `editManifest` is `forkTree`'s. `io`
 * replaces the registry maker and the person's and console's calls (for tests). Returns
 * `{fork, registry, changed, plan, installed, enabled}`: the forked folder, the registry,
 * the files rewritten, and the plan, install and enable answers.
 */
export async function installFork({ server, work, src, from, to, editManifest, io = {} }) {
  const { makeRegistry: registryOf, person, console: asConsole } = { ...DEFAULT_IO, ...io };
  const slug = to.slice(1).replace("/", "-");
  const fork = join(work, `fork-${slug}`);
  const { changed } = forkTree(src, fork, { from, to, editManifest });
  const dir = join(work, `registry-${slug}`);
  const registry = registryOf(work, slug, dir, [to.slice(1).split("/")[0]]);
  registry.publishDir(fork, to);
  await person(server, "registry.add", { cfg: { id: slug, path: dir }, root: { kind: "sha256", sha256: registry.rootSha256 } });
  const refreshed = (await asConsole(server, "registry.refresh", { id: slug })).results.map((r) => r.kind);
  if (refreshed.length !== 1 || refreshed[0] !== "refreshed") throw new Error(`the refresh of registry ${slug} answered ${JSON.stringify(refreshed)}, not ["refreshed"]`);
  const plan = await asConsole(server, "plugin.plan", { id: to });
  const accept = Object.fromEntries((plan.warnings ?? []).map((w) => [w.code, true]));
  const installed = await person(server, "plugin.install", { planId: plan.planId, digest: plan.digest, accept });
  const enabled = await person(server, "plugin.enable", { id: to });
  return { fork, registry, changed, plan, installed, enabled };
}

/** `fin-plugin test <dir> --profile <profile>`: exit status and JSON report (the failure's `details.report` when it failed). */
export function runProfile(dir, profile) {
  const r = spawnSync(FIN_PLUGIN, ["test", dir, "--profile", profile], { cwd: ROOT, encoding: "utf8", timeout: 180_000 });
  const text = (r.status === 0 ? r.stdout : r.stderr).trim();
  let json;
  try {
    json = JSON.parse(text);
  } catch {}
  log(`fin-plugin test ${dir} --profile ${profile} (exit ${r.status}) → ${text.slice(0, 160)}`);
  return { status: r.status, report: r.status === 0 ? json : json?.details?.report };
}
