// The file command job's parts the runtime shares (plan 8L Task 3; Decisions 3, 6 and 7),
// `fin_plugin_sdk::file_command`'s twin: the `plugin.file` v1 run decoded as a `FileCall`, the
// input read from `in/<name>` (checked against the run's declared size), an output
// written whole to `out/` with its declared size, and the check of a handler's answer before it
// is sent (`FileResult::check`). `file-command.ts` is the entry (`defineFileCommands`); this
// module imports no runtime so both can use it.
//
// Errors (the Rust SDK's): a command the code lacks is `PLUGIN_PROTOCOL {reason:
// unknownFileCommand, command}`; a run that is not a file run, or one without the input its
// direction reads, `{reason: params}`; an input that is not the file the run declares `{reason:
// size, file}`; an output that is not a plain name `PLUGIN_OUTPUT_INVALID {reason: name,
// file}`, one over `MAX_EXPORT_BYTES` `{reason: size, file, bytes, max}`; an answer of another
// direction than the run's, an export without a file, a receipt over 4 KiB `PLUGIN_OUTPUT_INVALID
// {reason: schema, rule}`, and an export file that is not plain, repeated or one too many or too
// large `FILE_OUTPUT_INVALID {file, reason}`. The media-type table is the host's: an export's
// extension against its type is checked by the host, not here.
//
// `readInput` and `writeOutput` hold the whole file in memory: for a large file, stream through
// `Host.open("in" | "out", …)`; a publish sends its input with `net.fetch`'s `body: {in}`
// (Decision 7), never read into memory.
//
// A cold job grants directories, not files: `in/` (read) and `out/` (write) as the handles `in`
// and `out`, so the process may open any name beneath them, not only the run's input and declared
// outputs.
import type { FileInput, FileOutput, FileResult, FileRun, FileTx } from "@finisher/core-types";
import { DEVICE_NAMES, readWhole, writeWhole } from "./analyzer-io.ts";
import { codes, PluginError, protocolError } from "./errors.ts";
import type { Host } from "./host.ts";

/** The job kind of a file command and its version (`fin_plugin_api::protocol::FILE_KIND`). */
export const FILE_KIND = "plugin.file";
export const FILE_KIND_VERSION = 1;
/** The longest input or output file name, in bytes. */
export const MAX_FILE_NAME_BYTES = 128;
/** The largest input an import or a publish stages: 2 GiB. */
export const MAX_FILE_INPUT_BYTES = 2 ** 31;
/** The most files one export answers. */
export const MAX_EXPORT_FILES = 16;
/** The most bytes one export's files hold together: 1 GiB. */
export const MAX_EXPORT_BYTES = 2 ** 30;
/** The most bytes a publish receipt's text holds, `url`, `id` and `message` together. */
export const MAX_RECEIPT_TEXT_BYTES = 4096;

/**
 * A receipt `url` a host UI may render as a link, the host's `receipt_url_ok` rule: `https://`; an
 * authority that is a non-empty host and at most a numeric port, no userinfo; no whitespace,
 * control, invisible or bidi character or backslash anywhere.
 */
export function receiptUrlOk(url: string): boolean {
  if (!url.startsWith("https://") || REFUSED_IN_URL.test(url)) return false;
  const authority = /^[^/?#]*/.exec(url.slice(8))![0];
  if (authority.includes("@")) return false;
  const m = /^(?:\[([^\]]*)\]|([^:[\]]*))(?::(\d{1,5}))?$/.exec(authority);
  if (m === null) return false;
  // An IPv6 literal is hex digits, colons and dots; a name has no percent escape.
  if (m[1] !== undefined ? !/^[0-9A-Fa-f:.]*:[0-9A-Fa-f:.]*$/.test(m[1]) : m[2] === undefined || m[2] === "" || m[2].includes("%")) return false;
  return m[3] === undefined || Number(m[3]) <= 65535;
}

const REFUSED_IN_URL = /[\s\p{Cc}\\\u00AD\u061C\u200B-\u200F\u202A-\u202E\u2060-\u2064\u2066-\u2069\uFEFF\uFFF9-\uFFFB\u{E0000}-\u{E007F}]/u;

const RECEIPT_KEYS: ReadonlySet<string> = new Set(["url", "id", "message"]);
const DIRECTIONS: ReadonlySet<string> = new Set(["import", "export", "publish"]);

