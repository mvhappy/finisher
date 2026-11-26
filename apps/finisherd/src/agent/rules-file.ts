// Writing a project's shared `finisher.rules.json` (`localize.ts`) and its remembered rules,
// `finisher.remembered.json` (`remember.ts`, `localize.ts`; #678): the file read as it is, never
// through a link or a FIFO (`INVALID_REQUEST {reason: notRegular}`), at most `RULES_FILE_MAX`
// bytes; its JSON changed and written back whole to a temporary file beside it, renamed over it
// (atomic replace, the file's mode kept). Errors name the file, the caller's `field` and say what
// else it could do (`instead`).
import { createHash } from "node:crypto";
import { chmodSync, closeSync, constants, fstatSync, lstatSync, openSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { ulid } from "../control/ulid.ts";
import { finError } from "../errors.ts";
import { CONFLICTED_FIX, hasConflictMarkers, PORTABLE_KEY, REMEMBERED_FILE, REMEMBERED_VERSION } from "./remembered-file.ts";
import { RULES_FILE, RULES_FILE_MAX } from "./trust.ts";

/** Who writes, for its errors: the request field, and a fix's alternative (`, or remember with projectLocal`). */
export interface RulesFileUse {
  readonly field: string;
  readonly instead: string;
  /** The file written (default `finisher.rules.json`). */
  readonly file?: string;
}

export const isObject = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

const name = (u: RulesFileUse) => u.file ?? RULES_FILE;
export const unreadable = (u: RulesFileUse) => finError("INVALID_REQUEST", `${name(u)} cannot be read`, { field: u.field, reason: "unreadable" }, `fix or remove ${name(u)}${u.instead}`);
export const notRegular = (u: RulesFileUse) => finError("INVALID_REQUEST", `${name(u)} is not a regular file (a symlink, a folder or a FIFO)`, { field: u.field, reason: "notRegular" }, `replace ${name(u)} with a plain file${u.instead}`);
/** `INVALID_REQUEST {reason: fileFull}`: the file is (or would be) past `RULES_FILE_MAX`. */
export const fileFull = (u: RulesFileUse, would = false) =>
  finError("INVALID_REQUEST", `${name(u)} ${would ? "would pass" : "is larger than"} ${RULES_FILE_MAX} bytes`, { field: u.field, reason: "fileFull" }, `remove rules from the file${u.instead}`);
/** `INVALID_REQUEST {reason: conflicted}`: the file holds git conflict markers, never written over. */
const conflicted = (u: RulesFileUse) => finError("INVALID_REQUEST", `${name(u)} holds git conflict markers`, { field: u.field, reason: "conflicted" }, `${CONFLICTED_FIX} in ${name(u)}${u.instead}`);
/** `INVALID_REQUEST {reason: invalidRules}`: the file is not `{"rules": [...]}`. */
export const notRules = (u: RulesFileUse) => finError("INVALID_REQUEST", `${name(u)} is not a rules file`, { field: u.field, reason: "invalidRules" }, `fix ${name(u)}${u.instead}`);

/** Never follow a link, never block on a FIFO (both 0 where the platform has none). */
const OPEN_FLAGS = constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0);

/** The file as it is: its bytes and mode, `undefined` when there is none; a non-regular file is refused. */
export function readRulesFile(path: string, u: RulesFileUse): { bytes: Buffer; mode: number } | undefined {
  try {
    if (!lstatSync(path).isFile()) throw notRegular(u);
  } catch (e) {
    const code = (e as { code?: unknown }).code;
    if (code === "ENOENT") return undefined;
    throw code === "INVALID_REQUEST" ? e : unreadable(u);
  }
  let fd: number;
  try {
    fd = openSync(path, OPEN_FLAGS);
  } catch (e) {
    throw (e as { code?: unknown }).code === "ELOOP" ? notRegular(u) : unreadable(u);
  }
  try {
    const st = fstatSync(fd);
    if (!st.isFile()) throw notRegular(u);
    if (st.size > RULES_FILE_MAX) throw fileFull(u);
    return { bytes: readFileSync(fd), mode: st.mode & 0o7777 };
  } catch (e) {
    throw (e as { code?: unknown }).code === "INVALID_REQUEST" ? e : unreadable(u);
  } finally {
    closeSync(fd);
  }
}

/** The rules file's JSON (`undefined`: not a rules file). */
export function parsedRules(bytes: Buffer): Record<string, unknown> & { rules: unknown[] } | undefined {
  let j: unknown;
  try {
    j = JSON.parse(bytes.toString("utf8"));
  } catch {
    return undefined;
  }
  return isObject(j) && Array.isArray(j.rules) ? (j as Record<string, unknown> & { rules: unknown[] }) : undefined;
}

/** The file's bytes as the server writes them: two-space JSON and a newline. */
export const encodeRules = (j: unknown) => Buffer.from(`${JSON.stringify(j, null, 2)}\n`, "utf8");

/** The known keys of a remembered entry, first on its line; any other follows in its order (a key that reads as an array index, `"1"`, goes first: JSON key order in JavaScript). */
const ENTRY_KEYS = ["id", "effect", "command"];
/** One entry as compact JSON: an object's known keys first; anything else as it is. */
function entryLine(e: unknown): string {
  if (!isObject(e)) return JSON.stringify(e);
  const keys = [...ENTRY_KEYS.filter((k) => Object.hasOwn(e, k)), ...Object.keys(e).filter((k) => !ENTRY_KEYS.includes(k))];
  return JSON.stringify(Object.fromEntries(keys.map((k) => [k, e[k]])));
}
const sha256 = (s: string) => createHash("sha256").update(s, "utf8").digest("hex");
/** A list's lines, ordered by sha256 of the entry's id (of its line when it has no string id), stably. */
function listLines(list: readonly unknown[]): string {
  const lines = list.map((e) => {
    const line = entryLine(e);
    return { line, key: sha256(isObject(e) && typeof e.id === "string" ? e.id : line) };
  });
  lines.sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
  return lines.map((l, i) => `${i === 0 ? "" : ","}${l.line}\n`).join("");
}

