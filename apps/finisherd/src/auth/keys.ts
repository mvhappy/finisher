// The server's key files (plan 5A Decision 5, spec §4.1):
//
//   <server-data>/auth/   (0700; protected owner-only DACL on Windows)
//     local.key            `fin`'s key        — new at every start (Windows: granted through
//                          the logon SID alone, #189 option B)
//     console.key          the console's key  — new at every start (as `local.key`)
//     credential.master    derives agent/MCP credential keys — created once, kept until
//                          `finisherd auth rotate-master` (which ends every credential)
//     approval.key         keys agent approvals' `argsHash` (sub-project 7B, `agent/approvals.ts`)
//                          — created once at the agent runtime's start, never rotated
//   <server-data>/run/    (0700) only the Unix socket `fin.sock`
//
// Each file is base64url (no padding) of 32 random bytes plus `\n`, mode 0600, written to a
// temp file in the same private directory (so it inherits the DACL on Windows), fsynced,
// renamed over the old one, and the directory fsynced (`writeKeyFile`).
//
// Backups (review of Tasks 8–9, M3): on macOS `auth/` is excluded from Time Machine
// (the sticky `NSURLIsExcludedFromBackupKey` exclusion that moves with the folder) at every start. Windows File History backs up libraries and the profile's
// folders, which the default server data (`%LOCALAPPDATA%`) is not in; other backup tools and
// Linux have no standard switch, so the README tells the owner to leave `auth/` out. A
// `credential.master` restored from a backup, or an old `control.db` restored beside it,
// brings back credentials that were revoked after that backup: `finisherd auth rotate-master`
// ends them all. `rotateKeys` runs after the server lock and before any listener opens, so
// a key read from disk while a server listens is always that server's. Keys are never logged.
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import * as fs from "node:fs";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { sandboxProtectSecret } from "@finisher/fin-node";
import { Context } from "effect";
import { ensurePrivateDir, ServerStartError } from "../config.ts";
import { b64u, KEY_BYTES } from "./crypto.ts";

export interface Keys {
  readonly local: Buffer;
  readonly console: Buffer;
  readonly credentialMaster: Buffer;
}

export const KEY_FILES = { local: "local.key", console: "console.key", credentialMaster: "credential.master" } as const;

/** `<server-data>/auth`. */
export function authDir(serverData: string): string {
  return join(serverData, "auth");
}

/** `<server-data>/run`: the only server-data directory a sandbox may reach (spec §4.11). */
export function runDir(serverData: string): string {
  return join(serverData, "run");
}

const KEY_TEXT = /^[A-Za-z0-9_-]{43}\n?$/;

/** A key file's 32 bytes; throws (without echoing the contents) if it is malformed. */
export function readKeyFile(path: string): Buffer {
  const text = readFileSync(path, "utf8");
  const key = KEY_TEXT.test(text) ? b64u.decode(text.trimEnd()) : null;
  if (key === null || key.length !== KEY_BYTES) {
    throw new ServerStartError("KEY_FILE_INVALID", `${path} is not a key file (base64url of ${KEY_BYTES} bytes)`, { path });
  }
  return key;
}

const RETRYABLE = new Set(["EPERM", "EBUSY", "EACCES"]);

