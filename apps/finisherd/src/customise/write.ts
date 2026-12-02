// The layer writes of `customise.set` (8I Task 10; plugins-first-class §4.2, §4.6, §4.8). Each
// layer is written where it lives and as its owner writes it, one key at a time, every other key
// kept; a document that does not read is never overwritten (a hand edit is not lost):
//
// - `server`: `<server-data>/server/customise.json`, temporary file then rename, 0600, fsynced
//   (as `settings-write.ts` writes `settings.json`); `SETTINGS_INVALID` / `SETTINGS_WRITE_FAILED`.
// - `user`: the `customise` key of `settings.json`, only through `patchSection` (finisherd is
//   the only program that writes that file; every other key is kept).
// - `local`: the project's row in the `customise` chain (`store.ts`; an empty document removes it).
// - `project`: `finisher.customise.json` beside the project, read and written in the path worker
//   (`agent/path-files.ts` `readFileAsk`/`writeFileAsk`, as `agent/remember.ts` writes
//   `finisher.remembered.json`): never through a link (`notRegular`), only while the file is still
//   what was read (`changed`), the mode kept. Its trust moves to the new `customiseHash` only if the
//   project was trusted with the old one (fc §4.8, as `remember: project` does, agent §7.3), by a
//   compare-and-set (`RuleStore.moveCustomiseTrust`), so a trust decision made meanwhile stands;
//   otherwise it stays where it was, so the written file applies once a person trusts it.
//
// Review fixes (T10): writes to one target (a project's file, its `local` row, the server file,
// the user layer) run one after another in this process, so two edits never both read the same
// old document. At most `QUEUE_MAX` wait per target (past it `INVALID_REQUEST {field: layer,
// reason: busy}`); one whose caller left before its turn (`signal`) never starts, and one that
// started finishes with its `commit` (the audit) inside the same turn, so nothing is written
// unaudited; a waiter whose caller leaves frees its slot at once. A project's write checks that
// its folder still holds that project (`finisher.project.json`'s id) inside the write's own job,
// right before the comparison and again before the rename (`path-files.ts`; the window from that
// last check to the rename stays, as for the file itself): a stale index entry never sends it into
// another project. A reply past the worker's deadline is an unknown outcome: the file holding the
// new bytes means it landed (trust moved, audited), anything else is `late`; an edit changes only its own field and keeps everything else as read; and a write
// whose output its layer's reader could not read back (`CONFIG_FILE_MAX`) is refused
// `INVALID_REQUEST {field: value, reason: fileFull}` before anything changes.

import { closeSync, fsyncSync, mkdirSync, openSync, readFileSync, renameSync, rmSync, writeSync } from "node:fs";
import { dirname, join } from "node:path";
import { CONFIG_FILE_MAX, hashOf } from "../agent/file-cache.ts";
import type { FileGot, WriteAsk, Wrote } from "../agent/path-files.ts";
import { LATE } from "../agent/path-job.ts";
import { pathWorker } from "../agent/path-worker.ts";
import { NEW_MODE } from "../agent/rules-file.ts";
import { finError } from "../errors.ts";
import { parseDoc } from "./doc.ts";
import { serverCustomisePath } from "./paths.ts";
import { PROJECT_CUSTOMISE_FILE, parseProjectFile, type ProjectFileRead, projectFileState } from "./project-file.ts";
import type { Checked, Target } from "./set-check.ts";
import type { CustomiseStore } from "./store.ts";
import type { SnapshotPack } from "./types.ts";

type Raw = Record<string, unknown>;

/** `settings-write.ts` `patchSection` with a function patch and a size cap (passed in: it loads the native module through `config.ts`). */
export type PatchSection = (serverData: string, section: string, patch: (current: Readonly<Raw>) => Readonly<Raw>, check?: (merged: Raw | undefined, file: string) => void, maxBytes?: number) => unknown;

/** The path worker's read and write of the project file (tests call `path-files.ts` directly). */
export interface ProjectFileIo {
  readonly read: (path: string, max: number) => Promise<FileGot | "late">;
  readonly write: (w: WriteAsk) => Promise<Wrote | "late">;
}

export interface WriterDeps {
  readonly serverData: string;
  readonly store: Pick<CustomiseStore, "local" | "setLocal">;
  readonly patchSection: PatchSection;
  /** The folder of a project (open, else indexed). */
  readonly dirOf: (projectId: string) => string | undefined;
  /** The project's trust: read, and moved by compare-and-set (`RuleStore.moveCustomiseTrust`). */
  readonly trust: { trustOf(projectId: string): { readonly customiseHash?: string } | undefined; moveCustomiseTrust(projectId: string, from: string, to: string): boolean };
  readonly files?: ProjectFileIo;
}

