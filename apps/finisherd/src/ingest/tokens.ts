// An upload session's capability token (plan 2026-11-28-remote-ingest Decision 1): the
// `Ingest-Token` header of `PUT|HEAD /ingest/<sessionId>`. Shaped as the media capability tokens
// (`media/cap-tokens.ts`): 32 random bytes in base64url, held in memory only and looked up by
// their SHA-256, so no token is ever kept or logged whole. Unlike those it has no time to live:
// it lives as long as its session (a phone's background upload may wait hours between chunks)
// and is dropped when the session ends (`done`, `failed`, `cancel`, `expired`), when the device
// is revoked (`Tickets.onDrop`, the one revoke path), and when `ingest.resume` or a repeated
// `ingest.begin` mints the session a new one. One live token per session; it is bound to
// `{session, device}`, so a token names one session and is good for no other.
import { createHash, randomBytes } from "node:crypto";
import type { Principal } from "@finisher/contracts";

/** A token is 32 random bytes in base64url. */
export const INGEST_TOKEN_BYTES = 32;
const TOKEN_SHAPE = /^[A-Za-z0-9_-]{43}$/;

/** What a live token is bound to. */
export interface IngestGrant {
  readonly session: string;
  readonly device: string;
  readonly principal: Principal;
}

const digest = (token: string): string => createHash("sha256").update(token, "utf8").digest("base64url");

export class IngestTokens {
  /** Grants by their token's digest. */
  readonly #live = new Map<string, IngestGrant>();
  /** The digest of each session's one live token. */
  readonly #bySession = new Map<string, string>();

  /** A new token for `session` of `principal`'s device; the session's previous one dies. */
  mint(principal: Principal, session: string): string {
    this.dropSession(session);
    const token = randomBytes(INGEST_TOKEN_BYTES).toString("base64url");
    const d = digest(token);
    this.#live.set(d, { session, device: principal.id, principal });
    this.#bySession.set(session, d);
    return token;
  }

  /** The grant of a live token for `session`; `undefined` for an unknown, malformed or dropped one, or one of another session. */
  resolve(token: string, session: string): IngestGrant | undefined {
    if (!TOKEN_SHAPE.test(token)) return undefined;
    const grant = this.#live.get(digest(token));
    return grant?.session === session ? grant : undefined;
  }

  /** Drops the session's token (its session ended). */
  dropSession(session: string): void {
    const d = this.#bySession.get(session);
    if (d === undefined) return;
    this.#bySession.delete(session);
    this.#live.delete(d);
  }

  /** Drops the tokens of the principals `pred` selects (a device revoked); how many. */
  dropWhere(pred: (p: Principal) => boolean): number {
    let n = 0;
    for (const [d, g] of this.#live) {
      if (!pred(g.principal)) continue;
      this.#live.delete(d);
      this.#bySession.delete(g.session);
      n++;
    }
    return n;
  }

  get size(): number {
    return this.#live.size;
  }
}
