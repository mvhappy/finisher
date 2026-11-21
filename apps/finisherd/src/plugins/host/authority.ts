// Authority keys (sp8 spec §3.3, §12, Decision 28; sp8b plan Decisions 4 and 5 as amended
// 2026-11-09): a long-lived plugin process and its private temp are keyed by the caller's
// effective authority, not its principal class alone (`pluginData` is not: it is keyed by its
// holder, arch D53, #310, `plugin-data.ts`). The authority key
// is `<class>.<rightsHash>.<generation>` (the class with `:` spelled `-`, so the key is one
// file name on every OS):
// - the **class** comes from the job's owner (`principalClass`), never from stored rights;
// - the **rights hash** is recomputed from the job's rights (`rightsHash`: scopes, project,
//   branch and library reach, grants; not the principal), so callers of one class with
//   different rights (a child agent session against its root: another root branch) never
//   share a process;
// - the **policy generation** is the class's, persisted in `control.db` (`plugin_authority`,
//   plugins migration 0005). It increments when a credential of the class is minted or ended
//   (an agent session tree that starts, gains a child or ends; an MCP credential revoked or
//   expired; credentials are never narrowed in place today) and when a device is revoked
//   (`person`). A key's generation is the class's generation **now** (a job queued before a
//   bump runs under the new key; its rights are narrowed again on every call, Task 7), so a
//   retired key is never started again. The host retires the old generation's processes and
//   removes their temp (`processes.ts`).
import type { JobView } from "@finisher/contracts";
import { isJobRights } from "@finisher/contracts";
import type { ControlStore } from "../../control/db.ts";
import { rightsHash } from "./rights.ts";

/** A class as one file-name-safe word: `agent:<id>` → `agent-<id>`; anything else is hashed. */
export function classSlug(cls: string): string {
  if (/^[a-z]+(:[A-Za-z0-9_]+)?$/.test(cls)) return cls.replace(":", "-");
  return `x${rightsHash({ class: cls, scopes: [], projects: [], libraries: [], grants: [] }).slice(0, 16)}`;
}

/** `<class slug>.<rights hash>.<generation>`. */
export function authorityKey(cls: string, hash: string, generation: number): string {
  return `${classSlug(cls)}.${hash}.${generation}`;
}

/** An authority key's parts, or `undefined` for anything else. */
export function parseAuthorityKey(key: string): { readonly slug: string; readonly hash: string; readonly generation: number } | undefined {
  const m = /^([A-Za-z0-9_-]+)\.([0-9a-f]{32})\.(\d+)$/.exec(key);
  return m === null ? undefined : { slug: m[1] as string, hash: m[2] as string, generation: Number(m[3]) };
}

/** The authority part of a warm key (`<plugin>@<ver>|<project|none>|<authorityKey>`, maybe `<project>/`-prefixed). */
export function authorityOfWarmKey(key: string): ReturnType<typeof parseAuthorityKey> {
  return parseAuthorityKey(key.slice(key.lastIndexOf("|") + 1));
}

/** Each class's policy generation. */
export interface AuthorityGenerations {
  /** The class's generation now (0 until its first bump). */
  of(cls: string): number;
  /** Increments the class's generation; the new one. */
  bump(cls: string): number;
  /** Raises the class's generation to at least `n` (a job seen at start carries `n`); never lowers it. */
  raise(cls: string, n: number): void;
}

/** Generations in memory only (tests and families built without a store). */
export function memoryGenerations(): AuthorityGenerations {
  const gens = new Map<string, number>();
  return {
    of: (cls) => gens.get(cls) ?? 0,
    bump: (cls) => {
      const n = (gens.get(cls) ?? 0) + 1;
      gens.set(cls, n);
      return n;
    },
    raise: (cls, n) => {
      if (n > (gens.get(cls) ?? 0)) gens.set(cls, n);
    },
  };
}

/**
 * Generations in `control.db` (`plugin_authority`), cached in memory. A bump the store cannot
 * write (busy) still takes effect in memory; a restart then reads the older value. Processes
 * and temp do not survive a restart; a job queued under the lost generation raises its class
 * back to it when the host binds the engine (`raise`), so no generation is handed out twice.
 */
export function storedGenerations(store: ControlStore): AuthorityGenerations {
  const cache = new Map<string, number>();
  const read = store.db.prepare("SELECT generation FROM plugin_authority WHERE class = ?");
  const write = store.db.prepare(
    "INSERT INTO plugin_authority (class, generation) VALUES (?, ?) ON CONFLICT(class) DO UPDATE SET generation = MAX(generation, excluded.generation)",
  );
  const of = (cls: string): number => {
    const hit = cache.get(cls);
    if (hit !== undefined) return hit;
    const n = Number((read.get(cls) as { generation?: number } | undefined)?.generation ?? 0);
    cache.set(cls, n);
    return n;
  };
  const set = (cls: string, n: number): void => {
    cache.set(cls, n);
    try {
      write.run(cls, n);
    } catch (e) {
      process.stderr.write(`finisherd: warning: cannot record a plugin authority generation (kept in memory): ${String(e)}\n`);
    }
  };
  return {
    of,
    bump: (cls) => {
      const n = of(cls) + 1;
      set(cls, n);
      return n;
    },
    raise: (cls, n) => {
      if (n > of(cls)) set(cls, n);
    },
  };
}

/** The authority a job runs under. */
export interface Authority {
  readonly class: string;
  readonly hash: string;
  readonly generation: number;
  readonly key: string;
}

/**
 * A job's authority: `cls` from its owner, the hash recomputed from its rights, the class's
 * generation now; `undefined` when the job carries no valid rights.
 */
export function jobAuthority(job: Pick<JobView, "rights">, cls: string, gens: AuthorityGenerations): Authority | undefined {
  if (!isJobRights(job.rights)) return undefined;
  const hash = rightsHash({ ...job.rights, class: cls });
  const generation = Math.max(job.rights.generation, gens.of(cls));
  return { class: cls, hash, generation, key: authorityKey(cls, hash, generation) };
}