/** What a project write did to the file and its trust. */
export interface Written {
  readonly customiseHash?: string;
  readonly trustMoved?: boolean;
}

/** Writes waiting (or running) per target at most. */
export const QUEUE_MAX = 16;
/** `finisher.project.json` (`chain/resolve.ts` `PROJECT_FILE_MAX`): what a project's folder names itself. */
const PROJECT_JSON = "finisher.project.json";
const PROJECT_JSON_MAX = 64 * 1024;

/** How a write is run: dropped if `signal` aborted before its turn; `commit` runs in its turn once it wrote. */
export interface WriteRun {
  readonly signal?: AbortSignal;
  readonly commit?: (w: Written) => void;
}

/** How long the project file's read and write may take in the path worker (ms), as `remember`'s. */
const PROJECT_FILE_MS = 10_000;

const isObject = (v: unknown): v is Raw => typeof v === "object" && v !== null && !Array.isArray(v);

/** `raw` with `target` set to `value` (`null` removes it, and the objects it leaves empty). */
export function edited(raw: Readonly<Raw>, target: Target, value: unknown): Raw {
  const out: Raw = { ...raw };
  const put = (obj: Raw, key: string, v: unknown): Raw => {
    const next = { ...obj };
    if (v === null) delete next[key];
    else next[key] = v;
    return next;
  };
  const setOrDrop = (key: string, obj: Raw) => {
    if (Object.keys(obj).length === 0) delete out[key];
    else out[key] = obj;
  };
  if (target.where === "values") setOrDrop("values", put(isObject(raw.values) ? raw.values : {}, target.key, value));
  else if (target.where === "profiles") setOrDrop("profiles", put(isObject(raw.profiles) ? raw.profiles : {}, "active", value));
  else {
    const names = isObject(raw.names) ? raw.names : {};
    const kind = put(isObject(names[target.kind]) ? (names[target.kind] as Raw) : {}, target.short, value);
    setOrDrop("names", Object.keys(kind).length === 0 ? put(names, target.kind, null) : { ...names, [target.kind]: kind });
  }
  return out;
}

const settingsInvalid = (file: string, why: string) => finError("SETTINGS_INVALID", `${file} cannot be updated: ${why}`, { file, reason: why }, `fix or remove ${file} by hand, then retry`);
/** The output would be larger than its layer's reader reads (`CONFIG_FILE_MAX`): refused, nothing written. */
const fileFull = (layer: string, size: number, projectId?: string) =>
  finError("INVALID_REQUEST", `customise.set: the ${layer} layer would be ${size} bytes, more than the ${CONFIG_FILE_MAX} its reader reads`, { field: "value", reason: "fileFull", layer, max: CONFIG_FILE_MAX, ...(projectId === undefined ? {} : { projectId }) }, "remove other entries of that layer first");

const projectRefused = (projectId: string, reason: string, why: string) =>
  finError("INVALID_REQUEST", `${PROJECT_CUSTOMISE_FILE} cannot be written: ${why}`, { field: "layer", reason, projectId }, reason === "changed" || reason === "late" ? "retry" : `fix or remove ${PROJECT_CUSTOMISE_FILE}, then retry`);

/** `text` written over `file`: a temporary file beside it (0600, fsynced), then a rename. */
function replacePrivate(file: string, text: string): void {
  const dir = dirname(file);
  const tmp = `${file}.${process.pid}.tmp`;
  try {
    mkdirSync(dir, { recursive: true, mode: 0o700 });
    rmSync(tmp, { force: true });
    const fd = openSync(tmp, "wx", 0o600);
    try {
      writeSync(fd, text);
      fsyncSync(fd);
    } finally {
      closeSync(fd);
    }
    renameSync(tmp, file);
    if (process.platform !== "win32") {
      const d = openSync(dir, "r");
      try {
        fsyncSync(d);
      } finally {
        closeSync(d);
      }
    }
  } catch (e) {
    rmSync(tmp, { force: true });
    const cause = (e as { code?: unknown } | null)?.code;
    throw finError("SETTINGS_WRITE_FAILED", `${file} could not be written: ${(e as Error)?.message ?? String(e)}`, { file, ...(typeof cause === "string" ? { cause } : {}) }, `check that ${file} and its folder are writable, then retry`);
  }
}

/** The path worker's own read and write (`remember.ts`'s jobs). */
const workerIo: ProjectFileIo = {
  read: async (path, max) => {
    const job = { workspace: "", platform: process.platform, files: { asks: [{ path, regular: true as const, max }], racyMs: 0 } };
    const answer = await pathWorker().run(job, process.platform, undefined, PROJECT_FILE_MS);
    return answer === LATE || answer.files?.[0] === undefined ? "late" : answer.files[0];
  },
  write: async (w) => {
    const answer = await pathWorker().run({ workspace: "", platform: process.platform, writeFile: w }, process.platform, undefined, PROJECT_FILE_MS);
    return answer === LATE || answer.wrote === undefined ? "late" : answer.wrote;
  },
};