/**
 * `finisher.remembered.json`'s bytes as the server writes them (#687 Q9): valid JSON, one entry per
 * line so that git merges concurrent remembers line by line. `{"version":…,"rules":[`, each entry
 * of `rules` compact on its own line (keys `id`, `effect`, `command` first, then any other in its
 * order), a leading comma on every line but the first, `],"portable":[`, the portable entries the
 * same way, `]`; then every other top-level key as `,"<key>":<compact JSON>` on its own line (a
 * `portable` that is no list first, as it is), `}` and a newline. Each list is ordered by sha256
 * of the entry's id, so two machines' new entries usually land in different gaps. U+2028, U+2029
 * and U+0085 are written escaped, so no tool reads a line break inside an entry. Idempotent; the
 * JSON reads back the same up to entry order (and a `portable` list made up when there was none).
 */
export function encodeRemembered(j: Record<string, unknown> & { rules: readonly unknown[] }): Buffer {
  const held = j[PORTABLE_KEY];
  const portable = held === undefined ? [] : held;
  const head = `{${j.version === undefined ? "" : `"version":${JSON.stringify(j.version)},`}"rules":[\n${listLines(j.rules)}]`;
  const lists = Array.isArray(portable) ? `,${JSON.stringify(PORTABLE_KEY)}:[\n${listLines(portable)}]\n` : `\n,${JSON.stringify(PORTABLE_KEY)}:${JSON.stringify(portable)}\n`;
  const rest = Object.keys(j)
    .filter((k) => k !== "version" && k !== "rules" && k !== PORTABLE_KEY && j[k] !== undefined)
    .map((k) => `,${JSON.stringify(k)}:${JSON.stringify(j[k])}\n`)
    .join("");
  return Buffer.from(`${head}${lists}${rest}}\n`.replace(/[\u2028\u2029\u0085]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`), "utf8");
}

/** Writes `bytes` over `path` atomically, with `mode`: a temporary file beside it, then a rename. */
export function replaceFile(path: string, bytes: Buffer, mode: number): void {
  const tmp = `${path}.${process.pid}.${ulid()}.tmp`;
  try {
    writeFileSync(tmp, bytes, { flag: "wx", mode });
    // The mode as it was, whatever the umask.
    chmodSync(tmp, mode);
    renameSync(tmp, path);
  } catch (e) {
    rmSync(tmp, { force: true });
    throw e;
  }
}

/** A new file's mode. */
export const NEW_MODE = 0o644;

/**
 * `finisher.remembered.json`'s bytes with `entries` appended to its `rules` and `portable` to its
 * `portable` list (`remembered-file.ts`; #687 P1), every other key kept: a new file is
 * `{"version": 1, "rules": [...]}` (with `portable` when it has some); one that is not rules, or of
 * another version (a newer server's: `INVALID_REQUEST {reason: unknownVersion}`) or holding git
 * conflict markers (`conflicted`, #687 Q9) is never overwritten, nor, for a portable entry, one
 * whose `portable` is no list (`invalidRules`). Written as `encodeRemembered` lays it out.
 */
export function withRemembered(bytes: Buffer | undefined, entries: readonly Record<string, unknown>[], u: RulesFileUse, portable: readonly Record<string, unknown>[] = []): Buffer {
  const more = portable.length === 0 ? {} : { [PORTABLE_KEY]: [...portable] };
  if (bytes === undefined) return encodeRemembered({ version: REMEMBERED_VERSION, rules: [...entries], ...more });
  // A merge left unresolved is never written over (`conflicted`, #687 Q9).
  if (hasConflictMarkers(bytes)) throw conflicted(u);
  const j = parsedRules(bytes);
  if (j === undefined) throw notRules(u);
  if (j.version !== REMEMBERED_VERSION) {
    throw finError("INVALID_REQUEST", `${REMEMBERED_FILE} is not version ${REMEMBERED_VERSION} (a newer server wrote it?)`, { field: u.field, reason: "unknownVersion" }, `remember on a newer server, or fix ${REMEMBERED_FILE}${u.instead}`);
  }
  const held = j[PORTABLE_KEY];
  // A `portable` that is no list is never written over (a rules entry still goes in, the key kept as it is).
  if (portable.length > 0 && held !== undefined && !Array.isArray(held)) throw notRules(u);
  return encodeRemembered({ ...j, rules: [...j.rules, ...entries], ...(portable.length === 0 ? {} : { [PORTABLE_KEY]: [...((held as unknown[] | undefined) ?? []), ...portable] }) });
}

/** A remembered file's JSON without the entry `id` in `rules` or `portable` (every other key kept), or undefined: it holds none. */
export function withoutEntry(j: Record<string, unknown> & { rules: unknown[] }, id: string): (Record<string, unknown> & { rules: unknown[] }) | undefined {
  const drop = (list: unknown[]) => list.filter((r) => !(isObject(r) && r.id === id));
  const rules = drop(j.rules);
  const held = j[PORTABLE_KEY];
  const portable = Array.isArray(held) ? drop(held) : undefined;
  if (rules.length === j.rules.length && (portable === undefined || portable.length === (held as unknown[]).length)) return undefined;
  return { ...j, rules, ...(portable === undefined ? {} : { [PORTABLE_KEY]: portable }) };
}
