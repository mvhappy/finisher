// What a plugin process writes to the server log (sp8b plan Task 7; spec §11): its `log`
// calls and its stderr, never journaled. Both are scrubbed (paths become `<path>`, control
// characters a space) and named by the plugin's keyed id (a bundled plugin by its name), so
// the server log carries no third-party id in the clear. `log`: at most 4 KiB a message and
// 20 messages a second per process, the rest counted and reported once the window allows
// again; stderr: at most 64 KiB a minute per process, likewise counted. The host's folders
// (the home, the temp folder, server data: `addLogRoots`) go whole, spaces and all (#531). The
// same folders are the known roots of a hook payload's text (#545, `hostRoots`).
import { createHmac, randomBytes } from "node:crypto";
import { realpathSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { rootStripper, stripPluginPaths } from "../scrub.ts";

export const LOG_MESSAGE_BYTES = 4096;
export const LOG_PER_SECOND = 20;
export const STDERR_BYTES_PER_MINUTE = 64 * 1024;
/** Processes tracked at once; the oldest window is forgotten past it. */
const MAX_SOURCES = 1024;

export type ServerLogLevel = "debug" | "info" | "warning" | "error";
export type ServerLog = (level: ServerLogLevel, message: string) => void;

/** C0, DEL, C1, line and paragraph separators and bidi controls. */
const CONTROL = new RegExp("[\\u0000-\\u001f\\u007f-\\u009f\\u2028\\u2029\\u200e\\u200f\\u202a-\\u202e\\u2066-\\u2069]", "g");

/** A folder as given and as resolved (a link such as macOS's `/var` → `/private/var`). */
const bothForms = (dir: string): string[] => {
  try {
    return [dir, realpathSync(dir)];
  } catch {
    return [dir];
  }
};

const baseRoots = [...bothForms(homedir()), ...bothForms(tmpdir())];
/** Added roots, counted: a host that closes takes out only what no other host still adds. */
const added = new Map<string, number>();
let roots: readonly string[] = baseRoots;
let stripLogRoots = rootStripper(roots);
const recompile = (): void => {
  roots = [...baseRoots, ...added.keys()];
  stripLogRoots = rootStripper(roots);
};

/**
 * The host's folders (the home, the temp folder, each as given and resolved, and those added by
 * `addLogRoots`), the known roots a plugin-bound hook payload's text loses (#545). The same
 * array until they change, so a cache may compare it by identity.
 */
export const hostRoots = (): readonly string[] => roots;

/**
 * Adds folders no log line names (the server's data folder), beside the home and the temp
 * folder; answers a function that takes them out again (a host that stops, a test).
 */
export function addLogRoots(dirs: readonly string[]): () => void {
  const mine = [...new Set(dirs.flatMap(bothForms))].filter((d) => !baseRoots.includes(d));
  for (const d of mine) added.set(d, (added.get(d) ?? 0) + 1);
  if (mine.length > 0) recompile();
  let done = false;
  return () => {
    if (done) return;
    done = true;
    for (const d of mine) {
      const n = (added.get(d) ?? 1) - 1;
      if (n <= 0) added.delete(d);
      else added.set(d, n);
    }
    if (mine.length > 0) recompile();
  };
}

/** `text` scrubbed and cut to `max` UTF-8 bytes (an ellipsis marks a cut). */
export function scrubLogText(text: string, max = LOG_MESSAGE_BYTES): string {
  // Control characters (C0, DEL, C1, line and paragraph separators, bidi controls) become a space.
  // At most `max` UTF-16 units go through the scrub (a UTF-8 byte is at least one of them).
  const truncated = text.length > max * 2;
  const flat = stripPluginPaths((truncated ? text.slice(0, max * 2) : text).replace(CONTROL, " "), stripLogRoots);
  const size = Buffer.byteLength(flat);
  if (!truncated && size <= max) return flat;
  if (size <= max - 3) return `${flat}…`;
  // Cut by code point, never inside a surrogate pair, in one pass.
  let bytes = 0;
  let cut = "";
  for (const ch of flat) {
    const n = Buffer.byteLength(ch);
    if (bytes + n > max - 3) break;
    bytes += n;
    cut += ch;
  }
  return `${cut}…`;
}

/** A fixed window: `take(cost)` until `limit` is spent within `windowMs`; refusals are counted. */
class Window {
  #start = 0;
  #used = 0;
  dropped = 0;
  readonly limit: number;
  readonly windowMs: number;
  constructor(limit: number, windowMs: number) {
    this.limit = limit;
    this.windowMs = windowMs;
  }
  /** Whether `cost` fits now; on a new window, how many were dropped in the last ones. */
  take(now: number, cost: number): { ok: boolean; reportDropped: number } {
    let reportDropped = 0;
    if (now - this.#start >= this.windowMs) {
      this.#start = now;
      this.#used = 0;
      reportDropped = this.dropped;
      this.dropped = 0;
    }
    if (this.#used + cost > this.limit) {
      this.dropped++;
      return { ok: false, reportDropped };
    }
    this.#used += cost;
    return { ok: true, reportDropped };
  }
}

export interface PluginLogDeps {
  readonly write: ServerLog;
  readonly clock?: () => number;
  /** Whether `id` is a bundled plugin (named in the clear). */
  readonly bundled?: (id: string) => boolean;
  /** A message or line of `plugin` dropped by its limit (`plugin.stats`, Task 15). */
  readonly dropped?: (plugin: string, what: "log" | "stderr") => void;
}

/** The plugin id (no version) of `<id>@<version>`. */
const idOf = (plugin: string): string => (plugin.lastIndexOf("@") > 0 ? plugin.slice(0, plugin.lastIndexOf("@")) : plugin);

export function makePluginLog(d: PluginLogDeps) {
  const clock = d.clock ?? Date.now;
  // A key of this run only: the server log is this process's, and the journal's keyed hash
  // (which never reaches TypeScript) is for the journal. It is not fin-node's hash (Task 15
  // looked): that hash exists only while the journal records, and the log needs a name when
  // it does not.
  const key = randomBytes(32);
  const name = (plugin: string): string => {
    const id = idOf(plugin);
    return d.bundled?.(id) === true ? id : `plugin#${createHmac("sha256", key).update(id).digest("hex").slice(0, 16)}`;
  };
  const windows = new Map<string, Window>();
  const windowOf = (source: string, make: () => Window): Window => {
    let w = windows.get(source);
    if (w === undefined) {
      if (windows.size >= MAX_SOURCES) windows.delete(windows.keys().next().value as string);
      w = make();
      windows.set(source, w);
    }
    return w;
  };
  const level = (l: string): ServerLogLevel => (l === "warn" ? "warning" : l === "error" ? "error" : l === "info" ? "info" : "debug");
  return {
    /** The display name of `plugin` in the server log. */
    name,
    /** A `log` call of the process `source` (its warm key, or `job:<id>`); whether it was written. */
    call(source: string, plugin: string, lvl: string, msg: string): boolean {
      const w = windowOf(`log:${source}`, () => new Window(LOG_PER_SECOND, 1000));
      const { ok, reportDropped } = w.take(clock(), 1);
      if (reportDropped > 0) d.write("warning", `[${name(plugin)}] ${reportDropped} log messages dropped (over ${LOG_PER_SECOND} a second)`);
      if (ok) d.write(level(lvl), `[${name(plugin)}] ${scrubLogText(msg)}`);
      else d.dropped?.(plugin, "log");
      return ok;
    },
    /** A stderr line of the process `source`. */
    stderr(source: string, plugin: string, line: string): boolean {
      // The window first, by the line's length as capped, so a flood is never scrubbed.
      const w = windowOf(`stderr:${source}`, () => new Window(STDERR_BYTES_PER_MINUTE, 60_000));
      const { ok, reportDropped } = w.take(clock(), Math.min(Buffer.byteLength(line), LOG_MESSAGE_BYTES));
      const text = ok ? scrubLogText(line) : "";
      if (reportDropped > 0) d.write("warning", `[${name(plugin)} stderr] ${reportDropped} lines dropped (over ${STDERR_BYTES_PER_MINUTE} bytes a minute)`);
      if (ok) d.write("debug", `[${name(plugin)} stderr] ${text}`);
      else d.dropped?.(plugin, "stderr");
      return ok;
    },
  };
}

export type PluginLog = ReturnType<typeof makePluginLog>;
