// Typed host calls of host API 1.1 (plan 8B Decision 2: `call {id, method, params}` →
// `reply`): `project.snapshot` (paged, joined here), `project.view`, `net.fetch` (+ `net.read`
// pages until `eof`, Decision 11) and `log`; and files by named handle (plugin protocol 1.0,
// arch D46: `open`, `list`, `remove`, the job files `input`/`output`; `roots.ts`). A `Host`
// serves one job: its calls are refused once the job is cancelled or has ended, and `signal`
// fires on the host's `cancel`. An analyzer job's host side (8C Task 26, `analyzer-io.ts`):
// `media.pcm`, the capped whole-file read, the output written whole and progress.
import type {
  CommandRun,
  FileMode,
  HostMethod,
  HttpRequest,
  LogLevel,
  MediaPcm,
  MediaPcmReply,
  NetFetchReply,
  NetReadPage,
  PluginContext,
  PluginFile,
  Project,
  ProjectSnapshotPage,
  ProjectView,
  ProjectViewText,
  Progress,
  ProgressUnit,
} from "@finisher/core-types";
import { mediaPcmProblem, readWhole, writeOutput } from "./analyzer-io.ts";
import { protocolError } from "./errors.ts";
import type { InputFile, OutputFile } from "./files.ts";
import { type DirEntry, type HandleFile, JobFiles } from "./roots.ts";

/** Sends one call and resolves to its reply's `value` (rejects with a `PluginError`). */
export type CallFn = (method: HostMethod, params: unknown) => Promise<unknown>;

/** One progress report of the job: the generated `Progress` without `job` (the runtime adds the job's id and sends the line at once). */
export type ProgressReport = Omit<Progress, "job">;

/** Every `ProgressUnit`: a unit added to the generated type fails the typecheck here. */
const UNITS: ReadonlySet<string> = new Set(Object.keys({ bytes: true, items: true, frames: true, seconds: true } satisfies Record<ProgressUnit, true>));

/**
 * The largest page this SDK asks for: 756 KiB (774,144 bytes), mirroring
 * `fin_plugin_api::protocol::PAGE_BYTES` (not in the generated types). Its base64 is 1,032,192
 * characters, which leaves room for the reply's own JSON inside one 1 MiB envelope line. The
 * context's `pageBytes` (768,000 from finisherd) is what a page asks for; this is its ceiling.
 */
export const PAGE_BYTES = 756 * 1024;
/** The longest response body this SDK reads (`net.fetch`'s declared `length`): 64 MiB. */
export const MAX_BODY_BYTES = 64 << 20;

/** A response read to its end: the body joined from `net.read` pages. */
export interface HttpResponse {
  readonly status: number;
  readonly headers: NetFetchReply["headers"];
  readonly body: Uint8Array;
  /** A cross-origin redirect the host returned unfollowed (`location` is in `headers`). */
  readonly redirectNotFollowed: boolean;
}

/** `fetch`'s options: `grant` names a secret grant (8G; in 8B it answers `SECRET_MISSING`). */
export interface FetchOptions {
  readonly grant?: string;
}

const b64 = (s: string): Buffer => Buffer.from(s, "base64");

export class Host {
  /** The job's context (`start.job.extra`): host API, plugin, grants, handles, locale, limits. */
  readonly context: PluginContext;
  /** The command run: `command`, `args`, `project`, `branch` and the pinned `rev`; none in a hook job. */
  readonly run: CommandRun | undefined;
  /**
   * Fires when the host cancels the job, when the process is shutting down, and also when the
   * job ends normally (its handler settled): work still holding it should stop then too.
   */
  readonly signal: AbortSignal;
  readonly #call: CallFn;
  readonly #files: JobFiles;
  readonly #report: ((p: ProgressReport) => void) | undefined;
  readonly #rev: number | undefined;

  /** @internal Built by the runtime for each job. */
  constructor(context: PluginContext, run: CommandRun | undefined, signal: AbortSignal, call: CallFn, files?: JobFiles, report?: (p: ProgressReport) => void, rev?: number) {
    this.context = context;
    this.run = run;
    this.#rev = run?.rev ?? rev;
    this.signal = signal;
    this.#call = call;
    this.#files = files ?? new JobFiles(new Map(), context.handles, []);
    this.#report = report;
  }

