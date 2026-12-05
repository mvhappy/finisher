// Server-data location, local socket path and the `finisherd.json` discovery file.
import { createHash } from "node:crypto";
import { chmodSync, lstatSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { join, resolve } from "node:path";
import { PROTOCOL_VERSION } from "@finisher/contracts";
import { checkPrivateDir, checkServerDataLocal, makePrivateDir } from "@finisher/fin-node";
import { harnessDirOf, type PreviewHarnessOptions } from "./http/harness.ts";
import { renameOverSync } from "./fs-replace.ts";
import { realPathNative } from "./real-path.ts";

export const SERVER_VERSION = "0.0.0";

/** Plan decision 6: `FIN_SERVER_DATA`, else the per-OS application data directory. */
export function defaultServerData(
  env: NodeJS.ProcessEnv = process.env,
  platform: NodeJS.Platform = process.platform,
  home: string = homedir(),
): string {
  if (env.FIN_SERVER_DATA) return resolve(env.FIN_SERVER_DATA);
  if (platform === "darwin") return join(home, "Library", "Application Support", "Finisher");
  if (platform === "win32") return join(env.LOCALAPPDATA ?? join(home, "AppData", "Local"), "Finisher");
  return join(env.XDG_DATA_HOME || join(home, ".local", "share"), "finisher");
}

/**
 * Plan decision 5 (5A Task 2: in `run/`): `<server-data>/run/fin.sock`, or on Windows the named pipe
 * `\\.\pipe\finisher-<username>` for the default server-data. Pipe names are global per
 * machine rather than per directory, so any other server-data gets its own pipe
 * `finisher-<username>-<hash>` (12 hex chars of SHA-256 of the lower-cased path): otherwise a
 * second server-data (tests, a temp dir) would collide with the default server's pipe.
 * Clients find the actual name in `finisherd.json`.
 */
export function socketPath(
  serverData: string,
  platform: NodeJS.Platform = process.platform,
  defaultDir: string = defaultServerData({ ...process.env, FIN_SERVER_DATA: undefined }, platform),
  username: string = userInfo().username,
): string {
  if (platform !== "win32") return join(serverData, "run", "fin.sock");
  const pipe = `\\\\.\\pipe\\finisher-${username}`;
  const key = (dir: string) => dir.replace(/[\\/]+$/, "").toLowerCase();
  if (key(serverData) === key(defaultDir)) return pipe;
  return `${pipe}-${createHash("sha256").update(key(serverData)).digest("hex").slice(0, 12)}`;
}

export interface CliArgs {
  readonly serverData: string;
  /** Developer mode (sp8b Task 11): one unpacked `@dev/<name>` plugin for this run. */
  readonly pluginDir?: string;
  /** 6F Decision 24: `--preview-harness <dir>`, `--preview-harness-remote` (test tooling; off by default). */
  readonly previewHarness?: PreviewHarnessOptions;
}

export function parseArgs(argv: ReadonlyArray<string>, env: NodeJS.ProcessEnv = process.env): CliArgs {
  let serverData: string | undefined;
  let pluginDir: string | undefined;
  let harness: string | undefined;
  let harnessRemote = false;
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--server-data") {
      const value = argv[++i];
      if (!value) throw new Error("--server-data needs a directory");
      serverData = resolve(value);
    } else if (arg?.startsWith("--server-data=")) {
      serverData = resolve(arg.slice("--server-data=".length));
    } else if (arg === "--plugin-dir") {
      const value = argv[++i];
      if (!value) throw new Error("--plugin-dir needs a directory");
      pluginDir = resolve(value);
    } else if (arg?.startsWith("--plugin-dir=")) {
      pluginDir = resolve(arg.slice("--plugin-dir=".length));
    } else if (arg === "--preview-harness" || arg?.startsWith("--preview-harness=")) {
      const value = arg === "--preview-harness" ? argv[++i] : arg.slice("--preview-harness=".length);
      if (!value) throw new Error("--preview-harness needs a directory");
      harness = resolve(value);
      harnessDirOf(harness);
    } else if (arg === "--preview-harness-remote") {
      harnessRemote = true;
    } else {
      throw new Error(`unknown argument: ${arg}`);
    }
  }
  if (harnessRemote && harness === undefined) throw new Error("--preview-harness-remote needs --preview-harness <dir>");
  const previewHarness = harness === undefined ? undefined : { dir: harness, ...(harnessRemote ? { remote: true } : {}) };
  return { serverData: serverData ?? defaultServerData(env), ...(pluginDir === undefined ? {} : { pluginDir }), ...(previewHarness === undefined ? {} : { previewHarness }) };
}

