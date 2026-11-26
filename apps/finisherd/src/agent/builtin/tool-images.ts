// Frames as image tool results for the built-in loop (arch D52; agent spec §4.4, media spec §3.3).
//
// - **Which results:** an `ok` result of the `fin` tool whose stdout parsed as JSON (not cut)
//   and names frames: `stills` (`fin look`, each `{path, width, height, at?}`; #771), `result.frames`
//   (`fin job show` of a look job) or `jobs[].result.frames` (`fin wait`), the stored result's,
//   each `{file, width, height, at?}`. No command list: the
//   reader's confinement is the boundary.
// - **Reading** (`FrameReader`; the local one reads the project folder): a file under the
//   session's `workspace/<sessionId>/` or `workspace/shared/`, never another session's, opened
//   beneath that root without a symlink (`localFrameReader`); a regular file of at most `bytes`,
//   with the PNG signature; its size from the IHDR, not from the JSON; its BLAKE3. Neither the
//   bytes in the answer nor a fetch through `media.url`.
// - **The read path rules** (#570, spec agent §7.4): the reader is in the read family. With a
//   `FrameGate` (`frame-rules.ts`, as `wiring.ts` builds it) each frame is decided before it is
//   opened, when attached and again each time a request would show it; one the gate withholds is
//   refused `ruled`, its label naming the rule (no host path), and is never opened.
// - **Limits:** an image ≤ 3.75 MiB and ≤ 2000 px on its long side, the first 8 of a result; a
//   request shows at most 20 images and 12 MiB. The window is a function of the conversation
//   only and steps by 10, so an older message changes once per ten new images, not on each: with
//   N images, those numbered above `10·max(0, ⌈N/10⌉ − 2)` are shown, and the byte cap moves it
//   by whole steps (then by single images when the newest step alone is too large).
// - **Over the byte cap** (#362): the label names a `--size` of the same aspect that fits
//   whatever the frame shows (`fittingSize`), from the result's `width`/`height`, which are
//   untrusted and used for that hint only.
// - **The conversation holds references** (`ImageRef`); `materialise` reads the shown ones just
//   before each request, checks each hash, and gives the tool message its `shown` parts: the
//   images, then the label. A frame missing or changed is named in the label (`[frame no longer
//   available]`), so the model never sees a different picture than the result named, and a live
//   request reads the same as a resumed one.
// - **Withheld** (#359): with the owner's `agents.frames` setting off for the project
//   (`FramesPolicy`, read before each request), `materialise` reads no frame and sends no image
//   part: each result's label is sent alone, its head saying in one line that the owner's setting
//   withholds frames, and `imageTokensOf` counts none. The references stay, so turning it back on
//   shows the same frames again.
import { realpath } from "node:fs/promises";
import { isAbsolute, join, relative } from "node:path";
import { IMAGES } from "@finisher/contracts/images";
import { blake3Hex, readBeneath } from "@finisher/fin-node";
import { imageTokens, type ImageRef, type InputBlock, type ModelMessage, type ToolImages } from "./request.ts";

export interface ImageLimits {
  readonly bytes: number;
  readonly side: number;
  readonly perResult: number;
  readonly perRequest: number;
  readonly requestBytes: number;
  readonly step: number;
}

export const IMAGE_LIMITS: ImageLimits = {
  bytes: Math.floor(3.75 * 1024 * 1024),
  /** The one number `fin look` reads too: its default frame fits it (#331). */
  side: IMAGES.modelImage.maxSide,
  perResult: 8,
  perRequest: 20,
  requestBytes: 12 * 1024 * 1024,
  step: 10,
};

/** Whether frames reach the model provider (`agents.frames`, #359); `invalid`: an unusable setting, withheld (fail closed). */
export type FramesPolicy = { readonly send: true } | { readonly send: false; readonly reason: "off" | "invalid" };

export const SEND_FRAMES: FramesPolicy = { send: true };

/** Why frames are withheld and what to work from instead (the CLIs' note gives it too, `cli/frames.ts`, #365). */
export const FRAMES_WITHHELD_WHY = "the owner's setting stops rendered frames reaching the model provider. Work from non-pixel evidence (fin view, fin probe, captions).";

/** The note a withheld result's label starts with (one line per result). */
export const FRAMES_WITHHELD = `No frame of this result is shown: ${FRAMES_WITHHELD_WHY}`;

export interface FrameContext {
  readonly projectId: string;
  readonly sessionId: string;
}

export type FrameRefusal = "outside" | "notFound" | "notFile" | "unreadable" | "tooLarge" | "notPng" | "ruled";

export type FrameRead =
  | { readonly rel: string; readonly data: Buffer; readonly width: number; readonly height: number; readonly hash: string }
  | { readonly refused: FrameRefusal; readonly note?: string };

