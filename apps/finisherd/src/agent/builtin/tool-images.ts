// Frames as image tool results for the built-in loop (arch D52; agent spec §4.4, media spec §3.3).
//
// - **Which results:** an `ok` result of the `fin` tool whose stdout parsed as JSON (not cut)
//   and names frames: `frames` (`fin look`), `result.frames` (`fin job show` of a look job) or
//   `jobs[].result.frames` (`fin wait`), each `{file, width, height, at?}`. No command list: the
//   reader's confinement is the boundary.
// - **Reading** (`FrameReader`; the local one reads the project folder): the real path under the
//   session's `workspace/<sessionId>/` or `workspace/shared/`, never another session's; a regular
//   file of at most `bytes`, with the PNG signature; its size from the IHDR, not from the JSON;
//   its BLAKE3. Neither the bytes in the answer nor a fetch through `media.url`.
// - **Limits:** an image ≤ 3.75 MiB and ≤ 2000 px on its long side, the first 8 of a result; a
//   request shows at most 20 images and 12 MiB. The window is a function of the conversation
//   only and steps by 10, so an older message changes once per ten new images, not on each: with
//   N images, those numbered above `10·max(0, ⌈N/10⌉ − 2)` are shown, and the byte cap moves it
//   by whole steps (then by single images when the newest step alone is too large).
// - **The conversation holds references** (`ImageRef`); `materialise` reads the shown ones just
//   before each request, checks each hash, and gives the tool message its `shown` parts: the
//   images, then the label. A frame missing or changed is named in the label (`[frame no longer
//   available]`), so the model never sees a different picture than the result named, and a live
//   request reads the same as a resumed one.
import { constants } from "node:fs";
import { lstat, open, readlink, realpath, stat } from "node:fs/promises";
import { dirname, isAbsolute, join, relative, sep } from "node:path";
import { blake3Hex } from "@finisher/fin-node";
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
  side: 2000,
  perResult: 8,
  perRequest: 20,
  requestBytes: 12 * 1024 * 1024,
  step: 10,
};

export interface FrameContext {
  readonly projectId: string;
  readonly sessionId: string;
}

export type FrameRefusal = "outside" | "notFound" | "notFile" | "tooLarge" | "notPng";

export type FrameRead =
  | { readonly rel: string; readonly data: Buffer; readonly width: number; readonly height: number; readonly hash: string }
  | { readonly refused: FrameRefusal };

/** Reads a frame a tool result named (an absolute path, or one relative to the project folder). */
export interface FrameReader {
  read(ctx: FrameContext, file: string, maxBytes: number): Promise<FrameRead>;
}

const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

type Id = { readonly dev: bigint; readonly ino: bigint };
const idOf = async (p: string): Promise<Id | undefined> => stat(p, { bigint: true }).then((s) => ({ dev: s.dev, ino: s.ino }), () => undefined);
const same = (a: Id, b: Id) => a.dev === b.dev && a.ino === b.ino;

/** Whether a folder above `real` is one of `roots`, by file identity (no case folding: a case-sensitive volume keeps `S1` and `s1` apart). */
async function under(real: string, roots: readonly Id[]): Promise<boolean> {
  for (let cur = dirname(real); ; ) {
    const id = await idOf(cur);
    if (id !== undefined && roots.some((r) => same(r, id))) return true;
    const up = dirname(cur);
    if (up === cur) return false;
    cur = up;
  }
}

/**
 * The open core's reader: the project folder `projectDir(projectId)` resolves. The path is
 * confined before the open and again after it: on Linux by the opened descriptor's own path
 * (`/proc/self/fd`), elsewhere by its real path then and the opened file's identity against it,
 * so a link swapped in between cannot point the read elsewhere. A root that is itself a link
 * (`workspace/shared` pointing elsewhere) is no root. Residual on macOS and Windows: an
 * ancestor folder swapped between the two checks after the open (Node has no descriptor path
 * there).
 */
