// Cold imports (#230): each entry point loads first in a fresh Node process, under type stripping
// as finisherd runs. An initialisation cycle (a feature module reading a binding of `rpc.ts` or
// `scopes.ts` before it is set) fails here; vitest's shared module graph can hide one.
import { execFile } from "node:child_process";
import { readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test } from "vitest";

const here = (p: string) => fileURLToPath(new URL(p, import.meta.url));

/** Imports `path` as the first module of a fresh process: its exit code and stderr. */
const loads = (path: string) =>
  new Promise<{ code: number; err: string }>((done) => {
    const code = `await import(${JSON.stringify(new URL(`file://${path}`).href)});`;
    execFile(process.execPath, ["--input-type=module", "-e", code], (e, _out, err) => done({ code: e === null ? 0 : typeof e.code === "number" ? e.code : 1, err }));
  });
const LOAD = { timeout: 60_000 };

test("barrel_loads_in_a_fresh_process", LOAD, async () => {
  expect(await loads(here("./index.ts"))).toEqual({ code: 0, err: "" });
});

test("each_feature_module_loads_first", LOAD, async () => {
  const modules = readdirSync(here("./rpc")).filter((f) => f.endsWith(".ts") && !f.endsWith(".test.ts"));
  expect(modules.length).toBeGreaterThan(1);
  // The feature modules, and the files that spread them (each may be what a process loads first).
  const entries = [...modules.map((f) => `./rpc/${f}`), "./scopes.ts", "./rpc.ts", "./diagnostics.ts", "./stream-rpcs.ts", "./auth.ts", "./credentials.ts", "./generated/rpc-index.ts"];
  const results = await Promise.all(entries.map(async (f) => ({ f, ...(await loads(here(f))) })));
  expect(results).toEqual(entries.map((f) => ({ f, code: 0, err: "" })));
});

// finisherd's handlers load fin-node's native binary: skipped where it is not built.
const native = readdirSync(here("../../fin-node")).some((f) => /^fin-node\..*\.node$/.test(f));

test.skipIf(!native)("server_entry_imports", LOAD, async () => {
  expect(await loads(here("../../../apps/finisherd/src/handlers.ts"))).toEqual({ code: 0, err: "" });
});
