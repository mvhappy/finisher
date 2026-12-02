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
//   project was trusted with the old one (fc §4.8, as `remember: project` does, agent §7.3);
//   otherwise it stays where it was, so the written file applies once a person trusts it.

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

/** `settings-write.ts` `patchSection` with a function patch (passed in: it loads the native module through `config.ts`). */
export type PatchSection = (serverData: string, section: string, patch: (current: Readonly<Raw>) => Readonly<Raw>, check?: (merged: Raw | undefined, file: string) => void) => unknown;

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
  readonly trust: { trustOf(projectId: string): { readonly customiseHash?: string } | undefined; trustCustomise(projectId: string, customiseHash: string): unknown };
  readonly files?: ProjectFileIo;
}

/** What a project write did to the file and its trust. */
export interface Written {
  readonly customiseHash?: string;
  readonly trustMoved?: boolean;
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
  else if (target.where === "profiles") {
    if (value === null) delete out.profiles;
    else out.profiles = { ...(isObject(raw.profiles) ? raw.profiles : {}), active: value };
  } else {
    const names = isObject(raw.names) ? raw.names : {};
    const kind = put(isObject(names[target.kind]) ? (names[target.kind] as Raw) : {}, target.short, value);
    setOrDrop("names", Object.keys(kind).length === 0 ? put(names, target.kind, null) : { ...names, [target.kind]: kind });
  }
  return out;
}

const settingsInvalid = (file: string, why: string) => finError("SETTINGS_INVALID", `${file} cannot be updated: ${why}`, { file, reason: why }, `fix or remove ${file} by hand, then retry`);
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

  constructor(d: WriterDeps) {
    this.#d = d;
  }

  /** Writes `c` (checked by `set-check.ts`); `packs` are the snapshot's, for the profile a project file names. */
  async write(c: Checked, projectId: string | undefined, packs: ReadonlyArray<SnapshotPack>, by: string): Promise<Written> {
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
    replacePrivate(file, `${JSON.stringify(next, null, 2)}\n`);
  }

  #user(c: Checked): void {
    this.#d.patchSection(
      this.#d.serverData,
      "customise",
      (current) => {
        const next = edited(this.#readable(current, "settings.json customise"), c.target, c.value);
        // Every key of the section: the new value, or `null` for one the edit removed.
        return Object.fromEntries([...new Set([...Object.keys(current), ...Object.keys(next)])].map((k) => [k, next[k] ?? null]));
      },
      (merged, file) => void this.#readable(merged ?? {}, file),
    );
  }

  #local(c: Checked, projectId: string, by: string): void {
    const row = this.#d.store.local(projectId);
    if (row !== undefined && "invalid" in row) throw finError("INVALID_REQUEST", `this project's local layer does not read: ${row.invalid}`, { field: "layer", reason: "unreadable", projectId });
    const next = parseDoc(edited((row?.doc ?? {}) as Raw, c.target, c.value), "local");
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
    const doc = parseProjectFile(next);
    const wrote = await io.write({ path, bytes, mode, before: before.kind === "file" ? hashOf(before.bytes) : null });
    if (wrote === "late") throw projectRefused(projectId, "late", "its folder does not answer");
    if ("changed" in wrote) throw projectRefused(projectId, "changed", "it changed while it was being written");
    if ("error" in wrote) throw projectRefused(projectId, wrote.error === "not a regular file" ? "notRegular" : "unreadable", wrote.error);
    const customiseHash = projectFileState({ kind: "file", bytes, doc }, undefined, packs).customiseHash!;
    // Trusted with the old file (its hash, `none` for none): the trust follows the person's own write.
    const trustMoved = trusted !== undefined && trusted === old.customiseHash;
    if (trustMoved) this.#d.trust.trustCustomise(projectId, customiseHash);
    return { customiseHash, trustMoved };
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
