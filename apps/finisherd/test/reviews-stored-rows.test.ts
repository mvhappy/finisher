// Stored review rows keep their shape (#571 re-check): a `reviews` and a `review_comments` row as
// `control.db` held them before #571, written as literal SQL, still read, and only the wire names
// them apart (`subject` tagged by `kind`, `requestedBy.principal` as `principalId`).
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { CommentSchema, ReviewItemSchema } from "@finisher/contracts";
import { Schema } from "effect";
import { afterEach, beforeEach, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { ReviewStore } from "../src/reviews/store.ts";

let dir: string;
let store: ControlStore;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "reviews-rows-"));
  store = openControlStore(dir, { serverId: "sid-1", checkpoint: false });
});
afterEach(async () => {
  await store.close();
  rmSync(dir, { recursive: true, force: true });
});

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const CONFLICTS = '{"conflicts":[{"txId":"t9","opIndex":0,"reason":"CHANGED_SINCE_SEEN","againstTx":"t8","fix":"re-read the branch","details":{"entity":"it1"}}]}';

/** Inserts a row exactly as a pre-#571 server wrote it (the columns are migration 0001's to 0003's). */
function oldRow(id: string, kind: string, subject: string | null): void {
  store.db
    .prepare(
      `INSERT INTO reviews (id, projectId, kind, state, source, target, snapshot, title, summary, requestedBy, createdAt, updatedAt, closedAt, closedBy, mergeId, rederived, subject, author)
       VALUES (?, ?, ?, 'open', 'br1', 'main', NULL, 'Old', NULL, '{"principal":"agent:a1","actor":{"kind":"agent","session":"s1","call":"c1"}}', 1000, 1000, NULL, NULL, NULL, 0, ?, NULL)`,
    )
    .run(id, P, kind, subject);
}

test("an old mergeConflict row reads as stored and is tagged only on the wire", () => {
  oldRow("01bbbbbbbbbbbbbbbbbbbbbbbb", "mergeConflict", CONFLICTS);
  const item = new ReviewStore(store).get("01bbbbbbbbbbbbbbbbbbbbbbbb")!;
  expect(item.subject).toEqual(JSON.parse(CONFLICTS));
  expect(item.requestedBy).toEqual({ principal: "agent:a1", actor: { kind: "agent", session: "s1", call: "c1" } });
  const wire = Schema.encodeUnknownSync(ReviewItemSchema)(item) as Record<string, unknown>;
  expect(wire.subject).toEqual({ kind: "conflicts", ...JSON.parse(CONFLICTS) });
  expect(wire.requestedBy).toEqual({ principalId: "agent:a1", actor: { kind: "agent", session: "s1", call: "c1" } });
});

test("an old pluginSuggestion row reads as stored; a new subject is written in the stored shape", () => {
  oldRow("01cccccccccccccccccccccccc", "pluginSuggestion", '{"pluginId":"@pub/p"}');
  const reviews = new ReviewStore(store);
  const item = reviews.get("01cccccccccccccccccccccccc")!;
  expect(item.subject).toEqual({ pluginId: "@pub/p" });
  expect((Schema.encodeUnknownSync(ReviewItemSchema)(item) as { subject: unknown }).subject).toEqual({ kind: "plugin", pluginId: "@pub/p" });

  oldRow("01dddddddddddddddddddddddd", "mergeConflict", CONFLICTS);
  reviews.setSubject("01dddddddddddddddddddddddd", { conflicts: [] });
  const raw = store.db.prepare("SELECT subject, requestedBy FROM reviews WHERE id = ?").get("01dddddddddddddddddddddddd") as { subject: string; requestedBy: string };
  expect(JSON.parse(raw.subject)).toEqual({ conflicts: [] });
  expect(JSON.parse(raw.requestedBy)).toHaveProperty("principal", "agent:a1");
});

test("an old comment row reads, its actor typed on the wire", () => {
  oldRow("01eeeeeeeeeeeeeeeeeeeeeeee", "mergeConflict", CONFLICTS);
  store.db
    .prepare("INSERT INTO review_comments (id, itemId, principal, actor, body, at, txId, createdAt) VALUES ('c1', ?, 'local:local', '{\"kind\":\"user\"}', 'b', NULL, NULL, 2000)")
    .run("01eeeeeeeeeeeeeeeeeeeeeeee");
  const [c] = new ReviewStore(store).comments("01eeeeeeeeeeeeeeeeeeeeeeee");
  expect(c).toEqual({ id: "c1", itemId: "01eeeeeeeeeeeeeeeeeeeeeeee", principal: "local:local", actor: { kind: "user" }, body: "b", createdAt: 2000 });
  expect(Schema.encodeUnknownSync(CommentSchema)(c)).toMatchObject({ principalId: "local:local", actor: { kind: "user" } });
});
