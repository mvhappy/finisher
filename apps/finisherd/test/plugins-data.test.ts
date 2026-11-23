// Plugin data by plugin + project + holder (sp8 §3.3, §5.1; arch D53; #310): the holder of
// each class, the directory path, the removal of an ended holder, the start sweep (fails
// closed) and the move of the layout before #310 (`data/`, `authdata/`). Pure file-system
// tests; the host's use of them is in `plugins-authority.test.ts`.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { JobView } from "@finisher/contracts";
import { afterEach, describe, expect, test } from "vitest";
import { principalClass } from "../src/plugins/host/keys.ts";
import { holderLive, holderOfClass, holderView, jobDataDir, LEGACY_AUTHDATA, LEGACY_DATA, migratePluginData, OWNER_HOLDER, PLUGIN_DATA, pluginDataPath, sweepHolderData } from "../src/plugins/host/plugin-data.ts";
import { rightsFor } from "../src/plugins/host/rights.ts";

const cleanups: Array<() => void> = [];
afterEach(() => {
  for (const c of cleanups.splice(0).reverse()) c();
});

function serverData(): string {
  const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-data-")));
  cleanups.push(() => rmSync(sd, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));
  return sd;
}

const at = (sd: string, ...parts: string[]) => join(sd, ...PLUGIN_DATA, "@test", "probe", ...parts);
function plant(dir: string, file = "state.json"): void {
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, file), "{}");
}

describe("holders", () => {
  test("holder_of_class: people and system share owner, an agent tree is its root session, others their credential", () => {
    const roots = (id: string) => (id === "CHILD" ? "ROOT" : undefined);
    const holder = (kind: string, id: string) => holderOfClass(principalClass({ kind, id } as never, roots));
    for (const kind of ["local", "console", "device"]) expect(holder(kind, "x")).toBe(OWNER_HOLDER);
    expect(holder("system", "library")).toBe(OWNER_HOLDER);
    expect(holder("agent", "ROOT")).toBe("session-ROOT");
    // A child session is its tree's holder (design review 2026-11-19, point 3).
    expect(holder("agent", "CHILD")).toBe("session-ROOT");
    expect(holder("mcp", "01MCP")).toBe("cred-mcp-01MCP");
    // A class that is not a plain `<kind>:<id>` gets a hashed name, never a path part.
    expect(holderOfClass("odd/class")).toMatch(/^x[0-9a-f]{16}$/);
    expect(holderOfClass("agent:../x")).toMatch(/^x[0-9a-f]{16}$/);
  });

  test("plugin_data_path: pdata/@pub/name/<project|_>/<holder>; never a rights hash", () => {
    const sd = "/srv/fin";
    expect(pluginDataPath(sd, "@test/probe@1.0.0", "p1", "session-R")).toBe(join(sd, "plugins", "pdata", "@test", "probe", "p1", "session-R"));
    expect(pluginDataPath(sd, "@test/probe", undefined, OWNER_HOLDER)).toBe(join(sd, "plugins", "pdata", "@test", "probe", "_", "owner"));
    expect(() => pluginDataPath(sd, "@test/probe", "../p", OWNER_HOLDER)).toThrow();
    expect(() => pluginDataPath(sd, "@test/probe", "p1", "../owner")).toThrow();
    expect(() => pluginDataPath(sd, "test/probe", "p1", OWNER_HOLDER)).toThrow();
  });

  test("job_data_dir: two rights of one tree share the directory; an ended holder gets none", () => {
    const sd = serverData();
    const job = (scopes: string[]): JobView =>
      ({
        id: "j",
        owner: { kind: "agent", id: "ROOT" },
        via: { plugin: "@test/probe@1.0.0" },
        project: "p1",
        rights: rightsFor({ invoker: { kind: "agent", id: "ROOT", scopes: scopes as never, projects: "*" }, grants: [{ perm: "fs", scope: "pluginData", access: "readWrite" }], class: "agent:ROOT", sessionRoot: "br1" }),
      }) as unknown as JobView;
    const wide = jobDataDir(sd, job(["project.read", "project.write"]), "session-ROOT");
    const narrow = jobDataDir(sd, job(["project.read"]), "session-ROOT");
    expect(wide?.path).toBe(at(sd, "p1", "session-ROOT"));
    expect(narrow?.path).toBe(wide?.path);
    expect(wide?.write).toBe(true);
    rmSync(at(sd, "p1", "session-ROOT"), { recursive: true });
    expect(jobDataDir(sd, job(["project.read"]), "session-ROOT", (h) => h === "session-ROOT")).toBeUndefined();
    expect(existsSync(at(sd, "p1", "session-ROOT"))).toBe(false);
  });

  test("holder_view: every live credential's holder; what a failed lookup leaves unknown", () => {
    const roots = (id: string) => (id === "CHILD" ? "ROOT" : undefined);
    const view = holderView({ list: () => [{ kind: "agent", id: "CHILD" }, { kind: "mcp", id: "M" }] }, roots);
    expect(view).toEqual({ holders: new Set(["session-ROOT", "cred-mcp-M"]), sessionsKnown: true, validUntil: Infinity });
    // A cached view is valid until the first clock expiry (idle from the last use, or absolute).
    expect(holderView({ list: () => [{ kind: "mcp", id: "A", createdAt: 0, lastUsedAt: 50, idleExpiryS: 1, absoluteExpiryAt: 5000 }, { kind: "mcp", id: "B", createdAt: 0, idleExpiryS: 10 }] }, roots)?.validUntil).toBe(1050);
    expect([holderLive(view, "session-ROOT"), holderLive(view, "session-X"), holderLive(view, "cred-mcp-M"), holderLive(view, "cred-mcp-X"), holderLive(view, OWNER_HOLDER)]).toEqual([true, false, true, false, true]);
    // No list: nothing is known about credential holders.
    expect(holderView({}, roots)).toBeUndefined();
    expect(holderLive(undefined, "cred-mcp-M")).toBeUndefined();
    expect(holderLive(undefined, OWNER_HOLDER)).toBe(true);
    expect(
      holderView(
        {
          list: () => {
            throw new Error("busy");
          },
        },
        roots,
      ),
    ).toBeUndefined();
    // A root lookup that fails leaves every session holder unknown, never another
    // credential's: a revoked MCP credential is still known ended.
    const failing = () => {
      throw new Error("no sessions table");
    };
    const partial = holderView({ list: () => [{ kind: "agent", id: "CHILD" }, { kind: "mcp", id: "M" }] }, failing);
    expect(partial?.sessionsKnown).toBe(false);
    expect([holderLive(partial, "session-ROOT"), holderLive(partial, "cred-mcp-M"), holderLive(partial, "cred-mcp-GONE")]).toEqual([undefined, true, false]);
  });
});

