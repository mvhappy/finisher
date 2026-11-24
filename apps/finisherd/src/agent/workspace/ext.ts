// A placed file's extension (plan 7G Decision 9): what its bytes are, as fin-probe's `sniff`
// reads the first of them, never only what the agent named it. The name's own extension is kept
// when it is one of the format's spellings (`jpeg` for a JPEG, `mov` for an ISO-BMFF file);
// otherwise the format's own one is used (`photo.jpg` holding a PNG is placed as `.png`).
import { open } from "node:fs/promises";
import { extname } from "node:path";
import type { Probe } from "@finisher/contracts";

type AssetKind = Probe["kind"];

const HEAD = 64;

/** The format's spellings, its own first: from the first bytes, as `fin-probe`'s `sniff` decides. */
function spellings(head: Buffer, kind: AssetKind): readonly string[] {
  const at = (i: number, magic: string | readonly number[]) => {
    const m = typeof magic === "string" ? Buffer.from(magic, "latin1") : Buffer.from(magic);
    return head.length >= i + m.length && head.subarray(i, i + m.length).equals(m);
  };
  const box = head.subarray(4, 8).toString("latin1");
  if (["ftyp", "moov", "mdat", "wide", "free", "skip"].includes(box)) {
    return at(8, "qt  ") || box !== "ftyp" ? ["mov", "mp4", "m4v", "m4a"] : ["mp4", "mov", "m4v", "m4a"];
  }
  if (at(0, [0x1a, 0x45, 0xdf, 0xa3])) return head.includes("webm", 0, "latin1") ? ["webm", "mkv", "mka"] : ["mkv", "mka", "webm"];
  if (at(0, [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])) return ["png"];
  if (at(0, [0xff, 0xd8, 0xff])) return ["jpg", "jpeg"];
  if (at(0, "RIFF") && at(8, "WEBP")) return ["webp"];
  if (at(0, "RIFF") && at(8, "WAVE")) return ["wav", "wave"];
  if (at(0, "FORM") && (at(8, "AIFF") || at(8, "AIFC"))) return ["aiff", "aif", "aifc"];
  if (at(0, "caff")) return ["caf"];
  if (at(0, "fLaC")) return ["flac"];
  if (at(0, "OggS")) return ["ogg", "oga", "opus"];
  if (at(0, "PK\x03\x04")) return ["lottie"];
  if (at(0, "ttcf")) return ["ttc"];
  if (at(0, "OTTO")) return ["otf"];
  if (at(0, [0, 1, 0, 0]) || at(0, "true")) return ["ttf"];
  if (kind === "svg") return ["svg"];
  if (kind === "lut") return ["cube"];
  // What is left the probe took for audio (`ID3`, an MPEG frame).
  if (kind === "media") return ["mp3"];
  return [];
}

/** The placed name's extension for the staged copy `staged` of `kind`, named `name` by the agent. */
export async function placedExt(staged: string, kind: AssetKind, name: string): Promise<string> {
  const fh = await open(staged, "r");
  const head = Buffer.alloc(HEAD);
  try {
    const { bytesRead } = await fh.read(head, 0, HEAD, 0);
    const forms = spellings(head.subarray(0, bytesRead), kind);
    const own = extname(name).slice(1).toLowerCase();
    return forms.includes(own) ? own : (forms[0] ?? "");
  } finally {
    await fh.close();
  }
}
