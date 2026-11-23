// Graphic asset bytes for the browser (6F plan Decision 17, review focus 4): `media.url {projectId,
// asset, branch?}` mints a capability URL for the original of an asset of kind `image`, `svg`,
// `lottieTemplate`, `lut` or `matte`, at most `MAX_ASSET_URL_BYTES`. The chain has checked
// `project.read` and, the rule resolving `projectId`, reach: a project out of the caller's reach
// is the chain's `PROJECT_NOT_FOUND`, as one that does not exist. Reach is checked here again
// (a direct caller), and within it an asset that is not there and one of any other kind (a video
// or audio original, a font) are one `NOT_FOUND`, byte for byte: video and audio reach the
// browser as proxies only, fonts through Task 5's own URLs.
//
// The bytes are staged as `media.thumbs` stages its inputs, checked against the model first. The
// stage folder is made first; then the stored path (relative to the project folder, or absolute)
// is `stat`ed, links followed as fin-probe follows them, and anything but a regular file is
// refused without being opened (opening a serial device or a FIFO has effects of its own). It is
// then opened once, without blocking, and the handle's own stat (the authoritative one) must say
// a regular, non-empty file. Its fingerprint is checked in place as fin-probe checks it
// (`fingerprintMatches`, by the stored value's tag: `fp1:` or `fp2:`, BLAKE3 of the size, for
// `fp1` the mtime, and the bytes, sampled past 192 KiB; `blake3:`, the whole file, read only up
// to the cap, so a file over it answers `ASSET_CHANGED`) and must match the model's before a
// byte is copied, so a path that is not the model's file costs one sampled read (a whole one of
// at most the cap for `blake3:`) and answers as fast whatever it names. The model's own file past the cap is `ASSET_TOO_LARGE
// {asset, max}`. Else its bytes are copied through that handle into a private `.tmp` file under
// `<server-data>/media/asset-urls/`, the handle's size, mtime, ctime, inode and device must be
// unchanged after the copy, and the copy is fingerprinted again with the handle's size and
// mtime: what is served is exactly what was checked, whatever the original does later.
//
// Every refusal before the fingerprint matches is one `ASSET_CHANGED {asset}`: missing, not a
// regular file, empty, unreadable, another fingerprint, or a stage that cannot be set up. The
// reason goes to the server log only (the path JSON-escaped), so a caller who can commit
// `asset.add {path}` with any path learns nothing of a file it does not have from the answer.
// Containment is content, as for every original: a crafted path reaches only a file whose
// fingerprint it knows. Nothing is parsed here (an SVG included: spec §11.2).
//
// A staged file is named by its SHA-256 (the URL's file and its `ETag`), shared by every URL of
// the same bytes, and kept while a live token names it. A URL for a path and fingerprint whose
// copy is live, and whose `stat` (size, mtime, ctime, inode, device) is the one staged, mints on
// that copy without opening the original again; concurrent requests for one path and
// fingerprint share one copy.
//
// Copies run outside the lock, at most `MAX_COPIES` at once (the others wait their turn), each
// within `COPY_DEADLINE_MS` of its request (`SERVER_TIMEOUT`, retryable). A filesystem call
// cannot be cancelled: a copy past its deadline still holds one of libuv's threads (4 by default,
// shared with every `fs`, crypto, zlib and DNS call of the server) until its call returns. So it
// keeps its slot until then, and its path (and its file, by device and inode, once opened) is
// answered `SERVER_TIMEOUT` at once, without a call, while it hangs; with every slot held by a
// hung copy, any other copy is refused the same way, and an abandoned copy that comes back stops
// at its next step. So asset URLs hold at most `MAX_COPIES` (2) of those threads, never the
// pool: that bounds this route only (other callers, such as the SVG check's staging and the
// thumbnails' `realpath`, have no such cap; a process-wide one is a follow-up). A handle opened
// after the deadline is closed as the copy stops. Only the sweep (staged files no live token
// names, and `.tmp` files no copy in flight owns), the rename and the mint run under the lock, so
// a sweep never removes a file being minted. The start sweeps too.
import { createHash, randomUUID } from "node:crypto";
import { type BigIntStats, constants } from "node:fs";
import { mkdir, open, readdir, rename, rm, stat, type FileHandle } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { blake3Hex } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { Principal } from "../principal.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { type AssetUrlService, type CapTokens, reaches } from "./cap-tokens.ts";

