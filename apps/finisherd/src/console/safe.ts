// Text from a registry or a publisher is shown to the owner on the approval screen, so it must
// not be able to rewrite that screen (review M1 of Tasks 10 and 12): a terminal obeys escape
// sequences (clear, move the cursor, retitle the window, hide a line with `\r`), and a
// bidirectional override makes `evil.exe` read `exe.live`.
import { CONTROL_CHARS } from "../plugins/host/log.ts";

/**
 * `value` as one plain line: a tab is two spaces; every other control (escape, carriage return,
 * newline, the 8-bit CSI, DEL), format (zero-width, tag) and bidirectional-formatting character
 * is shown as `\u{…}`, never passed on, so it cannot act on the terminal or hide text, and a
 * change that only swaps one stays visible. A zero-width joiner and non-joiner stay (Persian and
 * Indic words need them). The same set `fin plugin plan` escapes. Everything the console prints
 * that a registry, a publisher or a package wrote goes through it (names, titles, summaries,
 * licences, permission details, ids, versions, paths).
 */
export const safe = (value: unknown): string =>
  String(value).replace(CONTROL_CHARS, (c) => (c === "\t" ? "  " : `\\u{${(c.codePointAt(0) ?? 0).toString(16)}}`));
