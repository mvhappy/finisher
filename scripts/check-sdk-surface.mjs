// The Rust SDK's recorded public set (arch D45, #311; `crates/fin-plugin-sdk/public-api.json`)
// is a history: entries already on the integration branch are never rewritten, only followed
// by new ones. `tests/public_api.rs` checks the set against the newest entry and the entries'
// order; this gate stops the one thing a check of the file alone cannot: dropping a name by
// editing an entry that already landed at the same host API. The range is
// `check-commit-messages.mjs`'s (`FIN_GATE_BASE`, else the integration branch), and the entries
// that count as landed are those at the merge base of it and the head (a branch made before
// the integration branch recorded a newer entry does not lack it). A merge base without the
// file passes; a head that deletes a recorded file fails.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";
import { range } from "./check-commit-messages.mjs";
import { rootArg } from "./walk.mjs";

export const FILE = "crates/fin-plugin-sdk/public-api.json";

/** The findings for `before` (the base's entries, or undefined) against `after` (the head's). */
export function compare(before, after) {
  if (before === undefined) return [];
  if (after === undefined) return [`the file is gone while ${(before.entries ?? []).length} entries had landed`];
  const a = before.entries ?? [];
  const b = after.entries ?? [];
  const out = [];
  for (let i = 0; i < a.length; i++) {
    if (!isDeepStrictEqual(a[i], b[i])) out.push(`entry ${i} (host API ${a[i]?.hostApi}) was rewritten or removed: landed entries are kept as they are; add a new entry instead`);
  }
  return out;
}

function show(root, rev) {
  const r = spawnSync("git", ["show", `${rev}:${FILE}`], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 });
  return r.status === 0 ? JSON.parse(r.stdout) : undefined;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const r = range(root);
  if (r.error !== undefined) {
    process.stderr.write(`SDK_SURFACE_BASE_UNAVAILABLE: ${r.error}\n`);
    process.exit(1);
  }
  const mb = spawnSync("git", ["merge-base", r.base, r.head], { cwd: root, encoding: "utf8" });
  if (mb.status !== 0) {
    process.stderr.write(`SDK_SURFACE_BASE_UNAVAILABLE: no merge base of ${r.base} and ${r.head}\n`);
    process.exit(1);
  }
  const after = show(root, r.head);
  const findings = compare(show(root, mb.stdout.trim()), after);
  for (const f of findings) process.stderr.write(`SDK_SURFACE_REWRITTEN: ${FILE}: ${f}\n`);
  if (findings.length > 0) process.exit(1);
  process.stdout.write(`sdk surface: ${after?.entries?.length ?? 0} recorded entries, none rewritten\n`);
}
