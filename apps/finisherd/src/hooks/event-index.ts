// The hook engine's kept event index per project (Decision 5; `engine.ts` module docs,
// "Freshness and cost"): every dispatch `stat`s each server configuration file that applies
// (managed, user, the project's local layer) and compares their `(ino, size, mtime, ctime)`, the
// trusted hash, the project's folder and the plugins' digest with the index it keeps; anything
// changed resolves again through `HookConfig`.
//
// - **A trusted project's hooks file** (#781) is never stated or read on the event loop: its key
//   comes from the path worker (`HookConfig.head`), so such a project's index is a promise; on a
//   changed key the files its hooks name are read there too (`HookConfig.files`) before
//   `resolve`. Not read in time, the project's hooks are its `project.late` hooks (they block its
//   `blockingBefore` events), logged once until it answers again, and never kept.
// - **Not kept**: a file changed within `RACY_MS`, a trusted project file whose hooks do not apply
//   as trusted (`projectChanged`), a late resolution, and plugin rows that changed during it.
import type { HookEvent, HookLayer } from "@finisher/contracts";
import { RACY_MS } from "../agent/file-cache.ts";
import { type ConfiguredHook, type HookConfig, HOOKS_FILE } from "./config.ts";
import type { HookCredentialPort } from "./credential.ts";
import { type HookFiles, LATE_FILES } from "./project-read.ts";

/** A file's identity as the index keys it. */
export interface FileKey {
  readonly ino: number;
  readonly size: number;
  readonly mtimeMs: number;
  readonly ctimeMs: number;
}

export type EventIndex = ReadonlyMap<HookEvent, readonly ConfiguredHook[]>;

export interface EventIndexDeps {
  readonly config: HookConfig;
  readonly stat: (path: string) => FileKey | undefined;
  readonly plugins?: { digest(): string };
  readonly credentials?: Pick<HookCredentialPort, "retain">;
  readonly log?: (message: string) => void;
}

/** Kept indexes at most (past it the memo starts again). */
const MEMO_MAX = 1024;

export class EventIndexes {
  readonly #d: EventIndexDeps;
  readonly #memo = new Map<string, { readonly key: string; readonly index: EventIndex }>();
  /** Each slot's unreadable layers as its last resolution saw them (`HookEngine.stats`). */
  readonly unreadable = new Map<string, readonly HookLayer[]>();
  /** The projects whose hooks were late at their last resolution (said once until they answer). */
  readonly #late = new Set<string>();

  constructor(d: EventIndexDeps) {
    this.#d = d;
  }

  /** Whether `projectId`'s index is read in the path worker (its trusted hooks file applies): `of` then answers a promise. */
  async(projectId: string | undefined): boolean {
    return projectId !== undefined && this.#d.config.sources(projectId).dir !== undefined;
  }

  /** The event index of a project (or of the server layers alone), re-resolved when a key changed (module docs). */
  of(projectId: string | undefined): EventIndex | Promise<EventIndex> {
    const src = this.#d.config.sources(projectId);
    const now = Date.now();
    let racy = false;
    const parts: string[] = [src.trusted ?? "", src.dir ?? "", this.#d.plugins?.digest() ?? ""];
    for (const p of src.paths) {
      let st: FileKey | undefined;
      try {
        st = this.#d.stat(p);
      } catch (e) {
        parts.push(`error:${String((e as { code?: unknown }).code ?? e)}`);
        continue;
      }
      if (st === undefined) {
        parts.push("absent");
        continue;
      }
      parts.push(`${st.ino}:${st.size}:${st.mtimeMs}:${st.ctimeMs}`);
      if (Math.max(st.mtimeMs, st.ctimeMs) >= now - RACY_MS) racy = true;
    }
    if (projectId === undefined || src.dir === undefined) return this.#settle(projectId, parts, racy);
    return this.#read(projectId, parts, racy);
  }

  /** A trusted project's index: its hooks file's key from the path worker, then (changed) the rest (module docs). */
  async #read(projectId: string, parts: readonly string[], racy: boolean): Promise<EventIndex> {
    const head = await this.#d.config.head(projectId).catch(() => undefined);
    const key = [...parts, head?.key ?? "late"];
    const kept = this.#memo.get(projectId);
    if (head !== undefined && !head.late && kept?.key === key.join("\0")) return kept.index;
    const files = head === undefined ? LATE_FILES : ((await this.#d.config.files(projectId, head).catch(() => LATE_FILES)) ?? LATE_FILES);
    return this.#settle(projectId, key, racy || head?.racy === true, files);
  }

  #settle(projectId: string | undefined, parts: readonly string[], racy: boolean, files?: HookFiles): EventIndex {
    const slot = projectId ?? "";
    const key = parts.join("\0");
    const kept = this.#memo.get(slot);
    if (kept?.key === key && files?.late !== true) return kept.index;
    const resolved = this.#d.config.resolve(projectId, files);
    // The plugin rows changed between the key's digest and the resolution (a store folder went): not kept under that key (#192 review).
    const moved = (this.#d.plugins?.digest() ?? "") !== parts[2];
    this.#d.credentials?.retain(projectId, resolved.hooks);
    const index = new Map<HookEvent, ConfiguredHook[]>();
    for (const h of resolved.hooks) {
      const list = index.get(h.event);
      if (list === undefined) index.set(h.event, [h]);
      else list.push(h);
    }
    if (this.unreadable.size >= MEMO_MAX) this.unreadable.clear();
    this.unreadable.set(slot, [...new Set(resolved.hooks.filter((h) => h.unreadable === true).map((h) => h.layer))]);
    if (projectId !== undefined) this.#sayLate(projectId, resolved.late === true);
    if (racy || moved || resolved.projectChanged || resolved.late === true) {
      this.#memo.delete(slot);
    } else {
      if (this.#memo.size >= MEMO_MAX) this.#memo.clear();
      this.#memo.set(slot, { key, index });
    }
    return index;
  }

  /** Logs a project's late hooks once, until a resolution reads them again. */
  #sayLate(projectId: string, late: boolean): void {
    if (!late) {
      this.#late.delete(projectId);
      return;
    }
    if (this.#late.has(projectId)) return;
    if (this.#late.size >= MEMO_MAX) this.#late.clear();
    this.#late.add(projectId);
    this.#d.log?.(
      `hooks: the project ${projectId}'s ${HOOKS_FILE} or a file it names did not answer in time (its folder may be on a mount that does not answer): its blocking events are refused and its other events run without its hooks until it answers`,
    );
  }
}