export class LayerWriter {
  readonly #d: WriterDeps;
  /** Each target's last write: the next waits for it (one server process: no two edits read the same old document). */
  readonly #turns = new Map<string, Promise<unknown>>();
  /** Writes waiting or running per target. */
  readonly #pending = new Map<string, number>();

  constructor(d: WriterDeps) {
    this.#d = d;
  }

  /** How many writes wait for (or run on) `layer`'s target (`projectId` for `local` and `project`). */
  queued(layer: Checked["layer"], projectId?: string): number {
    return this.#pending.get(layer === "server" || layer === "user" ? layer : `${layer}:${projectId}`) ?? 0;
  }

  /** Writes `c` (checked by `set-check.ts`); `packs` are the snapshot's, for the profile a project file names. */
  write(c: Checked, projectId: string | undefined, packs: ReadonlyArray<SnapshotPack>, by: string, run: WriteRun = {}): Promise<Written> {
    const target = c.layer === "server" || c.layer === "user" ? c.layer : `${c.layer}:${projectId}`;
    const pending = this.#pending.get(target) ?? 0;
    if (pending >= QUEUE_MAX) {
      return Promise.reject(finError("INVALID_REQUEST", `customise.set: ${QUEUE_MAX} writes already wait for this layer`, { field: "layer", reason: "busy", layer: c.layer, max: QUEUE_MAX, ...(projectId === undefined ? {} : { projectId }) }, "retry in a moment"));
    }
    this.#pending.set(target, pending + 1);
    // Its slot is freed once: when it ends, or as soon as its caller leaves before its turn.
    let held = true;
    let started = false;
    const free = () => {
      if (!held) return;
      held = false;
      const left = (this.#pending.get(target) ?? 1) - 1;
      if (left <= 0) this.#pending.delete(target);
      else this.#pending.set(target, left);
    };
    run.signal?.addEventListener("abort", () => (started ? undefined : free()), { once: true });
    const turn = (this.#turns.get(target) ?? Promise.resolve()).then(async () => {
      // The caller left before this write's turn: it never starts.
      if (run.signal?.aborted === true) throw finError("INVALID_REQUEST", "customise.set: the caller left before the write started", { field: "layer", reason: "cancelled" });
      started = true;
      const written = await this.#write(c, projectId, packs, by);
      run.commit?.(written);
      return written;
    });
    const tail = turn.catch(() => undefined);
    this.#turns.set(target, tail);
    void tail.then(() => {
      free();
      if (this.#turns.get(target) === tail) this.#turns.delete(target);
    });
    return turn;
  }

  async #write(c: Checked, projectId: string | undefined, packs: ReadonlyArray<SnapshotPack>, by: string): Promise<Written> {
    switch (c.layer) {
      case "server":
        this.#server(c);
        return {};
      case "user":
        this.#user(c);
        return {};
      case "local":
        this.#local(c, projectId!, by);
        return {};
      case "project":
        return this.#project(c, projectId!, packs);
    }
  }

  #server(c: Checked): void {
    const file = serverCustomisePath(this.#d.serverData);
    let raw: unknown = {};
    try {
      raw = JSON.parse(readFileSync(file, "utf8"));
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      if (code !== "ENOENT") throw settingsInvalid(file, e instanceof SyntaxError ? `it is not valid JSON (${e.message})` : String(code ?? e));
    }
    const next = edited(this.#readable(raw, file), c.target, c.value);
    const text = `${JSON.stringify(next, null, 2)}\n`;
    const size = Buffer.byteLength(text);
    if (size > CONFIG_FILE_MAX) throw fileFull("server", size);
    replacePrivate(file, text);
  }

  #user(c: Checked): void {
    this.#d.patchSection(
      this.#d.serverData,
      "customise",
      (current) => {
        const next = edited(this.#readable(current, "settings.json customise"), c.target, c.value);
        // Only the field the edit touched (`null`: it removed it); every other one stays as read.
        const field = c.target.where;
        return { [field]: next[field] ?? null };
      },
      (merged, file) => void this.#readable(merged ?? {}, file),
      CONFIG_FILE_MAX,
    );
  }