/**
 * Contents of `<server-data>/finisherd.json` (mode 0600). No secret since 5A Task 6: a WebSocket
 * needs a one-time ticket minted over a proved connection, not a token from this file.
 */
export interface ServerInfo {
  readonly pid: number;
  readonly wsPort: number;
  readonly socket: string;
  readonly protocolVersion: number;
  /** The environment id (`control.db` `meta`, 5A). */
  readonly envId: string;
  /** Whether the server records diagnostics now (plan D, Decision 23: `fin` sends nothing when false). */
  readonly diagnostics: { readonly enabled: boolean };
}

export function infoPath(serverData: string): string {
  return join(serverData, "finisherd.json");
}

/** A startup failure with a stable code; `main` prints `finisherd: <code>: <message>`. */
export class ServerStartError extends Error {
  readonly code: string;
  readonly details: Record<string, unknown>;
  /** What the person can do about it, in words (no command line). */
  readonly fix: string | undefined;
  constructor(code: string, message: string, details: Record<string, unknown> = {}, fix?: string) {
    super(message);
    this.code = code;
    this.details = details;
    this.fix = fix;
  }
}

/**
 * Any startup failure as a `ServerStartError`: our own and fin-node's (`SERVER_RUNNING`,
 * `SERVER_START_FAILED`) keep their code; anything else (EACCES, ENOTDIR, …) becomes
 * `SERVER_START_FAILED` with the original code in `details.cause`.
 */
export function startFailure(e: unknown): ServerStartError {
  if (e instanceof ServerStartError) return e;
  const err = e as { code?: unknown; message?: unknown; details?: unknown; finNode?: unknown; name?: unknown } | null;
  const message = typeof err?.message === "string" ? err.message : String(e);
  if (err?.finNode === true && typeof err.code === "string") {
    const fix = (err as { fix?: unknown }).fix;
    return new ServerStartError(err.code, message, (err.details as Record<string, unknown>) ?? {}, typeof fix === "string" ? fix : undefined);
  }
  const cause = typeof err?.code === "string" ? err.code : typeof err?.name === "string" ? err.name : "unknown";
  return new ServerStartError("SERVER_START_FAILED", message, { cause });
}

/**
 * Creates `dir` (0700; on Windows a protected owner-only DACL) or checks an existing one: it
 * must be a real directory (not a symlink) owned by this user. On Unix group/other permissions
 * are stripped; on Windows a DACL that lets anyone else in is `SERVER_DATA_UNSAFE` (fin-node
 * `checkPrivateDir`: no `Everyone`, `Users`, `Authenticated Users` or other account).
 */
