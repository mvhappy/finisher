// Owner decision D3 in the server's own replays of a key (`media/idem-author.ts`, #305, #340):
// the author, then the kind, then the args hash (#351), then the branch, each in the store's shape.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Engine } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { describe, expect, test } from "vitest";
import { attemptJson, finError } from "../src/errors.ts";
import { matteFromLog } from "../src/jobs/kinds/media.matteEncode.ts";
import { anotherArgs, anotherAuthors, anotherBranch, anotherKind } from "../src/media/idem-author.ts";

const record = (over: Record<string, unknown> = {}) => ({ rev: 4, tx: { txId: "k", author: "ann", branch: "main", ops: [] }, ...over });
const resolveTo =
  (to: string | FinError) =>
  (_: string): Effect.Effect<string, FinError> =>
    typeof to === "string" ? Effect.succeed(to) : Effect.fail(to);

describe("a key's scope in the server's replays", () => {
  test("another author: IDEM_KEY_REUSED naming both; an empty author is not compared", () => {
    expect(anotherAuthors("k", 4, "ann", "bob")?.details).toEqual({ txId: "k", rev: 4, author: "ann", requestedAuthor: "bob" });
    expect(anotherAuthors("k", 4, "ann", "ann")).toBeUndefined();
    expect(anotherAuthors("k", 4, "", "bob")).toBeUndefined();
    expect(anotherAuthors("k", 4, "ann", undefined)).toBeUndefined();
  });

  test("another command: both args hashes set and different, in the store's same_args_hash shape; a record without one is not compared (#351)", () => {
    const c = record({ tx: { txId: "k", author: "ann", branch: "main", argsHash: "blake3:a", ops: [{ op: "asset.add" }] } });
    const e = anotherArgs("k", c as never, "blake3:b");
    expect(e?.code).toBe("IDEM_KEY_REUSED");
    expect(e?.details).toEqual({ txId: "k", rev: 4, committedOps: [{ op: "asset.add" }] });
    expect(anotherArgs("k", c as never, "blake3:a")).toBeUndefined();
    expect(anotherArgs("k", c as never, undefined)).toBeUndefined();
    expect(anotherArgs("k", record() as never, "blake3:b")).toBeUndefined();
  });

  test("another kind: a record with a link that is no edit, in the store's key_reused shape", () => {
    const pick = anotherKind("k", record({ link: { kind: "cherryPick", origin: "o", from: "br1" } }) as never);
    expect(pick?.code).toBe("IDEM_KEY_REUSED");
    expect(pick?.details).toEqual({ txId: "k", rev: 4, branch: "main", kind: "cherryPick" });
    expect(anotherKind("k", record() as never)).toBeUndefined();
    expect(anotherKind("k", record({ link: { kind: "edit" } }) as never)).toBeUndefined();
  });

  test("another branch: resolved as the store resolves it; a reference that names nothing keeps the record's", async () => {
    const run = (requested: string, to: string | FinError) => Effect.runPromiseExit(anotherBranch("k", 4, "main", requested, resolveTo(to)));
    const elsewhere = await run("feature", "br2");
    expect(Exit.isSuccess(elsewhere) && elsewhere.value?.details).toEqual({ txId: "k", rev: 4, branch: "main", requestedBranch: "br2" });
    // The same branch by its id, or by a name that resolves to it.
    expect(await run("main", "never-asked")).toEqual(Exit.succeed(undefined));
    expect(await run("trunk", "main")).toEqual(Exit.succeed(undefined));
    // Renamed since: the record's branch stands.
    expect(await run("gone", finError("BRANCH_NOT_FOUND", "no branch gone", { branch: "gone" }))).toEqual(Exit.succeed(undefined));
    // Any other failure fails the call.
    const broken = await run("feature", finError("PROJECT_NOT_FOUND", "gone", {}));
    expect(Exit.isFailure(broken)).toBe(true);
  });

  test("matteFromLog: the author, then the kind, before the command's own shape; the record's branch for the caller", () => {
    const op = { op: "asset.add", kind: "matte", location: { root: { kind: "project" }, path: `assets/matte-${"a".repeat(64)}.mp4` } };
    const matte = (over: Record<string, unknown> = {}) => record({ tx: { txId: "k", author: "ann", branch: "br2", ops: [op] }, diff: { changes: [] }, ...over });
    const theirs = matteFromLog(matte(), "k", "bob");
    expect(theirs !== undefined && "error" in theirs && theirs.error.details).toMatchObject({ author: "ann", requestedAuthor: "bob" });
    const copied = matteFromLog(matte({ link: { kind: "cherryPick", origin: "o", from: "br1" } }), "k", "ann");
    expect(copied !== undefined && "error" in copied && copied.error.details).toMatchObject({ kind: "cherryPick" });
    // Both wrong: the author answers, never the record's kind.
    const both = matteFromLog(matte({ link: { kind: "cherryPick", origin: "o", from: "br1" } }), "k", "bob");
    expect(both !== undefined && "error" in both && both.error.details).toMatchObject({ author: "ann", requestedAuthor: "bob" });
    const own = matteFromLog(matte(), "k", "ann");
    expect(own !== undefined && !("error" in own) && own.branch).toBe("br2");
  });

  test("another branch through the store's own resolver: an archived branch's id is another branch; its former name, unclaimed, names none", async () => {
    const work = mkdtempSync(join(tmpdir(), "fin-idem-scope-"));
    const engine = await Engine.create(join(work, "sd"), join(work, "p"), "P", "25");
    try {
      const made = JSON.parse(await engine.branchCreate(JSON.stringify({ txId: "b1", author: "ann", name: "feature", from: "main" }))) as { branchInfo: { id: string } };
      const id = made.branchInfo.id;
      await engine.branchSet(JSON.stringify({ txId: "s1", author: "ann", branch: id, archived: true }));
      const resolve = (r: string) => attemptJson<string>(() => engine.resolveBranch(r));
      const byId = await Effect.runPromise(anotherBranch("k", 1, "main", id, resolve));
      expect(byId?.details).toEqual({ txId: "k", rev: 1, branch: "main", requestedBranch: id });
      expect(await Effect.runPromise(anotherBranch("k", 1, "main", "feature", resolve))).toBeUndefined();
    } finally {
      await engine.close();
      rmSync(work, { recursive: true, force: true });
    }
  });
});