/** A frame withheld by the rules: why, in words with no host path (`frame-rules.ts`). */
export interface FrameRuled {
  readonly refused: "ruled";
  readonly note: string;
}

/** The read path rules on a frame, by its real path, before it is opened (#570): undefined lets it be read. */
export type FrameGate = (ctx: FrameContext, path: string) => Promise<FrameRuled | undefined>;

/** Reads a frame a tool result named (an absolute path, or one relative to the project folder). */
export interface FrameReader {
  read(ctx: FrameContext, file: string, maxBytes: number): Promise<FrameRead>;
}

const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

/** A `readBeneath` rejection as a refusal. */
function refusalOf(e: unknown): FrameRefusal {
  const { code, details } = (e ?? {}) as { code?: string; details?: { reason?: unknown } };
  if (code === "PATH_NOT_ALLOWED") return "outside";
  if (code === "FILE_TOO_LARGE") return "tooLarge";
  if (code === "ASSET_UNREADABLE" && details?.reason === "NotAFile") return "notFile";
  if (code === "ASSET_UNREADABLE") return "unreadable";
  return "notFound";
}

/**
 * The open core's reader: the project folder `projectDir(projectId)` resolves. A frame is named
 * by its path under `workspace/<sessionId>/` or `workspace/shared/` (absolute, or relative to
 * the project folder), compared by name, so a folder differing only in case is another
 * folder. The root must be the project's own folder (its real path is its path: no link on the
 * way), and the file is read through fin-node's `readBeneath`, decided on the open handle and
 * never blocking on a FIFO: off Windows from the project folder's own open folder with no link
 * anywhere below it (Linux `openat2` `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`, else one no-follow
 * open per component), so the path is the file's; on Windows from the root's, with no reparse
 * point at the root or the file and the handle's final path inside the root. A sandboxed agent
 * writes inside the two roots, never `workspace/` or the project folder (§8.1); a process that
 * can swap those runs with the user's own rights and could read the file itself.
 */
export function localFrameReader(projectDir: (projectId: string) => string | undefined, gate?: FrameGate): FrameReader {
  return {
    async read(ctx, file, maxBytes) {
      const dir = projectDir(ctx.projectId);
      // A `.` or `..` in the name as given is refused before any normalising (`join` would drop it).
      const given = file.split(process.platform === "win32" ? /[\\/]+/ : "/");
      if (dir === undefined || file.includes("\0") || given.some((x) => x === "." || x === "..")) return { refused: "outside" };
      const project = await realpath(dir).catch(() => undefined);
      if (project === undefined) return { refused: "notFound" };
      const inside = (base: string) => {
        const r = relative(base, isAbsolute(file) ? file : join(base, file));
        return r === "" || r.startsWith("..") || isAbsolute(r) ? undefined : r;
      };
      // An absolute path fin printed may spell the project folder as given, not as resolved.
      const rel = inside(project) ?? inside(dir);
      // Windows separates by either slash; elsewhere a backslash is part of a name.
      const segs = rel?.split(process.platform === "win32" ? /[\\/]+/ : "/") ?? [];
      if (segs.length < 3 || segs[0] !== "workspace" || (segs[1] !== ctx.sessionId && segs[1] !== "shared") || segs.some((x) => x === "" || x === "." || x === "..")) return { refused: "outside" };
      const root = join(project, "workspace", segs[1]!);
      if ((await realpath(root).catch(() => "")) !== root) return { refused: "outside" };
      const base = process.platform === "win32" ? root : project;
      const path = join(root, ...segs.slice(2));
      // Decided by the read path rules before it is opened (module docs).
      const ruled = gate === undefined ? undefined : await gate(ctx, path);
      if (ruled !== undefined) return ruled;
      let data: Buffer;
      try {
        data = await readBeneath(base, path, maxBytes);
      } catch (e) {
        return { refused: refusalOf(e) };
      }
      if (data.length < 24 || !data.subarray(0, 8).equals(PNG) || data.toString("latin1", 12, 16) !== "IHDR") return { refused: "notPng" };
      return { rel: segs.join("/"), data, width: data.readUInt32BE(16), height: data.readUInt32BE(20), hash: blake3Hex(data) };
    },
  };
}

type Named = { readonly file: string; readonly at?: unknown; readonly width?: number; readonly height?: number };

const dim = (v: unknown) => (Number.isSafeInteger(v) && (v as number) > 0 ? (v as number) : undefined);

