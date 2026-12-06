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

/** Every module a fresh process resolves when `path` is the first one imported, itself included (types are stripped, so an `import type` is none). */
const graphOf = (path: string) =>
  new Promise<{ code: number; err: string; loaded: string[] }>((done) => {
    const code = `import { registerHooks } from "node:module";
const seen = [];
registerHooks({ resolve(specifier, context, next) { const r = next(specifier, context); seen.push(r.url); return r; } });
await import(${JSON.stringify(new URL(`file://${path}`).href)});
process.stdout.write(JSON.stringify(seen));`;
    execFile(process.execPath, ["--input-type=module", "-e", code], (e, out, err) => done({ code: e === null ? 0 : typeof e.code === "number" ? e.code : 1, err, loaded: e === null ? (JSON.parse(out) as string[]) : [] }));
  });
const urlOf = (p: string) => new URL(`file://${here(p)}`).href;

// What the page may load (sub-project 9 plan Task 5: nothing that reaches `effect`): the measure of
// an inline value and the predicates of who a principal is, which the server and the client both ask.
test("the_page_safe_modules_import_nothing", LOAD, async () => {
  for (const f of ["./inline-value.ts", "./principal-is.ts"]) expect({ f, ...(await graphOf(here(f))) }).toEqual({ f, code: 0, err: "", loaded: [urlOf(f)] });
  // The walk sees an import where there is one: the payloads' module, which re-exports the measure, loads `effect`.
  expect((await graphOf(here("./customise.ts"))).loaded.some((u) => u.includes("/effect/"))).toBe(true);
});

// finisherd's handlers load fin-node's native binary: skipped where it is not built.
const native = readdirSync(here("../../fin-node")).some((f) => /^fin-node\..*\.node$/.test(f));

test.skipIf(!native)("server_entry_imports", LOAD, async () => {
  expect(await loads(here("../../../apps/finisherd/src/handlers.ts"))).toEqual({ code: 0, err: "" });
});
