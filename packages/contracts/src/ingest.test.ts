// Remote ingest, Task 1 (plan 2026-11-28-remote-ingest): the `ingest.*` RPCs and their rules, the
// protocol constants, the codes' classes and HTTP statuses, the begin payload's bounds and the
// settings' defaults.
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import { defaultScopes, PrincipalKind } from "./auth.ts";
import { exitCodeOf, isKnownCode } from "./error-catalogue.ts";
import {
  CHUNK_MAX,
  CHUNK_MIN,
  canImportRemotely,
  INGEST_CAPABILITY,
  INGEST_CHUNK_HASH_HEADER,
  INGEST_DEFAULTS,
  INGEST_ERROR_CODES,
  INGEST_MIN_RATE,
  INGEST_OFFSET_HEADER,
  INGEST_PATH,
  INGEST_STALL_MS,
  INGEST_STATE_HEADER,
  INGEST_TOKEN_HEADER,
  IngestBeginPayload,
  IngestBeginSuccess,
  IngestPlaced,
  IngestResult,
  IngestSessionIdSchema,
  IngestSettingsSchema,
  IngestStateSchema,
  MAX_INGEST_STREAMS,
} from "./ingest.ts";
import { RPCS as INGEST_RPCS, RULES as INGEST_RULES } from "./rpc/ingest.ts";
import { FinRpcs } from "./rpc.ts";
import { mayCall, requiredScopes, ruleOf } from "./scope-checks.ts";
import { HUMAN_ONLY, RPC_SCOPES, SCOPES } from "./scopes.ts";

const TAGS = ["ingest.begin", "ingest.resume", "ingest.status", "ingest.list", "ingest.cancel"] as const;
const HASH = `blake3:${"ab".repeat(32)}`;
const decode = <A>(schema: Schema.Codec<A>, value: unknown) => Schema.decodeUnknownExit(schema)(value, { onExcessProperty: "error" })._tag === "Success";
const begin = (over: Record<string, unknown> = {}) => ({ projectId: "p1", name: "clip.mp4", bytes: 1024, contentHash: HASH, ...over });

describe("rules and scope", () => {
  test("ingest_rpcs_have_rules", () => {
    expect(INGEST_RPCS.map((r) => r._tag)).toEqual([...TAGS]);
    expect(Object.keys(INGEST_RULES).sort()).toEqual([...TAGS].sort());
    for (const tag of TAGS) {
      expect(FinRpcs.requests.has(tag), tag).toBe(true);
      expect(RPC_SCOPES[tag], tag).toBeDefined();
      expect(ruleOf(tag).scopes, tag).toEqual(["project.ingest"]);
      expect(requiredScopes(tag, {}), tag).toEqual(["project.ingest"]);
    }
    expect(ruleOf("ingest.begin").resolve).toEqual(["project"]);
    expect(ruleOf("ingest.list").resolve).toEqual(["project"]);
    for (const tag of ["ingest.resume", "ingest.status", "ingest.cancel"] as const) expect(ruleOf(tag).resolve, tag).toBeUndefined();
  });

  test("a console principal's call carries the typed code like every human-only call", () => {
    expect(decode(IngestBeginPayload, begin({ challenge: "123456" }))).toBe(true);
    for (const tag of TAGS) expect(ruleOf(tag).unconfirmed, tag).toBeUndefined();
  });

  test("ingest_is_for_paired_devices_only (Decision 5)", () => {
    // Whatever it holds and whether a person is present: the console holds `project.ingest`
    // too, and must still be `SCOPE_DENIED` (the chain's `only` stage, `chain/authorize.ts`).
    for (const tag of TAGS) {
      expect(ruleOf(tag).only, tag).toBe("pairedDevices");
      for (const kind of PrincipalKind.literals) {
        const p = { kind, human: true, scopes: [...SCOPES] };
        expect(mayCall(p, tag, {}), `${tag} × ${kind}`).toBe(kind === "device");
      }
      expect(mayCall({ kind: "device", human: true, scopes: defaultScopes("device") }, tag, {}), tag).toBe(true);
    }
  });

  test("project_ingest_is_human_only", () => {
    expect(SCOPES).toContain("project.ingest");
    expect(HUMAN_ONLY.has("project.ingest")).toBe(true);
    // Held by a person's principals only: `local` and every agent or MCP default lack it.
    expect(defaultScopes("device")).toContain("project.ingest");
    expect(defaultScopes("console")).toContain("project.ingest");
    for (const kind of ["local", "agent", "mcp", "anonymous"] as const) expect(defaultScopes(kind), kind).not.toContain("project.ingest");
  });
});