export function ensurePrivateDir(dir: string, platform: NodeJS.Platform = process.platform): void {
  let created = false;
  try {
    lstatSync(dir);
  } catch (e) {
    if ((e as { code?: unknown }).code !== "ENOENT") throw e;
    mkdirSync(dir, { recursive: true, mode: 0o700 });
    created = true;
  }
  const st = lstatSync(dir);
  if (st.isSymbolicLink()) throw new ServerStartError("SERVER_DATA_UNSAFE", `${dir} is a symlink`);
  if (!st.isDirectory()) throw new ServerStartError("SERVER_DATA_UNSAFE", `${dir} is not a directory`);
  if (platform === "win32") {
    if (created) makePrivateDir(dir);
    const report = checkPrivateDir(dir);
    if (!report.ok) {
      throw new ServerStartError(
        "SERVER_DATA_UNSAFE",
        `${dir} can be opened by other accounts on this computer`,
        { path: dir, problems: report.problems },
        "finisherd keeps its keys and its control database here, so only your account may open this folder. " +
          "It probably inherits access for Users or Everyone from the folder it is in. " +
          "Move the server data to a folder only you can open (the default is in your local application data), " +
          "or remove the other accounts from this folder's security settings and turn off inheritance.",
      );
    }
    return;
  }
  if (process.getuid && st.uid !== process.getuid()) {
    throw new ServerStartError("SERVER_DATA_UNSAFE", `${dir} is owned by uid ${st.uid}, not this user`);
  }
  if (st.mode & 0o077) chmodSync(dir, 0o700);
}

/**
 * The server-data directory itself (see `ensurePrivateDir`), first refused with
 * `SERVER_DATA_NOT_LOCAL` before anything is created when it (its nearest existing ancestor,
 * symlinks resolved) is not on a known local filesystem, unless `FIN_ALLOW_NONLOCAL_SERVER_DATA=1`
 * (review #4: SQLite's WAL and the server's OS locks need a local disk).
 */
export function ensureServerData(serverData: string, platform: NodeJS.Platform = process.platform): void {
  checkServerDataLocal(serverData);
  ensurePrivateDir(serverData, platform);
}

/**
 * Server data as the file system spells it (#870), taken once at start after it exists. On
 * Windows the native real path (`GetFinalPathNameByHandleW`: each component in its on-disk case,
 * the drive letter upper-cased, links resolved); the JS `realpathSync` keeps the typed case. A
 * contained worker's fin-shm requires a file's final path to be the path it was handed, exactly
 * past the volume, so every path the host builds under server data (jobs and their `in/`, `out/`
 * and `tmp/`, warm workers, grants, plugin calls) starts from this one. Elsewhere unchanged: those
 * names are case-sensitive, and the openers there resolve no final path; what finisherd compares
 * or hands a worker is resolved by `realPathNative` there too (#228).
 */
export function canonicalServerData(
  serverData: string,
  platform: NodeJS.Platform = process.platform,
  real: (p: string) => string = realPathNative,
): string {
  return platform === "win32" ? real(serverData) : serverData;
}

/** Writes the discovery file atomically: a private `<file>.<pid>.tmp` (0600, `wx`) renamed into place. */
export function writeServerInfo(serverData: string, info: Omit<ServerInfo, "protocolVersion">): ServerInfo {
  const full: ServerInfo = { ...info, protocolVersion: PROTOCOL_VERSION };
  const file = infoPath(serverData);
  const tmp = `${file}.${process.pid}.tmp`;
  rmSync(tmp, { force: true });
  writeFileSync(tmp, `${JSON.stringify(full, null, 2)}\n`, { mode: 0o600, flag: "wx" });
  // Retried on Windows while a reader (`fin`, a client finding the server) holds the old one (#228).
  try {
    renameOverSync(tmp, file);
  } catch (e) {
    rmSync(tmp, { force: true });
    throw e;
  }
  return full;
}

/**
 * finisherd's settings, `<server-data>/settings.json`, re-read while the server runs:
 * - `fonts.autoFetch` (default `true`): fetch the fonts projects pin without being asked
 *   (plan 4C Decision 34). `false` leaves fetching to `fin fonts fetch`; so does
 *   `FIN_FONTS_OFFLINE=1`, whatever this says.
 */
export interface Settings {
  readonly fonts: { readonly autoFetch: boolean };
}

export const DEFAULT_SETTINGS: Settings = { fonts: { autoFetch: true } };

export function settingsPath(serverData: string): string {
  return join(serverData, "settings.json");
}