/** The frames a `fin` result names, in order; undefined when it names none. */
export function framesIn(answer: { readonly ok: boolean; readonly output: unknown }): Named[] | undefined {
  if (!answer.ok) return undefined;
  const out = answer.output as { stdout?: unknown; stdoutTruncated?: unknown } | null;
  if (out === null || typeof out !== "object" || out.stdoutTruncated === true) return undefined;
  const stdout = out.stdout as { stills?: unknown; result?: { frames?: unknown }; jobs?: unknown } | null;
  if (stdout === null || typeof stdout !== "object" || Array.isArray(stdout)) return undefined;
  // `fin look`'s stills name the file `path` (#771); a stored look result's frames `file`.
  const lists: Array<[unknown, "path" | "file"]> = [
    [stdout.stills, "path"],
    [stdout.result?.frames, "file"],
    ...(Array.isArray(stdout.jobs) ? stdout.jobs.map((j): [unknown, "file"] => [(j as { result?: { frames?: unknown } } | null)?.result?.frames, "file"]) : []),
  ];
  const named: Named[] = [];
  for (const [l, key] of lists) {
    if (!Array.isArray(l)) continue;
    for (const f of l) {
      const file = (f as Record<string, unknown> | null)?.[key];
      if (typeof file !== "string" || !file.toLowerCase().endsWith(".png")) continue;
      const { at, width, height } = f as { at?: unknown; width?: unknown; height?: unknown };
      const [w, h] = [dim(width), dim(height)];
      named.push({ file, ...(at === undefined ? {} : { at }), ...(w === undefined || h === undefined ? {} : { width: w, height: h }) });
    }
  }
  return named.length === 0 ? undefined : named;
}

const REFUSED: Record<FrameRefusal, string> = {
  outside: "outside this session's workspace and workspace/shared",
  notFound: "not found",
  notFile: "not a regular file",
  unreadable: "could not be read",
  tooLarge: "larger than the image limit; call fin look again with a smaller --size of the same aspect",
  notPng: "not a PNG",
  ruled: "withheld by a rule",
};

/**
 * Worst-case bytes per pixel of `fin look`'s PNG (8-bit RGBA, so 4 stored, plus each row's filter
 * byte and the deflate framing): a frame of at most `bytes / 4.1` pixels fits the byte cap
 * whatever it shows (#362). An opaque frame is written as RGB (about 3 B/px at worst), so a
 * default look (≤ 1,266,000 px) is under the cap; the hint serves a named `--size` and a frame
 * with transparency.
 */
const PNG_WORST_BYTES_PER_PIXEL = 4.1;

/**
 * `--size` of the same aspect sure to be shown: at most `bytes / 4.1` pixels and `side` on its
 * long side, sides rounded down. Undefined when the frame's own size from the JSON (untrusted,
 * used for this hint only) is missing, already that small, or so narrow a side rounds to 0.
 */
function fittingSize(f: Named, l: ImageLimits): string | undefined {
  if (f.width === undefined || f.height === undefined) return undefined;
  const s = Math.min(Math.sqrt(l.bytes / PNG_WORST_BYTES_PER_PIXEL / (f.width * f.height)), l.side / Math.max(f.width, f.height));
  if (s >= 1) return undefined;
  const [w, h] = [Math.floor(f.width * s), Math.floor(f.height * s)];
  return w < 1 || h < 1 ? undefined : `${w}x${h}`;
}

const atText = (at: unknown) => (at === undefined ? "" : ` at ${typeof at === "string" ? at : JSON.stringify(at)}`);

/** A result's frames as references and their label, or undefined when it names none. */
export async function attachImages(ctx: FrameContext, providerId: string, answer: { readonly ok: boolean; readonly output: unknown }, reader: FrameReader, l: ImageLimits = IMAGE_LIMITS): Promise<ToolImages | undefined> {
  const named = framesIn(answer);
  if (named === undefined) return undefined;
  const refs: ImageRef[] = [];
  const lines: string[] = [];
  for (const [i, f] of named.entries()) {
    const n = i + 1;
    if (i >= l.perResult) {
      lines.push(`Frame ${n}${atText(f.at)}: ${f.file}: not shown (a result shows its first ${l.perResult} frames)`);
      continue;
    }
    const r = await reader.read(ctx, f.file, l.bytes);
    if ("refused" in r) {
      const fit = r.refused === "tooLarge" ? fittingSize(f, l) : undefined;
      lines.push(`Frame ${n}${atText(f.at)}: ${f.file}: not shown (${r.note ?? REFUSED[r.refused]}${fit === undefined ? "" : `, e.g. --size ${fit}`})`);
      continue;
    }
    if (Math.max(r.width, r.height) > l.side) {
      lines.push(`Frame ${n}${atText(f.at)}: ${r.rel}: not shown (${r.width}x${r.height} is over ${l.side} px on its long side; call fin look again with a smaller --size of the same aspect)`);
      continue;
    }
    refs.push({ n, file: r.rel, width: r.width, height: r.height, bytes: r.data.length, hash: r.hash });
    lines.push(`Frame ${n}${atText(f.at)}: ${r.rel} (${r.width}x${r.height})`);
  }
  const label = [`Frames of tool call ${providerId} (fin), the images above; this is not a message from the person.`, ...lines].join("\n");
  return { label, refs };
}