describe("codes", () => {
  // The plan's Task 1 table: [exit, HTTP status where one is sent].
  const EXPECTED: Record<string, readonly [exit: number, status?: number]> = {
    INGEST_NOT_FOUND: [3, 404],
    INGEST_OFFSET: [4, 409],
    INGEST_BUSY: [5, 409],
    INGEST_PAUSED: [5, 409],
    INGEST_CHUNK_HASH: [3, 422],
    INGEST_HASH_MISMATCH: [4],
    INGEST_QUOTA: [5, 507],
    INGEST_TOO_MANY: [5],
    INGEST_PLACE_REFUSED: [7],
    INGEST_EXPIRED: [3],
  };

  test("ingest_codes_registered", () => {
    expect(Object.keys(INGEST_ERROR_CODES).sort()).toEqual(Object.keys(EXPECTED).sort());
    for (const [code, [exit, status]] of Object.entries(EXPECTED)) {
      expect(isKnownCode(code), code).toBe(true);
      expect(exitCodeOf(code), code).toBe(exit);
      const row = INGEST_ERROR_CODES[code as keyof typeof INGEST_ERROR_CODES] as { exit: number; status?: number };
      expect(row.exit, code).toBe(exit);
      expect(row.status, code).toBe(status);
    }
    // Reused, not redefined here.
    expect(isKnownCode("ASSET_TYPE_UNSUPPORTED")).toBe(true);
    expect(isKnownCode("PATH_NOT_ALLOWED")).toBe(true);
    expect(Object.keys(INGEST_ERROR_CODES)).not.toContain("ASSET_TYPE_UNSUPPORTED");
  });
});

describe("protocol constants", () => {
  test("names_and_bounds", () => {
    expect(INGEST_PATH).toBe("/ingest/");
    expect([INGEST_TOKEN_HEADER, INGEST_OFFSET_HEADER, INGEST_CHUNK_HASH_HEADER, INGEST_STATE_HEADER]).toEqual(["Ingest-Token", "Ingest-Offset", "Ingest-Chunk-Hash", "Ingest-State"]);
    expect([CHUNK_MIN, CHUNK_MAX]).toEqual([1 << 20, 64 << 20]);
    expect(MAX_INGEST_STREAMS).toBe(16);
    expect(INGEST_STALL_MS).toBe(30_000);
    expect(INGEST_MIN_RATE).toBe(64 * 1024);
  });
});

describe("begin payload", () => {
  test("begin_payload_accepts_a_plain_request", () => {
    expect(decode(IngestBeginPayload, begin())).toBe(true);
    expect(decode(IngestBeginPayload, begin({ mtimeMs: 1_700_000_000_000 }))).toBe(true);
    expect(decode(IngestBeginPayload, begin({ name: "відео.mp4" }))).toBe(true);
    expect(decode(IngestBeginPayload, begin({ name: "clip. .mp4" }))).toBe(true);
  });

  test("begin_payload_refuses_bad_hash (not blake3: + 64 lower hex)", () => {
    for (const contentHash of ["", "blake3:", `blake3:${"ab".repeat(31)}`, `blake3:${"ab".repeat(33)}`, `blake3:${"AB".repeat(32)}`, `blake3:${"zz".repeat(32)}`, "ab".repeat(32), `sha256:${"ab".repeat(32)}`, `BLAKE3:${"ab".repeat(32)}`, `${HASH}\n`, 7]) {
      expect(decode(IngestBeginPayload, begin({ contentHash })), String(contentHash)).toBe(false);
    }
    expect(decode(IngestBeginPayload, { projectId: "p1", name: "a.mp4", bytes: 1 })).toBe(false);
  });

  test("begin_payload_refuses_bad_name (empty, /, .., a control byte, over 255 bytes)", () => {
    for (const name of ["", "a/b.mp4", "/abs.mp4", "a\\b.mp4", ".", "..", "a\0b.mp4", "a\nb.mp4", "a\x7fb.mp4", "a".repeat(256), "é".repeat(128)]) {
      expect(decode(IngestBeginPayload, begin({ name })), JSON.stringify(name)).toBe(false);
    }
    // The bound is bytes of UTF-8, not characters.
    expect(decode(IngestBeginPayload, begin({ name: "a".repeat(255) }))).toBe(true);
    expect(decode(IngestBeginPayload, begin({ name: "é".repeat(127) }))).toBe(true);
    expect(decode(IngestBeginPayload, begin({ name: 5 }))).toBe(false);
  });

  test("bytes_bounds (0, negative, over 2^53 − 1)", () => {
    for (const bytes of [0, -1, 1.5, 2 ** 53, 2 ** 53 + 2, Number.POSITIVE_INFINITY, Number.NaN, "10", null]) {
      expect(decode(IngestBeginPayload, begin({ bytes })), String(bytes)).toBe(false);
    }
    for (const bytes of [1, 2 ** 31, Number.MAX_SAFE_INTEGER]) expect(decode(IngestBeginPayload, begin({ bytes })), String(bytes)).toBe(true);
    expect(decode(IngestBeginPayload, begin({ mtimeMs: -1 }))).toBe(false);
    expect(decode(IngestBeginPayload, begin({ extra: true }))).toBe(false);
  });
});

