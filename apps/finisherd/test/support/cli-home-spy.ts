// The CLI-home spy (plan 7D Task 19, spec §8.6.1–§8.6.2): wraps `node:fs`, `node:fs/promises`
// and `node:child_process` as finisherd's own code imports them (`check-module-escapes.mjs`
// keeps that the only way in) and records each call's function and path arguments, so a test
// can show that finisherd never opens, reads, writes, copies, lists (`readdir`), chmods or
// removes anything under the CLI's home: only the CLI does. A `stat`/`lstat`/`realpath` of the
// home root (resolved once per sandbox) or of a tool call's target (the `cliHome` rule) is
// allowed, and a listing only inside the credential folders the guard names for their inodes
// (`listable`, review 7D opus-r3 S4); every other call naming a path under the home is a finding. A path is recorded as a
// string, a `URL` or a `Buffer`, a relative one resolved against the cwd; a spawn's `cwd`, its
// program and its arguments are recorded too (a process started inside the home, or handed a
// path in it).
//
// One exception it does not model (spec §8.6.2, #290): Codex's exec-policy check lists
// `<codex home>/rules/` and reads its regular `*.rules` files' text; entries are `lstat`ed, and a
// link entry is not opened. No Codex
// session runs under the spy; one that does must allow those calls under `rules/` alone.
//
// Use it from `vi.hoisted` (it must exist before the mocks):
//   const spy = await vi.hoisted(async () => (await import("./support/cli-home-spy.ts")).cliHomeSpy());
//   vi.mock("node:fs", async (orig) => spy.mockFs(await orig()));
//   vi.mock("node:fs/promises", async (orig) => spy.mockFs(await orig()));
//   vi.mock("node:child_process", async (orig) => spy.mockSpawns(await orig()));

import { isAbsolute, resolve } from "node:path";

/** One recorded call: the function's name and one path argument. */
export interface Touch {
  readonly fn: string;
  readonly path: string;
}

/** Calls that only inspect a path's metadata or resolve it: what the `cliHome` rule may make anywhere. */
const INSPECT = new Set(["stat", "statSync", "lstat", "lstatSync", "realpath", "realpathSync", "native", "readlink", "readlinkSync"]);
/** Directory listings: allowed only inside a `listable` folder (the guard's credential folders, `cli-inventory.ts`). */
const LIST = new Set(["readdir", "readdirSync", "opendir", "opendirSync"]);

export interface CliHomeSpy {
  readonly touched: Touch[];
  /** `node:fs` or `node:fs/promises` with every function wrapped (its `promises` too). */
  mockFs<T extends object>(m: T): T & { default: T };
  /** `node:child_process` with its spawners recording each `cwd`. */
  mockSpawns<T extends object>(m: T): T & { default: T };
}

export function cliHomeSpy(): CliHomeSpy {
  const touched: Touch[] = [];
  const asPath = (a: string) => (isAbsolute(a) ? a : resolve(a));
  const record = (fn: string, args: unknown[]) => {
    args.slice(0, 2).forEach((a, i) => {
      // A `Buffer` names a path only first (a second one is data: `writeFile`'s, `appendFile`'s).
      if (typeof a === "string") touched.push({ fn, path: asPath(a) });
      else if (a instanceof URL) touched.push({ fn, path: a.pathname });
      else if (i === 0 && Buffer.isBuffer(a)) touched.push({ fn, path: asPath(a.toString("utf8")) });
    });
  };
  const wrap = <T extends object>(m: T): T => {
    const out: Record<string, unknown> = { ...(m as Record<string, unknown>) };
    for (const [k, v] of Object.entries(m)) {
      if (k === "promises" && v !== null && typeof v === "object") out[k] = wrap(v as object);
      if (typeof v !== "function" || /^[A-Z]/.test(k)) continue;
      const f = v as (...a: unknown[]) => unknown;
      // Keeps `realpathSync.native` and the like (as `native`, an inspection).
      const wrapped: ((...args: unknown[]) => unknown) & { native?: unknown } = Object.assign((...args: unknown[]) => (record(k, args), f(...args)), f);
      const native = (f as { native?: unknown }).native;
      if (typeof native === "function") wrapped.native = (...args: unknown[]) => (record("native", args), (native as (...a: unknown[]) => unknown)(...args));
      out[k] = wrapped;
    }
    return out as T;
  };
  const wrapSpawns = <T extends object>(m: T): T => {
    const out: Record<string, unknown> = { ...(m as Record<string, unknown>) };
    for (const k of ["spawn", "spawnSync", "execFile", "execFileSync", "exec", "execSync", "fork"]) {
      const f = (m as Record<string, unknown>)[k];
      if (typeof f !== "function") continue;
      out[k] = Object.assign((...args: unknown[]) => {
        // The program and its arguments (`exec`'s one command string, word by word).
        const [cmd, list] = args;
        const argv = [...(typeof cmd === "string" ? (k === "exec" || k === "execSync" ? cmd.split(/\s+/) : [cmd]) : []), ...(Array.isArray(list) ? list : [])];
        for (const a of argv) if (typeof a === "string" && a !== "") touched.push({ fn: `${k}.argv`, path: a });
        for (const a of args) {
          const cwd = a !== null && typeof a === "object" && !Array.isArray(a) ? (a as { cwd?: unknown }).cwd : undefined;
          if (typeof cwd === "string" || cwd instanceof URL) touched.push({ fn: `${k}.cwd`, path: String(cwd) });
        }
        return (f as (...a: unknown[]) => unknown)(...args);
      }, f);
    }
    return out as T;
  };
  return {
    touched,
    mockFs: (m) => {
      const w = wrap(m);
      return { ...w, default: w };
    },
    mockSpawns: (m) => {
      const w = wrapSpawns(m);
      return { ...w, default: w };
    },
  };
}

const sepOf = (p: string) => (p.includes("\\") && !p.includes("/") ? "\\" : "/");
const inside = (p: string, root: string) => p === root || p.startsWith(root.endsWith(sepOf(root)) ? root : root + sepOf(root));

/**
 * The calls among `touched` that the CLI-home rule forbids (spec §8.6.1): any call but an
 * inspection (`stat`, `lstat`, `realpath`) naming a path in one of `roots` (each given as
 * written and as resolved), a listing outside every `listable` folder, and any process started there.
 */
export function forbiddenTouches(roots: readonly string[], touched: readonly Touch[], listable: readonly string[] = []): Touch[] {
  return touched.filter((t) => roots.some((r) => inside(t.path, r)) && !INSPECT.has(t.fn) && !(LIST.has(t.fn) && listable.some((l) => inside(t.path, l))));
}