  /**
   * Opens `path` (relative, `/`-separated) under `handle` (`pkg`, `tmp`, `data`, … as
   * `context.handles` lists them): `read`; `write` creates or truncates it, its parent
   * directories made; `readWrite` opens it for both, created when missing.
   */
  open(handle: string, path: string, mode: FileMode = "read"): HandleFile {
    return this.#files.open(handle, path, mode);
  }

  /** The entries of the directory `path` under `handle` (`""`: the handle's root), sorted by name. */
  list(handle: string, path = ""): DirEntry[] {
    return this.#files.list(handle, path);
  }

  /** Removes `path` under `handle` (a directory with all it holds); needs `readWrite`. */
  remove(handle: string, path: string): void {
    this.#files.remove(handle, path);
  }

  /** The job's files (a cold job's `in`/`out`, 8C onward) by name, handle and relative path. */
  get files(): ReadonlyArray<PluginFile> {
    return this.#files.files;
  }

  /** The job file `name` as an input, read by position. */
  input(name: string): InputFile {
    return this.#files.jobFile(name, "input");
  }

  /** The job file `name` as an output of its declared size. */
  output(name: string): OutputFile {
    return this.#files.jobFile(name, "output");
  }

  /**
   * Whether the host announced the host-API feature `id` (`call:media.pcm`, `kind:analyzers`;
   * arch D39): a plugin that can do without a feature asks before relying on it. A host built
   * before feature ids announces none.
   */
  hasFeature(id: string): boolean {
    return Array.isArray(this.context.features) && this.context.features.includes(id);
  }

