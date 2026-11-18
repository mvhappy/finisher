// A job's idempotency scope (owner decision D3, readiness audit CTRL-J3): the hash stored with
// a submit's `idemKey`. A later submit with the same key and owner must carry the same scope to
// replay the job it made; any other scope answers `IDEM_KEY_REUSED`.
import { createHash } from "node:crypto";
import type { JobOwner } from "@finisher/contracts";

/** What a job's key is bound to: principal + project (or library) + branch + kind + kind version + params. */
export interface IdemScopeInput {
  readonly owner: JobOwner;
  readonly kind: string;
  readonly kindVersion: number;
  /** The validated params, as stored. */
  readonly params: unknown;
  readonly project?: string | undefined;
  readonly library?: string | undefined;
  /** The branch the job's rights reach (a plugin job's `rights.branch`); a branch named in params is in the params hash. */
  readonly branch?: string | undefined;
}

/** Canonical JSON: object keys sorted, `undefined` members left out; arrays keep their order. */
function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (v !== null && typeof v === "object") {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o)
      .filter((k) => o[k] !== undefined)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canonical(o[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(v ?? null);
}

/** The scope's hash: 64 lower-case hex characters (SHA-256 of the canonical scope). */
export function idemScope(s: IdemScopeInput): string {
  const scope = {
    v: 1,
    principal: [s.owner.kind, s.owner.id],
    project: s.project ?? null,
    library: s.library ?? null,
    branch: s.branch ?? null,
    kind: s.kind,
    kindVersion: s.kindVersion,
    params: createHash("sha256").update(canonical(s.params)).digest("hex"),
  };
  return createHash("sha256").update(canonical(scope)).digest("hex");
}

/** The branch a job's rights reach, if they name one (only plugin jobs carry rights). */
export function rightsBranch(rights: unknown): string | undefined {
  const b = (rights as { readonly branch?: unknown } | null | undefined)?.branch;
  return typeof b === "string" ? b : undefined;
}
