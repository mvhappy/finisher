// Whether a file is a manifest's recorded original (#583) over crates/fin-node/src/media/original_match.rs.
import { native } from "./native.js";

/** Whether `path` is the file `recorded` describes, as the look worker's opener judges it; see `media-originals.d.ts`. */
export async function originalMatches(path, recorded) {
  try {
    const r = { size: recorded.size, mtimeNs: recorded.mtimeNs, ...(recorded.fileId == null ? {} : { fileId: recorded.fileId }) };
    return await native.originalMatches(path, JSON.stringify(r));
  } catch {
    return false;
  }
}
