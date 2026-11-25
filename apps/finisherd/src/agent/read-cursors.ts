// Read cursors (agent 0016; arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 4): for each
// `agent` and `mcp` author (the stamped one), project and branch id, the rev the author last read
// there and the generation it read it at. The chain stamps an agent write's `tx.seenRev` from it
// (`chain/seen.ts`); the store judges the write over what other authors did since.
//
// A cursor never moves on a bare rev. `branch.seen` issues a receipt for the interval it listed
// (`Receipts`: an HMAC binding author, project, branch id, generation, `from` and `through`), and
// only its ack moves the cursor, to `through`, when the receipt's generation is the branch's now
// and `from <= cursor < through`: every other author's record in `(cursor, through]`, and every
// merge or cherry-pick copy of the author's own (#746), was in a delivered list. With no row at
// that generation the ack seeds one. The only other move is the author's own committed write,
// over its own records only (`advance`, the own-records rule, #634): to the commit's
// `seenThrough` (fin-store: the largest rev `t` with no record in `(seenRev, t]` the judge
// compares: another author's, a copy of the author's own, or an unjudged one above either) by
// the same rule, the row's generation the stamp's and
// `stamp.seenRev <= cursor < seenThrough`; an author's first write seeds the row there.
//
// Rows go with their author (#634): a session's with its other state (`store-ledger.ts`), an
// `mcp` credential's and a hand-minted `agent` one's (author `<kind>:<id>`) when the credential
// ends (`forgetEndedCredentials`), and at start when it is no longer live, ended or expired while
// the server was down (`cursorsFollowCredentials`, wired before the first expiry sweep). Projects and branches are never deleted through the server, so
// a row of a folder removed by hand stays (a few bytes; read by nothing). The receipt key is per
// process: an ack after a restart moves nothing (the author reads again; a longer window only
// refuses more).
import { createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import type { StatementSync } from "node:sqlite";
import { Effect } from "effect";
import type { CredentialChange } from "../auth/credentials.ts";
import type { ControlStore } from "../control/db.ts";

export interface Generation {
  readonly incarnation: string;
  readonly n: number;
}

/** A kept cursor: the rev read and the generation it was read at. */
export interface Cursor {
  readonly rev: number;
  readonly generation: Generation;
}

/** What a receipt binds: `from` and `through` of one delivered interval, for one author and branch. */
export interface ReceiptBody {
  readonly author: string;
  readonly projectId: string;
  readonly branch: string;
  readonly generation: Generation;
  readonly from: number;
  readonly through: number;
}

export const sameGeneration = (a: Generation, b: Generation): boolean => a.incarnation === b.incarnation && a.n === b.n;

/**
 * The server's receipts: `<body>.<mac>`, both base64url, the MAC an HMAC-SHA256 of the body under
 * a key made at start. A receipt from before a restart opens as nothing (its ack moves nothing,
 * which only makes a later write's window longer).
 */
export class Receipts {
  readonly #key: Buffer;

  constructor(key: Buffer = randomBytes(32)) {
    this.#key = key;
  }

  #mac(body: string): Buffer {
    return createHmac("sha256", this.#key).update(body).digest();
  }

  issue(r: ReceiptBody): string {
    const body = Buffer.from(JSON.stringify([1, r.author, r.projectId, r.branch, r.generation.incarnation, r.generation.n, r.from, r.through])).toString("base64url");
    return `${body}.${this.#mac(body).toString("base64url")}`;
  }

  /** The receipt's body, or `undefined` when the server did not issue it (or not since its start). */
  open(receipt: string): ReceiptBody | undefined {
    const [body, mac, extra] = receipt.split(".");
    if (body === undefined || mac === undefined || extra !== undefined) return undefined;
    const got = Buffer.from(mac, "base64url");
    const want = this.#mac(body);
    if (got.length !== want.length || !timingSafeEqual(got, want)) return undefined;
    const v = JSON.parse(Buffer.from(body, "base64url").toString("utf8")) as [1, string, string, string, string, number, number, number];
    return { author: v[1], projectId: v[2], branch: v[3], generation: { incarnation: v[4], n: v[5] }, from: v[6], through: v[7] };
  }
}

/** One key per server process: both transports' handlers issue and open receipts with it. */
export const SERVER_RECEIPTS = new Receipts();

interface Row {
  rev: number;
  incarnation: string;
  generation: number;
}

const SQL = {
  get: "SELECT rev, incarnation, generation FROM read_cursors WHERE author = ? AND projectId = ? AND branch = ?",
  put:
    "INSERT INTO read_cursors (author, projectId, branch, rev, incarnation, generation, at) VALUES (?, ?, ?, ?, ?, ?, ?) " +
    "ON CONFLICT (author, projectId, branch) DO UPDATE SET rev = excluded.rev, incarnation = excluded.incarnation, generation = excluded.generation, at = excluded.at",
  seed: "INSERT INTO read_cursors (author, projectId, branch, rev, incarnation, generation, at) VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
  ofAuthor: "SELECT projectId, branch, rev, incarnation, generation FROM read_cursors WHERE author = ? ORDER BY projectId, branch",
  forget: "DELETE FROM read_cursors WHERE author = ?",
  authors: "SELECT DISTINCT author FROM read_cursors",
} as const;

export class ReadCursors {
  readonly #cs: ControlStore;
  readonly #now: () => number;
  #s: Record<keyof typeof SQL, StatementSync> | undefined;

  constructor(cs: ControlStore, now: () => number = Date.now) {
    this.#cs = cs;
    this.#now = now;
  }

  // Prepared on first use: the agent chain's migrations have run by then.
  get #sql(): Record<keyof typeof SQL, StatementSync> {
    this.#s ??= Object.fromEntries(Object.entries(SQL).map(([k, q]) => [k, this.#cs.db.prepare(q)])) as Record<keyof typeof SQL, StatementSync>;
    return this.#s;
  }

  /** The author's cursor on a branch id of a project, at whatever generation it was read. */
  get(author: string, projectId: string, branch: string): Cursor | undefined {
    const r = this.#sql.get.get(author, projectId, branch) as unknown as Row | undefined;
    return r === undefined ? undefined : { rev: Number(r.rev), generation: { incarnation: r.incarnation, n: Number(r.generation) } };
  }

  /** Every cursor of an author (tests and the admin view). */
  ofAuthor(author: string): ReadonlyArray<Cursor & { readonly projectId: string; readonly branch: string }> {
    return (this.#sql.ofAuthor.all(author) as unknown as Array<Row & { projectId: string; branch: string }>).map((r) => ({
      projectId: r.projectId,
      branch: r.branch,
      rev: Number(r.rev),
      generation: { incarnation: r.incarnation, n: Number(r.generation) },
    }));
  }

  /** Every author with a cursor. */
  authors(): ReadonlyArray<string> {
    return (this.#sql.authors.all() as Array<{ author: string }>).map((r) => r.author);
  }

  /** Deletes every cursor of an author (its credential ended). */
  forget(author: string): void {
    this.#sql.forget.run(author);
  }

  /** A row at `at` unless one exists (tests, and `advance`'s first write). */
  seed(author: string, projectId: string, branch: string, at: Cursor): void {
    this.#sql.seed.run(author, projectId, branch, at.rev, at.generation.incarnation, at.generation.n, this.#now());
  }

  /**
   * The own-records rule (#634; plan Task 4 point 8): after a committed write stamped `s`
   * whose answer's `seenThrough` is `through`, the row moves there when its generation is the
   * stamp's and `s.seenRev <= cursor < through` (a concurrent ack that went further wins); with
   * no row, an author's first write (`s.first`) seeds it there. Answers as `ack`.
   */
  advance(s: { readonly author: string; readonly projectId: string; readonly branch: string; readonly seenRev: number; readonly seenGeneration: Generation; readonly first: boolean }, through: number): { readonly moved: boolean; readonly rev?: number } {
    return this.#cs.tx(() => {
      const row = this.get(s.author, s.projectId, s.branch);
      if (row === undefined) {
        if (!s.first) return { moved: false };
        this.seed(s.author, s.projectId, s.branch, { rev: through, generation: s.seenGeneration });
        return { moved: true, rev: through };
      }
      if (!sameGeneration(row.generation, s.seenGeneration) || !(s.seenRev <= row.rev && row.rev < through)) return { moved: false, rev: row.rev };
      this.#sql.put.run(s.author, s.projectId, s.branch, through, s.seenGeneration.incarnation, s.seenGeneration.n, this.#now());
      return { moved: true, rev: through };
    });
  }

  /**
   * The ack of an opened receipt at the branch's generation `now` (module docs): moves the cursor
   * to `through`, or seeds it there when there is no row at the receipt's generation; otherwise
   * nothing moves. Answers whether it moved and the cursor after (none when there is no row at
   * the current generation).
   */
  ack(r: ReceiptBody, now: Generation): { readonly moved: boolean; readonly rev?: number } {
    return this.#cs.tx(() => {
      const row = this.get(r.author, r.projectId, r.branch);
      const current = row !== undefined && sameGeneration(row.generation, now) ? row.rev : undefined;
      const unchanged = current === undefined ? { moved: false } : { moved: false, rev: current };
      if (!sameGeneration(r.generation, now)) return unchanged;
      // A row at the receipt's generation moves only from inside the delivered interval.
      if (row !== undefined && sameGeneration(row.generation, r.generation) && !(r.from <= row.rev && row.rev < r.through)) return unchanged;
      this.#sql.put.run(r.author, r.projectId, r.branch, r.through, r.generation.incarnation, r.generation.n, this.#now());
      return { moved: true, rev: r.through };
    });
  }
}

