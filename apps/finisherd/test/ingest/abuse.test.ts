// Remote ingest, Task 11 (plan 2026-11-28-remote-ingest): the abuse corpus. Each case runs on both
// listeners (the loopback one, plain HTTP; a remote one, TLS with the remote Host policy and its
// per-address cap), over the whole server side (`support/ingest-rig.ts`): the sessions, the chunk
// route, the finish and the sweeper, with fin-node's real staging and placement. What an attacker
// may try with a token, offsets, sizes, names, types, races with cancel and revoke, and the file
// system under an upload: refused, or harmless, never a byte outside the session's own file and
// the project's `sources/`.
import { randomBytes } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { type FinError, IngestBeginPayload } from "@finisher/contracts";
import { ingestFinish, ingestPlacedName } from "@finisher/fin-node";
import { Effect, Exit, Schema } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { MAX_OPEN_PER_DEVICE, MAX_OPEN_PER_SERVER } from "../../src/ingest/quota.ts";
import { GIB, inMemory, MIB, media } from "../support/ingest-content.ts";
import { closeIngestRigs, device, type IngestRig, ingestRig, LISTENERS, PROJECT } from "../support/ingest-rig.ts";
import { until } from "../support/jobs.ts";

const HOUR = 3_600_000;
const DEV_A = device(1);
const DEV_B = device(2);

afterEach(closeIngestRigs);

const errorOf = (body: Buffer) => (JSON.parse(body.toString("utf8")) as { error: { code: string; details?: Record<string, unknown> } }).error;
const failureOf = <A>(exit: Exit.Exit<A, FinError>): FinError => {
  if (Exit.isSuccess(exit)) throw new Error(`expected a failure, got ${JSON.stringify(exit.value)}`);
  return (Exit.findErrorOption(exit) as { value: FinError }).value;
};
/** What a session's row shows of it: what an attack must leave untouched. */
const rowOf = (r: IngestRig, s: string) => {
  const row = r.store.get(s);
  return row === undefined ? undefined : { state: row.state, offset: row.offset, touchedAt: row.touchedAt };
};
/** Everything under the project folder, as relative paths. */
const tree = (dir: string, at = ""): string[] =>
  readdirSync(join(dir, at)).flatMap((n) => {
    const rel = at === "" ? n : `${at}/${n}`;
    return lstatSync(join(dir, rel)).isDirectory() ? [rel + "/", ...tree(dir, rel)] : [rel];
  });