/** What an unusable `settings.json` means before any good read: fetch nothing unasked. */
export const UNREADABLE_SETTINGS: Settings = { fonts: { autoFetch: false } };

/**
 * The settings: defaults for a missing file. A present file that can't be used (unreadable,
 * invalid or truncated JSON — an editor mid-save, a trailing comma — or a wrongly typed value)
 * keeps `last`, the last good settings, or before any is known `UNREADABLE_SETTINGS`, so a bad
 * save never switches fetching on; `error` says why the file was not used.
 */
export function readSettings(serverData: string, last?: Settings): { settings: Settings; error?: string } {
  const fallback = last ?? UNREADABLE_SETTINGS;
  let text: string;
  try {
    text = readFileSync(settingsPath(serverData), "utf8");
  } catch (e) {
    const code = (e as { code?: unknown }).code;
    return code === "ENOENT" ? { settings: DEFAULT_SETTINGS } : { settings: fallback, error: String(e) };
  }
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch (e) {
    return { settings: fallback, error: (e as Error).message };
  }
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) {
    return { settings: fallback, error: "settings must be a JSON object" };
  }
  const fonts = (raw as { fonts?: unknown }).fonts;
  if (fonts !== undefined && (fonts === null || typeof fonts !== "object" || Array.isArray(fonts))) {
    return { settings: fallback, error: "fonts must be an object" };
  }
  const autoFetch = (fonts as { autoFetch?: unknown } | undefined)?.autoFetch;
  if (autoFetch !== undefined && typeof autoFetch !== "boolean") {
    return { settings: fallback, error: "fonts.autoFetch must be true or false" };
  }
  return { settings: { fonts: { autoFetch: autoFetch ?? DEFAULT_SETTINGS.fonts.autoFetch } } };
}

/**
 * `settings.json` `media.cacheMaxGiB` (6B-1 plan Decision 12): the media cache's cap in GiB, a
 * number above 0 (fractions allowed). Absent (or no file): `cacheMaxGiB` is undefined and the
 * cache uses its default, `min(50 GiB, 15 % of the volume)`. A present file that cannot be
 * used, or a value that is not a positive number, is `error` (the caller keeps what it has).
 */
export function readMediaSettings(serverData: string): { cacheMaxGiB?: number; error?: string } {
  let raw: unknown;
  try {
    raw = JSON.parse(readFileSync(settingsPath(serverData), "utf8"));
  } catch (e) {
    return (e as { code?: unknown }).code === "ENOENT" ? {} : { error: (e as Error).message ?? String(e) };
  }
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) return { error: "settings must be a JSON object" };
  const media = (raw as { media?: unknown }).media;
  if (media === undefined) return {};
  if (media === null || typeof media !== "object" || Array.isArray(media)) return { error: "media must be an object" };
  const gib = (media as { cacheMaxGiB?: unknown }).cacheMaxGiB;
  if (gib === undefined) return {};
  if (typeof gib !== "number" || !Number.isFinite(gib) || gib <= 0) return { error: "media.cacheMaxGiB must be a number of GiB above 0" };
  return { cacheMaxGiB: gib };
}

/**
 * `settings.json` `analysis.models.autoFetch` (8C Decision 11, owner question 5 (a)): fetch the
 * models an analysis needs without being asked (default `true`). `false` makes a missing model
 * `MODEL_MISSING` with the fetch command as its fix. A present file that cannot be used, or a
 * value that is not a boolean, is `error` (the caller keeps what it has, or before any good
 * read fetches nothing unasked).
 */