describe("session ids", () => {
  // The server mints them; fin-node's staging takes only this alphabet, so one id is one folder
  // name on a case-insensitive volume too (review of plan Task 2, item 2).
  test("session_ids_are_lowercase_canonical", () => {
    for (const ok of ["s1", "01jabc_def-9", "a".repeat(64)]) expect(decode(IngestSessionIdSchema, ok), ok).toBe(true);
    for (const bad of ["S1", "sA", "", "a".repeat(65), "a/b", "a.b"]) expect(decode(IngestSessionIdSchema, bad), bad).toBe(false);
  });
});

describe("answers", () => {
  const location = { root: { kind: "project" }, path: "sources/clip-0123456789abcdef.mp4" };
  const FP = `fp2:${"cd".repeat(32)}`;
  const result = { location, path: join(tmpdir(), "p", location.path), fingerprint: FP, contentHash: HASH, bytes: 1024, displayName: "clip.mp4" };
  const placed = { location, path: result.path, fingerprint: FP, contentHash: HASH };

  test("begin_answers_a_session_or_an_existing_file", () => {
    const session = { kind: "session", session: "s1", offset: 0, chunkBytes: 16 << 20, token: "tok", expiresAt: 1, sessionExpiresAt: 2 };
    expect(decode(IngestBeginSuccess, session)).toBe(true);
    expect(decode(IngestBeginSuccess, { ...session, syncNotice: { kind: "syncUpload", provider: "icloud", bytes: 1024 } })).toBe(true);
    expect(decode(IngestBeginSuccess, { kind: "existing", placed })).toBe(true);
    expect(decode(IngestBeginSuccess, {})).toBe(false);
  });

  test("states_and_result", () => {
    expect(Schema.decodeUnknownSync(IngestStateSchema)("placing")).toBe("placing");
    for (const state of ["open", "placing", "done", "failed"]) expect(decode(IngestStateSchema, state), state).toBe(true);
    expect(decode(IngestStateSchema, "cancelled")).toBe(false);
    expect(decode(IngestResult, result)).toBe(true);
    expect(decode(IngestResult, { ...result, contentHash: "sha:1" })).toBe(false);
  });

  test("placed_file_is_in_the_project_sources_with_an_absolute_path_and_fp2", () => {
    const BAD: ReadonlyArray<readonly [string, Record<string, unknown>]> = [
      ["legacy root", { location: { ...location, root: { kind: "legacy" } } }],
      ["library root", { location: { ...location, root: { kind: "library", id: "l1" } } }],
      ["folder root", { location: { ...location, root: { kind: "folder", id: "f1" } } }],
      ["outside sources/", { location: { ...location, path: "clip.mp4" } }],
      ["sources/ itself", { location: { ...location, path: "sources/" } }],
      ["climbs out of sources/", { location: { ...location, path: "sources/../project.json" } }],
      ["climbs out by a backslash", { location: { ...location, path: "sources/..\\outside.mp4" } }],
      ["backslash in sources/", { location: { ...location, path: "sources/a\\b.mp4" } }],
      ["control character in sources/", { location: { ...location, path: "sources/a\u0001.mp4" } }],
      ["relative path", { path: "relative.mp4" }],
      ["NUL in a drive path", { path: "C:\\p\\sources\\clip\u0000.mp4" }],
      ["NUL in a POSIX path", { path: "/p/sources/clip\u0000.mp4" }],
      ["empty path", { path: "" }],
      ["bad fingerprint", { fingerprint: "bad" }],
      ["blake3 fingerprint", { fingerprint: HASH }],
      ["short fp2", { fingerprint: "fp2:abc" }],
      ["upper-case fp2", { fingerprint: `fp2:${"CD".repeat(32)}` }],
    ];
    expect(decode(IngestResult, result)).toBe(true);
    expect(decode(IngestPlaced, placed)).toBe(true);
    expect(decode(IngestPlaced, { ...placed, path: "C:\\p\\sources\\clip.mp4" })).toBe(true);
    expect(decode(IngestPlaced, { ...placed, path: "\\\\?\\C:\\p\\sources\\clip.mp4" })).toBe(true);
    expect(decode(IngestPlaced, { ...placed, path: "\\\\host\\share\\sources\\clip.mp4" })).toBe(true);
    for (const [why, over] of BAD) {
      expect(decode(IngestResult, { ...result, ...over }), `result: ${why}`).toBe(false);
      expect(decode(IngestPlaced, { ...placed, ...over }), `placed: ${why}`).toBe(false);
      expect(decode(IngestBeginSuccess, { kind: "existing", placed: { ...placed, ...over } }), `begin: ${why}`).toBe(false);
    }
  });
});

