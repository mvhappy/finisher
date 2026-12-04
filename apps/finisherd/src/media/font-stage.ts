// Font asset files staged for the browser (6F Task 5, Decision 18): a face pinned from a font
// asset (`source: {type: "asset"}`) is never in the font cache; natively fin-node reads the
// asset's file itself (`crates/fin-node/src/fonts/provider.rs`), so `fonts.url` serves it the
// same way, staged as `media.url` stages a graphic asset (`asset-url.ts`).
//
// The asset's file (resolved as the native provider resolves it: as stored when absolute, else
// relative to the project folder) is opened once, links followed as natively, and without
// blocking (a FIFO never blocks); the handle's own stat says it is a regular file of at most
// `MAX_FONT_FILE_BYTES` (larger: `hashMismatch`, as natively). Its bytes are copied through that
// handle into a private `.tmp` file under `<server-data>/media/font-urls/` and hashed (SHA-256)
// on the way; only bytes that hash to the pin's SHA-256 are staged, named by it, and served
// (through a no-follow handle, `media/http.ts`). So what is served is exactly what was checked,
// whatever the asset's file does later: containment is content, as for every original.
//
// A file that cannot be opened, is not a regular file or cannot be read is `notFound`; other
// bytes are `hashMismatch` (the native reasons). The last hash of each file is kept by its
// identity (device, inode, size, mtime, ctime): an unchanged file is not read again (a mismatch
// is answered at once, a match mints on its staged copy while one lives), and concurrent calls
// on the same changed file share one copy. Opening the file, its stat and the copy run outside
// the lock and within `FONT_COPY_DEADLINE_MS` of the call (past it: `timeout`; a handle opened
// late is closed, the copy stops at its next chunk and its `.tmp` is removed); only the sweep,
// the rename and the mint run one at a time. The sweep runs at startup and before each rename
// (not when a token expires): it removes the staged files no live token names and no call is
// about to mint on, and the `.tmp` files no copy owns.
//
// The open with its stat, and the copy's reads, each run as one call under the shared limiter
// for originals (#218, `original-fs.ts`): each takes a place in the process's budget and has the
// copy's deadline; a call past it keeps its place until it returns and its mount is stuck
// meanwhile (every later font asset file under it is `timeout` at once, without a call).
//
// `fonts.url` reads only the file of the asset the face was pinned from: narrower than native,
// where any open project's font asset whose bytes hash to the pin serves.
import { createHash, randomUUID } from "node:crypto";
import { type BigIntStats, constants } from "node:fs";
import { type FileHandle, mkdir, open, readdir, rename, rm, stat } from "node:fs/promises";
import { join } from "node:path";
import type { Principal } from "../principal.ts";
import type { CapTokens } from "./cap-tokens.ts";
import { isBusy, ORIGINAL_FS, type OriginalFs } from "./original-fs.ts";

/** fin-fonts' `MAX_FILE_SIZE`: a larger font file is never read. */
export const MAX_FONT_FILE_BYTES = 64 * 1024 * 1024;
/** How long one copy of a font asset's file may take: within the preview client's 30 s call. */
export const FONT_COPY_DEADLINE_MS = 25_000;
/** A staged file's name: the SHA-256 of its bytes, in lower-case hex. */
const STAGED = /^[0-9a-f]{64}$/;
/** Opening an asset's file: links followed (as natively), never blocking on a FIFO. */
const ORIGINAL = constants.O_RDONLY | (constants.O_NONBLOCK ?? 0);
export const CHUNK = 1024 * 1024;

/** A file's identity: its hash is reused while this is unchanged. */
export const identOf = (st: { dev: bigint; ino: bigint; size: bigint; mtimeNs: bigint; ctimeNs: bigint }): string => `${st.dev}:${st.ino}:${st.size}:${st.mtimeNs}:${st.ctimeNs}`;

/** Why an asset's file cannot serve the pinned bytes (fin-node's `AssetProblem`). */
export type AssetReason = "notFound" | "hashMismatch";

export type StageOutcome =
  | { readonly url: string; readonly expiresAt: number }
  | { readonly refused: AssetReason }
  | { readonly failed: "timeout"; readonly waitedMs: number }
  | { readonly failed: "io"; readonly cause: string };

