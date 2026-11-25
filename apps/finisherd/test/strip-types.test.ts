// finisherd runs as `node src/main.ts`: Node strips the types itself, with no build step, and
// refuses syntax that is not erasable (ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX). vitest transforms
// TypeScript on its own, so this test loads every source file in a plain `node` child.
// The worker entry points run on import (they talk to `parentPort`, null outside a thread), so
// they are left out: every file that takes `parentPort` from `node:worker_threads` (#615: a list
// by hand missed `agent/path-worker-thread.ts`). Their own tests load them in real worker
// threads, and `scripts/check-strip-types.mjs` covers them.
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { expect, test } from "vitest";

const SRC = fileURLToPath(new URL("../src/", import.meta.url));
/** A worker thread's entry: it imports `parentPort` from `node:worker_threads`. */
function isThreadEntry(file: string): boolean {
  return /import\s*\{[^}]*\bparentPort\b[^}]*\}\s*from\s*["']node:worker_threads["']/.test(readFileSync(file, "utf8"));
}

function sources(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const path = join(dir, e.name);
    if (e.isDirectory()) return sources(path);
    return e.name.endsWith(".ts") && !e.name.endsWith(".d.ts") ? [path] : [];
  });
}

test("finisherd_sources_load_under_node_type_stripping", () => {
  const all = sources(SRC);
  const entries = all.filter(isThreadEntry).map((f) => relative(SRC, f).split("\\").join("/"));
  // The rule finds the entries it must: a change to how they import `parentPort` shows here.
  expect(entries).toEqual(expect.arrayContaining(["agent/path-worker-thread.ts", "control/checkpoint-worker.ts", "library/catalog/indexer-thread.ts", "library/catalog/reader-thread.ts"]));
  const files = all.filter((f) => !isThreadEntry(f));
  expect(files.length).toBeGreaterThan(20);
  const script = `${files.map((f) => `await import(${JSON.stringify(pathToFileURL(f).href)});`).join("\n")}\nconsole.log("loaded");`;
  // On stdin, not `--eval`: one import per file is longer than a Windows command line (32 767).
  const r = spawnSync(process.execPath, ["--input-type=module"], { input: script, encoding: "utf8", timeout: 60_000 });
  expect(r.error).toBeUndefined();
  expect(r.stderr).not.toMatch(/ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX/);
  expect(r.status, r.stderr).toBe(0);
  expect(r.stdout.trim()).toBe("loaded");
});