/**
 * Whether `name` is an input or output file name (`fin_plugin_api::protocol::file_name_ok`):
 * `[A-Za-z0-9._-]{1,128}`, not starting or ending with `.`, its stem no Windows device name.
 */
export function fileNameOk(name: string): boolean {
  const stem = name.split(".")[0] ?? "";
  return name.length <= MAX_FILE_NAME_BYTES && /^[A-Za-z0-9_-][A-Za-z0-9._-]*$/.test(name) && !name.endsWith(".") && !DEVICE_NAMES.has(stem.toLowerCase());
}

/** A command the code lacks: `PLUGIN_PROTOCOL {reason: unknownFileCommand, command}`. */
export const unknownFileCommand = (name: string): PluginError => protocolError(`the plugin does not implement the file command ${JSON.stringify(name)}`, { reason: "unknownFileCommand", command: name });

const inputError = (reason: string, file: string): PluginError => protocolError(`the input ${JSON.stringify(file)} is not the file the run declares: ${reason}`, { reason, file });

const outputError = (reason: string, file: string, message: string, more: { [k: string]: unknown } = {}): PluginError => new PluginError(codes.PLUGIN_OUTPUT_INVALID, message, { reason, file, ...more });

/** One file command: the host-built `FileRun` (the command, its direction, the arguments, the staged input and the snapshot). */
export class FileCall {
  readonly run: FileRun;

  /** @internal Built by the runtime from a checked run (`decodeFileRun`). */
  constructor(run: FileRun) {
    this.run = run;
  }

  /** The command's name in the manifest (not the `plugin:<id>/` registry name). */
  get command(): string {
    return this.run.command;
  }

  /** The arguments, which passed the manifest schema already. */
  get args(): unknown {
    return this.run.args;
  }

  /** The answer to a command this plugin does not implement. */
  unknown(): PluginError {
    return unknownFileCommand(this.run.command);
  }

  /** The staged input (an import's and a publish's); `PLUGIN_PROTOCOL {reason: params}` for an export's run. */
  input(): FileInput {
    if (this.run.input === undefined || this.run.input === null) throw protocolError("the run carries no input file", { reason: "params" });
    return this.run.input;
  }

  /**
   * The whole of the input, `in/<name>`: at most the run's declared size, exactly that size (the
   * host copied it so before the process started); else `PLUGIN_PROTOCOL {reason: size, file}`.
   * The declared BLAKE3 is the host's: `in/` is the host's and mapped read-only, so it is not
   * re-verified here.
   */
  readInput(host: Host): Uint8Array {
    const input = this.input();
    if (typeof input.name !== "string" || !fileNameOk(input.name)) throw protocolError("the input's name is not a plain name", { reason: "params" });
    const bytes = readWhole(host, "in", input.name, input.bytes);
    if (bytes.length !== input.bytes) throw inputError("size", input.name);
    return bytes;
  }

  /**
   * Writes `out/<name>` whole and syncs it (an earlier attempt's file, a link included, is
   * replaced) and describes it for an export's result: its type and its size, the declared one.
   * `name` is a plain output name (`fileNameOk`); at most `MAX_EXPORT_BYTES`; a string is UTF-8.
   */
  writeOutput(host: Host, name: string, mediaType: string, bytes: Uint8Array | string): FileOutput {
    const data = typeof bytes === "string" ? new TextEncoder().encode(bytes) : bytes;
    if (!fileNameOk(name)) throw outputError("name", name, `${JSON.stringify(name)} is not a plain output name`);
    if (data.length > MAX_EXPORT_BYTES) throw outputError("size", name, `an output of ${data.length} bytes passes ${MAX_EXPORT_BYTES}`, { bytes: data.length, max: MAX_EXPORT_BYTES });
    writeWhole(host, name, data);
    return { name, mediaType, bytes: data.length };
  }
}

/** The job's params as a file run; `PLUGIN_PROTOCOL {reason: params}` when they are not one. */
export function decodeFileRun(params: unknown): FileCall {
  const run = params as Partial<FileRun> | null;
  const ok = typeof run === "object" && run !== null && typeof run.command === "string" && typeof run.direction === "string" && DIRECTIONS.has(run.direction);
  if (!ok) throw protocolError("a file job's params are not a file run", { reason: "params" });
  return new FileCall(run as FileRun);
}

