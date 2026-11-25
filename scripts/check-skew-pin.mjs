// The N-1 client pin gate (arch D49, #317). `third_party/skew-client.json` pins the client one
// model schema step behind the tree: `{commit, schemaVersion, firstClientSchema, seam,
// distSha256?}`, where `commit` is the last commit of the integration branch at `schemaVersion`
// and `seam` lists, per file of the old tree (relative to its root), the export names the skew
// rows drive it through (build-skew-client.mjs checks them in the old build).
//
// It fails when the tree's `SCHEMA_VERSION` (the generated schema's `x-schemaVersion`) is not
// exactly one above `schemaVersion`, or equal to it with a null `commit` at `firstClientSchema`
// (no client existed below it); when `commit` is not an ancestor of HEAD; when the schema file
// at `commit` does not say `schemaVersion`. So a model bump cannot merge without moving the pin.
// A pin at schema 10 or later must also list `Session.writable` (the tolerant client read) in
// its wasm seam.
// With `--mainline` (or FIN_SKEW_PIN_MAINLINE=1: CI on the integration branch itself), `commit`
// must also be the last commit at `schemaVersion` on HEAD's first-parent chain, the one directly
// below the first commit at the next schema. Only there is the chain the integration branch: on
// a feature branch git cannot tell which parent of a merge is integration, so it is not judged.
// The rule holds while integration merges are `--no-ff` with integration as the first parent (the
// `merge:` convention); a fast-forward onto a branch that synced integration would mislead it.
// A non-null pin needs the whole history: a shallow clone fails (SKEW_PIN_HISTORY_UNAVAILABLE)
// instead of passing. CI checks out with `fetch-depth: 0`.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

export const PIN = "third_party/skew-client.json";
export const SCHEMA = "packages/core-types/schema/fin-core.schema.json";
/** The first model schema a client existed at (6F, `7b9cdfade`). A constant here, not trusted from
 * the pin: raising the pin's own `firstClientSchema` must not turn a null commit into a waiver. */
export const FIRST_CLIENT_SCHEMA = 8;
/** The first model schema whose clients have the tolerant read (`Session.writable` in the wasm
 * bindings, #317): a pin at or above it must name it in the seam, so that build-skew-client.mjs
 * refuses a build without it and S1 cannot fall back to the strict reader's expectations. */
export const TOLERANT_READ_SCHEMA = 10;
export const WASM_SEAM = "packages/preview/dist/wasm/fin_wasm.js";
export const TOLERANT_READ_EXPORT = "Session.writable";

/** `env` without GIT_* (GIT_DIR, GIT_INDEX_FILE, GIT_WORK_TREE, … set by a git hook), so a git
 * call works on the repository its cwd names and nothing else. */
export function withoutGitVars(env = process.env) {
  return Object.fromEntries(Object.entries(env).filter(([k]) => !k.startsWith("GIT_")));
}

function git(root, args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 30, env: withoutGitVars() });
  return { ok: r.status === 0, out: (r.stdout ?? "").trim(), err: (r.stderr ?? "").trim() };
}

/** `x-schemaVersion` of a schema file's text, or null. */
export function schemaVersionOf(text) {
  try {
    const v = JSON.parse(text)["x-schemaVersion"];
    return Number.isInteger(v) ? v : null;
  } catch {
    return null;
  }
}

/** The pin's shape problems (empty when it is well formed). */
export function pinProblems(pin) {
  if (pin === null || typeof pin !== "object" || Array.isArray(pin)) return ["the pin is not a JSON object"];
  const out = [];
  if (pin.commit !== null && !(typeof pin.commit === "string" && /^[0-9a-f]{40}$/.test(pin.commit)))
    out.push(`commit must be null or a full 40-hex commit id (got ${JSON.stringify(pin.commit)})`);
  for (const k of ["schemaVersion", "firstClientSchema"])
    if (!Number.isInteger(pin[k]) || pin[k] < 1) out.push(`${k} must be a positive integer (got ${JSON.stringify(pin[k])})`);
  if (Number.isInteger(pin.firstClientSchema) && pin.firstClientSchema !== FIRST_CLIENT_SCHEMA)
    out.push(`firstClientSchema must be ${FIRST_CLIENT_SCHEMA} (got ${pin.firstClientSchema}); it is fixed by this gate, not by the pin`);
  if (Number.isInteger(pin.schemaVersion) && Number.isInteger(pin.firstClientSchema) && pin.schemaVersion < pin.firstClientSchema)
    out.push(`schemaVersion ${pin.schemaVersion} is below firstClientSchema ${pin.firstClientSchema}: no client existed there`);
  if ("distSha256" in pin && !(typeof pin.distSha256 === "string" && /^[0-9a-f]{64}$/.test(pin.distSha256)))
    out.push("distSha256, when present, is a 64-hex sha256");
  const seam = pin.seam;
  if (seam === null || typeof seam !== "object" || Array.isArray(seam) || Object.keys(seam).length === 0)
    out.push("seam must map at least one file to the export names it must carry");
  else
    for (const [path, names] of Object.entries(seam)) {
      if (path.startsWith("/") || path.includes("\\") || path.split("/").some((p) => p === ".." || p === "" || p === "."))
        out.push(`seam path ${JSON.stringify(path)} must be relative to the old tree's root, without . or ..`);
      if (!Array.isArray(names) || names.length === 0 || !names.every((n) => typeof n === "string" && /^[A-Za-z_$][\w$]*(\.[A-Za-z_$][\w$]*)?$/.test(n)))
        out.push(`seam ${JSON.stringify(path)} must list export names (Name or Class.member)`);
    }
  if (Number.isInteger(pin.schemaVersion) && pin.schemaVersion >= TOLERANT_READ_SCHEMA && !(Array.isArray(seam?.[WASM_SEAM]) && seam[WASM_SEAM].includes(TOLERANT_READ_EXPORT)))
    out.push(
      `a pin at schema ${pin.schemaVersion} (>= ${TOLERANT_READ_SCHEMA}) must list ${TOLERANT_READ_EXPORT} under seam ${JSON.stringify(WASM_SEAM)}: ` +
        "every client from there on has the tolerant read",
    );
  return out;
}