describe.each(LISTENERS)("the abuse corpus on the %s listener", (kind) => {
  test("token_guessing_rate (1,000 random tokens: every answer the one 404, no session touched)", { timeout: 120_000 }, async () => {
    const r = await ingestRig(kind);
    const s = await r.begin(DEV_A, inMemory(media(3 * MIB)));
    expect((await r.put(s, 0, MIB)).status).toBe(204);
    const before = rowOf(r, s.session);
    const known = await r.head(s, randomBytes(32).toString("base64url"));
    const unknown = await r.call("HEAD", "/ingest/01nosuchsession00000000000", { "ingest-token": randomBytes(32).toString("base64url") });
    // A known session with a wrong token and an unknown session: the same answer, byte for byte.
    expect([known.status, unknown.status]).toEqual([404, 404]);
    expect(known.body.equals(unknown.body)).toBe(true);
    const a = r.agent();
    // Each answer, by the session id and method it named: one status, one body for each.
    const answers = new Map<string, Set<string>>();
    for (let i = 0; i < 1000; i++) {
      const token = randomBytes(32).toString("base64url");
      // Half on the real session id, half on made-up ones; half HEAD, half PUT with a body.
      const target = i % 2 === 0 ? s.session : `01guess${String(i).padStart(19, "0")}`;
      const method = i % 4 < 2 ? "HEAD" : "PUT";
      const got = method === "HEAD" ? await r.call("HEAD", `/ingest/${target}`, { "ingest-token": token }, undefined, a) : await r.call("PUT", `/ingest/${target}`, { "ingest-token": token, "ingest-offset": String(MIB), "ingest-chunk-hash": s.content.chunkHash(MIB, 16), "content-type": "application/octet-stream", "content-length": "16" }, s.content.slice(MIB, 16), a);
      const key = `${target} ${method}`;
      answers.set(key, (answers.get(key) ?? new Set()).add(`${got.status} ${got.body.toString("base64")}`));
    }
    expect(answers.size).toBe(502);
    for (const [key, seen] of answers) expect([...seen], key).toHaveLength(1);
    expect([...answers.get(`${s.session} HEAD`)!][0]).toBe(`404 ${known.body.toString("base64")}`);
    expect([...answers.values()].every((seen) => [...seen][0]!.startsWith("404 "))).toBe(true);
    expect(rowOf(r, s.session)).toEqual(before);
    expect((await r.head(s)).headers["ingest-offset"]).toBe(String(MIB));
  });

  test("replayed_chunk_after_advance_409 (with the current offset; nothing written twice)", async () => {
    const r = await ingestRig(kind);
    const s = await r.begin(DEV_A, inMemory(media(3 * MIB)));
    expect((await r.put(s, 0, MIB)).status).toBe(204);
    const replay = await r.put(s, 0, MIB);
    expect([replay.status, replay.headers["ingest-offset"], errorOf(replay.body).code]).toEqual([409, String(MIB), "INGEST_OFFSET"]);
    expect(rowOf(r, s.session)?.offset).toBe(MIB);
    expect(readFileSync(join(r.staged(s), "data")).length).toBe(MIB);
  });

  test("overlapping_offsets (inside the written range or ahead of it: 409, the file unchanged)", async () => {
    const r = await ingestRig(kind);
    const s = await r.begin(DEV_A, inMemory(media(4 * MIB)));
    expect((await r.put(s, 0, MIB)).status).toBe(204);
    const data = () => readFileSync(join(r.staged(s), "data"));
    const before = data();
    for (const offset of [MIB / 2, MIB - 1, MIB + 1, 2 * MIB]) {
      const got = await r.put(s, offset, MIB);
      expect([got.status, got.headers["ingest-offset"]], String(offset)).toEqual([409, String(MIB)]);
    }
    expect(data().equals(before)).toBe(true);
    expect((await r.put(s, MIB, MIB)).status).toBe(204);
  });

  test("interleaved_two_devices_one_project (no cross-write; each places its own bytes)", async () => {
    const r = await ingestRig(kind);
    const a = await r.begin(DEV_A, inMemory(media(3 * MIB)), { name: "a.mp4" });
    const b = await r.begin(DEV_B, inMemory(media(3 * MIB)), { name: "b.mp4" });
    // One device's token on the other's session: the one 404, nothing moves.
    const cross = await r.put({ ...b, token: a.token }, 0, MIB);
    expect(cross.status).toBe(404);
    expect(rowOf(r, b.session)?.offset).toBe(0);
    for (let at = 0; at < 3 * MIB; at += MIB) {
      const status = at + MIB < 3 * MIB ? 204 : 202;
      expect((await r.put(a, at, MIB)).status).toBe(status);
      expect((await r.put(b, at, MIB)).status).toBe(status);
    }
    await r.settled();
    for (const [s, name] of [[a, "a.mp4"], [b, "b.mp4"]] as const) {
      const placed = join(r.projectDir, "sources", ingestPlacedName(name, s.content.hash));
      expect(readFileSync(placed).equals(s.content.slice(0, s.content.size)), name).toBe(true);
      expect(r.store.get(s.session)?.state).toBe("done");
    }
  });

  test("huge_declared_bytes_refused_at_begin (headroom; over 2^53 by the schema)", async () => {
    const r = await ingestRig(kind);
    const req = { projectId: PROJECT, name: "huge.mp4", bytes: Number.MAX_SAFE_INTEGER, contentHash: `blake3:${"a".repeat(64)}` };
    expect(failureOf(await r.beginExit(DEV_A, req))).toMatchObject({ code: "INGEST_QUOTA", details: { reason: "disk", needed: Number.MAX_SAFE_INTEGER } });
    expect(Schema.decodeUnknownExit(IngestBeginPayload)({ ...req, bytes: 2 ** 53 })._tag).toBe("Failure");
    expect(Schema.decodeUnknownExit(IngestBeginPayload)({ ...req, bytes: -1 })._tag).toBe("Failure");
    expect([r.store.live(), readdirSync(r.stagingDir)]).toEqual([[], []]);
  });

  test("many_tiny_chunks_rate (1-byte chunks refused unread: the chunkBytes floor but the last)", async () => {
    const r = await ingestRig(kind);
    const s = await r.begin(DEV_A, inMemory(media(2 * MIB + 3)));
    const a = r.agent();
    for (const offset of [0, 0, 0]) {
      const tiny = await r.put(s, offset, 1, a);
      expect([tiny.status, errorOf(tiny.body).details?.reason]).toEqual([400, "chunkLength"]);
    }
    expect(rowOf(r, s.session)?.offset).toBe(0);
    expect((await r.put(s, 0, MIB, a)).status).toBe(204);
    expect((await r.put(s, MIB, MIB, a)).status).toBe(204);
    // The last chunk may be short: 3 bytes.
    expect((await r.put(s, 2 * MIB, 3, a)).status).toBe(202);
  });

  test("begin_flood_hits_open_cap (8 per device, 64 per server; nothing made for a refusal)", async () => {
    const r = await ingestRig(kind);
    const hash = (n: number) => `blake3:${n.toString(16).padStart(64, "0")}`;
    const req = (n: number) => ({ projectId: PROJECT, name: "clip.mp4", bytes: 4096, contentHash: hash(n) });
    for (let n = 1; n <= MAX_OPEN_PER_DEVICE; n++) expect(Exit.isSuccess(await r.beginExit(DEV_A, req(n)))).toBe(true);
    expect(failureOf(await r.beginExit(DEV_A, req(100)))).toMatchObject({ code: "INGEST_TOO_MANY", details: { limit: MAX_OPEN_PER_DEVICE } });
    // Many devices: the server's cap.
    for (let d = 2; r.store.live().length < MAX_OPEN_PER_SERVER; d++) {
      r.live.add(device(d).id);
      for (let n = 0; n < MAX_OPEN_PER_DEVICE && r.store.live().length < MAX_OPEN_PER_SERVER; n++) expect(Exit.isSuccess(await r.beginExit(device(d), req(d * 100 + n)))).toBe(true);
    }
    r.live.add(device(99).id);
    expect(failureOf(await r.beginExit(device(99), req(9999)))).toMatchObject({ code: "INGEST_TOO_MANY", details: { limit: MAX_OPEN_PER_SERVER } });
    expect(readdirSync(r.stagingDir)).toHaveLength(MAX_OPEN_PER_SERVER);
  });

  test("cancel_race_with_put (cancel during a write: staging gone, the write answers 404)", async () => {
    const r = await ingestRig(kind);
    const s = await r.begin(DEV_A, inMemory(media(3 * MIB)));
    const h = r.hold(s, 0, MIB);
    const body = s.content.slice(0, MIB);
    h.req.write(body.subarray(0, MIB / 2));
    await until(() => r.flights.busy(s.session));
    expect(await Effect.runPromise(r.api.cancel(DEV_A, s.session))).toEqual({ session: s.session, cancelled: true });
    h.req.end(body.subarray(MIB / 2));
    const got = await h.result;
    expect(got).toMatchObject({ status: 404, code: "INGEST_NOT_FOUND" });
    await until(() => !existsSync(r.staged(s)));
    expect(rowOf(r, s.session)).toMatchObject({ state: "cancelled", offset: 0 });
  });

  test("revoke_during_finish (the placement is discarded, never a half file in sources/)", async () => {
    const r = await ingestRig(kind);
    const s = await r.begin(DEV_A, inMemory(media(2 * MIB)));
    // The device is revoked while fin-node places the file.
    r.hooks.finish = async (req) => {
      const placing = ingestFinish(req);
      r.sweeper.revoke(DEV_A.id);
      return placing;
    };
    expect(await r.upload(s)).toEqual([204, 202]);
    await r.settled();
    expect(r.store.get(s.session)).toMatchObject({ state: "failed", error: { code: "DEVICE_REVOKED" } });
    expect(existsSync(join(r.projectDir, "sources")) ? readdirSync(join(r.projectDir, "sources")) : []).toEqual([]);
    await until(() => !existsSync(r.staged(s)));
    expect(r.store.placed(PROJECT, `sources/${ingestPlacedName("clip.mp4", s.content.hash)}`)).toBeUndefined();
  });

  test("symlink_planted_in_sources_during_upload (the placement refused, the link's target untouched)", async () => {
    const r = await ingestRig(kind);
    const s = await r.begin(DEV_A, inMemory(media(2 * MIB)));
    expect((await r.put(s, 0, MIB)).status).toBe(204);
    const victim = join(r.tmp, "victim");
    mkdirSync(victim);
    writeFileSync(join(victim, "keep.txt"), "precious");
    symlinkSync(victim, join(r.projectDir, "sources"));
    expect((await r.put(s, MIB, MIB)).status).toBe(202);
    await r.settled();
    expect(r.store.get(s.session)).toMatchObject({ state: "failed", error: { code: "INGEST_PLACE_REFUSED", details: { reason: "symlink" } } });
    expect(readdirSync(victim)).toEqual(["keep.txt"]);
    await until(() => !existsSync(r.staged(s)));
  });

  test("project_folder_moved_during_upload (rootMoved: refused, nothing placed in either folder)", async () => {
    const r = await ingestRig(kind);
    const s = await r.begin(DEV_A, inMemory(media(2 * MIB)));
    expect((await r.put(s, 0, MIB)).status).toBe(204);
    // The project folder moved away and another made in its place.
    renameSync(r.projectDir, join(r.roots, "Moved"));
    mkdirSync(r.projectDir);
    expect((await r.put(s, MIB, MIB)).status).toBe(202);
    await r.settled();
    expect(r.store.get(s.session)).toMatchObject({ state: "failed", error: { code: "INGEST_PLACE_REFUSED", details: { reason: "rootMoved" } } });
    expect([tree(r.projectDir), tree(join(r.roots, "Moved"))]).toEqual([[], []]);
    await until(() => !existsSync(r.staged(s)));
  });

  test("staging_filled_by_abandoned_sessions_expires (fake clock: the headroom comes back)", async () => {
    // A staging volume with room for 3 files of 4 MiB (no reserve kept: the rig's settings).
    const r = await ingestRig(kind, { volumes: { staging: { free: 12 * MIB, total: GIB, dev: "1" }, project: { free: 12 * MIB, total: GIB, dev: "1" } } });
    const sessions = [];
    for (let n = 0; n < 3; n++) {
      const s = await r.begin(DEV_A, inMemory(media(4 * MIB)), { name: `${n}.mp4` });
      expect((await r.put(s, 0, MIB)).status).toBe(204);
      sessions.push(s);
    }
    const next = inMemory(media(4 * MIB));
    const req = { projectId: PROJECT, name: "next.mp4", bytes: next.size, contentHash: next.hash };
    expect(failureOf(await r.beginExit(DEV_B, req))).toMatchObject({ code: "INGEST_QUOTA", details: { reason: "disk" } });
    // Abandoned: 48 hours with no chunk.
    r.clock.now += 48 * HOUR + 1;
    await r.sweeper.sweep();
    for (const s of sessions) expect(r.store.get(s.session)?.state).toBe("expired");
    expect(readdirSync(r.stagingDir)).toEqual([]);
    expect(Exit.isSuccess(await r.beginExit(DEV_B, req))).toBe(true);
  });

  test("name_injection (refused, or sanitised to a name in sources/; never a path outside it)", async () => {
    const r = await ingestRig(kind);
    const refused = ["../x", "a/b", "a\\b", "..", ".", "", "nul\u0000.mp4", "x".repeat(4096)];
    for (const name of refused) {
      const c = inMemory(media(5000));
      const req = { projectId: PROJECT, name, bytes: c.size, contentHash: c.hash };
      // The RPC's schema refuses each before the handler; the handler again behind it.
      expect(Schema.decodeUnknownExit(IngestBeginPayload)(req)._tag, JSON.stringify(name.slice(0, 20))).toBe("Failure");
      expect(failureOf(await r.beginExit(DEV_A, req)).code, JSON.stringify(name.slice(0, 20))).toBe("INGEST_PLACE_REFUSED");
    }
    expect(r.store.live()).toEqual([]);
    const placed: Record<string, RegExp> = {
      "C:x.mp4": /^C_x-[0-9a-f]{16}\.mp4$/,
      "evil‮gpj.mp4": /^evil_gpj-[0-9a-f]{16}\.mp4$/,
      "CON.mp4": /^CON_-[0-9a-f]{16}\.mp4$/,
      ".hidden.mp4": /^_hidden-[0-9a-f]{16}\.mp4$/,
      "%2e%2e%2fx.mp4": /^_2e_2e_2fx-[0-9a-f]{16}\.mp4$/,
    };
    for (const [name, want] of Object.entries(placed)) {
      const s = await r.begin(DEV_A, inMemory(media(5000)), { name });
      expect(await r.upload(s)).toEqual([202]);
      await r.settled();
      const row = r.store.get(s.session);
      expect(row?.state, name).toBe("done");
      expect(row?.result?.location.path.slice("sources/".length), name).toMatch(want);
      expect(row?.result?.displayName, name).toBe(name);
    }
    // Every file is a plain name directly in `sources/`.
    expect(tree(r.projectDir).filter((p) => !p.startsWith("sources/") && p !== "sources/")).toEqual([]);
    expect(readdirSync(join(r.projectDir, "sources")).every((n) => /^[A-Za-z0-9_][A-Za-z0-9._-]*$/.test(n))).toBe(true);
    expect(existsSync(join(r.roots, "x"))).toBe(false);
  });

  test("content_type_confusion (HTML and SVG placed only as files; the route never serves them back)", async () => {
    const r = await ingestRig(kind);
    // The type check is the probe's allow-list by the first bytes: text starting with `<` passes as
    // SVG for its 16 MiB limit (the SVG check itself runs at `asset.probe`), so an HTML page is
    // stored as the bytes it is, under its own extension, and is no asset until probed.
    const html = Buffer.from(`<!DOCTYPE html><html><body><script>alert(document.cookie)</script>${" ".repeat(600)}</body></html>`);
    const svg = Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script><rect width="4" height="4"/>${" ".repeat(600)}</svg>`);
    const elf = Buffer.concat([Buffer.from("7f454c4602010100", "hex"), randomBytes(600)]);
    const bad = await r.begin(DEV_A, inMemory(elf), { name: "tool.html" });
    const refused = await r.put(bad, 0, elf.length);
    expect([refused.status, errorOf(refused.body).code]).toEqual([415, "ASSET_TYPE_UNSUPPORTED"]);
    for (const [bytes, name] of [[html, "page.html"], [svg, "logo.svg"]] as const) {
      const s = await r.begin(DEV_A, inMemory(bytes), { name });
      expect(await r.upload(s)).toEqual([202]);
      await r.settled();
      const row = r.store.get(s.session);
      expect(row?.state, name).toBe("done");
      expect(readFileSync(join(r.projectDir, row!.result!.location.path)).equals(bytes), name).toBe(true);
      // Every method but PUT and HEAD is refused, never with the bytes or a document type.
      for (const method of ["GET", "POST", "PATCH", "DELETE"]) {
        const got = await r.call(method, `/ingest/${s.session}`, { "ingest-token": s.token });
        expect(got.status, `${name} ${method}`).toBe(405);
        expect(got.headers["x-content-type-options"], method).toBe("nosniff");
        expect(String(got.headers["content-type"] ?? ""), method).not.toMatch(/html|svg|xml/);
        expect(got.body.includes(bytes.subarray(0, 40)), method).toBe(false);
      }
      // A HEAD answers the offset only (the session ended: the one 404).
      const head = await r.head(s);
      expect([head.status, head.body.length]).toEqual([404, 0]);
    }
  });
});