export function localFrameReader(projectDir: (projectId: string) => string | undefined): FrameReader {
  return {
    async read(ctx, file, maxBytes) {
      const dir = projectDir(ctx.projectId);
      if (dir === undefined || file.includes("\0")) return { refused: "outside" };
      let project: string;
      let real: string;
      try {
        project = await realpath(dir);
        real = await realpath(isAbsolute(file) ? file : join(project, file));
      } catch {
        return { refused: "notFound" };
      }
      // A root counts only as the project's own folder: its real path is its path (no link on the way).
      const named = [join(project, "workspace", ctx.sessionId), join(project, "workspace", "shared")];
      const own = (await Promise.all(named.map(async (r) => ((await realpath(r).catch(() => "")) === r ? r : undefined)))).filter((r): r is string => r !== undefined);
      const roots = (await Promise.all(own.map(idOf))).filter((r): r is Id => r !== undefined);
      if (!(await under(real, roots))) return { refused: "outside" };
      const st = await lstat(real).catch(() => undefined);
      if (st === undefined) return { refused: "notFound" };
      if (!st.isFile()) return { refused: "notFile" };
      if (st.size > maxBytes) return { refused: "tooLarge" };
      const fh = await open(real, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0)).catch(() => undefined);
      if (fh === undefined) return { refused: "notFound" };
      let data: Buffer;
      let after: string;
      try {
        const opened = await fh.stat({ bigint: true });
        if (process.platform === "linux") {
          // The kernel's path of the file this descriptor reads: bound to the open itself.
          after = await readlink(`/proc/self/fd/${fh.fd}`).catch(() => "");
          if (!own.some((r) => after.startsWith(r + sep))) return { refused: "outside" };
        } else {
          after = await realpath(real).catch(() => "");
          const there = after === "" ? undefined : await idOf(after);
          if (there === undefined || !same(there, { dev: opened.dev, ino: opened.ino }) || !(await under(after, roots))) return { refused: "outside" };
        }
        if (!opened.isFile()) return { refused: "notFile" };
        const buf = Buffer.alloc(maxBytes + 1);
        const { bytesRead } = await fh.read(buf, 0, maxBytes + 1, 0);
        if (bytesRead > maxBytes) return { refused: "tooLarge" };
        data = buf.subarray(0, bytesRead);
      } finally {
        await fh.close();
      }
      if (data.length < 24 || !data.subarray(0, 8).equals(PNG) || data.toString("latin1", 12, 16) !== "IHDR") return { refused: "notPng" };
      const rel = relative(project, after).split(sep).join("/");
      return { rel, data, width: data.readUInt32BE(16), height: data.readUInt32BE(20), hash: blake3Hex(data) };
    },
  };
}

type Named = { readonly file: string; readonly at?: unknown };

/** The frames a `fin` result names, in order; undefined when it names none. */
export function framesIn(answer: { readonly ok: boolean; readonly output: unknown }): Named[] | undefined {
  if (!answer.ok) return undefined;
  const out = answer.output as { stdout?: unknown; stdoutTruncated?: unknown } | null;
  if (out === null || typeof out !== "object" || out.stdoutTruncated === true) return undefined;
  const stdout = out.stdout as { frames?: unknown; result?: { frames?: unknown }; jobs?: unknown } | null;
  if (stdout === null || typeof stdout !== "object" || Array.isArray(stdout)) return undefined;
  const lists: unknown[] = [stdout.frames, stdout.result?.frames, ...(Array.isArray(stdout.jobs) ? stdout.jobs.map((j) => (j as { result?: { frames?: unknown } } | null)?.result?.frames) : [])];
  const named: Named[] = [];
  for (const l of lists) {
    if (!Array.isArray(l)) continue;
    for (const f of l) {
      const file = (f as { file?: unknown } | null)?.file;
      if (typeof file === "string" && file.toLowerCase().endsWith(".png")) named.push({ file, ...((f as { at?: unknown }).at === undefined ? {} : { at: (f as { at?: unknown }).at }) });
    }
  }
  return named.length === 0 ? undefined : named;
}

const REFUSED: Record<FrameRefusal, string> = {
  outside: "outside this session's workspace and workspace/shared",
  notFound: "not found",
  notFile: "not a regular file",
  tooLarge: "larger than the image limit; call fin look again with a smaller --size of the same aspect",
  notPng: "not a PNG",
};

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
      lines.push(`Frame ${n}${atText(f.at)}: ${f.file}: not shown (${REFUSED[r.refused]})`);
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

/** The image tokens of the references `messages` shows. */
export function imageTokensOf(messages: readonly ModelMessage[], l: ImageLimits = IMAGE_LIMITS): number {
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
export async function materialise(ctx: FrameContext, messages: readonly ModelMessage[], reader: FrameReader, l: ImageLimits = IMAGE_LIMITS): Promise<ModelMessage[]> {
  const shown = shownRefs(messages, l);
  const out: ModelMessage[] = [];
  for (const [i, m] of messages.entries()) {
    if (m.role !== "tool" || m.images === undefined) {
      out.push(m);
      continue;
    }
    const parts: InputBlock[] = [];
    const notes: string[] = [];
    for (const [j, r] of m.images.refs.entries()) {
      if (!shown.has(`${i}:${j}`)) {
        notes.push(`Frame ${r.n}: not shown in this request (older frames are left out)`);
        continue;
      }
      const got = await reader.read(ctx, r.file, l.bytes);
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