describe("removal and the start sweep", () => {
  test("sweep: removes session and credential holders that are not live; keeps owner, subjects and unknown names", () => {
    const sd = serverData();
    const names = ["session-LIVE", "session-GONE", "cred-mcp-LIVE", "cred-mcp-GONE", OWNER_HOLDER, "subject-x", "xabc", "other"];
    for (const n of names) plant(at(sd, "p1", n));
    expect(sweepHolderData(sd, { holders: new Set(["session-LIVE", "cred-mcp-LIVE"]), sessionsKnown: true, validUntil: Infinity })).toBe(2);
    expect(names.filter((n) => existsSync(at(sd, "p1", n)))).toEqual(["session-LIVE", "cred-mcp-LIVE", OWNER_HOLDER, "subject-x", "xabc", "other"]);
    // Fails closed: without a list of live credentials nothing is removed; with unknown
    // session roots, no session holder.
    expect(sweepHolderData(sd, undefined)).toBe(0);
    plant(at(sd, "p1", "session-GONE"));
    plant(at(sd, "p1", "cred-mcp-GONE"));
    expect(sweepHolderData(sd, { holders: new Set(["cred-mcp-LIVE"]), sessionsKnown: false, validUntil: Infinity })).toBe(1);
    expect([existsSync(at(sd, "p1", "session-GONE")), existsSync(at(sd, "p1", "cred-mcp-GONE"))]).toEqual([true, false]);
    expect(existsSync(at(sd, "p1", "session-LIVE"))).toBe(true);
  });
});

describe("what the start sweep reports (#336)", () => {
  test("sweep_report: the count and bytes of the ended holders' directories removed, once; kept data and link targets are not counted", () => {
    const sd = serverData();
    const outside = join(sd, "outside");
    mkdirSync(outside);
    writeFileSync(join(outside, "big.bin"), Buffer.alloc(5000));
    mkdirSync(at(sd, "p1", "session-GONE"), { recursive: true });
    writeFileSync(join(at(sd, "p1", "session-GONE"), "a"), Buffer.alloc(10));
    mkdirSync(join(at(sd, "_", "cred-mcp-GONE"), "deep"), { recursive: true });
    writeFileSync(join(at(sd, "_", "cred-mcp-GONE"), "deep", "b"), Buffer.alloc(20));
    // A link to a directory outside (a junction on Windows: no symlink privilege needed).
    symlinkSync(outside, join(at(sd, "_", "cred-mcp-GONE"), "link"), process.platform === "win32" ? "junction" : "dir");
    if (process.platform === "linux") {
      // A name that is not UTF-8 still counts (5 bytes more).
      const raw = Buffer.concat([Buffer.from(join(at(sd, "_", "cred-mcp-GONE"), "deep") + "/"), Buffer.from([0x66, 0xff])]);
      writeFileSync(raw, Buffer.alloc(5));
    }
    for (const kept of [OWNER_HOLDER, "session-LIVE"]) {
      mkdirSync(at(sd, "p1", kept), { recursive: true });
      writeFileSync(join(at(sd, "p1", kept), "big"), Buffer.alloc(1000));
    }
    const reports: [number, number][] = [];
    const view = { holders: new Set(["session-LIVE"]), sessionsKnown: true, validUntil: Infinity };
    expect(sweepHolderData(sd, view, () => {}, (n, bytes) => reports.push([n, bytes]))).toBe(2);
    expect(reports).toEqual([[2, process.platform === "linux" ? 35 : 30]]);
    expect(existsSync(join(outside, "big.bin"))).toBe(true);
    // Nothing left to remove, or a view that cannot tell: no report.
    expect(sweepHolderData(sd, view, () => {}, (n, bytes) => reports.push([n, bytes]))).toBe(0);
    plant(at(sd, "p1", "session-GONE"));
    expect(sweepHolderData(sd, undefined, () => {}, (n, bytes) => reports.push([n, bytes]))).toBe(0);
    expect(reports).toHaveLength(1);
  });
});

