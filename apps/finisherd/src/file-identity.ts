// One file's identity across two `stat`s, for the "replaced while checked" tests: device and inode
// as **bigint** (`stat(…, { bigint: true })`). Number `ino`/`dev` lose precision past 2^53, which
// NTFS file ids pass (the Windows PC run at a5ca841a: 65 of 400 new files collided), so two
// different files could compare equal.

/** A `stat`'s identity fields, as bigint. */
export interface FileIdentity {
  readonly dev: bigint;
  readonly ino: bigint;
}

/** Whether two bigint stats name the same file. */
export function sameFile(a: FileIdentity, b: FileIdentity): boolean {
  return a.dev === b.dev && a.ino === b.ino;
}
