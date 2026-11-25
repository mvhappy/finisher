// How the catalog stores fingerprints (#643): an `fp2:` and 64 lowercase hex value takes 68
// bytes as text, and again in `files_fp`, which took a real catalog past its 1 KiB-per-file
// budget. So `files.fp` and `stages.fp` hold it as a 33-byte BLOB: kind tag 0x02, then the
// 32-byte digest. Any other value (a test's short one, uppercase hex) stays text as written,
// so the round trip is exact. The columns keep their declared TEXT type: TEXT affinity
// leaves a BLOB as it is.
// Readers select `fpText(col)`, writers bind through `FP_PARAM` (or `fpStored(expr)`), so the
// wire and API form stays text. Plain SQL built-ins, so any connection (a test's, a
// migration's) reads and writes it alike. Core step 4 converted the stored values; it inlines
// this encoding, since migrations are frozen. A new kind needs a new tag here and a step.

/** SQL: the stored form of text expression `x` (a column or `value`; `x` is evaluated more than once). */
export const fpStored = (x: string): string =>
  `CASE WHEN length(${x}) = 68 AND substr(${x}, 1, 4) = 'fp2:' AND NOT substr(${x}, 5) GLOB '*[^0-9a-f]*' ` +
  `THEN unhex('02' || substr(${x}, 5)) ELSE ${x} END`;

/** SQL: one bound text fingerprint (`?`), in its stored form. */
export const FP_PARAM = `(SELECT ${fpStored("v")} FROM (SELECT ? AS v))`;

/** SQL: the text form of stored column `c`. */
export const fpText = (c: string): string =>
  `CASE WHEN typeof(${c}) = 'blob' AND substr(${c}, 1, 1) = x'02' THEN 'fp2:' || lower(hex(substr(${c}, 2))) ELSE ${c} END`;
