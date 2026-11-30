// The shared CLI locator's trust and identity (#874, review of e1c555581): a group is trusted for
// write only when it is the user's alone; every hop of a link is checked; detection carries the
// checked target and its identity out, and a launch refuses an absent or changed one.
import { describe, expect, test } from "vitest";
import { accountDb, exclusiveGroup, readDsclList, readGroups, readPrimaries } from "../src/sandbox/account-db.ts";
import { checkedTarget, checkProbed, identityKey, resolveCli, trustedGroups } from "../src/agent/cli/locate.ts";
import { CLAUDE_SPEC } from "../src/agent/claude/locate.ts";

const db = (members: Record<number, string[] | undefined>, primaries: Record<number, string[]> | undefined) => ({
  members: (g: number) => members[g],
  primaryOf: (g: number) => (primaries === undefined ? undefined : (primaries[g] ?? [])),
});

describe("the private-group exception (review of e1c555581)", () => {
  test("the_private_group_needs_no_other_member_or_primary_account", () => {
    expect(exclusiveGroup(1000, "u", db({ 1000: [] }, { 1000: ["u"] }))).toBe(true);
    expect(exclusiveGroup(1000, "u", db({ 1000: ["u"] }, { 1000: ["u"] }))).toBe(true);
    // An empty member list does not prove it: another account has the gid as its primary group.
    expect(exclusiveGroup(1000, "u", db({ 1000: [] }, { 1000: ["u", "v"] }))).toBe(false);
    expect(exclusiveGroup(1000, "u", db({ 1000: ["v"] }, { 1000: ["u"] }))).toBe(false);
    // Not established: the group or the accounts cannot be read, or the listing lacks the user.
    expect(exclusiveGroup(1000, "u", db({}, { 1000: ["u"] }))).toBe(false);
    expect(exclusiveGroup(1000, "u", db({ 1000: [] }, undefined))).toBe(false);
    expect(exclusiveGroup(1000, "u", db({ 1000: [] }, { 1000: [] }))).toBe(false);
    // Only the user's own primary gid, and only with a known user.
    expect(trustedGroups(1000, "u", db({ 1000: [], 1001: [] }, { 1000: ["u"], 1001: ["u"] }))(1001)).toBe(false);
    expect(trustedGroups(1000, undefined, db({ 1000: [] }, { 1000: ["u"] }))(1000)).toBe(false);
    expect(trustedGroups(1000, "u", db({ 1000: [] }, { 1000: ["u"] }))(1000)).toBe(true);
  });

  test("account_database_sources_per_platform", () => {
    expect(readGroups("root:x:0:\nu:x:1000:\nstaff:x:50:a,b\n")).toEqual(new Map([[0, []], [1000, []], [50, ["a", "b"]]]));
    expect(readPrimaries("root:x:0:0::/root:/bin/sh\nu:x:1000:1000::/home/u:/bin/zsh\nv:x:1001:1000::/home/v:/bin/sh\n")).toEqual(new Map([[0, ["root"]], [1000, ["u", "v"]]]));
    expect(readDsclList("root   0\nu      20\nv      20\n")).toEqual(new Map([[0, ["root"]], [20, ["u", "v"]]]));
    // Linux: getent first, else the files; neither readable is unknown (refused).
    const calls: string[] = [];
    const linux = accountDb("linux", {
      exec: (cmd, args) => {
        calls.push([cmd, ...args].join(" "));
        return args[0] === "group" ? "u:x:1000:\n" : "u:x:1000:1000::/home/u:/bin/sh\nv:x:1001:1000::/home/v:/bin/sh\n";
      },
      read: () => undefined,
    });
    expect(exclusiveGroup(1000, "u", linux)).toBe(false);
    expect(calls).toEqual(["getent group 1000", "getent passwd"]);
    const files = accountDb("linux", { exec: () => undefined, read: (p) => (p === "/etc/group" ? "u:x:1000:\n" : "u:x:1000:1000::/home/u:/bin/sh\n") });
    expect(exclusiveGroup(1000, "u", files)).toBe(true);
    expect(exclusiveGroup(1000, "u", accountDb("linux", { exec: () => undefined, read: () => undefined }))).toBe(false);
    // macOS: the local directory.
    const mac = accountDb("darwin", {
      exec: (_cmd, args) => (args[2] === "/Users" ? "u 501\nroot 0\n" : args[2] === "/Groups" ? "u 501\nstaff 20\n" : args[2] === "/Groups/u" ? "" : undefined),
    });
    expect(exclusiveGroup(501, "u", mac)).toBe(true);
    expect(exclusiveGroup(20, "u", mac)).toBe(false);
  });
});

type Entry = [uid: number, mode: number, kind: "d" | "f" | "l", target?: string];
/** A fake file system: each path's owner, mode and kind (a link with its target), never followed. */
const fsOf = (entries: Record<string, Entry>) => ({
  lstat: (p: string) => {
    const e = entries[p];
    if (e === undefined) throw new Error(`ENOENT ${p}`);
    return { uid: e[0], mode: e[1], dev: 1, ino: p.length, size: 10, mtimeMs: 5, ctimeMs: 6, isDirectory: () => e[2] === "d", isSymbolicLink: () => e[2] === "l" };
  },
  readlink: (p: string) => entries[p]?.[3] ?? "",
  uid: 1000,
});
const BASE: Record<string, Entry> = {
  "/": [0, 0o755, "d"],
  "/home": [0, 0o755, "d"],
  "/home/u": [1000, 0o755, "d"],
  "/home/u/bin": [1000, 0o755, "d"],
  "/home/u/real": [1000, 0o755, "d"],
  "/home/u/real/claude": [1000, 0o755, "f"],
  "/srv": [0, 0o755, "d"],
  "/srv/hop": [1000, 0o755, "d"],
};

