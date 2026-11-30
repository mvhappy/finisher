// Every workspace member with a test target is tested in CI (readiness audit XCUT-3): some
// `cargo test` line of `.github/workflows/ci.yml` runs all of its tests. A bare `cargo test`
// covers the default members, `--workspace` (or `--all`) every member but its `--exclude`s, and
// `-p <name>` that package. A line that only builds (`--no-run`) or picks targets (`--test x`,
// `--lib`, `--doc`, ...) covers nothing: it leaves the member's other tests unrun. Nor does a
// filtered one: a test-name filter (before or after `--`) or a harness argument that narrows the
// run (`--ignored`, `--exact`, `--skip`, or any one not known not to: `--nocapture`,
// `--test-threads`, ...) can leave every test unrun. A line ending in `\` continues on the next.
// A member none of whose targets is a test (`fin-store-xhost`, its bin has `test = false`)
// needs no line.
// Findings: `CI_TESTS <member>: ...`.
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

export const WORKFLOW = ".github/workflows/ci.yml";

const PARTIAL = new Set(["--no-run", "--lib", "--bin", "--bins", "--test", "--tests", "--example", "--examples", "--bench", "--benches", "--doc"]);
// The cargo options that take a separate value; any other bare word is a test-name filter.
const CARGO_VALUED = new Set(["-p", "--package", "--exclude", "-F", "--features", "--target", "--test", "--bin", "--example", "--bench", "-j", "--jobs", "--profile", "--target-dir", "--manifest-path", "--color", "--message-format", "-Z", "--config", "--lockfile-path"]);
// The libtest harness options that leave every test running (the value-taking ones map to true).
const HARNESS_FULL = new Map([["--nocapture", false], ["--no-capture", false], ["--show-output", false], ["--include-ignored", false], ["-q", false], ["--quiet", false], ["--test-threads", true], ["--color", true], ["--format", true]]);

/** A workflow's text as shell lines: a line ending in `\` joined with the next, comments dropped. */
function shellLines(text) {
  const out = [];
  let acc = null;
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (acc === null && (line.startsWith("#") || /^-?\s*name:/.test(line))) continue;
    const joined = acc === null ? line : `${acc} ${line}`;
    if (joined.endsWith("\\")) acc = joined.slice(0, -1).trimEnd();
    else {
      out.push(joined);
      acc = null;
    }
  }
  if (acc !== null) out.push(acc);
  return out;
}

/** The `cargo test` invocations of a workflow's text, as their argument lists (`--` and the harness's included). */
export function cargoTestInvocations(text) {
  const out = [];
  for (const line of shellLines(text)) {
    for (const seg of line.replace(/^-?\s*run:\s*/, "").split(/&&|\|\||;|\|/)) {
      const m = seg.match(/(?:^|\s)cargo\s+test(?=\s|$)(.*)$/);
      if (!m) continue;
      // `--no-fail-fast` changes when cargo stops, not what it runs (land-plan adds it to every line).
      const args = m[1].trim().split(/\s+/).filter(Boolean).map((a) => a.replace(/^(["'])(.*)\1$/, "$2"));
      out.push(args.filter((a) => a !== "--no-fail-fast"));
    }
  }
  return out;
}

/** Whether an invocation's arguments filter its tests: a cargo-side name, or a narrowing harness argument. */
function filtered(cargoArgs, harnessArgs) {
  for (let i = 0; i < cargoArgs.length; i++) {
    const a = cargoArgs[i];
    if (!a.startsWith("-")) return true;
    if (CARGO_VALUED.has(a)) i++;
  }
  for (let i = 0; i < harnessArgs.length; i++) {
    const [flag, inline] = harnessArgs[i].split("=", 2);
    if (!HARNESS_FULL.has(flag)) return true;
    if (HARNESS_FULL.get(flag) && inline === undefined) i++;
  }
  return false;
}

/** Which members a set of invocations runs in full. */
export function coverage(invocations, { members, defaultMembers }) {
  const covered = new Set();
  for (const all of invocations) {
    const end = all.indexOf("--");
    const args = end === -1 ? all : all.slice(0, end);
    if (args.some((a) => PARTIAL.has(a.split("=")[0]))) continue;
    if (filtered(args, end === -1 ? [] : all.slice(end + 1))) continue;
    const named = [];
    const excluded = new Set();
    let workspace = false;
    for (let i = 0; i < args.length; i++) {
      const [flag, inline] = args[i].split("=", 2);
      const value = () => inline ?? args[++i];
      if (flag === "-p" || flag === "--package") named.push(value());
      else if (flag === "--exclude") excluded.add(value());
      else if (flag === "--workspace" || flag === "--all") workspace = true;
      else if (args[i].startsWith("-p") && args[i].length > 2) named.push(args[i].slice(2));
    }
    const runs = workspace ? members.filter((m) => !excluded.has(m)) : named.length ? named : defaultMembers;
    for (const m of runs) covered.add(m);
  }
  return covered;
}

/** Findings for the members with a test target that no invocation covers. */
export function findings(workflowText, workspace) {
  const covered = coverage(cargoTestInvocations(workflowText), workspace);
  return workspace.testable
    .filter((m) => !covered.has(m))
    .map((m) => `CI_TESTS ${m}: no \`cargo test\` line of ${WORKFLOW} runs its tests (add \`-p ${m}\` to one)`);
}

/** The workspace's members, default members and the members with a test target, by name. */
export function workspaceOf(root) {
  const r = spawnSync("cargo", ["metadata", "--no-deps", "--format-version", "1", "--manifest-path", join(root, "Cargo.toml")], {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (r.status !== 0) throw new Error(`cargo metadata failed: ${r.stderr}`);
  const meta = JSON.parse(r.stdout);
  const byId = new Map(meta.packages.map((p) => [p.id, p]));
  const name = (id) => byId.get(id).name;
  const members = meta.workspace_members.map(name);
  return {
    members,
    defaultMembers: (meta.workspace_default_members ?? meta.workspace_members).map(name),
    testable: meta.workspace_members.filter((id) => byId.get(id).targets.some((t) => t.test)).map(name),
  };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  report(findings(readFileSync(join(root, WORKFLOW), "utf8"), workspaceOf(root)));
}