  #local(c: Checked, projectId: string, by: string): void {
    const row = this.#d.store.local(projectId);
    if (row !== undefined && "invalid" in row) throw finError("INVALID_REQUEST", `this project's local layer does not read: ${row.invalid}`, { field: "layer", reason: "unreadable", projectId });
    // The row as stored, every field kept (a newer server's too); only the target changes.
    const next = edited(row === undefined ? {} : (JSON.parse(row.text) as Raw), c.target, c.value);
    parseDoc(next, "local");
    this.#d.store.setLocal(projectId, next, by);
  }

  async #project(c: Checked, projectId: string, packs: ReadonlyArray<SnapshotPack>): Promise<Written> {
    const dir = this.#d.dirOf(projectId);
    if (dir === undefined) throw finError("PROJECT_NOT_FOUND", "no such project on this server", { projectId }, "open the project first");
    const path = join(dir, PROJECT_CUSTOMISE_FILE);
    const io = this.#d.files ?? workerIo;
    const got = await io.read(path, CONFIG_FILE_MAX);
    if (got === "late") throw projectRefused(projectId, "late", "its folder does not answer");
    if ("notRegular" in got) throw projectRefused(projectId, "notRegular", "not a regular file (a link, a folder or a FIFO)");
    if ("error" in got) throw projectRefused(projectId, got.error.startsWith("larger than") ? "fileFull" : "unreadable", got.error);
    let before: ProjectFileRead = { kind: "none" };
    let raw: Raw = {};
    let mode = NEW_MODE;
    if (!("absent" in got)) {
      if (got.bytes === undefined) throw projectRefused(projectId, "unreadable", "it could not be read");
      const bytes = Buffer.from(got.bytes.buffer, got.bytes.byteOffset, got.bytes.byteLength);
      try {
        const json = JSON.parse(bytes.toString("utf8")) as unknown;
        before = { kind: "file", bytes, doc: parseProjectFile(json) };
        raw = json as Raw;
      } catch (e) {
        throw projectRefused(projectId, "invalidCustomise", e instanceof Error ? e.message : String(e));
      }
      mode = got.mode;
    }
    const trusted = this.#d.trust.trustOf(projectId)?.customiseHash;
    const old = projectFileState(before, trusted, packs);
    const next = edited(raw, c.target, c.value);
    const bytes = Buffer.from(`${JSON.stringify(next, null, 2)}\n`);
    if (bytes.length > CONFIG_FILE_MAX) throw fileFull("project", bytes.length, projectId);
    const doc = parseProjectFile(next);
    // The folder's identity is checked in the write's own job, right before the comparison and again
    // before the rename (`path-files.ts` `writeFileAsk`): a stale index entry, or another project
    // taking the folder after this read, is refused there (`anotherProject`).
    const project = { file: join(dir, PROJECT_JSON), id: projectId, max: PROJECT_JSON_MAX };
    let wrote = await io.write({ path, bytes, mode, before: before.kind === "file" ? hashOf(before.bytes) : null, project });
    // A reply past the worker's deadline says nothing of the outcome: the file decides. Holding the
    // new bytes, the write landed (moved and audited as any); else it is refused `late`.
    if (wrote === "late") wrote = (await this.#landed(io, path, bytes)) ? { ok: true } : "late";
    if (wrote === "late") throw projectRefused(projectId, "late", "its folder does not answer");
    if ("anotherProject" in wrote) {
      throw finError("INVALID_REQUEST", `the folder recorded for project ${projectId} holds another project now (or none)`, { field: "projectId", reason: "anotherProject", projectId }, "open the project from where it is now, then retry");
    }
    if ("changed" in wrote) throw projectRefused(projectId, "changed", "it changed while it was being written");
    if ("error" in wrote) throw projectRefused(projectId, wrote.error === "not a regular file" ? "notRegular" : "unreadable", wrote.error);
    const customiseHash = projectFileState({ kind: "file", bytes, doc }, undefined, packs).customiseHash!;
    // Trusted with the old file (its hash, `none` for none): the trust follows the person's own write.
    // A compare-and-set: a trust decision made while the write ran stands.
    const trustMoved = trusted !== undefined && old.customiseHash !== undefined && trusted === old.customiseHash && this.#d.trust.moveCustomiseTrust(projectId, trusted, customiseHash);
    return { customiseHash, trustMoved };
  }

  /** Whether `path` holds exactly `bytes` now (read in the path worker, never through a link). */
  async #landed(io: ProjectFileIo, path: string, bytes: Buffer): Promise<boolean> {
    const got = await io.read(path, CONFIG_FILE_MAX);
    return got !== "late" && "bytes" in got && got.bytes !== undefined && hashOf(Buffer.from(got.bytes)) === hashOf(bytes);
  }

  /** `raw` as a layer document that reads (`doc.ts`), else `SETTINGS_INVALID`: it is never overwritten. */
  #readable(raw: unknown, file: string): Raw {
    try {
      parseDoc(raw, "customise");
    } catch (e) {
      throw settingsInvalid(file, e instanceof Error ? e.message : String(e));
    }
    return raw as Raw;
  }
}