const schema = (rule: string, message: string): PluginError => new PluginError(codes.PLUGIN_OUTPUT_INVALID, message, { reason: "schema", rule });
const fileInvalid = (file: string, reason: string): PluginError => new PluginError(codes.FILE_OUTPUT_INVALID, "an output of the export is not what the host accepts", { file, reason });

/**
 * What a handler returned as the job's `FileResult`: of its run's direction and well formed
 * (`FileResult::check` bar the media-type table), an import's tx stamped with this build's model
 * schema as a command's is (`stamp`); else `PLUGIN_OUTPUT_INVALID {reason: schema, rule}` or, for
 * an export's file, `FILE_OUTPUT_INVALID {file, reason}`.
 */
export function toFileOut(r: unknown, run: FileRun, stamp: (tx: FileTx) => FileTx): FileResult {
  const o = r as { direction?: unknown; tx?: unknown; files?: unknown; receipt?: unknown } | null;
  if (typeof o !== "object" || o === null || typeof o.direction !== "string") throw protocolError("a file command returned no {direction}", { reason: "badResult" });
  if (o.direction !== run.direction) throw schema("direction", "the file command answered a result of another direction than its run's");
  switch (o.direction) {
    case "import": {
      const tx = o.tx as FileTx | undefined;
      if (typeof tx !== "object" || tx === null || !Array.isArray(tx.ops)) throw protocolError("an import returned no {tx: {ops}}", { reason: "badResult" });
      return { direction: "import", tx: stamp(tx) };
    }
    case "export": {
      if (!Array.isArray(o.files)) throw protocolError("an export returned no {files}", { reason: "badResult" });
      checkExport(o.files as FileOutput[]);
      return { direction: "export", files: o.files as FileOutput[] };
    }
    default: {
      const receipt = o.receipt as { url?: string; id?: string; message?: string } | undefined;
      if (typeof receipt !== "object" || receipt === null || Array.isArray(receipt)) throw protocolError("a publish returned no {receipt}", { reason: "badResult" });
      const proto = Object.getPrototypeOf(receipt);
      if ((proto !== Object.prototype && proto !== null) || Object.keys(receipt).some((k) => !RECEIPT_KEYS.has(k))) throw schema("receipt", "the publish target's receipt is a plain object of url, id and message");
      // Each field read once (a getter or a proxy answers the check and the copy alike): what is sent is what was checked.
      const { url, id, message } = receipt;
      if ([url, id, message].some((t) => t !== undefined && typeof t !== "string")) throw schema("receipt", "the publish target's receipt holds text only");
      const text = [url, id, message].reduce((n, t) => n + (typeof t === "string" ? Buffer.byteLength(t) : 0), 0);
      if (text > MAX_RECEIPT_TEXT_BYTES) throw schema("receipt", "the publish target's receipt is over 4 KiB of text");
      if (url !== undefined && !receiptUrlOk(url)) throw schema("receiptUrl", "the publish target's receipt url is not an https link");
      return { direction: "publish", receipt: { ...(url === undefined ? {} : { url }), ...(id === undefined ? {} : { id }), ...(message === undefined ? {} : { message }) } };
    }
  }
}

/** Decision 6 over an export's declared files, in order: the first refused names the rule. */
function checkExport(files: ReadonlyArray<FileOutput>): void {
  if (files.length === 0) throw schema("files", "the export answered no file");
  const seen = new Set<string>();
  let total = 0;
  files.forEach((f, i) => {
    // Not a plain name: named by its place, never echoed.
    if (typeof f !== "object" || f === null || typeof f.name !== "string" || !fileNameOk(f.name)) throw fileInvalid(`#${i}`, "name");
    if (i >= MAX_EXPORT_FILES) throw fileInvalid(f.name, "tooMany");
    const folded = f.name.toLowerCase();
    if (seen.has(folded)) throw fileInvalid(f.name, "duplicate");
    seen.add(folded);
    // A size that is not a non-negative integer cannot be counted: refused as too large.
    total += Number.isSafeInteger(f.bytes) && f.bytes >= 0 ? f.bytes : Number.POSITIVE_INFINITY;
    if (total > MAX_EXPORT_BYTES) throw fileInvalid(f.name, "tooLarge");
  });
}