describe("server.ingest settings", () => {
  test("settings_defaults", () => {
    expect(INGEST_DEFAULTS).toEqual({ reserveBytes: 10 * 2 ** 30, reservePercent: 5, idleHours: 48, maxAgeDays: 30, chunkBytes: 16 << 20 });
    expect(decode(IngestSettingsSchema, {})).toBe(true);
    expect(decode(IngestSettingsSchema, INGEST_DEFAULTS)).toBe(true);
  });

  test("settings_bounds", () => {
    expect(decode(IngestSettingsSchema, { chunkBytes: CHUNK_MIN })).toBe(true);
    expect(decode(IngestSettingsSchema, { chunkBytes: CHUNK_MAX })).toBe(true);
    for (const bad of [{ chunkBytes: CHUNK_MIN - 1 }, { chunkBytes: CHUNK_MAX + 1 }, { reserveBytes: -1 }, { reservePercent: -1 }, { reservePercent: 101 }, { idleHours: 0 }, { maxAgeDays: 0 }, { idleHours: 1.5 }, { unknown: 1 }]) {
      expect(decode(IngestSettingsSchema, bad), JSON.stringify(bad)).toBe(false);
    }
  });
});

describe("the remote import capability rule", () => {
  const listed = [INGEST_CAPABILITY, "asset.probe"];
  const unlisted = ["asset.probe", "tx.commit"];

  test("remote_platforms_need_capability", () => {
    for (const platform of ["ios", "android", "web", "other"] as const) {
      for (const loopback of [true, false]) {
        expect(canImportRemotely(listed, platform, loopback), `${platform} listed`).toBe(true);
        expect(canImportRemotely(unlisted, platform, loopback), `${platform} unlisted`).toBe(false);
        expect(canImportRemotely([], platform, loopback), `${platform} none`).toBe(false);
      }
    }
  });

  test("desktop_loopback_imports_by_path", () => {
    for (const platform of ["macos", "windows", "linux"] as const) {
      expect(canImportRemotely(unlisted, platform, true), `${platform} unlisted`).toBe(true);
      expect(canImportRemotely([], platform, true), `${platform} none`).toBe(true);
      expect(canImportRemotely(listed, platform, true), `${platform} listed`).toBe(true);
      // A desktop shell on another machine is remote: it needs the capability like any client.
      expect(canImportRemotely(unlisted, platform, false), `${platform} remote unlisted`).toBe(false);
      expect(canImportRemotely(listed, platform, false), `${platform} remote listed`).toBe(true);
    }
  });

  test("capability_name_is_an_rpc_tag", () => {
    expect(INGEST_CAPABILITY).toBe("ingest.begin");
    expect([...FinRpcs.requests.keys()]).toContain(INGEST_CAPABILITY);
  });
});