export interface FontStageDeps {
  readonly tokens: CapTokens;
  /** Where staged bytes live (`<server-data>/media/font-urls`, made 0700). */
  readonly stageDir: string;
  /** Tests lower the copy's deadline (`FONT_COPY_DEADLINE_MS`). */
  readonly copyDeadlineMs?: number;
  /** Opens an asset's file (default `fs.open`; tests stall or count opens). */
  readonly openOriginal?: (path: string, flags: number) => Promise<FileHandle>;
  /** The limiter for originals (tests: their own); default the process's, `ORIGINAL_FS`. */
  readonly originals?: OriginalFs;
  readonly log: (message: string) => void;
}

export interface FontStage {
  /** A URL on the bytes of the font asset file `path` when they hash to `sha256`, or why not. */
  readonly stageAndMint: (principal: Principal, path: string, sha256: string) => Promise<StageOutcome>;
  /** The path of the staged file `name` (a token's), or `undefined` for any other name. */
  readonly file: (name: string) => string | undefined;
  /** Removes the staged files no live token names. */
  readonly sweep: () => Promise<void>;
}

/** A copy's answer: the SHA-256 of the bytes read (staged when a call waits for it), or why not. */
type Copied = { readonly sha: string } | Exclude<StageOutcome, { url: string }>;

/**
 * `work`'s answer within `ms`, else `"late"`: whatever `work` answers after that goes to `drop`
 * (a late handle is closed there), and a late failure is ignored.
 */
const within = <A>(work: Promise<A>, ms: number, drop: (a: A) => void): Promise<A | "late"> =>
  new Promise((resolve, reject) => {
    let late = false;
    const timer = setTimeout(() => {
      late = true;
      resolve("late");
    }, Math.max(0, ms));
    timer.unref?.();
    work.then(
      (a) => {
        if (late) return drop(a);
        clearTimeout(timer);
        resolve(a);
      },
      (e: unknown) => {
        if (late) return;
        clearTimeout(timer);
        reject(e);
      },
    );
  });

const exists = (path: string): Promise<boolean> => stat(path).then(() => true, () => false);
const codeOf = (e: unknown): string => String((e as { code?: unknown }).code ?? "unknown");

