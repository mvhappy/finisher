// The pinned Codex feature list per OS (#861, judge ruling on #832, comment 17561).
//
// `vendor/codex/<version>/features.txt` is the `features list` of the Linux build, the default
// section (macOS's is the same). Codex's Windows build differs in a few rows (it turns
// `secret_auth_storage` on), so `features.win32.txt` holds the rows that differ there, in the same
// `name  stage  default` form: the Windows section is the default one with those rows replaced
// or added. Linux and macOS read the default section alone, and stay strict: a row the Windows
// section lists is no excuse for them. `pnpm codex:pin` writes only the host's section
// (`scripts/codex-pin.mjs`, which reads the same split).
import { existsSync, readFileSync } from "node:fs";

/** The row's name, or `undefined` for a blank line. */
const nameOf = (line: string): string | undefined => line.trim().split(/\s+/)[0] || undefined;

/**
 * `base` (a `features list` output) with each row of `overrides` replacing the row of its name,
 * or appended when `base` has none; the order of `base` kept.
 */
export function mergeFeatureRows(base: string, overrides: string): string {
  const over = new Map<string, string>();
  for (const line of overrides.replace(/\r\n/g, "\n").split("\n")) {
    const name = nameOf(line);
    if (name !== undefined) over.set(name, line);
  }
  const used = new Set<string>();
  const rows: string[] = [];
  for (const line of base.replace(/\r\n/g, "\n").split("\n")) {
    const name = nameOf(line);
    if (name === undefined) continue;
    const row = over.get(name);
    if (row !== undefined) used.add(name);
    rows.push(row ?? line);
  }
  for (const [name, row] of over) if (!used.has(name)) rows.push(row);
  return rows.length === 0 ? "" : `${rows.join("\n")}\n`;
}

/** The feature list of `os` from the snapshot folder `dir`: `features.txt`, with the Windows overrides on Windows. */
export function featuresFor(dir: URL, os: NodeJS.Platform): string {
  const base = readFileSync(new URL("features.txt", dir), "utf8");
  const over = new URL("features.win32.txt", dir);
  return os === "win32" && existsSync(over) ? mergeFeatureRows(base, readFileSync(over, "utf8")) : base;
}