/** The asset kinds whose originals the browser may read (Decision 17). */
export const GRAPHIC_ASSET_KINDS: ReadonlySet<string> = new Set(["image", "svg", "lottieTemplate", "lut", "matte"]);
/** The largest original served. */
export const MAX_ASSET_URL_BYTES = 64 * 1024 * 1024;
/** How long a URL's copy (its wait for a slot included) may take before it is `SERVER_TIMEOUT`. */
export const COPY_DEADLINE_MS = 30_000;
/** Copies at once, hung ones included: below libuv's default pool of 4. */
export const MAX_COPIES = 2;
/** A staged file's name: the SHA-256 of its bytes, in lower-case hex. */
const STAGED = /^[0-9a-f]{64}$/;
/** fin-probe's fast fingerprint: files under this are hashed whole, else 64 KiB at three places. */
const WHOLE_FILE_LIMIT = 192 * 1024;
const SAMPLE = 64 * 1024;
const CHUNK = 1024 * 1024;
/** Opening the original: links followed (as fin-probe), never blocking on a FIFO. */
const ORIGINAL = constants.O_RDONLY | (constants.O_NONBLOCK ?? 0) | (constants.O_NOCTTY ?? 0);

export interface AssetUrlRequest {
  readonly projectId: string;
  readonly asset: string;
  readonly branch?: string | undefined;
}

export interface AssetUrlsDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "snapshot" | "resolveBranch" | "dirOf">;
  readonly tokens: CapTokens;
  /** Where staged bytes live (`<server-data>/media/asset-urls`, made 0700). */
  readonly stageDir: string;
  /** Tests lower the cap (`MAX_ASSET_URL_BYTES`). */
  readonly maxBytes?: number;
  /** Tests lower the deadline (`COPY_DEADLINE_MS`). */
  readonly copyDeadlineMs?: number;
  /** Tests change the copies at once (`MAX_COPIES`). */
  readonly maxCopies?: number;
  /** Where a refusal's reason goes (the answer never says it). */
  readonly log?: (message: string) => void;
  /** Stats an original by its path (default `fs.stat`, links followed). */
  readonly statOriginal?: (path: string) => Promise<BigIntStats>;
  /** Opens an original (default `fs.open`). */
  readonly openOriginal?: (path: string, flags: number) => Promise<FileHandle>;
  /** Creates a staged copy, exclusively (default `fs.open(path, "wx+", 0o600)`). */
  readonly openStage?: (path: string) => Promise<FileHandle>;
}

export interface AssetUrls extends AssetUrlService {
  /** The path of the staged file `name` (a token's file), or `undefined` for any other name. */
  readonly file: (name: string) => string | undefined;
  /** Removes the staged files no live token names. */
  readonly sweep: () => Promise<void>;
}

interface AssetJson {
  readonly kind?: unknown;
  readonly path?: unknown;
  readonly fingerprint?: unknown;
}

type Minted = { readonly url: string; readonly expiresAt: number };

/** The one answer to an asset out of reach, not there, or of a kind never served. */
const notFound = (): FinError => finError("NOT_FOUND", "no such graphic asset", {}, "ask for an image, SVG, Lottie template, LUT or matte asset of the project");
/** The one answer to every file that is not the one the model fingerprinted. */
const changed = (asset: string): FinError =>
  finError("ASSET_CHANGED", `asset ${asset}'s file is missing or changed since it was added`, { asset }, "relink the asset to its file, or add the file again as a new asset");