export function makeFontStage(deps: FontStageDeps): FontStage {
  const deadline = deps.copyDeadlineMs ?? FONT_COPY_DEADLINE_MS;
  const openOriginal = deps.openOriginal ?? open;
  const originals = deps.originals ?? ORIGINAL_FS;
  /** A limiter's refusal (#218) as a timeout, with what it waited. */
  const timedOut = (e: unknown): Copied => {
    if (!isBusy(e)) throw e;
    const waited = (e as { details?: { waitedMs?: unknown } }).details?.waitedMs;
    return { failed: "timeout", waitedMs: typeof waited === "number" ? waited : deadline };
  };
  let chain: Promise<unknown> = Promise.resolve();
  /** Runs `f` after every earlier sweep, rename and mint (never a copy). */
  const serial = <A>(f: () => Promise<A>): Promise<A> => {
    const run = chain.then(f);
    chain = run.catch(() => undefined);
    return run;
  };
  /** The `.tmp` names of the copies in flight: the sweep leaves them. */
  const inFlight = new Set<string>();
  /** The staged names calls are waiting to mint on (how many calls): the sweep leaves them. */
  const held = new Map<string, number>();
  /** The last SHA-256 of each asset file, by its identity. */
  const known = new Map<string, { ident: string; sha: string }>();
  /** The copies in flight, by `<path>\0<identity>`: concurrent calls share one. */
  const copies = new Map<string, Promise<Copied>>();

  const sweepNow = async (): Promise<void> => {
    const live = deps.tokens.liveFiles("font");
    const names = await readdir(deps.stageDir).catch(() => [] as string[]);
    await Promise.all(names.filter((n) => !live.has(n) && !held.has(n) && !inFlight.has(n)).map((n) => rm(join(deps.stageDir, n), { force: true, recursive: true }).catch(() => undefined)));
  };

  const mint = (principal: Principal, sha256: string) => {
    const { token, expiresAt } = deps.tokens.mintFor(principal, { kind: "font", sha256, from: "stage" });
    return { url: `/media/cap/${token}/${sha256}`, expiresAt };
  };
  /** A token on the staged copy of `sha256`, if one is there (under the lock). */
  const mintStaged = (principal: Principal, sha256: string) => serial(async () => ((await exists(join(deps.stageDir, sha256))) ? mint(principal, sha256) : undefined));

  /** Copies `fh` (the file `path`, `before` its stat) into `.tmp`, hashing it; owns and closes `fh`. */
  const copy = async (path: string, fh: FileHandle, before: { size: bigint } & Parameters<typeof identOf>[0], tmpName: string, gone: { late: boolean }): Promise<Copied> => {
    const tmp = join(deps.stageDir, tmpName);
    let kept = false;
    try {
      await mkdir(deps.stageDir, { recursive: true, mode: 0o700 });
      const out = await open(tmp, "wx+", 0o600);
      const hash = createHash("sha256");
      try {
        const buf = Buffer.alloc(Math.min(CHUNK, Number(before.size) + 1));
        for (let at = 0; ; ) {
          // The deadline has answered: whatever this copy says is dropped, so it reads no further.
          if (gone.late) return { failed: "timeout", waitedMs: deadline };
          const read = await fh.read(buf, 0, buf.length, at).catch((e: unknown) => ({ error: codeOf(e) }));
          if ("error" in read) {
            deps.log(`fonts.url: the font asset file ${path} could not be read (${read.error}): notFound`);
            return { refused: "notFound" };
          }
          if (read.bytesRead === 0) break;
          at += read.bytesRead;
          // A file that grew past fin-fonts' limit while it was read: as natively, never these bytes.
          if (at > MAX_FONT_FILE_BYTES) return { refused: "hashMismatch" };
          hash.update(buf.subarray(0, read.bytesRead));
          await out.write(buf, 0, read.bytesRead, at - read.bytesRead);
        }
      } finally {
        await out.close();
      }
      const sha = hash.digest("hex");
      const after = await fh.stat({ bigint: true }).catch(() => undefined);
      // Remembered only when the file did not change while it was read (as natively).
      if (after !== undefined && identOf(after) === identOf(before)) known.set(path, { ident: identOf(before), sha });
      return await serial(async () => {
        // Staged under its SHA-256 only while a call waits for exactly these bytes.
        if (gone.late || !held.has(sha)) return { sha };
        await sweepNow();
        const final = join(deps.stageDir, sha);
        // The same bytes staged before: that file serves (it may be open for a stream).
        if (await exists(final)) await rm(tmp, { force: true });
        else await rename(tmp, final);
        kept = true;
        return { sha };
      });
    } catch (e) {
      deps.log(`fonts.url: the font asset file ${path} could not be staged (${codeOf(e)})`);
      return { failed: "io", cause: codeOf(e) };
    } finally {
      await fh.close().catch(() => undefined);
      if (!kept) await rm(tmp, { force: true }).catch(() => undefined);
      inFlight.delete(tmpName);
    }
  };

  /** The copy of `fh` (the file `path`, whose identity is `key`), shared with every call on the same file meanwhile. */
  const shared = (path: string, key: string, start: (tmpName: string, gone: { late: boolean }) => Promise<Copied>, close: () => void, ms: number): Promise<Copied> => {
    const running = copies.get(key);
    if (running !== undefined) {
      close();
      return running;
    }
    const tmpName = `.${randomUUID()}.tmp`;
    inFlight.add(tmpName);
    const gone = { late: false };
    let ran = false;
    // The reads under the limiter, its deadline the copy's own; the caller waits what is left of its deadline.
    const limited = originals
      .call(path, () => ((ran = true), start(tmpName, gone)), { deadlineMs: deadline })
      .catch(async (e: unknown): Promise<Copied> => {
        gone.late = true;
        // Refused before it ran (its mount stuck): the handle is the caller's to close.
        if (!ran) close();
        // The copy may never end (a stalled mount): its file goes now, whatever it answers later is dropped.
        inFlight.delete(tmpName);
        await rm(join(deps.stageDir, tmpName), { force: true }).catch(() => undefined);
        return timedOut(e);
      });
    const answer = within(limited, ms, () => undefined).then(async (first): Promise<Copied> => {
      if (first !== "late") return first;
      // The copy may never end (a stalled mount): its file goes now, and whatever it answers later is dropped.
      gone.late = true;
      inFlight.delete(tmpName);
      await rm(join(deps.stageDir, tmpName), { force: true }).catch(() => undefined);
      return { failed: "timeout", waitedMs: deadline };
    });
    copies.set(key, answer);
    void answer.finally(() => {
      if (copies.get(key) === answer) copies.delete(key);
    });
    return answer;
  };

  /** The asset's file `path`, opened, and its handle's stat: a regular file within the limit, or why not. */
  const openChecked = async (path: string): Promise<{ readonly fh: FileHandle; readonly st: BigIntStats } | { readonly refused: AssetReason }> => {
    const fh = await openOriginal(path, ORIGINAL).catch((e: unknown) => {
      deps.log(`fonts.url: the font asset file ${path} cannot be opened (${codeOf(e)}): notFound`);
      return undefined;
    });
    if (fh === undefined) return { refused: "notFound" };
    const st = await fh.stat({ bigint: true }).catch(() => undefined);
    if (st === undefined || !st.isFile()) {
      void fh.close().catch(() => undefined);
      deps.log(`fonts.url: the font asset file ${path} is not a regular file: notFound`);
      return { refused: "notFound" };
    }
    if (st.size > BigInt(MAX_FONT_FILE_BYTES)) {
      void fh.close().catch(() => undefined);
      deps.log(`fonts.url: the font asset file ${path} is larger than ${MAX_FONT_FILE_BYTES} bytes: hashMismatch`);
      return { refused: "hashMismatch" };
    }
    return { fh, st };
  };

  const stageAndMint = async (principal: Principal, path: string, sha256: string): Promise<StageOutcome> => {
    held.set(sha256, (held.get(sha256) ?? 0) + 1);
    const started = Date.now();
    try {
      // A stalled mount may never answer the open or the stat: they are timed with the copy.
      const opened = await originals
        .call(path, () => openChecked(path), { deadlineMs: deadline, discard: (o) => "fh" in o && o.fh.close().catch(() => undefined) })
        .catch((e: unknown) => timedOut(e) as Extract<Copied, { failed: "timeout" }>);
      if ("failed" in opened) {
        deps.log(`fonts.url: the font asset file ${path} did not open (${opened.waitedMs === 0 ? "its volume is stalled" : `within ${opened.waitedMs} ms`}): timeout`);
        return opened;
      }
      if ("refused" in opened) return opened;
      const { fh, st } = opened;
      const close = () => void fh.close().catch(() => undefined);
      const ident = identOf(st);
      const seen = known.get(path);
      if (seen?.ident === ident) {
        if (seen.sha !== sha256) {
          close();
          deps.log(`fonts.url: the font asset file ${path} hashes to ${seen.sha}, not ${sha256}: hashMismatch`);
          return { refused: "hashMismatch" };
        }
        const reused = await mintStaged(principal, sha256).catch((e: unknown) => {
          close();
          throw e;
        });
        if (reused !== undefined) {
          close();
          return reused;
        }
      }
      const got = await shared(path, `${path}\0${ident}`, (tmpName, gone) => copy(path, fh, st, tmpName, gone), close, deadline - (Date.now() - started));
      if (!("sha" in got)) return got;
      if (got.sha !== sha256) {
        deps.log(`fonts.url: the font asset file ${path} hashes to ${got.sha}, not ${sha256}: hashMismatch`);
        return { refused: "hashMismatch" };
      }
      return (await mintStaged(principal, sha256)) ?? { failed: "io", cause: "ENOENT" };
    } finally {
      const n = (held.get(sha256) ?? 1) - 1;
      if (n <= 0) held.delete(sha256);
      else held.set(sha256, n);
    }
  };

  return {
    stageAndMint,
    file: (name) => (STAGED.test(name) ? join(deps.stageDir, name) : undefined),
    sweep: () => serial(sweepNow),
  };
}