  /** The page size to ask for: the context's `pageBytes`, at most `PAGE_BYTES`. */
  get #pageBytes(): number {
    const p = this.context.limits.pageBytes;
    return Number.isInteger(p) && p > 0 ? Math.min(p, PAGE_BYTES) : PAGE_BYTES;
  }

  /**
   * The project at the job's pinned `rev` (`project:read`; a hook job pins none: the first
   * page's): every page fetched and joined.
   * `PLUGIN_PROTOCOL {reason, page, expected, got}` when a page names another index
   * (`snapshotPage`), the page count is 0 or changes (`snapshotPages`) or a page is of another
   * `rev` (`snapshotRev`).
   */
  async snapshot(): Promise<Project> {
    const first = (await this.#call("project.snapshot", {})) as ProjectSnapshotPage;
    const pages = first.pages;
    if (!Number.isInteger(pages) || pages < 1) throw protocolError("a snapshot has no pages", { reason: "snapshotPages", page: 0, expected: 1, got: pages });
    const rev = this.#rev ?? first.rev;
    const parts: Buffer[] = [];
    for (let page = 0; page < pages; page++) {
      const p = page === 0 ? first : ((await this.#call("project.snapshot", { page })) as ProjectSnapshotPage);
      if (p.rev !== rev) throw protocolError("a snapshot page is of another revision", { reason: "snapshotRev", page, expected: rev, got: p.rev });
      if (p.page !== page) throw protocolError("a snapshot page is out of order", { reason: "snapshotPage", page, expected: page, got: p.page });
      if (p.pages !== pages) throw protocolError("a snapshot's page count changed", { reason: "snapshotPages", page, expected: pages, got: p.pages });
      parts.push(b64(p.bytesB64));
    }
    try {
      return JSON.parse(Buffer.concat(parts).toString("utf8")) as Project;
    } catch {
      throw protocolError("a snapshot is not JSON", { reason: "snapshotJson" });
    }
  }

  /** `fin view`'s text of the job's branch (`project:read`). */
  async view(opts: ProjectView = {}): Promise<string> {
    return ((await this.#call("project.view", opts)) as ProjectViewText).text;
  }

  /**
   * An HTTPS request through the host's broker (`net`, approved origins only): the head from
   * `net.fetch`, then the body in `net.read` pages until `eof`. `PLUGIN_PROTOCOL` when the
   * declared `length` passes `MAX_BODY_BYTES` (`bodyTooLarge`, nothing read), a page is longer
   * than asked or empty before `eof` (`bodyPage`), or the pages do not add up to `length`
   * (`bodyLength`).
   */
  async fetch(request: HttpRequest, opts: FetchOptions = {}): Promise<HttpResponse> {
    const head = (await this.#call("net.fetch", opts.grant === undefined ? { request } : { request, grant: opts.grant })) as NetFetchReply;
    if (!Number.isSafeInteger(head.length) || head.length < 0) throw protocolError("a response has no valid length", { reason: "bodyLength", length: head.length });
    if (head.length > MAX_BODY_BYTES) throw protocolError("a response body is larger than this SDK reads", { reason: "bodyTooLarge", length: head.length, max: MAX_BODY_BYTES });
    const parts: Buffer[] = [];
    let offset = 0;
    for (;;) {
      const length = Math.min(this.#pageBytes, Math.max(head.length - offset, 0)) || 1;
      const page = (await this.#call("net.read", { handle: head.handle, offset, length })) as NetReadPage;
      const bytes = b64(page.bytesB64);
      if (bytes.length > length) throw protocolError("a response page is longer than asked", { reason: "bodyPage", offset, length, got: bytes.length });
      parts.push(bytes);
      offset += bytes.length;
      if (offset > head.length) throw protocolError("a response body is longer than its length", { reason: "bodyLength", length: head.length, got: offset });
      if (page.eof) break;
      if (bytes.length === 0) throw protocolError("an empty response page before the end", { reason: "bodyPage", offset });
    }
    if (offset !== head.length) throw protocolError("a response body is shorter than its length", { reason: "bodyLength", length: head.length, got: offset });
    return { status: head.status, headers: head.headers, body: new Uint8Array(Buffer.concat(parts)), redirectNotFollowed: head.redirectNotFollowed === true };
  }

  /** A line in the server log (rate-limited and scrubbed by the host, never journaled). Fire and forget. */
  log(level: LogLevel, msg: string): void {
    this.#call("log", { level, msg }).catch(() => {});
  }

  /**
   * `media.pcm` (`media:read`): a range of the input's decoded audio copied into `in/`, its file
   * named by the reply (read it with `readWhole("in", reply.file, reply.frames * 4 * channels)`).
   * `req` is checked first (exactly one of `fingerprint` and `asset`, a non-empty `range`):
   * else `PLUGIN_PROTOCOL {reason: params, method}`, nothing sent. The host's refusals arrive as
   * they are (`MEDIA_LIMIT`, `ARTIFACT_NOT_FOUND`, `INVALID_REQUEST`).
   */
  async mediaPcm(req: MediaPcm): Promise<MediaPcmReply> {
    const why = mediaPcmProblem(req);
    if (why !== undefined) throw protocolError(`media.pcm: ${why}`, { reason: "params", method: "media.pcm" });
    return (await this.#call("media.pcm", req)) as MediaPcmReply;
  }

  /**
   * All of `path` under `handle`, at most `cap` bytes: a larger file is `PLUGIN_PROTOCOL
   * {reason: size, handle, path, cap}`; the open's refusals are `open`'s.
   */
  readWhole(handle: string, path: string, cap: number): Uint8Array {
    return readWhole(this.#files, handle, path, cap);
  }

  /**
   * Writes `out/<name>` whole and syncs it, its size `bytes`'s (the result's declared size):
   * `name` plain (`PLUGIN_OUTPUT_INVALID {reason: name, file}`), at most 64 MiB (`{reason: size,
   * file, bytes, max}`). A file already there (an earlier attempt's) is replaced; a link there
   * is unlinked, never followed. `AnalyzerCall.artifact` writes and describes it in one step.
   */
  writeOutput(name: string, bytes: Uint8Array): void {
    writeOutput(this.#files, name, bytes);
  }

  /**
   * Reports `done` of `total` in `unit`, in `phase`: the `progress` line is written now, by
   * whatever calls it (a timer while an awaited call is pending, too), never queued behind the
   * job's work. Dropped once the job is cancelled or has ended (checked first). `RangeError` for a `done` or `total` that is not a finite number, or an unknown unit: thrown from a timer's callback it is the process's uncaught exception,
   * so a value that may be bad is checked by the caller.
   */
  progress(done: number, total: number | undefined, unit: ProgressUnit, phase?: string): void {
    if (this.signal.aborted || this.#report === undefined) return;
    if (!Number.isFinite(done) || (total !== undefined && !Number.isFinite(total)) || !UNITS.has(unit)) throw new RangeError("progress is finite numbers in bytes, items, frames or seconds");
    this.#report({ done, unit, ...(total === undefined ? {} : { total }), ...(phase === undefined ? {} : { phase }) });
  }
}