function sleepSync(ms: number): void {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

/** The `node:fs` calls a key write makes (tests inject a recording one). */
export interface KeyFs {
  openSync: typeof fs.openSync;
  /** Writes some of `data` (a short write is possible), returning how many bytes. */
  writeSync: (fd: number, data: Uint8Array) => number;
  fsyncSync: typeof fs.fsyncSync;
  closeSync: typeof fs.closeSync;
  renameSync: typeof fs.renameSync;
  rmSync: typeof fs.rmSync;
  chmodSync: typeof fs.chmodSync;
  /** Windows: the per-start secret DACL (default `sandboxProtectSecret`). */
  protectSecret?: (path: string) => void;
}

// Built field by field, never the `node:fs` module itself (#228): a test's strict `node:fs` mock
// throws on reading an export it lacks, and `protectSecret` is none of `node:fs`'s.
const REAL_FS: KeyFs = {
  openSync: fs.openSync,
  writeSync: (fd, data) => fs.writeSync(fd, data),
  fsyncSync: fs.fsyncSync,
  closeSync: fs.closeSync,
  renameSync: fs.renameSync,
  rmSync: fs.rmSync,
  chmodSync: fs.chmodSync,
};

/**
 * Writes `key` to `path` (0600) durably: a temp file in the same directory, written and
 * fsynced, renamed over `path` (retried on Windows sharing violations), then the directory
 * fsynced so the rename survives a crash. On Windows `fsync` is `FlushFileBuffers` on the
 * temp file's write descriptor; Node cannot open a directory for flushing there, and NTFS
 * journals the rename itself.
 */
export function writeKeyFile(path: string, key: Buffer, platform: NodeJS.Platform = process.platform, io: KeyFs = REAL_FS, secret = false): void {
  writePrivateFile(path, `${b64u.encode(key)}\n`, platform, io, secret);
}

/**
 * `writeKeyFile` for any text (`agent/cli/account.ts`'s state, `agent/provider-pid.ts`): a
 * temp file unique to this call, 0600 at every write, written whole (a short write is continued;
 * one that writes nothing fails), fsynced, renamed over `path` (retried on Windows), the
 * directory fsynced.
 */
export function writePrivateFile(path: string, text: string, platform: NodeJS.Platform = process.platform, io: KeyFs = REAL_FS, secret = false): void {
  const tmp = `${path}.${process.pid}.${randomBytes(6).toString("hex")}.tmp`;
  io.rmSync(tmp, { force: true });
  const fd = io.openSync(tmp, "wx", 0o600);
  try {
    // A per-start secret on Windows (#189 option B): the empty file is granted through this
    // process's logon SID alone before the key is written through `fd`, opened before.
    if (secret && platform === "win32") (io.protectSecret ?? sandboxProtectSecret)(tmp);
    const bytes = Buffer.from(text, "utf8");
    for (let done = 0; done < bytes.byteLength; ) {
      const n = io.writeSync(fd, bytes.subarray(done));
      if (!(n > 0)) throw new Error(`short write: ${done} of ${bytes.byteLength} bytes of ${path}`);
      done += n;
    }
    io.fsyncSync(fd);
  } catch (e) {
    io.closeSync(fd);
    io.rmSync(tmp, { force: true });
    throw e;
  }
  io.closeSync(fd);
  if (platform !== "win32") io.chmodSync(tmp, 0o600);
  for (let attempt = 0; ; attempt++) {
    try {
      io.renameSync(tmp, path);
      break;
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      if (platform !== "win32" || typeof code !== "string" || !RETRYABLE.has(code) || attempt >= 20) {
        io.rmSync(tmp, { force: true });
        throw e;
      }
      sleepSync(25);
    }
  }
  if (platform === "win32") return;
  const dir = io.openSync(dirname(path), "r");
  try {
    io.fsyncSync(dir);
  } finally {
    io.closeSync(dir);
  }
}

/**
 * Makes `auth/` and `run/` private, writes new `local.key` and `console.key`, and creates
 * `credential.master` if it is missing (a present but malformed master refuses the start:
 * replacing it would silently invalidate every credential). Returns the keys in memory.
 */
export function rotateKeys(serverData: string, io: KeyFs = REAL_FS): Keys {
  const auth = authDir(serverData);
  ensurePrivateDir(auth);
  ensurePrivateDir(runDir(serverData));
  const local = randomBytes(KEY_BYTES);
  const console = randomBytes(KEY_BYTES);
  // Granted through the server's logon SID alone on Windows (#189 option B): the restricted agent
  // CLI tree runs as the same user and cannot open them. `credential.master` persists across
  // logon sessions, so it keeps `auth/`'s owner-only DACL (spec 7 §25.4).
  writeKeyFile(join(auth, KEY_FILES.local), local, process.platform, io, true);
  writeKeyFile(join(auth, KEY_FILES.console), console, process.platform, io, true);
  const masterPath = join(auth, KEY_FILES.credentialMaster);
  let credentialMaster: Buffer;
  try {
    credentialMaster = readKeyFile(masterPath);
  } catch (e) {
    if ((e as { code?: unknown }).code !== "ENOENT") throw e;
    credentialMaster = randomBytes(KEY_BYTES);
    writeKeyFile(masterPath, credentialMaster, process.platform, io);
  }
  return { local, console, credentialMaster };
}

/** Runs a command (tests inject one); the exit status, `null` when it could not run. */
export type RunCommand = (command: string, args: ReadonlyArray<string>) => number | null;

const runCommand: RunCommand = (command, args) => {
  const r = spawnSync(command, args, { stdio: "ignore", timeout: 10_000 });
  return r.error === undefined ? r.status : null;
};

/** The attribute that holds macOS's sticky backup exclusion. */
const BACKUP_EXCLUDE_ATTR = "com.apple.metadata:com_apple_backup_excludeItem";
/** Its value, byte for byte what `tmutil addexclusion` writes: a binary plist of the string `com.apple.backupd`. */
export const BACKUP_EXCLUDE_HEX = "62706c69737430305f1011636f6d2e6170706c652e6261636b75706408000000000000010100000000000000010000000000000000000000000000001c";

/**
 * Keeps `dir` out of backups where the OS has a switch for it (module docs): on macOS the
 * sticky exclusion's attribute, written by `/usr/bin/xattr` (no administrator rights needed;
 * `tmutil isexcluded` reads it as excluded). Not `tmutil addexclusion`, which writes the same
 * attribute but takes 11 s on some hosts (it waits on backupd), and the start waited for it.
 * Never fails the start: a warning on stderr. Answers whether it was excluded.
 */
export function excludeFromBackups(dir: string, platform: NodeJS.Platform = process.platform, run: RunCommand = runCommand): boolean {
  if (platform !== "darwin") return false;
  if (run("/usr/bin/xattr", ["-wx", BACKUP_EXCLUDE_ATTR, BACKUP_EXCLUDE_HEX, dir]) === 0) return true;
  process.stderr.write(`finisherd: warning: cannot exclude ${dir} from Time Machine backups; leave it out of backups yourself\n`);
  return false;
}

/** The keys this server rotated at start (5A Task 3's handshake reads them). */
export class KeysTag extends Context.Service<KeysTag, Keys>()("finisherd/Keys") {}
