// Every workspace member with a test target is tested in CI (readiness audit XCUT-3): some
// `cargo test` line of `.github/workflows/ci.yml` runs all of its tests. A bare `cargo test`
// covers the default members, `--workspace` (or `--all`) every member but its `--exclude`s, and
// `-p <name>` that package. A line that only builds (`--no-run`) or picks targets (`--test x`,
// `--lib`, `--doc`, ...) covers nothing: it leaves the member's other tests unrun. A member none
// of whose targets is a test (`fin-store-xhost`, its bin has `test = false`) needs no line.
// Findings: `CI_TESTS <member>: ...`.
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

export const WORKFLOW = ".github/workflows/ci.yml";

const PARTIAL = new Set(["--no-run", "--lib", "--bin", "--bins", "--test", "--tests", "--example", "--examples", "--bench", "--benches", "--doc"]);

/** The `cargo test` invocations of a workflow's text, as their argument lists (up to `--`). */
export function cargoTestInvocations(text) {
  const out = [];
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (line.startsWith("#") || /^-?\s*name:/.test(line)) continue;
    for (const seg of line.replace(/^-?\s*run:\s*/, "").split(/&&|\|\||;|\|/)) {
      const m = seg.match(/(?:^|\s)cargo\s+test(?=\s|$)(.*)$/);
      if (!m) continue;
      const args = m[1].trim().split(/\s+/).filter(Boolean);
      const end = args.indexOf("--");
      out.push(end === -1 ? args : args.slice(0, end));
    }
  }
  return out;
}

/** Which members a set of invocations runs in full. */
export function coverage(invocations, { members, defaultMembers }) {
  const covered = new Set();
  for (const args of invocations) {
    if (args.some((a) => PARTIAL.has(a.split("=")[0]))) continue;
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
