// The CLI-home spy (plan 7D Task 19, spec §8.6.1–§8.6.2): wraps `node:fs`, `node:fs/promises`
// and `node:child_process` as finisherd's own code imports them (`check-module-escapes.mjs`
// keeps that the only way in) and records each call's function and path arguments, so a test
// can show that finisherd never opens, reads, writes, copies, lists (`readdir`), chmods or
// removes anything under the CLI's home: only the CLI does. A `stat`/`lstat`/`realpath` of the
// home root (resolved once per sandbox) or of a tool call's target (the `cliHome` rule) is
// allowed; every other call naming a path under the home is a finding. A spawn's `cwd` is
// recorded too (a process started inside the home).
//
// Use it from `vi.hoisted` (it must exist before the mocks):
//   const spy = await vi.hoisted(async () => (await import("./support/cli-home-spy.ts")).cliHomeSpy());
//   vi.mock("node:fs", async (orig) => spy.mockFs(await orig()));
//   vi.mock("node:fs/promises", async (orig) => spy.mockFs(await orig()));
//   vi.mock("node:child_process", async (orig) => spy.mockSpawns(await orig()));

/** One recorded call: the function's name and one path argument. */
export interface Touch {
  readonly fn: string;
  readonly path: string;
}

/** Calls that only inspect a path's metadata or resolve it: what the `cliHome` rule may make. */
const INSPECT = new Set(["stat", "statSync", "lstat", "lstatSync", "realpath", "realpathSync", "native"]);

export interface CliHomeSpy {
  readonly touched: Touch[];
  /** `node:fs` or `node:fs/promises` with every function wrapped (its `promises` too). */
  mockFs<T extends object>(m: T): T & { default: T };
  /** `node:child_process` with its spawners recording each `cwd`. */
  mockSpawns<T extends object>(m: T): T & { default: T };
}

export function cliHomeSpy(): CliHomeSpy {
  const touched: Touch[] = [];
  const record = (fn: string, args: unknown[]) => {
    for (const a of args.slice(0, 2)) if (typeof a === "string" || a instanceof URL) touched.push({ fn, path: a instanceof URL ? a.pathname : a });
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
 * written and as resolved), and any process started there.
 */
export function forbiddenTouches(roots: readonly string[], touched: readonly Touch[]): Touch[] {
  return touched.filter((t) => roots.some((r) => inside(t.path, r)) && !INSPECT.has(t.fn));
}
