// Types of `media-originals.js` (re-exported by `index.d.ts`): whether a file is a manifest's
// recorded original (#583).

/** What a manifest records of an original (`OriginalFile` without its path): `mtimeNs` decimal, `fileId` base64. */
export interface RecordedOriginal {
  readonly size?: number;
  readonly mtimeNs?: string;
  readonly fileId?: string | null;
}

/**
 * #583: whether the file at `path` (absolute) is the one `recorded` describes, judged by the look
 * worker's own opener (fin-library's `open_absolute`: its directory the root, the file opened
 * without following a link, its size, mtime and whole file id compared, on its directory's
 * volume, a cloud placeholder never hydrated). On the libuv pool. Never rejects: a record the
 * worker could not use (no `size` or `mtimeNs`), a relative path, a link, a placeholder or another
 * file resolve `false`.
 */
export declare function originalMatches(path: string, recorded: RecordedOriginal): Promise<boolean>;