const tooLarge = (asset: string, max: number): FinError => finError("ASSET_TOO_LARGE", `asset ${asset}'s file is larger than the browser is given`, { asset, max }, "use a smaller file for this asset");
const timedOut = (asset: string, waitedMs: number): FinError => finError("SERVER_TIMEOUT", `asset ${asset}'s file could not be read in time`, { asset, waitedMs }, "try again in a moment");
/** `e`'s `code` (anything may be thrown, `undefined` and `null` included). */
const codeOf = (e: unknown): string => String((e as { code?: unknown } | null | undefined)?.code ?? "unknown");
const ioError = (asset: string, e: unknown): FinError => finError("IO_ERROR", `asset ${asset}'s file could not be staged`, { asset, cause: codeOf(e) });

/** A refusal of the original, for the log: answered as `changed`. */
class Refused {
  readonly reason: string;
  constructor(reason: string) {
    this.reason = reason;
  }
}
/** `p`, a call on the original (or, before the check, on the stage: `what`): any failure is a refusal. */
const refusing = <A>(p: Promise<A>, what = ""): Promise<A> =>
  p.catch((e: unknown) => {
    if (e instanceof Refused) throw e;
    const code = codeOf(e);
    if (what === "" && (code === "ENOENT" || code === "ENOTDIR")) throw new Refused("missing");
    throw new Refused(`${what}unreadable (${code})`);
  });

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** The tags of fin-probe's sampled fingerprints. */
export type SampledTag = "fp1" | "fp2";
/** A stored fingerprint: a known tag and 64 lower-case hex digits. */
const STORED = /^(fp1|fp2|blake3):[0-9a-f]{64}$/;

/**
 * fin-probe's sampled fingerprint (`crates/fin-probe/src/fingerprint.rs`) of `size` bytes read
 * through `fh`: `<tag>:` + BLAKE3 of the size (little-endian `u64`), for `fp1` then the mtime
 * (little-endian `i64`; `fp2` has none), then the whole file under 192 KiB, else 64 KiB at its
 * start, its middle and its end. A file shorter than `size` is refused (`shrank`).
 */
export async function sampledFingerprintOf(fh: FileHandle, size: bigint, mtimeNs: bigint, tag: SampledTag): Promise<string> {
  const head = Buffer.alloc(tag === "fp1" ? 16 : 8);
  head.writeBigUInt64LE(size, 0);
  if (tag === "fp1") head.writeBigInt64LE(mtimeNs, 8);
  // Offsets in `bigint`, as fin-probe's `u64` (a `number` is exact only to 2^53).
  const whole = BigInt(WHOLE_FILE_LIMIT);
  const sample = BigInt(SAMPLE);
  const spans: Array<[bigint, number]> = size < whole ? [[0n, Number(size)]] : [0n, size / 2n - sample / 2n, size - sample].map((at) => [at, SAMPLE]);
  const parts: Buffer[] = [head];
  for (const [at, len] of spans) {
    // A read may return fewer bytes than asked: filled until the span is, or the file ends.
    const b = Buffer.alloc(len);
    for (let got = 0; got < len; ) {
      const { bytesRead } = await fh.read(b, got, len - got, at + BigInt(got));
      if (bytesRead === 0) throw new Refused("shrank");
      got += bytesRead;
    }
    parts.push(b);
  }
  return `${tag}:${blake3Hex(Buffer.concat(parts))}`;
}

/** `blake3:` + the BLAKE3 of the `size` bytes `fh` holds (read whole: callers bound `size`). */
export async function contentHashOf(fh: FileHandle, size: bigint): Promise<string> {
  const all = Buffer.alloc(Number(size));
  for (let at = 0; at < all.length; ) {
    const { bytesRead } = await fh.read(all, at, all.length - at, at);
    if (bytesRead === 0) throw new Refused("shrank");
    at += bytesRead;
  }
  return `blake3:${blake3Hex(all)}`;
}

/**
 * fin-probe's `fingerprint_matches`: whether the `size` bytes `fh` holds are the content
 * `expected` names, checked with the algorithm its tag names (`fp2`, `fp1` with `mtimeNs`, or
 * the whole file's BLAKE3 for `blake3:`). Another tag or a malformed value never matches and
 * reads nothing. The whole file is read into memory, so a `blake3:` value over `maxWholeBytes`
 * (default `MAX_ASSET_URL_BYTES`) is not read and does not match.
 */
