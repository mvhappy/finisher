// The bytes an `asset.add` adds, for `where.bytesOver` (spec 7 §7.2; #785). A commit never reads
// an added file: the store records the op's `location` and `fingerprint`, and every read of the
// asset later checks the file against that fingerprint (`fingerprintMatches`, fin-probe's
// `fingerprint_matches`). So the bytes a commit adds are the content its fingerprint names, not
// whatever lies at the path when the rule looks: an agent could add a small file, pass the rule,
// and swap in a large one with the large one's fingerprint before the commit lands.
//
// The size is therefore measured through the fingerprint: the file is opened once and its size
// taken from that handle's own stat, then the op's fingerprint is checked against the same handle
// at that size. Every fingerprint folds in the size (`fp1`/`fp2` hash it with the samples, `blake3`
// hashes every byte), so a match means the committed content is exactly that many bytes, whatever
// the file does afterwards. Anything else is a size that cannot be known (`undefined`), which a
// `deny` or `ask` with `bytesOver` treats as holding (fails closed): another fingerprint, a value
// that is not one, a file that is not regular, unreadable or gone, a `blake3` value over
// `MAX_ASSET_URL_BYTES` (read whole into memory; such values follow only a sampled collision).
//
// A path is `stat`ed before it is opened, and opened without blocking, as an original is
// (`asset-url.ts`): opening a FIFO or a device has effects of its own. The calls run under the
// shared limiter for originals (#218, `ORIGINAL_FS`), so a dead mount answers `MEDIA_BUSY`, here an
// unknown size, instead of holding the decision.
import { constants } from "node:fs";
import { type FileHandle, open, stat } from "node:fs/promises";
import { fingerprintMatches, MAX_ASSET_URL_BYTES } from "../media/asset-url.ts";
import { ORIGINAL_FS, type OriginalFs } from "../media/original-fs.ts";

const NO_BLOCK = constants.O_RDONLY | (constants.O_NONBLOCK ?? 0) | (constants.O_NOCTTY ?? 0);

/**
 * The size in bytes of the content `fingerprint` names, read from the file at `path`; `undefined`
 * when the file there is not that content or cannot be read (module docs).
 */
export async function fingerprintedSize(path: string, fingerprint: unknown, fs: OriginalFs = ORIGINAL_FS): Promise<number | undefined> {
  if (typeof fingerprint !== "string") return undefined;
  try {
    const named = await fs.call(path, () => stat(path));
    if (!named.isFile()) return undefined;
    return await fs.call(
      path,
      async () => {
        let fh: FileHandle | undefined;
        try {
          fh = await open(path, NO_BLOCK);
          const held = await fh.stat({ bigint: true });
          if (!held.isFile()) return undefined;
          return (await fingerprintMatches(fingerprint, fh, held.size, held.mtimeNs, { maxWholeBytes: MAX_ASSET_URL_BYTES })) ? Number(held.size) : undefined;
        } finally {
          await fh?.close().catch(() => {});
        }
      },
      { kind: "read" },
    );
  } catch {
    return undefined;
  }
}