/**
 * Deletes an `mcp` or a hand-minted `agent` credential's cursors when it ends (revoked by its
 * owner or itself, or expired): its author is `<kind>:<id>`. A session's author is
 * `agent:<role>:<session>`, so its rows stay until its session's state is purged. Answers the
 * unsubscribe.
 */
export function forgetEndedCredentials(source: { onChange(f: (c: CredentialChange) => void): () => void }, cursors: Pick<ReadCursors, "forget">): () => void {
  return source.onChange((c) => {
    if (c.change === "ended") cursors.forget(`${c.kind}:${c.id}`);
  });
}

/**
 * At start, before the first expiry sweep: deletes the cursors of every credential author
 * (`agent:<id>`, `mcp:<id>`) whose credential is not live (ended or expired while the server was
 * down: no `ended` fires for it), then follows `forgetEndedCredentials`. Answers the unsubscribe.
 */
export function cursorsFollowCredentials(
  cs: ControlStore,
  credentials: Parameters<typeof forgetEndedCredentials>[0] & { isLive(p: { readonly kind: string; readonly id: string }): boolean },
): () => void {
  const cursors = new ReadCursors(cs);
  const off = forgetEndedCredentials(credentials, cursors);
  for (const author of cursors.authors()) {
    const m = /^(agent|mcp):([^:]+)$/.exec(author);
    if (m !== null && !credentials.isLive({ kind: m[1]!, id: m[2]! })) cursors.forget(author);
  }
  return off;
}

/** `cursorsFollowCredentials` for the server's scope: unsubscribed when the scope closes. */
export const followCredentialsScoped = (cs: ControlStore, credentials: Parameters<typeof cursorsFollowCredentials>[1]) =>
  Effect.acquireRelease(Effect.sync(() => cursorsFollowCredentials(cs, credentials)), (off) => Effect.sync(off));
