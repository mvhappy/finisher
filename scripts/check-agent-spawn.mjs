// Agent processes start only through the session sandbox (plan 7C Task 11, spec §8): no
// process-starting module under `apps/finisherd/src/agent/` except `sandbox.ts`, the built-in
// `fin` tool (`builtin/fin-tool.ts`, our own `fin` with the session's credential, outside the OS
// sandbox as spec §8.9 says) and the built-in environment's `fin` command map
// (`builtin/environment.ts`: our own `fin` with no credential and only `PATH`). Each finding is
// `AGENT_SPAWN <path>:<line>: <module>`. The path worker (`path-worker.ts` and its thread's entry
// `path-worker-thread.ts`, #288) may import `worker_threads` and nothing else here: it starts a
// thread, never a process, and runs only the permission engine's path checks. Hooks (7F plan Task 3) start their processes through
// `apps/finisherd/src/sandbox/launch.ts` only: no file under `apps/finisherd/src/hooks/` is exempt.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg, walk } from "./walk.mjs";

export const ROOT = "apps/finisherd/src/agent/";
export const ROOTS = [ROOT, "apps/finisherd/src/hooks/"];
export const ALLOWED = new Set([`${ROOT}sandbox.ts`, `${ROOT}builtin/fin-tool.ts`, `${ROOT}builtin/environment.ts`]);
/** Checked, but may import `worker_threads` (module docs). */
export const THREADS_ONLY = new Set([`${ROOT}path-worker.ts`, `${ROOT}path-worker-thread.ts`]);

/** A static or dynamic import, or a `require`, of one of `modules`. */
const importing = (modules) => {
  const m = String.raw`(?:node:)?(?:${modules})`;
  return [
    new RegExp(String.raw`\bfrom\s*["']${m}["']`),
    new RegExp(String.raw`\bimport\s*\(\s*["']${m}["']\s*\)`),
    new RegExp(String.raw`\brequire\s*\(\s*["']${m}["']\s*\)`),
    new RegExp(String.raw`^\s*import\s*["']${m}["']`),
  ];
};
// Bun's and Deno's own process APIs, `process.binding("spawn_sync")` and a `require` made
// by hand. A lint, not a boundary: a helper module outside `agent/` still gets past it.
const OWN = /\bBun\.spawn(?:Sync)?\b|\bDeno\.(?:Command|run)\b|process\.binding\s*\(|\bcreateRequire\b/;
/** The modules that start processes or threads. */
export const FORBIDDEN = [...importing("child_process|cluster|worker_threads"), OWN];
/** For `THREADS_ONLY`: the same, `worker_threads` aside. */
const FORBIDDEN_BUT_THREADS = [...importing("child_process|cluster"), OWN];

/** Whether `path` (repo-relative, "/") is checked. */
export function checked(path) {
  return ROOTS.some((r) => path.startsWith(r)) && /\.(?:[cm]?[jt]s|tsx)$/.test(path) && !ALLOWED.has(path);
}

/** The findings in one file's text. */
export function findings(path, text) {
  const out = [];
  text.split("\n").forEach((line, n) => {
    if (/^\s*(?:\/\/|\*)/.test(line)) return;
    if ((THREADS_ONLY.has(path) ? FORBIDDEN_BUT_THREADS : FORBIDDEN).some((re) => re.test(line))) out.push(`AGENT_SPAWN ${path}:${n + 1}: ${line.trim().slice(0, 120)}`);
  });
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const violations = [];
  for (const path of walk(root)) if (checked(path)) violations.push(...findings(path, readFileSync(join(root, path), "utf8")));
  report(violations);
}
