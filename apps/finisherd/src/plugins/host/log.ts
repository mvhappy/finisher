// What a plugin process writes to the server log (sp8b plan Task 7; spec §11): its `log`
// calls and its stderr, never journaled. Both are scrubbed (paths become `<path>`, control
// characters a space) and named by the plugin's keyed id (a bundled plugin by its name), so
// the server log carries no third-party id in the clear. `log`: at most 4 KiB a message and
// 20 messages a second per process, the rest counted and reported once the window allows
// again; stderr: at most 64 KiB a minute per process, likewise counted. The host's folders
// (the home, the temp folder, server data: `addLogRoots`) go whole, spaces and all (#531), and
// so do the server's roots (the open projects' folders, the libraries and the linked folders:
// `addLogRootSource`, read again after each change it is told of, so a library mapped later is
// taken out from its next line on, #697). The same folders are the known roots of a hook payload's text (#545,
// `hostRoots`).
import { createHmac, randomBytes } from "node:crypto";
import { homedir, tmpdir } from "node:os";
import { rootStripper, stripPluginPaths } from "../scrub.ts";
import { diagnostics } from "../provenance.ts";
import { realPathNative } from "../../real-path.ts";

export const LOG_MESSAGE_BYTES = 4096;
export const LOG_PER_SECOND = 20;
export const STDERR_BYTES_PER_MINUTE = 64 * 1024;
/** Processes tracked at once; the oldest window is forgotten past it. */
const MAX_SOURCES = 1024;

export type ServerLogLevel = "debug" | "info" | "warning" | "error";
export type ServerLog = (level: ServerLogLevel, message: string) => void;

/**
 * Every control (`\p{Cc}`: C0, DEL, C1) and format character (`\p{Cf}`: the zero-width ones
 * U+200B, U+2060–2064, U+FEFF, the tag characters U+E0001–E007F), U+E0000, the line and
 * paragraph separators and the bidi controls (listed too, though `Cf` holds them). ZWNJ (U+200C)
 * and ZWJ (U+200D) stay: Persian and Indic words and joined emoji need them.
 */
export const CONTROL_CHARS = new RegExp("(?![\\u200c\\u200d])[\\p{Cc}\\p{Cf}\\u{E0000}-\\u{E007F}\\u2028\\u2029\\u200e\\u200f\\u202a-\\u202e\\u2066-\\u2069]", "gu");

/**
 * Folders resolved before, by folder: a folder is resolved once while it stays a root, so a hung
 * mount blocks at most its first use, never every scrub after a source's change (#761 review);
 * one that did not resolve is not kept and is resolved again at its next use. A folder that
 * leaves the list of a source still registered loses its entry (resolved anew if it comes back;
 * a removed source's folders age out of the bounded cache). Residual: a folder
 * replaced by a link while it stays a root keeps its old resolved form.
 */
const resolved = new Map<string, readonly string[]>();
const MAX_RESOLVED = 4096;

/**
 * A folder as given and as resolved (a link such as macOS's `/var` → `/private/var`), resolved
 * at its first use and kept while it is a root (`resolved`); one that does not resolve (not
 * mounted yet) is used as given and resolved again at its next use.
 */
export const bothForms = (dir: string): readonly string[] => {
  const kept = resolved.get(dir);
  if (kept !== undefined) return kept;
  let forms: readonly string[];
  try {
    forms = [dir, realPathNative(dir)];
  } catch {
    return [dir];
  }
  if (resolved.size >= MAX_RESOLVED) resolved.delete(resolved.keys().next().value as string);
  resolved.set(dir, forms);
  return forms;
};

const baseRoots = [...bothForms(homedir()), ...bothForms(tmpdir())];
/** Added roots, counted: a host that closes takes out only what no other host still adds. */
const added = new Map<string, number>();
/** A source of folders that change while the server runs (`addLogRootSource`): its last read, and whether it changed since. */
interface Source {
  readonly read: () => ReadonlyArray<string>;
  last: ReadonlyArray<string>;
  stale: boolean;
}
const sources = new Set<Source>();
/** The source being read by `refresh`: a signal its own read fires is no change to read again. */
let reading: Source | undefined;
/** Whether a source changed (or one came or went) since the last `refresh`. */
let dirty = false;
/** What the sources named at their last read (`\0`-joined). */
let sourceKey = "";
/** Those folders, as given and resolved. */
let sourced: readonly string[] = [];
let roots: readonly string[] = baseRoots;
let stripLogRoots = rootStripper(roots);
const recompile = (): void => {
  roots = [...new Set([...baseRoots, ...added.keys(), ...sourced])];
  stripLogRoots = rootStripper(roots);
};
/**
 * Reads again the sources told of a change since (only those: a scrub of many strings reads
 * none); recompiles only when the folders they name changed.
 */
const refresh = (): void => {
  if (!dirty) return;
  dirty = false;
  let changed = false;
  const before = new Set([...sources].flatMap((s) => s.last));
  for (const s of sources) {
    if (!s.stale) continue;
    s.stale = false;
    changed = true;
    reading = s;
    try {
      s.last = s.read();
    } catch {
      // Fails closed: a source that cannot be read (a store closed with the server) keeps the
      // folders it named last; they go when its host takes it out.
    } finally {
      reading = undefined;
    }
  }
  const dirs = [...sources].flatMap((s) => s.last);
  // Only the folders no source names any more lose their resolved forms; the others stay
  // resolved, and a new one is resolved below, once (`resolved`).
  const now = new Set(dirs);
  for (const d of before) if (!now.has(d)) resolved.delete(d);
  const key = dirs.join("\0");
  if (key === sourceKey && !changed) return;
  sourceKey = key;
  sourced = [...new Set(dirs.flatMap(bothForms))];
  recompile();
};

/**
 * The host's folders (the home, the temp folder, each as given and resolved, those added by
 * `addLogRoots` and those its sources named at their last change: `addLogRootSource`), the
 * known roots a plugin-bound hook payload's text loses (#545, #697). The same array until they
 * change, so a cache may compare it by identity.
 */
export const hostRoots = (): readonly string[] => {
  refresh();
  return roots;
};

/**
 * Adds a source of folders that change while the server runs (the open projects', the
 * libraries', the linked folders': `plugins/host/roots.ts`), read now and again only after
 * `subscribe`'s listener is called (a library mapped, a project opened: the next scrub or
 * `hostRoots` reads it); answers a function that takes it out again (a host that stops, a test).
 */
export function addLogRootSource(read: () => ReadonlyArray<string>, subscribe: (changed: () => void) => () => void): () => void {
  const mine: Source = { read, last: [], stale: true };
  sources.add(mine);
  dirty = true;
  const unsubscribe = subscribe(() => {
    // Fired by its own read in `refresh` (the probe ledger's expiry, seen as it is read): that
    // read is the change's, so it is not read again for it.
    if (reading === mine) return;
    mine.stale = true;
    dirty = true;
  });
  return () => {
    unsubscribe();
    if (sources.delete(mine)) dirty = true;
  };
}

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
  // Control and format characters (`CONTROL_CHARS`) become a space.
  // At most `max` UTF-16 units go through the scrub (a UTF-8 byte is at least one of them).
  const truncated = text.length > max * 2;
  refresh();
  const flat = stripPluginPaths((truncated ? text.slice(0, max * 2) : text).replace(CONTROL_CHARS, " "), stripLogRoots);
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
    return diagnostics.logsInClear(d, id) ? id : `plugin#${createHmac("sha256", key).update(id).digest("hex").slice(0, 16)}`;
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
