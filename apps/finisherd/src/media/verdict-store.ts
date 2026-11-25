// The verdict store of the media checks that run untrusted files in a cold, single-use worker
// (`media.svgCheck`, 6D Decision 13; `media.templateCheck`, 6D Decisions 17 and 27): a verdict by
// key, in memory (the `KEPT` most recently used) and in one file per key under `dir` (pruned to
// `keepFiles` files, least recently used first), so a re-add is instant and survives a restart.
// A file holds its key, so a hash collision or a file from another key is a miss. A key with no
// file is remembered as a miss until a verdict is stored under it. Also what a
// worker's crash means for a verdict, shared by both checks (`crashOf`).
import { createHash, randomUUID } from "node:crypto";
import { mkdir, readdir, readFile, rename, rm, stat, utimes, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { toFinError } from "../errors.ts";

/** Verdicts kept in memory (the rest are read from disk when asked). */
const KEPT = 4096;
/** Keys remembered as having no file (a template look asks four sized keys per template, mostly misses). */
const MISSES_KEPT = 65_536;
/** Verdicts stored between prunes of the directory. */
const PRUNE_EVERY = 256;

interface StoredVerdict<V> {
  readonly key: string;
  readonly verdict: V;
}

export interface VerdictStore<V> {
  /** The verdict kept for `key` (now the most recently used), or none. */
  lookup(key: string): Promise<V | undefined>;
  /** Keeps `v` for `key` in memory and on disk (a failed write is logged, the verdict still answers). */
  store(key: string, v: V): Promise<void>;
  /** Resolves when the prunes so far are done (tests). */
  settled(): Promise<void>;
}

export function makeVerdictStore<V>(dir: string, keepFiles: number, log: ((message: string) => void) | undefined, what: string): VerdictStore<V> {
  const kept = new Map<string, V>();
  /** Keys with no file, until a verdict is stored under them (only this process writes `dir`: the server lock). */
  const missing = new Set<string>();
  /** Stores so far: a lookup remembers its miss only if no store began since its read did. */
  let generation = 0;
  let stores = 0;
  let pruning: Promise<void> = Promise.resolve();
  const fileOf = (key: string) => join(dir, `${createHash("sha256").update(key).digest("hex")}.json`);
  const remember = (key: string, v: V) => {
    kept.delete(key);
    kept.set(key, v);
    if (kept.size > KEPT) kept.delete(kept.keys().next().value as string);
  };

  /** Keeps the `keepFiles` most recently used verdicts on disk. */
  async function prune(): Promise<void> {
    const names = (await readdir(dir).catch(() => [] as string[])).filter((n) => n.endsWith(".json"));
    if (names.length <= keepFiles) return;
    const aged = await Promise.all(names.map(async (n) => ({ n, t: await stat(join(dir, n)).then((s) => s.mtimeMs, () => 0) })));
    aged.sort((a, b) => a.t - b.t);
    for (const { n } of aged.slice(0, aged.length - keepFiles)) await rm(join(dir, n), { force: true });
  }

  return {
    async lookup(key) {
      const hit = kept.get(key);
      if (hit !== undefined) return hit;
      if (missing.has(key)) return undefined;
      const began = generation;
      try {
        const file = fileOf(key);
        const stored = JSON.parse(await readFile(file, "utf8")) as StoredVerdict<V>;
        if (stored.key !== key) return undefined;
        remember(key, stored.verdict);
        // Used now: the prune keeps the most recently used.
        const now = new Date();
        await utimes(file, now, now).catch(() => undefined);
        return stored.verdict;
      } catch (e) {
        if ((e as { code?: unknown }).code === "ENOENT" && generation === began) {
          if (missing.size >= MISSES_KEPT) missing.clear();
          missing.add(key);
        }
        return undefined;
      }
    },
    async store(key, v) {
      generation += 1;
      missing.delete(key);
      remember(key, v);
      try {
        await mkdir(dir, { recursive: true, mode: 0o700 });
        const to = fileOf(key);
        const tmp = `${to}.${randomUUID()}.tmp`;
        await writeFile(tmp, JSON.stringify({ key, verdict: v } satisfies StoredVerdict<V>), { mode: 0o600 });
        await rename(tmp, to);
        stores += 1;
        if (stores % PRUNE_EVERY === 1 || keepFiles < PRUNE_EVERY) pruning = pruning.then(prune, prune).catch(() => undefined);
      } catch (e) {
        log?.(`${what}: a verdict was not kept on disk: ${toFinError(e).message}`);
      }
    },
    settled: () => pruning,
  };
}

/** What a file can make the worker die of: an abort (Rust's, or a failed allocation) and a stack overflow. */
const CONTENT_SIGNALS = new Set(["abrt", "segv"]);
/**
 * The same on Windows, where an exit has no signal, only its NTSTATUS: `STATUS_STACK_BUFFER_OVERRUN`
 * (0xC0000409, a `__fastfail`: Rust's `abort`, its failed-allocation handler and `panic = abort`
 * end there), `STATUS_STACK_OVERFLOW` (0xC00000FD) and `STATUS_ACCESS_VIOLATION` (0xC0000005,
 * the Unix `segv`). A kill from outside ends with the code its killer chose (the job host's 137,
 * 1, `STATUS_CONTROL_C_EXIT`), never these.
 */
const CONTENT_NTSTATUS = new Set([0xc0000409, 0xc00000fd, 0xc0000005]);

/**
 * What a `WORKER_CRASHED` of a check means: `outside` (a kill from outside, a disk fault, an
 * abandoned process, a protocol break, or an end no file can cause: not the file's verdict),
 * `memory` (a content crash whose stderr says an allocation failed: the worker's address-space
 * limit) or `crashed` (what the file made the worker die of).
 */
export function crashOf(details: unknown): "outside" | "memory" | "crashed" {
  const d = (details ?? {}) as { stderrTail?: unknown; signal?: unknown; exitCode?: unknown; resourceFault?: unknown; abandoned?: unknown; killed?: unknown; protocol?: unknown };
  const outside = d.resourceFault === true || d.abandoned === true || d.killed !== undefined || d.protocol !== undefined;
  const content = CONTENT_SIGNALS.has(String(d.signal)) || (typeof d.exitCode === "number" && CONTENT_NTSTATUS.has(d.exitCode >>> 0));
  if (outside || !content) return "outside";
  return /memory allocation of \d+ bytes failed/.test(String(d.stderrTail ?? "")) ? "memory" : "crashed";
}