describe("migration of the layout before #310", () => {
  test("data/ moves to pdata/…/owner, authdata/ is removed, and a second run changes nothing", () => {
    const sd = serverData();
    const old = (...p: string[]) => join(sd, ...LEGACY_DATA, ...p);
    plant(old("@test", "probe", "p1"));
    plant(old("@test", "probe", "_"), "cache.bin");
    plant(join(sd, ...LEGACY_AUTHDATA, "@test", "probe", "p1", `agent-R.${"a".repeat(32)}.3`));
    const warnings: string[] = [];
    expect(migratePluginData(sd, (m) => warnings.push(m)).moved).toBe(2);
    expect(readFileSync(join(at(sd, "p1", OWNER_HOLDER), "state.json"), "utf8")).toBe("{}");
    expect(existsSync(join(at(sd, "_", OWNER_HOLDER), "cache.bin"))).toBe(true);
    expect(existsSync(join(sd, ...LEGACY_DATA))).toBe(false);
    expect(existsSync(join(sd, ...LEGACY_AUTHDATA))).toBe(false);
    expect(warnings).toEqual([]);
    expect(migratePluginData(sd, (m) => warnings.push(m)).moved).toBe(0);
    expect(existsSync(join(at(sd, "p1", OWNER_HOLDER), "state.json"))).toBe(true);
  });

  test("a target that already exists is kept, the source left in place with a warning", () => {
    const sd = serverData();
    plant(join(sd, ...LEGACY_DATA, "@test", "probe", "p1"), "old.json");
    plant(at(sd, "p1", OWNER_HOLDER), "new.json");
    const warnings: string[] = [];
    expect(migratePluginData(sd, (m) => warnings.push(m))).toEqual({ moved: 0, blocked: new Set() });
    expect(existsSync(join(at(sd, "p1", OWNER_HOLDER), "new.json"))).toBe(true);
    expect(existsSync(join(at(sd, "p1", OWNER_HOLDER), "old.json"))).toBe(false);
    expect(existsSync(join(sd, ...LEGACY_DATA, "@test", "probe", "p1", "old.json"))).toBe(true);
    expect(warnings).toHaveLength(1);
  });

  test.skipIf(process.platform === "win32" || process.getuid?.() === 0)("a move that fails blocks the destination until it succeeds (review of #310)", () => {
    const sd = serverData();
    const parent = join(sd, ...LEGACY_DATA, "@test", "probe");
    plant(join(parent, "p1"));
    chmodSync(parent, 0o500);
    cleanups.push(() => {
      if (existsSync(parent)) chmodSync(parent, 0o700);
    });
    const warnings: string[] = [];
    const r = migratePluginData(sd, (m) => warnings.push(m));
    expect(r.moved).toBe(0);
    expect([...r.blocked]).toEqual([at(sd, "p1", OWNER_HOLDER)]);
    expect(warnings).toHaveLength(1);
    // Once it can move, the next start moves it.
    chmodSync(parent, 0o700);
    expect(migratePluginData(sd, () => {}).moved).toBe(1);
    expect(existsSync(join(at(sd, "p1", OWNER_HOLDER), "state.json"))).toBe(true);
  });

  test.skipIf(process.platform === "win32" || process.getuid?.() === 0)("a directory the sweep or the migration cannot remove never stops the start (sixth review of #310)", () => {
    const sd = serverData();
    const stuck = join(at(sd, "p1", "cred-mcp-GONE"), "ro");
    plant(stuck);
    chmodSync(stuck, 0o500);
    const auth = join(sd, ...LEGACY_AUTHDATA, "@test", "probe", "p1", "k", "ro");
    plant(auth);
    chmodSync(auth, 0o500);
    cleanups.push(() => {
      for (const d of [stuck, auth]) if (existsSync(d)) chmodSync(d, 0o700);
    });
    const warnings: string[] = [];
    const reports: number[] = [];
    expect(() => sweepHolderData(sd, { holders: new Set(), sessionsKnown: true, validUntil: Infinity }, (m) => warnings.push(m), (n) => reports.push(n))).not.toThrow();
    // A holder that could not be removed is not counted as removed (#336).
    expect(reports).toEqual([]);
    expect(() => migratePluginData(sd, (m) => warnings.push(m))).not.toThrow();
    expect(warnings.length).toBeGreaterThanOrEqual(2);
  });
});