export function readAnalysisSettings(serverData: string): { autoFetch?: boolean; error?: string } {
  let raw: unknown;
  try {
    raw = JSON.parse(readFileSync(settingsPath(serverData), "utf8"));
  } catch (e) {
    return (e as { code?: unknown }).code === "ENOENT" ? { autoFetch: true } : { error: (e as Error).message ?? String(e) };
  }
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) return { error: "settings must be a JSON object" };
  const analysis = (raw as { analysis?: unknown }).analysis;
  if (analysis === undefined) return { autoFetch: true };
  if (analysis === null || typeof analysis !== "object" || Array.isArray(analysis)) return { error: "analysis must be an object" };
  const models = (analysis as { models?: unknown }).models;
  if (models === undefined) return { autoFetch: true };
  if (models === null || typeof models !== "object" || Array.isArray(models)) return { error: "analysis.models must be an object" };
  const on = (models as { autoFetch?: unknown }).autoFetch;
  if (on === undefined) return { autoFetch: true };
  if (typeof on !== "boolean") return { error: "analysis.models.autoFetch must be true or false" };
  return { autoFetch: on };
}

/**
 * `settings.json`'s raw `privacy` section (plan D, Decision 8): `privacy` is what the file
 * holds (`undefined` when the file or the key is absent); `error` says why a present file can't
 * be used (unreadable, invalid JSON, not an object), which keeps the last good privacy
 * settings, or before any is known means recording nothing. The section's own validation
 * (`on`/`off`, ranges) is the journal's, with the same last-good rule.
 */
export function readPrivacy(serverData: string): { privacy?: unknown; error?: string; missing?: true } {
  let text: string;
  try {
    text = readFileSync(settingsPath(serverData), "utf8");
  } catch (e) {
    return (e as { code?: unknown }).code === "ENOENT" ? { missing: true } : { error: String(e) };
  }
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch (e) {
    return { error: (e as Error).message };
  }
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) return { error: "settings must be a JSON object" };
  return { privacy: (raw as { privacy?: unknown }).privacy };
}

/**
 * The `privacy` argument of fin-node's `Journal.open`/`applySettings`: the section's JSON,
 * `null` when absent, or text that is not JSON for an unusable file (the journal then keeps
 * the last good settings, or records nothing before any).
 */
export function privacyArg(read: { privacy?: unknown; error?: string; missing?: true }): string | null {
  if (read.error !== undefined) return "<unusable settings.json>";
  return read.privacy === undefined ? null : JSON.stringify(read.privacy);
}

/**
 * `settings.json` `server.origins`: browser origins (besides the server's own) allowed to open
 * the WebSocket (spec §4.3). Each entry is normalised (`new URL(o).origin`); entries that are
 * not origins are skipped. A missing or unusable file allows none.
 */
export function readOrigins(serverData: string): ReadonlyArray<string> {
  let raw: unknown;
  try {
    raw = JSON.parse(readFileSync(settingsPath(serverData), "utf8"));
  } catch {
    return [];
  }
  const origins = (raw as { server?: { origins?: unknown } } | null)?.server?.origins;
  if (!Array.isArray(origins)) return [];
  const out: string[] = [];
  for (const o of origins) {
    if (typeof o !== "string") continue;
    try {
      const origin = new URL(o).origin;
      if (origin !== "null") out.push(origin);
    } catch {
      // not an origin
    }
  }
  return out;
}

/**
 * `readOrigins`, read again only when `settings.json` changes (its mtime, size or inode): the
 * upgrade check runs before any authentication, so it must not read a file per attempt
 * (review of Task 6, finding 8). A file that cannot be stat'ed is no origins.
 */
export function cachedOrigins(serverData: string, read: (serverData: string) => ReadonlyArray<string> = readOrigins): () => ReadonlyArray<string> {
  let key: string | undefined;
  let value: ReadonlyArray<string> = [];
  return () => {
    let now: string;
    try {
      const st = statSync(settingsPath(serverData), { bigint: true });
      now = `${st.mtimeNs}:${st.size}:${st.ino}`;
    } catch {
      now = "missing";
    }
    if (now !== key) {
      key = now;
      value = now === "missing" ? [] : read(serverData);
    }
    return value;
  };
}

export function removeServerInfo(serverData: string): void {
  rmSync(infoPath(serverData), { force: true });
}
