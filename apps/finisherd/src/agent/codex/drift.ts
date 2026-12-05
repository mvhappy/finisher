// The drift policy against the vendored protocol (#874, judge decisions of 2026-11-30; replaces
// 010df00f3's version rule): detection asks the user's Codex for its own protocol schema
// (`codex app-server generate-json-schema --experimental --out <dir>`, the bundle sessions speak:
// they initialize with `experimentalApi`), kept per binary identity, and diffs it
// (`schema-diff.ts`) against `vendor/codex/<pin>/schema-experimental/`:
// - **identical**: runs, silently, whatever version it reports;
// - **only additive** (new methods, optional fields, enum values outside approval and sandbox
//   types): runs with the `untestedVersion` warning and a session notice once per version per
//   server, both naming what was added;
// - **any change to an approval or sandbox message**: refused `PROVIDER_VERSION {reason:
//   "approvalOrSandbox", changed}`, naming the types;
// - **any removal or incompatible change** elsewhere: refused `PROVIDER_VERSION {reason:
//   "incompatible", changed}`;
// - **no schema** (the CLI has no such command, fails, or writes no bundle): refused
//   `PROVIDER_VERSION {reason: "noSchema"}`.
// The version is reported in each message; it decides nothing.
import { closeSync, constants, fstatSync, lstatSync, mkdtempSync, openSync, readFileSync, readSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import { type FileIdentity, sameFile } from "../../file-identity.ts";
import { diffCodexSchema } from "./schema-diff.ts";

const HARNESS = "codex";
/** The bundle file the schema directory holds. */
export const SCHEMA_BUNDLE = "codex_app_server_protocol.schemas.json";
/** The largest bundle read (0.167.0's is about 0.9 MB): a larger one is no schema. */
export const BUNDLE_CAP = 16 * 1024 * 1024;
/** How many names a message lists before "and N more". */
const LISTED = 8;

const REPO = fileURLToPath(new URL("../../../../../", import.meta.url));
const references = new Map<string, unknown>();

/** The vendored bundle of `pinned` (`vendor/codex/<pinned>/schema-experimental/`), read once. */
export function referenceSchema(pinned: string): unknown {
  let r = references.get(pinned);
  if (r === undefined) {
    r = JSON.parse(readFileSync(join(REPO, "vendor/codex", pinned, "schema-experimental", SCHEMA_BUNDLE), "utf8")) as unknown;
    references.set(pinned, r);
  }
  return r;
}

/** `names` for a message: the first `LISTED`, then how many more. */
export const listed = (names: readonly string[]): string => (names.length <= LISTED ? names.join(", ") : `${names.slice(0, LISTED).join(", ")} and ${names.length - LISTED} more`);

/** What detection does with a Codex whose schema is `candidate` (module docs). */
export type SchemaVerdict = { readonly added: readonly string[] } | { readonly problem: FinError };

const fix = (pinned: string) => `install Codex ${pinned} (\`npm install -g @openai/codex@${pinned}\`), or a Finisher tested with this Codex`;

export function codexSchemaVerdict(reference: unknown, candidate: unknown, version: string, pinned: string): SchemaVerdict {
  const bundle = typeof candidate === "object" && candidate !== null && typeof (candidate as { definitions?: unknown }).definitions === "object" ? candidate : undefined;
  if (bundle === undefined) {
    return {
      problem: finError("PROVIDER_VERSION", `Codex ${version} did not give its protocol schema (codex app-server generate-json-schema), so Finisher cannot check it against ${pinned}, the version it is tested with`, { harness: HARNESS, version, pinned, reason: "noSchema" }, fix(pinned)),
    };
  }
  const d = diffCodexSchema(reference, bundle);
  if (d.sensitive.length > 0) {
    return {
      problem: finError(
        "PROVIDER_VERSION",
        `Codex ${version} changes approval or sandbox messages against ${pinned}, the version this Finisher is tested with: ${listed(d.sensitive)}`,
        { harness: HARNESS, version, pinned, reason: "approvalOrSandbox", changed: d.sensitive },
        fix(pinned),
      ),
    };
  }
  if (d.incompatible.length > 0) {
    return {
      problem: finError(
        "PROVIDER_VERSION",
        `Codex ${version} removes or changes protocol Finisher reads against ${pinned}, the version it is tested with: ${listed(d.incompatible)}`,
        { harness: HARNESS, version, pinned, reason: "incompatible", changed: d.incompatible },
        fix(pinned),
      ),
    };
  }
  return { added: d.added };
}

// Answers kept per binary identity (`detect.ts`'s key: path, device, inode, mtime, size).
const kept = new Map<string, Promise<unknown>>();

/** Forgets the kept schemas (`invalidateCodexDetection`). */
export function invalidateSchemaCache(): void {
  kept.clear();
}

/** Forgets the schema kept for `key` (the file changed since it was checked). */
export function forgetSchema(key: string): void {
  kept.delete(key);
}

/** Whether a schema is kept for `key` (detection opens no sandbox for it then). */
export const schemaKnown = (key: string | undefined): boolean => key !== undefined && kept.has(key);

/** `source`'s answer for the binary `key` names, asked once per identity (none: every time). */
export function schemaFor(key: string | undefined, source: () => Promise<unknown>): Promise<unknown> {
  if (key === undefined) return source().catch(() => undefined);
  let r = kept.get(key);
  if (r === undefined) {
    r = source().catch(() => undefined);
    kept.set(key, r);
    // A failed read is not kept: the next detection asks again.
    void r.then((v) => {
      if (v === undefined && kept.get(key) === r) kept.delete(key);
    });
  }
  return r;
}

/** A test's seams inside `readBundle`: a hook between the folder's check and the bundle's open (a race), and the OS. */
export interface ReadBundleRace {
  readonly beforeOpen?: () => void;
  readonly platform?: NodeJS.Platform;
}

/**
 * The bundle `dir` holds, parsed, or `undefined` (reviews of f8ae69812 and ec8451e37). Node has no
 * `openat`, so the folder is held open and the file is proven to be in it:
 * - the folder is opened itself (`O_DIRECTORY|O_NOFOLLOW`) and its descriptor's status must be a
 *   folder this user owns, mode 0700, and (`made`) the one `schemaDir` made (identities as
 *   bigint: NTFS file ids pass 2^53, where Number ids of two folders can be equal, #228);
 * - the bundle is opened by its path without following a link and without blocking, and its
 *   descriptor's status must be a regular file this user owns, with one link (never another file
 *   linked in), of at most `cap` bytes;
 * - then the path is looked up again: the folder there must still be the held one and the name in
 *   it must still be the opened file, so a folder swapped in between is caught;
 * - the bundle is read through its descriptor with a bounded read.
 * On Windows (review of 61e61238c) a folder cannot be opened and its mode bits only mirror the
 * read-only attribute, so the folder is checked by its status instead (a folder, the one
 * `schemaDir` made under the sandbox's own workspace) with no mode or owner check, and the rest
 * holds: a regular file with one link (NTFS counts them) within the cap, and the path proven to
 * name the same folder and file after the open.
 * Anything else (missing, a link, a FIFO or device, another folder, too large, not JSON) is no schema.
 */
export function readBundle(dir: string, made?: FileIdentity, cap: number = BUNDLE_CAP, race?: ReadBundleRace): unknown {
  const posix = (race?.platform ?? process.platform) !== "win32";
  const uid = posix ? process.getuid?.() : undefined;
  let dfd: number | undefined;
  let fd: number | undefined;
  try {
    // POSIX: the folder held open; Windows: its status (no folder descriptor there).
    if (posix) dfd = openSync(dir, constants.O_RDONLY | (constants.O_DIRECTORY ?? 0) | (constants.O_NOFOLLOW ?? 0));
    const d = dfd !== undefined ? fstatSync(dfd, { bigint: true }) : lstatSync(dir, { bigint: true });
    if (!d.isDirectory()) return undefined;
    if (posix && ((d.mode & 0o777n) !== 0o700n || (uid !== undefined && d.uid !== BigInt(uid)))) return undefined;
    if (made !== undefined && !sameFile(d, made)) return undefined;
    race?.beforeOpen?.();
    const name = join(dir, SCHEMA_BUNDLE);
    fd = openSync(name, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
    const st = fstatSync(fd, { bigint: true });
    if (!st.isFile() || st.size > BigInt(cap)) return undefined;
    // One link on every OS (review of 8f5231eb5): libuv reads NTFS's link count on Windows too.
    if (st.nlink !== 1n || (posix && uid !== undefined && st.uid !== BigInt(uid))) return undefined;
    // The path again: still the held folder, and the name in it still the opened file.
    const again = lstatSync(dir, { bigint: true });
    const there = lstatSync(name, { bigint: true });
    if (!again.isDirectory() || !sameFile(again, d) || !sameFile(there, st)) return undefined;
    // One byte past the cap tells a file that grew since its status.
    const buf = Buffer.alloc(Math.min(Number(st.size), cap) + 1);
    let n = 0;
    for (;;) {
      const r = readSync(fd, buf, n, buf.length - n, null);
      if (r === 0) break;
      n += r;
      if (n > cap) return undefined;
    }
    return JSON.parse(buf.subarray(0, n).toString("utf8")) as unknown;
  } catch {
    return undefined;
  } finally {
    if (fd !== undefined) closeSync(fd);
    if (dfd !== undefined) closeSync(dfd);
  }
}

/** The arguments that make Codex write its schema into `dir`. */
export const schemaArgs = (dir: string): string[] => ["app-server", "generate-json-schema", "--experimental", "--out", dir];

/** A fresh folder for one schema run, under the sandbox's workspace (`mkdtemp`: mode 0700), and its identity. */
export function schemaDir(workspace: string): { readonly dir: string } & FileIdentity {
  const dir = mkdtempSync(join(workspace, "codex-schema-"));
  const st = lstatSync(dir, { bigint: true });
  return { dir, dev: st.dev, ino: st.ino };
}

/** What `runSchema` needs of a started process (`SandboxedChild`). */
export interface SchemaChild {
  readonly stdin: { end(): void };
  readonly stdout: { resume(): void };
  readonly stderr: { resume(): void };
  readonly exited: Promise<{ readonly code: number | null }>;
  kill(signal?: NodeJS.Signals): void;
}

/** Calls `fire` after `ms`; the function returned cancels it (detection's steps; a test fires it itself). */
export type DeadlineTimer = (ms: number, fire: () => void) => () => void;
export const systemTimer: DeadlineTimer = (ms, fire) => clearTimeout.bind(undefined, setTimeout(fire, ms));

/**
 * The schema the started `codex app-server generate-json-schema … --out <made.dir>` wrote, once it
 * exits 0 within `ms` on `after` (`readBundle`); else `undefined` (no such command, a failure, a
 * timeout: the child is killed).
 */
export async function runSchema(child: SchemaChild, made: { readonly dir: string } & FileIdentity, ms: number, after: DeadlineTimer = systemTimer): Promise<unknown> {
  child.stdin.end();
  child.stdout.resume();
  child.stderr.resume();
  let cancel = () => {};
  const late = new Promise<"timeout">((resolve) => (cancel = after(ms, () => resolve("timeout"))));
  const r = await Promise.race([child.exited.catch(() => ({ code: null })), late]);
  cancel();
  if (r === "timeout") {
    child.kill("SIGKILL");
    await child.exited.catch(() => undefined);
    return undefined;
  }
  return r.code === 0 ? readBundle(made.dir, made) : undefined;
}
