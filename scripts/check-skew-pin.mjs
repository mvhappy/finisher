// The N-1 client pin gate (arch D49, #317). `third_party/skew-client.json` pins the client one
// model schema step behind the tree: `{commit, schemaVersion, firstClientSchema, seam,
// distSha256?}`, where `commit` is the last commit of the integration branch at `schemaVersion`
// and `seam` lists, per file of the old tree (relative to its root), the export names the skew
// rows drive it through (build-skew-client.mjs checks them in the old build).
//
// It fails when the tree's `SCHEMA_VERSION` (the generated schema's `x-schemaVersion`) is not
// exactly one above `schemaVersion`, or equal to it with a null `commit` at `firstClientSchema`
// (no client existed below it); when `commit` is not an ancestor of HEAD; when the schema file
// at `commit` does not say `schemaVersion`; or when `commit` is not the last commit at it (the next
// commit on HEAD's first-parent path is not at `schemaVersion + 1`). So a model bump cannot merge without moving the pin to
// the last commit before it. A non-null pin needs the whole history: a shallow clone fails
// (SKEW_PIN_HISTORY_UNAVAILABLE) instead of passing. CI checks out with `fetch-depth: 0`.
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

/** The findings for `root`'s pin against its tree and history. */
export function check(root) {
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
  // The last commit at `schemaVersion`: some child of it (a commit in `commit..HEAD` with it as a
  // parent) is already one schema above. A merge that only brought it into a branch is a child at
  // the same schema, so any one child at the next schema is enough. None, with HEAD at the commit,
  // means the step is in the working tree, which the step check covers.
  const list = git(root, ["rev-list", "--parents", `${commit}..HEAD`]);
  if (!list.ok) return [`SKEW_PIN_HISTORY_UNAVAILABLE: git rev-list ${commit.slice(0, 12)}..HEAD failed: ${list.err}`];
  const children = list.out
    .split("\n")
    .filter(Boolean)
    .map((line) => line.split(" "))
    .filter(([, ...parents]) => parents.includes(commit))
    .map(([c]) => c);
  if (children.length === 0) return [];
  const versions = children.map((c) => {
    const at = git(root, ["show", `${c}:${SCHEMA}`]);
    return at.ok ? schemaVersionOf(at.out) : null;
  });
  if (!versions.includes(pinned + 1))
    return [
      `SKEW_PIN_NOT_LAST: ${commit.slice(0, 12)} is not the last commit at schema ${pinned}: no commit after it ` +
        `(${children.map((c) => c.slice(0, 12)).join(", ")}) is at schema ${pinned + 1}; pin the last commit at schema ${pinned}`,
    ];
  return [];
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(check(rootArg()));