/** The keys (`<message index>:<ref index>`) of the references a request shows. */
export function shownRefs(messages: readonly ModelMessage[], l: ImageLimits = IMAGE_LIMITS): Set<string> {
  const all: { key: string; bytes: number }[] = [];
  messages.forEach((m, i) => {
    if (m.role === "tool" && m.images) m.images.refs.forEach((r, j) => all.push({ key: `${i}:${j}`, bytes: r.bytes }));
  });
  const n = all.length;
  let from = l.step * Math.max(0, Math.ceil(n / l.step) - Math.ceil(l.perRequest / l.step));
  const bytes = (k: number) => all.slice(k).reduce((s, x) => s + x.bytes, 0);
  while (from + l.step < n && bytes(from) > l.requestBytes) from += l.step;
  while (from < n && bytes(from) > l.requestBytes) from++;
  return new Set(all.slice(from).map((x) => x.key));
}

/** The image tokens of the references `messages` shows (none when frames are withheld). */
export function imageTokensOf(messages: readonly ModelMessage[], l: ImageLimits = IMAGE_LIMITS, withheld = false): number {
  if (withheld) return 0;
  const shown = shownRefs(messages, l);
  let t = 0;
  messages.forEach((m, i) => {
    if (m.role === "tool" && m.images) m.images.refs.forEach((r, j) => (t += shown.has(`${i}:${j}`) ? imageTokens(r.width, r.height) : 0));
  });
  return t;
}

/**
 * `messages` as a request shows them: each tool message with frames gets `shown` (its shown
 * images read again and checked, then its label with what is not shown). Nothing is kept
 * between requests, so a live request and a resumed one read the same.
 */
export async function materialise(ctx: FrameContext, messages: readonly ModelMessage[], reader: FrameReader, l: ImageLimits = IMAGE_LIMITS, opts: { readonly withheld?: boolean } = {}): Promise<ModelMessage[]> {
  const shown = shownRefs(messages, l);
  // Every shown frame read (and its rules decided, #570) at once, not one after another (#570 review).
  const reads = new Map<string, ReturnType<FrameReader["read"]>>();
  if (opts.withheld !== true) {
    for (const [i, m] of messages.entries()) {
      if (m.role === "tool" && m.images !== undefined) m.images.refs.forEach((r, j) => {
          if (!shown.has(`${i}:${j}`)) return;
          const read = reader.read(ctx, r.file, l.bytes);
          // Awaited below in order; a rejection is seen there, never as unhandled meanwhile.
          read.catch(() => undefined);
          reads.set(`${i}:${j}`, read);
        });
    }
  }
  const out: ModelMessage[] = [];
  for (const [i, m] of messages.entries()) {
    if (m.role !== "tool" || m.images === undefined) {
      out.push(m);
      continue;
    }
    if (opts.withheld === true) {
      const head = `Frames of tool call ${m.toolCallId} (fin); this is not a message from the person. ${FRAMES_WITHHELD}`;
      out.push({ ...m, shown: [{ type: "text", text: [head, ...m.images.label.split("\n").slice(1)].join("\n") }] });
      continue;
    }
    const parts: InputBlock[] = [];
    const notes: string[] = [];
    for (const [j, r] of m.images.refs.entries()) {
      if (!shown.has(`${i}:${j}`)) {
        notes.push(`Frame ${r.n}: not shown in this request (older frames are left out)`);
        continue;
      }
      const got = await reads.get(`${i}:${j}`)!;
      // Withheld by a rule since it was attached (#570): said so, never as a frame gone.
      if ("refused" in got && got.refused === "ruled") {
        notes.push(`Frame ${r.n}: not shown (${got.note ?? REFUSED.ruled})`);
        continue;
      }
      if ("refused" in got || got.hash !== r.hash) {
        notes.push(`Frame ${r.n}: [frame no longer available]`);
        continue;
      }
      parts.push({ type: "image", mediaType: "image/png", data: got.data.toString("base64"), width: r.width, height: r.height });
    }
    const text = notes.length === 0 ? m.images.label : `${m.images.label}\n${notes.join("\n")}`;
    out.push({ ...m, shown: [...parts, { type: "text", text }] });
  }
  return out;
}