describe("every hop of the traversal is checked (review of e1c555581)", () => {
  test("every_link_hop_and_its_folder_is_checked", () => {
    // `bin/claude` → `/srv/hop/claude` → `../../home/u/real/claude`: the middle hop's folder too.
    const chain = { ...BASE, "/home/u/bin/claude": [1000, 0o777, "l", "/srv/hop/claude"] as Entry, "/srv/hop/claude": [1000, 0o777, "l", "../../home/u/real/claude"] as Entry };
    expect(checkedTarget("/home/u/bin/claude", fsOf(chain))).toEqual({ real: "/home/u/real/claude", identity: { dev: 1, ino: "/home/u/real/claude".length, size: 10, mtimeMs: 5, ctimeMs: 6 } });
    // A writable folder holding a middle hop, off both the found and the canonical chains.
    expect(checkedTarget("/home/u/bin/claude", fsOf({ ...chain, "/srv/hop": [1000, 0o777, "d"] }))).toEqual({ problem: "/srv/hop is writable by other users" });
    // A link another user owns (its own mode means nothing; its owner does).
    expect(checkedTarget("/home/u/bin/claude", fsOf({ ...chain, "/srv/hop/claude": [1001, 0o777, "l", "../../home/u/real/claude"] }))).toEqual({ problem: "/srv/hop/claude is owned by another user (uid 1001)" });
    // A folder link on the way (`/home/u/bin` → `/srv/hop`), then the file there.
    const dirLink = { ...BASE, "/home/u/bin": [1000, 0o777, "l", "/srv/hop"] as Entry, "/srv/hop/claude": [1000, 0o755, "f"] as Entry };
    expect(checkedTarget("/home/u/bin/claude", fsOf(dirLink))).toMatchObject({ real: "/srv/hop/claude" });
    expect(checkedTarget("/home/u/bin/claude", fsOf({ ...dirLink, "/srv": [0, 0o775, "d"] }))).toEqual({ problem: "/srv is writable by its group" });
    // A loop, a folder, a missing file: refused.
    expect(checkedTarget("/home/u/bin/claude", fsOf({ ...BASE, "/home/u/bin/claude": [1000, 0o777, "l", "claude"] }))).toMatchObject({ problem: expect.stringMatching(/too many links/) });
    expect(checkedTarget("/home/u/bin", fsOf(BASE))).toMatchObject({ problem: expect.stringMatching(/cannot be resolved/) });
    expect(checkedTarget("/home/u/bin/claude", fsOf(BASE))).toEqual({ problem: "/home/u/bin/claude cannot be read" });
  });

  test("the_search_hands_out_the_checked_target_and_identity", () => {
    const id = { dev: 7, ino: 8, size: 9, mtimeMs: 10, ctimeMs: 11 };
    const r = resolveCli(CLAUDE_SPEC, { pathEnv: "/a", platform: "linux", isFile: (p) => p === "/a/claude", realpath: () => "/b/claude", identity: () => id });
    expect(r).toMatchObject({ path: "/a/claude", real: "/b/claude", identity: id });
  });

  test("an_absent_identity_is_refused_at_the_launch", () => {
    const e = (() => {
      try {
        checkProbed(CLAUDE_SPEC, "/b/claude", undefined);
      } catch (x) {
        return x;
      }
    })();
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "binaryChanged" } });
    expect(() => checkProbed(CLAUDE_SPEC, undefined, { dev: 1, ino: 1, size: 1, mtimeMs: 1, ctimeMs: 1 })).toThrow();
  });

  test("a_change_in_place_with_its_mtime_put_back_is_another_file (review of ec8451e37)", () => {
    const id = { dev: 1, ino: 2, size: 3, mtimeMs: 4, ctimeMs: 5 };
    expect(checkProbed(CLAUDE_SPEC, "/b/claude", id, () => id)).toBe("/b/claude");
    expect(() => checkProbed(CLAUDE_SPEC, "/b/claude", id, () => ({ ...id, ctimeMs: 6 }))).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "binaryChanged" }) }));
    expect(identityKey("/b/claude", id)).not.toBe(identityKey("/b/claude", { ...id, ctimeMs: 6 }));
  });
});

describe("a provider line for anyone but a present person (review of e1c555581)", () => {
  test("untrusted_messages_name_no_path_for_a_non_person", async () => {
    const { unplaced } = await import("../src/agent/rpc.ts");
    const line = {
      harness: "claudeCode",
      path: "/home/u/real/claude",
      problem: { code: "PROVIDER_UNAVAILABLE", message: "Claude Code was found only where Finisher does not run it: /srv/hop is writable by other users", fix: "make /home/u/bin writable only by you" },
      warnings: [{ code: "W", message: "seen at /opt/x/claude", details: {} }],
    };
    const out = unplaced(line);
    expect(out).not.toHaveProperty("path");
    expect(JSON.stringify(out)).not.toMatch(/\/srv\/hop|\/home\/u|\/opt\/x/);
    expect(out.problem?.message).toBe("Claude Code was found only where Finisher does not run it: <path> is writable by other users");
  });
});