/** The parsed pin of `root`, or `{ error }`. */
export function readPin(root) {
  const file = join(root, PIN);
  if (!existsSync(file)) return { error: `SKEW_PIN_INVALID: ${PIN} is missing` };
  let pin;
  try {
    pin = JSON.parse(readFileSync(file, "utf8"));
  } catch (e) {
    return { error: `SKEW_PIN_INVALID: ${PIN} is not JSON (${e.message})` };
  }
  const problems = pinProblems(pin);
  return problems.length ? { error: `SKEW_PIN_INVALID: ${PIN}: ${problems.join("; ")}` } : { pin };
}

/** The findings for `root`'s pin; `mainline` when HEAD is the integration branch itself. */
export function check(root, { mainline = false } = {}) {
  const { pin, error } = readPin(root);
  if (error) return [error];
  const schemaFile = join(root, SCHEMA);
  const tree = existsSync(schemaFile) ? schemaVersionOf(readFileSync(schemaFile, "utf8")) : null;
  if (tree === null) return [`SKEW_PIN_INVALID: ${SCHEMA} has no integer x-schemaVersion`];
  const { commit, schemaVersion: pinned, firstClientSchema: first } = pin;
  if (commit === null) {
    if (tree === pinned && pinned === first) return [];
    return [
      `SKEW_PIN_STEP: the tree is at schema ${tree} but the pin's commit is null, which holds only while the tree is at ` +
        `firstClientSchema ${first} (pin schemaVersion ${pinned}); pin the last commit at schema ${tree - 1}`,
    ];
  }
  if (tree !== pinned + 1)
    return [
      `SKEW_PIN_STEP: the tree is at schema ${tree} but the pin is at ${pinned}: the pin must be exactly one above ` +
        `the pin's schema; move it to the last commit at schema ${tree - 1}` +
        (tree === pinned && pinned === first ? " (or set commit to null at firstClientSchema)" : ""),
    ];
  const inside = git(root, ["rev-parse", "--is-inside-work-tree"]);
  if (!inside.ok || inside.out !== "true")
    return [`SKEW_PIN_HISTORY_UNAVAILABLE: ${root} is not a git checkout; the pin's ancestry needs its history`];
  if (git(root, ["rev-parse", "--is-shallow-repository"]).out === "true")
    return [
      `SKEW_PIN_HISTORY_UNAVAILABLE: ${root} is a shallow clone; the pin's ancestry needs the whole history ` +
        "(git fetch --unshallow, or fetch-depth: 0 in CI)",
    ];
  if (!git(root, ["cat-file", "-e", `${commit}^{commit}`]).ok)
    return [`SKEW_PIN_NOT_ANCESTOR: ${commit} is not a commit of this repository`];
  if (!git(root, ["merge-base", "--is-ancestor", commit, "HEAD"]).ok)
    return [`SKEW_PIN_NOT_ANCESTOR: ${commit} is not an ancestor of HEAD; pin a commit of the integration branch`];
  const at = git(root, ["show", `${commit}:${SCHEMA}`]);
  const then = at.ok ? schemaVersionOf(at.out) : null;
  if (then !== pinned)
    return [`SKEW_PIN_SCHEMA_AT_COMMIT: ${SCHEMA} at ${commit.slice(0, 12)} says ${then ?? "nothing"} but the pin says ${pinned}`];
  if (!mainline) return [];
  // The last commit at `schemaVersion` on the integration branch: walking HEAD's first-parent
  // chain back from HEAD, the first commit at `schemaVersion`.
  const chain = git(root, ["rev-list", "--first-parent", "HEAD"]);
  if (!chain.ok) return [`SKEW_PIN_HISTORY_UNAVAILABLE: git rev-list --first-parent HEAD failed: ${chain.err}`];
  for (const c of chain.out.split("\n").filter(Boolean)) {
    const at = git(root, ["show", `${c}:${SCHEMA}`]);
    const v = at.ok ? schemaVersionOf(at.out) : null;
    if (v === pinned + 1) continue;
    if (v === pinned && c === commit) return [];
    return [
      `SKEW_PIN_NOT_LAST: ${commit.slice(0, 12)} is not the last commit at schema ${pinned} on the integration branch: ` +
        (v === pinned ? `${c.slice(0, 12)} is` : `the first-parent commit below the step, ${c.slice(0, 12)}, is at ${v ?? "no schema"}`) +
        `; pin the last commit at schema ${pinned}`,
    ];
  }
  return [`SKEW_PIN_NOT_LAST: no commit at schema ${pinned} on HEAD's first-parent chain`];
}

if (process.argv[1] === fileURLToPath(import.meta.url))
  report(check(rootArg(), { mainline: process.argv.includes("--mainline") || process.env.FIN_SKEW_PIN_MAINLINE === "1" }));