export async function fingerprintMatches(expected: string, fh: FileHandle, size: bigint, mtimeNs: bigint, opts: { readonly maxWholeBytes?: number } = {}): Promise<boolean> {
  const m = STORED.exec(expected);
  if (m === null) return false;
  const tag = m[1]!;
  if (tag === "blake3") return size <= BigInt(opts.maxWholeBytes ?? MAX_ASSET_URL_BYTES) && (await contentHashOf(fh, size)) === expected;
  return (await sampledFingerprintOf(fh, size, mtimeNs, tag as SampledTag)) === expected;
}

type Ident = { size: bigint; mtimeNs: bigint; ctimeNs: bigint; ino: bigint; dev: bigint };
const sameFile = (a: Ident, b: Ident): boolean => a.size === b.size && a.mtimeNs === b.mtimeNs && a.ctimeNs === b.ctimeNs && a.ino === b.ino && a.dev === b.dev;
const idOf = (s: Ident): string => `${s.dev}:${s.ino}`;
const exists = (path: string): Promise<boolean> => stat(path).then(() => true, () => false);

/** A refusal, built for each request on a copy with its own asset id (never another's). */
type Failure = { readonly fail: (asset: string) => FinError };
/** A copy's outcome: staged under `name` (`tmp` to rename), a live copy reused, or refused. */
type Copied = { readonly tmp: string; readonly name: string; readonly ident: Ident } | { readonly reused: string } | Failure;
const failed = (f: (asset: string) => FinError): Failure => ({ fail: f });

/** One copy for one path and fingerprint, and the requests waiting on it. */
interface Job {
  readonly on: Array<{ readonly principal: Principal; readonly asset: string; readonly done: (r: Minted | FinError) => void }>;
}

/** The copy's call returned after its job was abandoned: it stops here. */
class Abandoned {}

export function makeAssetUrls(deps: AssetUrlsDeps): AssetUrls {
  const max = deps.maxBytes ?? MAX_ASSET_URL_BYTES;
  const deadline = deps.copyDeadlineMs ?? COPY_DEADLINE_MS;
  const slots = Math.max(1, deps.maxCopies ?? MAX_COPIES);
  const statOriginal = deps.statOriginal ?? ((p: string) => stat(p, { bigint: true }));
  const openOriginal = deps.openOriginal ?? open;
  const openStage = deps.openStage ?? ((p: string) => open(p, "wx+", 0o600));
  const log = deps.log ?? (() => undefined);
  /** The reason of a refusal, for the server log (a log that throws changes no answer). */
  const refusedLog = (asset: string, path: string, why: string) => {
    try {
      log(`media.url: asset ${JSON.stringify(asset)} at ${JSON.stringify(path)} refused: ${why}`);
    } catch {
      // The answer does not depend on the log.
    }
  };
  let chain: Promise<unknown> = Promise.resolve();
  /** Runs `f` after every earlier sweep and mint (never a copy). */
  const serial = <A>(f: () => Promise<A>): Promise<A> => {
    const run = chain.then(f);
    chain = run.catch(() => undefined);
    return run;
  };
  /** The `.tmp` names of the copies in flight: the sweep leaves them. */
  const inFlight = new Set<string>();
  /** The live copy of a path at a fingerprint (`<path>\0<fingerprint>`): its name and its stat then. */
  const reuse = new Map<string, { readonly name: string; readonly ident: Ident }>();
  /** The copies running, by key. */
  const jobs = new Map<string, Job>();
  /** Slots taken (hung copies included), and the copies waiting for one. */
  let taken = 0;
  const waiting: Array<{ readonly go: () => void; cancelled: boolean }> = [];
  /** Copies past their deadline whose call has not returned: by path, and by file once opened. */
  const hungPaths = new Map<string, number>();
  const hungFiles = new Map<string, number>();
  let hung = 0;
  const bump = (m: Map<string, number>, k: string, by: number) => {
    const n = (m.get(k) ?? 0) + by;
    if (n <= 0) m.delete(k);
    else m.set(k, n);
  };
  const release = () => {
    taken--;
    for (let w = waiting.shift(); w !== undefined; w = waiting.shift()) {
      if (w.cancelled) continue;
      taken++;
      return w.go();
    }
  };

  const sweepNow = async (): Promise<void> => {
    const live = deps.tokens.liveFiles("asset");
    for (const [k, r] of reuse) if (!live.has(r.name)) reuse.delete(k);
    const names = await readdir(deps.stageDir).catch(() => [] as string[]);
    await Promise.all(names.filter((n) => !live.has(n) && !inFlight.has(n)).map((n) => rm(join(deps.stageDir, n), { force: true, recursive: true }).catch(() => undefined)));
  };

  /** A token on the staged `name` (under the lock). The file is the staged name: no path, no name the project chose. */
  const mint = (principal: Principal, fingerprint: string, name: string): Minted => {
    const { token, expiresAt } = deps.tokens.mintFor(principal, { kind: "asset", fingerprint, file: name });
    return { url: `/media/cap/${token}/${name}`, expiresAt };
  };

  /**
   * Stages the original at `path`, checked against `fingerprint`, in `tmp`; or answers the live
   * copy `key` names when the path's stat is the one staged. `onFile` vets the file opened;
   * `over` says the job was abandoned (checked after every call: the copy then stops); `waited`
   * is the time since the request.
   */
  const copy = async (
    asset: string,
    path: string,
    fingerprint: string,
    key: string,
    tmp: string,
    onFile: (id: string) => boolean,
    over: () => boolean,
    waited: () => number,
  ): Promise<Copied> => {
    let fh: FileHandle | undefined;
    let keep = false;
    let checked = false;
    const step = async <A>(p: Promise<A>): Promise<A> => {
      const v = await p;
      if (over()) throw new Abandoned();
      return v;
    };
    try {
      await step(refusing(mkdir(deps.stageDir, { recursive: true, mode: 0o700 }), "stage "));
      const named = await step(refusing(statOriginal(path)));
      if (!named.isFile()) throw new Refused("notAFile");
      const live = reuse.get(key);
      if (live !== undefined && sameFile(live.ident, named) && deps.tokens.liveFiles("asset").has(live.name)) {
        if (await step(exists(join(deps.stageDir, live.name)))) return { reused: live.name };
        // Its staged file is gone (removed by hand): copied again.
        reuse.delete(key);
      }
      // Held before the check, so a handle opened past the deadline is closed below.
      fh = await refusing(openOriginal(path, ORIGINAL));
      if (over()) throw new Abandoned();
      const src = fh;
      const before = await step(refusing(src.stat({ bigint: true })));
      if (!before.isFile()) throw new Refused("notAFile");
      if (!onFile(idOf(before))) {
        const ms = waited();
        return failed((a) => timedOut(a, ms));
      }
      // An empty file's fingerprint is its size (and mtime) alone: nothing a crafted path could not know.
      if (before.size === 0n) throw new Refused("empty");
      // The model's file, or not a byte copied (nor the time a copy takes spent).
      if (!(await step(refusing(fingerprintMatches(fingerprint, src, before.size, before.mtimeNs, { maxWholeBytes: max }))))) throw new Refused("fingerprint");
      checked = true;
      if (before.size > BigInt(max)) return failed((a) => tooLarge(a, max));
      const out = await openStage(tmp);
      const hash = createHash("sha256");
      try {
        // Checked once held, so a stage opened past the deadline is closed below.
        if (over()) throw new Abandoned();
        const size = Number(before.size);
        const buf = Buffer.alloc(Math.min(CHUNK, size + 1));
        let at = 0;
        for (;;) {
          const { bytesRead } = await step(refusing(src.read(buf, 0, buf.length, at)));
          if (bytesRead === 0) break;
          at += bytesRead;
          // A file that grew while it was copied is not the one checked.
          if (at > size) throw new Refused("grew");
          const chunk = buf.subarray(0, bytesRead);
          hash.update(chunk);
          await step(out.write(chunk, 0, bytesRead, at - bytesRead));
        }
        if (at !== size) throw new Refused("shrank");
        if (!sameFile(before, await step(refusing(src.stat({ bigint: true }))))) throw new Refused("changedWhileCopied");
        // The fingerprint of exactly the bytes that will be served.
        if (!(await step(fingerprintMatches(fingerprint, out, before.size, before.mtimeNs, { maxWholeBytes: max })))) throw new Refused("fingerprint");
      } finally {
        await out.close();
      }
      keep = true;
      return { tmp, name: hash.digest("hex"), ident: before };
    } catch (e) {
      // Abandoned, or a call failing past the deadline: nobody waits for an answer (the job was
      // answered at its deadline), and no reason is logged.
      if (e instanceof Abandoned || over()) return failed((a) => timedOut(a, deadline));
      // Past the check a failure of the stage is the server's own.
      if (!(e instanceof Refused) && checked) return failed((a) => ioError(a, e));
      refusedLog(asset, path, e instanceof Refused ? e.reason : `unreadable (${codeOf(e)})`);
      return failed(changed);
    } finally {
      await fh?.close().catch(() => undefined);
      if (!keep) await rm(tmp, { force: true }).catch(() => undefined);
    }
  };

  /** Runs the copy of `job` (in a slot, within the deadline), then mints for every request on it. */
  const run = (job: Job, path: string, fingerprint: string, key: string): void => {
    const asset = job.on[0]!.asset;
    let over = false;
    let started = false;
    let closed = false;
    let holding = false;
    let file: string | undefined;
    const since = Date.now();
    const tmpName = `.${randomUUID()}.tmp`;
    const tmp = join(deps.stageDir, tmpName);
    const free = () => {
      if (!holding) return;
      holding = false;
      release();
    };
    /** The answer of every request on the job (none joins after), delivered by the call it returns. */
    const close = (r: (p: Principal, asset: string) => Minted | FinError): (() => void) => {
      if (closed) return () => undefined;
      // Built first: a mint that throws leaves the job open for the refusal that follows.
      const out = job.on.map((j) => r(j.principal, j.asset));
      closed = true;
      jobs.delete(key);
      return () => job.on.forEach((j, i) => j.done(out[i]!));
    };
    const refuse = (f: (asset: string) => FinError) => close((_, a) => f(a))();
    let unhung = false;
    /** A hung copy's call returned: its path and file are free again (once). */
    const unhang = () => {
      if (unhung) return;
      unhung = true;
      hung--;
      bump(hungPaths, path, -1);
      if (file !== undefined) bump(hungFiles, file, -1);
    };
    const settled = async (r: Copied) => {
      free();
      if (over) {
        // What it staged is dropped.
        unhang();
        if ("tmp" in r) await rm(r.tmp, { force: true }).catch(() => undefined);
        return;
      }
      clearTimeout(timer);
      if ("fail" in r) {
        inFlight.delete(tmpName);
        return refuse(r.fail);
      }
      await serial(async () => {
        try {
          const name = "reused" in r ? r.reused : r.name;
          const final = join(deps.stageDir, name);
          if ("tmp" in r) {
            // The same bytes staged before: that file serves (it may be open for a stream).
            if (await exists(final)) await rm(r.tmp, { force: true });
            else await rename(r.tmp, final);
            reuse.set(key, { name, ident: r.ident });
          } else if (!(await exists(final))) {
            // Gone since the copy looked (removed by hand): the next request copies it again.
            reuse.delete(key);
            return refuse((a) => ioError(a, { code: "ENOENT" }));
          }
          // Minted first (a name a live token holds is never swept), answered once swept.
          const deliver = close((p) => mint(p, fingerprint, name));
          await sweepNow().finally(deliver);
        } catch (e) {
          await rm(tmp, { force: true }).catch(() => undefined);
          refuse((a) => ioError(a, e));
        } finally {
          inFlight.delete(tmpName);
        }
      });
    };
    const start = () => {
      holding = true;
      if (over) return free();
      started = true;
      inFlight.add(tmpName);
      // Called within the deadline only (the copy stops at the call past it, before its file is
      // known): the file learnt here is the one the deadline registers as hung.
      const onFile = (id: string) => {
        if (hungFiles.has(id)) return false;
        file = id;
        return true;
      };
      void copy(asset, path, fingerprint, key, tmp, onFile, () => over, () => Date.now() - since)
        .then(settled)
        .catch((e: unknown) => {
          // A copy or a settle that threw (a log that throws, a rejection with nothing): the slot
          // is freed and every request answered, never left waiting.
          free();
          clearTimeout(timer);
          if (over) unhang();
          inFlight.delete(tmpName);
          void rm(tmp, { force: true }).catch(() => undefined);
          refuse((a) => ioError(a, e));
        });
    };
    const ticket = { go: start, cancelled: false };
    const timer = setTimeout(() => {
      over = true;
      ticket.cancelled = true;
      if (started && holding) {
        // The copy's call may never return (a stalled mount): it keeps its slot, and its path and
        // file are refused at once until it does. Its `.tmp` goes now.
        hung++;
        bump(hungPaths, path, 1);
        if (file !== undefined) bump(hungFiles, file, 1);
        inFlight.delete(tmpName);
        refusedLog(asset, path, `not read within ${deadline} ms`);
        const deliver = close((_, a) => timedOut(a, deadline));
        return void rm(tmp, { force: true }).catch(() => undefined).finally(deliver);
      }
      refuse((a) => timedOut(a, deadline));
    }, deadline);
    timer.unref?.();
    if (taken < slots) {
      taken++;
      start();
    } else if (hung >= taken) {
      // Every slot is held by a hung copy: refused at once, no call made.
      clearTimeout(timer);
      refuse((a) => timedOut(a, 0));
    } else {
      waiting.push(ticket);
    }
  };

  /** The URL of `path`'s bytes at `fingerprint`, for `principal`. */
  const stageAndMint = (principal: Principal, asset: string, path: string, fingerprint: string): Promise<Minted | FinError> =>
    new Promise((done) => {
      // A path whose copy hangs is not touched again until that call returns.
      if (hungPaths.has(path)) return done(timedOut(asset, 0));
      const key = `${path}\0${fingerprint}`;
      const running = jobs.get(key);
      if (running !== undefined) return void running.on.push({ principal, asset, done });
      const job: Job = { on: [{ principal, asset, done }] };
      jobs.set(key, job);
      run(job, path, fingerprint, key);
    });

  const url = (principal: Principal, req: AssetUrlRequest): Effect.Effect<Minted, FinError> =>
    Effect.gen(function* () {
      if (!reaches(principal, [req.projectId])) return yield* Effect.fail(notFound());
      yield* deps.registry.ensure(req.projectId);
      const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch ?? "main");
      const snap = yield* deps.registry.snapshot(req.projectId, branch);
      const assets = isObj(snap.project) && isObj(snap.project.assets) ? snap.project.assets : {};
      const a = Object.hasOwn(assets, req.asset) ? (assets[req.asset] as AssetJson) : undefined;
      if (a === undefined || typeof a.kind !== "string" || !GRAPHIC_ASSET_KINDS.has(a.kind) || typeof a.path !== "string" || typeof a.fingerprint !== "string") return yield* Effect.fail(notFound());
      const dir = deps.registry.dirOf(req.projectId);
      const path = isAbsolute(a.path) || dir === undefined ? a.path : join(dir, a.path);
      const fingerprint = a.fingerprint;
      const minted = yield* Effect.promise(() => stageAndMint(principal, req.asset, path, fingerprint));
      if (!("url" in minted)) return yield* Effect.fail(minted);
      return minted;
    });

  return {
    url,
    file: (name) => (STAGED.test(name) ? join(deps.stageDir, name) : undefined),
    sweep: () => serial(sweepNow),
  };
}
