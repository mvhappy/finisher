// The trust check's macOS admin exception and extended ACLs (#874, judge decisions of
// 2026-11-30): group write is trusted for gid 80 (matched by number, never by the name `admin`)
// only when the server's user is a member of it; an owner may be root, the server's user or an
// admin; any ACL entry that lets anyone outside root, the server's user and the trusted groups
// write, append, delete or chown refuses the path. Every folder up to `/`, every link hop and the
// file reached are checked. Everything runs through injected stat, ACL and group seams.
import { execFileSync } from "node:child_process";
import { lstatSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import { pathAcl, type PathAclEntry, type PathAclRead } from "@finisher/fin-node";
import { ADMIN_GID, type AclEntry, checkedTarget, hostTrust, macAclEntries, macPrincipal, parseGetfacl, type TrustFs, type TrustStat } from "../src/agent/cli/trust.ts";
import { EXEC_RESPAWN_PAUSE_MS, EXEC_TIMEOUT_MS, type ExecSync, retryingExec } from "../src/sandbox/acl.ts";

type Entry = [uid: number, gid: number, mode: number, kind: "d" | "f" | "l", target?: string];
const UID = 501;
const OTHER_ADMIN = 502;
const STRANGER = 503;

/** A fake file system: each path's owner, group, mode and kind; ACLs by path; admin members by uid. */
function fsOf(entries: Record<string, Entry>, o: { acls?: Record<string, AclEntry[] | undefined>; admins?: number[]; adminSeam?: boolean } = {}): TrustFs & { aclAsked: string[] } {
  const aclAsked: string[] = [];
  const admins = new Set(o.admins ?? [UID]);
  return {
    lstat: (p) => {
      const e = entries[p];
      if (e === undefined) throw new Error(`ENOENT ${p}`);
      return { uid: e[0], gid: e[1], mode: e[3] === "d" ? 0o40000 | e[2] : e[2], dev: 1, ino: p.length, size: 10, mtimeMs: 5, ctimeMs: 6, isDirectory: () => e[3] === "d", isSymbolicLink: () => e[3] === "l" };
    },
    readlink: (p) => entries[p]?.[4] ?? "",
    uid: UID,
    ...(o.adminSeam === false ? {} : { admin: { member: (uid: number) => admins.has(uid) } }),
    acl: (p) => {
      aclAsked.push(p);
      return o.acls !== undefined && p in o.acls ? o.acls[p] : [];
    },
    aclAsked,
  };
}

// Homebrew's layout on Apple silicon: `/x/brew/bin` is `user:admin 775`, links into the Cellar.
const BREW: Record<string, Entry> = {
  "/": [0, 0, 0o755, "d"],
  "/x": [0, 0, 0o755, "d"],
  "/x/brew": [UID, ADMIN_GID, 0o755, "d"],
  "/x/brew/bin": [UID, ADMIN_GID, 0o775, "d"],
  "/x/brew/bin/codex": [UID, ADMIN_GID, 0o755, "l", "../Cellar/codex/1.0/bin/codex"],
  "/x/brew/Cellar": [UID, ADMIN_GID, 0o775, "d"],
  "/x/brew/Cellar/codex": [UID, ADMIN_GID, 0o755, "d"],
  "/x/brew/Cellar/codex/1.0": [UID, ADMIN_GID, 0o755, "d"],
  "/x/brew/Cellar/codex/1.0/bin": [UID, ADMIN_GID, 0o755, "d"],
  "/x/brew/Cellar/codex/1.0/bin/codex": [UID, ADMIN_GID, 0o755, "f"],
};
const REAL = "/x/brew/Cellar/codex/1.0/bin/codex";

describe("the macOS admin exception (gid 80, by number)", () => {
  test("gid_80_group_write_is_trusted_when_the_server_user_is_an_admin", () => {
    expect(checkedTarget("/x/brew/bin/codex", fsOf(BREW))).toMatchObject({ real: REAL });
    // Not a member: the same tree is refused at its first group-writable folder.
    expect(checkedTarget("/x/brew/bin/codex", fsOf(BREW, { admins: [OTHER_ADMIN] }))).toEqual({ problem: "/x/brew/bin is writable by its group" });
    // No admin seam (Linux): gid 80 is an ordinary group.
    expect(checkedTarget("/x/brew/bin/codex", fsOf(BREW, { adminSeam: false }))).toEqual({ problem: "/x/brew/bin is writable by its group" });
  });

  test("a_group_named_admin_with_another_gid_is_not_the_admin_group", () => {
    // A directory service may name another group `admin`: only the number counts.
    const renamed = Object.fromEntries(Object.entries(BREW).map(([p, e]) => [p, e[1] === ADMIN_GID ? ([e[0], 1080, e[2], e[3], e[4]] as Entry) : e]));
    expect(checkedTarget("/x/brew/bin/codex", fsOf(renamed))).toEqual({ problem: "/x/brew/bin is writable by its group" });
  });

  test("an_owner_is_root_the_server_user_or_an_admin, never another user", () => {
    const by = (uid: number) => ({ ...BREW, [REAL]: [uid, ADMIN_GID, 0o755, "f"] as Entry });
    expect(checkedTarget("/x/brew/bin/codex", fsOf(by(0)))).toMatchObject({ real: REAL });
    expect(checkedTarget("/x/brew/bin/codex", fsOf(by(OTHER_ADMIN), { admins: [UID, OTHER_ADMIN] }))).toMatchObject({ real: REAL });
    expect(checkedTarget("/x/brew/bin/codex", fsOf(by(STRANGER), { admins: [UID, OTHER_ADMIN] }))).toEqual({ problem: `${REAL} is owned by another user (uid ${STRANGER})` });
    // Without the admin seam another admin is just another user (folders not group-writable here).
    const closed = { ...by(OTHER_ADMIN), "/x/brew/bin": [UID, ADMIN_GID, 0o755, "d"] as Entry, "/x/brew/Cellar": [UID, ADMIN_GID, 0o755, "d"] as Entry };
    expect(checkedTarget("/x/brew/bin/codex", fsOf(closed, { adminSeam: false }))).toEqual({ problem: `${REAL} is owned by another user (uid ${OTHER_ADMIN})` });
  });

  test("other_write_is_never_trusted_even_for_an_admin_folder", () => {
    expect(checkedTarget("/x/brew/bin/codex", fsOf({ ...BREW, "/x/brew/bin": [UID, ADMIN_GID, 0o777, "d"] }))).toEqual({ problem: "/x/brew/bin is writable by other users" });
  });
});

describe("extended ACLs", () => {
  const grant = (kind: AclEntry["kind"], id: number | undefined, perms: string[], allow = true): AclEntry => ({ kind, ...(id === undefined ? {} : { id }), allow, perms, raw: `${kind}:${id} ${allow ? "allow" : "deny"} ${perms.join(",")}` });

  test("an_acl_write_grant_to_anyone_outside_root_the_user_and_admin_is_refused", () => {
    for (const perms of [["write"], ["append"], ["delete"], ["chown"], ["add_file"], ["delete_child"], ["add_subdirectory"], ["writesecurity"]]) {
      const r = checkedTarget("/x/brew/bin/codex", fsOf(BREW, { acls: { "/x/brew/bin": [grant("group", 20, perms)] } }));
      expect(r, perms[0]).toMatchObject({ problem: expect.stringMatching(/^\/x\/brew\/bin has an access control entry that lets group 20 /) });
    }
    expect(checkedTarget("/x/brew/bin/codex", fsOf(BREW, { acls: { [REAL]: [grant("user", STRANGER, ["write"])] } }))).toMatchObject({ problem: expect.stringMatching(/lets user 503/) });
    // An entry naming no known account (another user's UUID) is someone else.
    expect(checkedTarget("/x/brew/bin/codex", fsOf(BREW, { acls: { [REAL]: [grant("unknown", undefined, ["write"])] } }))).toMatchObject({ problem: expect.stringMatching(/has an access control entry/) });
  });

  test("acl_entries_that_grant_no_write, deny, or name root, the user or admin are fine", () => {
    const fine = [grant("group", 20, ["read", "execute"]), grant("group", 12, ["delete"], false), grant("user", 0, ["write"]), grant("user", UID, ["write", "chown"]), grant("group", ADMIN_GID, ["add_file", "delete_child"])];
    expect(checkedTarget("/x/brew/bin/codex", fsOf(BREW, { acls: { "/x/brew/bin": fine } }))).toMatchObject({ real: REAL });
    // The admin group is trusted only while the server's user is an admin.
    expect(checkedTarget("/x/brew/bin/codex", fsOf({ ...BREW, "/x/brew/bin": [UID, ADMIN_GID, 0o755, "d"] }, { admins: [], acls: { "/x/brew/bin": [grant("group", ADMIN_GID, ["add_file"])] } }))).toMatchObject({ problem: expect.stringMatching(/lets group 80/) });
  });

  test("an_unreadable_acl_is_refused", () => {
    expect(checkedTarget("/x/brew/bin/codex", fsOf(BREW, { acls: { "/x": undefined } }))).toEqual({ problem: "/x: its access control list cannot be read" });
  });

  test("the_parent_chain: every folder up to /, each link hop and the target are checked", () => {
    const fs = fsOf(BREW);
    expect(checkedTarget("/x/brew/bin/codex", fs)).toMatchObject({ real: REAL });
    expect(fs.aclAsked).toEqual(["/", "/x", "/x/brew", "/x/brew/bin", "/x/brew/bin/codex", "/x/brew/Cellar", "/x/brew/Cellar/codex", "/x/brew/Cellar/codex/1.0", "/x/brew/Cellar/codex/1.0/bin", REAL]);
    // A grant on any of them refuses: `/` itself, the link hop, a folder only the target's path passes.
    for (const p of ["/", "/x/brew/bin/codex", "/x/brew/Cellar/codex", REAL]) {
      expect(checkedTarget("/x/brew/bin/codex", fsOf(BREW, { acls: { [p]: [grant("group", 20, ["write"])] } })), p).toMatchObject({ problem: expect.stringContaining(`${p} has an access control entry`) });
    }
    // A writable folder holding a middle hop: refused as before.
    expect(checkedTarget("/x/brew/bin/codex", fsOf({ ...BREW, "/x/brew/Cellar": [STRANGER, 20, 0o755, "d"] }, { admins: [UID] }))).toEqual({ problem: `/x/brew/Cellar is owned by another user (uid ${STRANGER})` });
  });
});

describe("ACL readers", () => {
  const ME = "4143C2DD-54A3-428A-AEBD-D59CD5BD63EE";
  const W = 1 << 2;
  const rec = (qualifier: string | null, perms: number, tag = 1): PathAclEntry => ({ tag, qualifier, perms });
  const place = (uuid: string) => macPrincipal(uuid, ME, UID, (u) => (u === "AAAAAAAA-0000-0000-0000-000000000050" ? "gid: 80\n" : u === "BBBBBBBB-0000-0000-0000-000000000001" ? "uid: 503\n" : undefined));

  test("macOS pathAcl: principals by number and record type: compatibility UUIDs, the user's own, a typed lookup; others unknown", () => {
    const entries = macAclEntries(
      [
        rec("FFFFEEEE-DDDD-CCCC-BBBB-AAAA00000000", 1 << 4, 2),
        rec("ABCDEFAB-CDEF-ABCD-EFAB-CDEF0000000C", 1 << 13),
        rec("ABCDEFAB-CDEF-ABCD-EFAB-CDEF00000050", W | (1 << 5)),
        rec(ME.toLowerCase(), W | (1 << 6)),
        rec("AAAAAAAA-0000-0000-0000-000000000050", W),
        rec("BBBBBBBB-0000-0000-0000-000000000001", W),
        rec("11111111-2222-3333-4444-555555555555", W),
      ],
      place,
    );
    expect(entries?.map(({ raw: _, ...e }) => e)).toEqual([
      { kind: "user", id: 0, allow: false, perms: ["delete"] },
      { kind: "group", id: 12, allow: true, perms: ["chown"] },
      { kind: "group", id: 80, allow: true, perms: ["write", "append"] },
      { kind: "user", id: UID, allow: true, perms: ["write", "delete_child"] },
      { kind: "group", id: 80, allow: true, perms: ["write"] },
      { kind: "user", id: 503, allow: true, perms: ["write"] },
      { kind: "unknown", allow: true, perms: ["write"] },
    ]);
    expect(macAclEntries([], place)).toEqual([]);
    // The real gid 80 group by a UUID other than the compatibility one: trusted as admin.
    const fs = fsOf(BREW, { acls: { "/x/brew/bin": macAclEntries([rec("AAAAAAAA-0000-0000-0000-000000000050", W)], place)! } });
    expect(checkedTarget("/x/brew/bin/codex", fs)).toMatchObject({ real: REAL });
    // A lookup that answers nothing usable is someone else.
    for (const answer of [undefined, "", "There was an unknown error.", "gid: x", "uid: 1 2"]) expect(macPrincipal("CCCCCCCC-0000-0000-0000-000000000000", ME, UID, () => answer), String(answer)).toBeUndefined();
  });

  test("macOS: a malformed entry refuses the path (review of f8ae69812)", () => {
    for (const [name, r] of [
      ["tag", rec("ABCDEFAB-CDEF-ABCD-EFAB-CDEF00000050", W, 0)],
      ["no qualifier", rec(null, W)],
      ["not a UUID", rec("admin", W)],
      ["unknown bit", rec("ABCDEFAB-CDEF-ABCD-EFAB-CDEF00000050", 1 << 30)],
      // Past 32 bits (the whole mask, review of ec8451e37): JS's bitwise operators would drop it.
      ["unknown high bit", rec("ABCDEFAB-CDEF-ABCD-EFAB-CDEF00000050", 2 ** 40 + W)],
      ["not a mask", rec("ABCDEFAB-CDEF-ABCD-EFAB-CDEF00000050", -1)],
    ] as const) {
      expect(macAclEntries([rec("FFFFEEEE-DDDD-CCCC-BBBB-AAAA00000000", W), r], place), name).toBeUndefined();
      // fsOf's `/`: device 1, inode 1.
      const h = hostTrust("darwin", UID, () => undefined, () => ({ dev: 1, ino: 1, entries: [r] }));
      const fs: TrustFs = { ...fsOf(BREW), acl: (p, st) => h.acl!(p, st) };
      expect(checkedTarget("/x/brew/bin/codex", fs), name).toEqual({ problem: "/: its access control list cannot be read" });
    }
  });

  test("Linux getfacl -n: named entries and the owning group, masked to their effective rights; defaults ignored", () => {
    const text = [
      "# file: /x/bin",
      "# owner: 1000",
      "# group: 1000",
      "user::rwx",
      "user:1001:rwx\t\t#effective:r-x",
      "user:1002:rwx",
      "group::r-x",
      "group:27:rw-",
      "mask::rwx",
      "other::r-x",
      "default:user:1003:rwx",
      "",
    ].join("\n");
    expect(parseGetfacl(text, 1000)!.map(({ raw: _, ...e }) => e)).toEqual([
      { kind: "user", id: 1001, allow: true, perms: ["read", "execute"] },
      { kind: "user", id: 1002, allow: true, perms: ["read", "write", "execute"] },
      { kind: "group", id: 1000, allow: true, perms: ["read", "execute"] },
      { kind: "group", id: 27, allow: true, perms: ["read", "write"] },
    ]);
    // A line that does not parse refuses, never skipped.
    for (const bad of ["user:alice:rwx", "group:27:rwz", "flags: -s-", "garbage"]) expect(parseGetfacl(`user::rwx\n${bad}\n`, 1000), bad).toBeUndefined();
  });

  test("Linux: a named group's write follows the private-group rule", () => {
    const linux: Record<string, Entry> = { "/": [0, 0, 0o755, "d"], "/x": [0, 0, 0o755, "d"], "/x/u": [1000, 1000, 0o755, "d"], "/x/u/codex": [1000, 1000, 0o755, "f"] };
    const fs = (privateGroup: (g: number) => boolean, acl: AclEntry[]): TrustFs => ({ ...fsOf(linux, { adminSeam: false, acls: { "/x/u": acl } }), uid: 1000, privateGroup });
    const named = parseGetfacl("group:1000:rwx\n", 1000)!;
    expect(checkedTarget("/x/u/codex", fs((g) => g === 1000, named))).toMatchObject({ real: "/x/u/codex" });
    expect(checkedTarget("/x/u/codex", fs(() => false, named))).toMatchObject({ problem: expect.stringMatching(/lets group 1000/) });
    expect(checkedTarget("/x/u/codex", fs(() => true, parseGetfacl("user:1001:-w-\n", 1000)!))).toMatchObject({ problem: expect.stringMatching(/lets user 1001/) });
  });
});

describe("the host's runs (retryingExec)", () => {
  const failing = (code: string | undefined, status: number | null) => Object.assign(new Error("x"), { code, status });
  const seq = (outcomes: (string | Error)[]) => {
    const timeouts: number[] = [];
    const waits: number[] = [];
    const sync: ExecSync = (_c, _a, o) => {
      timeouts.push(o.timeout);
      const next = outcomes.shift()!;
      if (next instanceof Error) throw next;
      return next;
    };
    const run = (failed?: (why: string) => void) => retryingExec(sync, (ms) => waits.push(ms))("getfacl", ["-n", "/tmp"], failed);
    return { run, timeouts, waits };
  };

  test("a stalled run is tried again at once; one that could not start, after a pause", () => {
    const stalled = seq([failing("ETIMEDOUT", null), "user::rwx\n"]);
    expect(stalled.run()).toBe("user::rwx\n");
    expect([stalled.timeouts, stalled.waits]).toEqual([[EXEC_TIMEOUT_MS, EXEC_TIMEOUT_MS], []]);
    for (const code of ["EAGAIN", "ENOMEM", "EMFILE", "ENFILE"]) {
      const r = seq([failing(code, null), "user::rwx\n"]);
      expect(r.run(), code).toBe("user::rwx\n");
      expect([r.timeouts.length, r.waits], code).toEqual([2, [EXEC_RESPAWN_PAUSE_MS]]);
    }
  });

  test("a second failure, a failed command or a missing one answers undefined and says why", () => {
    const cases: [Error[], string, number][] = [
      [[failing("ETIMEDOUT", null), failing("ETIMEDOUT", null)], "ETIMEDOUT", 2],
      [[failing("EAGAIN", null), failing("EAGAIN", null)], "EAGAIN", 2],
      [[failing(undefined, 1)], "exit 1", 1],
      [[failing("ENOENT", null)], "ENOENT", 1],
    ];
    for (const [outcomes, why, tries] of cases) {
      const r = seq([...outcomes, "never"]);
      const heard: string[] = [];
      expect(r.run((w) => heard.push(w)), why).toBeUndefined();
      expect([heard, r.timeouts.length], why).toEqual([[why], tries]);
    }
  });

  test("Linux: getfacl's write on a sticky folder is the mode check's exemption, elsewhere it refuses (#228)", () => {
    // GitHub's ubuntu runner has getfacl: `/tmp` (1777, root's) lists `group::rwx`, group 0.
    const facl = hostTrust("linux", 1000, (cmd) => (cmd === "getfacl" ? "user::rwx\ngroup::rwx\nuser:1001:rwx\nmask::rwx\nother::rwx\n" : undefined));
    const dir = (mode: number, ino: number): TrustStat => ({ uid: 0, gid: 0, mode, dev: 1, ino, isDirectory: () => true, isSymbolicLink: () => false });
    const writes = (e: readonly { perms: readonly string[] }[] | undefined) => e!.filter((x) => x.perms.includes("write")).length;
    expect(writes(facl.acl!("/tmp", dir(0o41777, 80)))).toBe(0);
    expect(facl.acl!("/tmp", dir(0o41777, 80))).toMatchObject([{ kind: "group", id: 0, perms: ["read", "execute"] }, { kind: "user", id: 1001 }]);
    // Not sticky: the same grants refuse.
    expect(writes(facl.acl!("/srv/shared", dir(0o40775, 81)))).toBe(2);
    // A file never is a sticky folder.
    const file: TrustStat = { uid: 0, gid: 0, mode: 0o101775, dev: 1, ino: 82, isDirectory: () => false, isSymbolicLink: () => false };
    expect(writes(facl.acl!("/srv/f", file))).toBe(2);
  });

  test("Linux: a CLI staged under a sticky /tmp walks through getfacl's group write; a stranger's folder there still refuses (#228)", () => {
    // Run 47472138143's failure end to end: every folder's getfacl lists its owning group, `/tmp`'s with write.
    const getfacl = (_cmd: string, args: readonly string[]) => (args.at(-1) === "/tmp" ? "user::rwx\ngroup::rwx\nother::rwx\n" : "user::rwx\ngroup::r-x\nother::r-x\n");
    const tree = (stage: number): Record<string, Entry> => ({
      "/": [0, 0, 0o755, "d"],
      "/tmp": [0, 0, 0o1777, "d"],
      "/tmp/stage": [stage, stage, 0o755, "d"],
      "/tmp/stage/claude": [UID, UID, 0o755, "f"],
    });
    const linux = (entries: Record<string, Entry>): TrustFs => ({ ...fsOf(entries), acl: hostTrust("linux", UID, getfacl).acl! });
    expect(checkedTarget("/tmp/stage/claude", linux(tree(UID)))).toMatchObject({ real: "/tmp/stage/claude" });
    expect(checkedTarget("/tmp/stage/claude", linux(tree(STRANGER)))).toEqual({ problem: `/tmp/stage is owned by another user (uid ${STRANGER})` });
    // Not sticky, the same group write refuses.
    expect(checkedTarget("/tmp/stage/claude", linux({ ...tree(UID), "/tmp": [0, 0, 0o777, "d"] }))).toMatchObject({ problem: expect.stringContaining("/tmp") });
    // Without a mode or a kind the write stays (fail closed).
    const bare = hostTrust("linux", UID, getfacl).acl!("/tmp", { gid: 0, isSymbolicLink: () => false });
    expect(bare!.some((e) => e.perms.includes("write"))).toBe(true);
  });

  test("Linux: a getfacl that failed but exists refuses; only a missing one falls back to ls", () => {
    const st: TrustStat = { uid: 1000, gid: 0, mode: 0o1777, dev: 1, ino: 2, ctimeMs: 3, isDirectory: () => true, isSymbolicLink: () => false };
    const ran: string[] = [];
    const runner = (getfacl: string) => (cmd: string, _a: readonly string[], failed?: (why: string) => void) => {
      ran.push(cmd);
      if (cmd === "getfacl") return void failed?.(getfacl);
      return "drwxrwxrwt 1 root root 1 Nov 30 07:34 /t\n";
    };
    expect(hostTrust("linux", 1000, runner("ETIMEDOUT")).acl!("/t1", st)).toBeUndefined();
    expect(ran).toEqual(["getfacl"]);
    ran.length = 0;
    expect(hostTrust("linux", 1000, runner("ENOENT")).acl!("/t2", st)).toEqual([]);
    expect(ran).toEqual(["getfacl", "ls"]);
  });

  test.skipIf(process.platform === "win32")("the real runner: output, a non-zero exit and a missing command", () => {
    const run = retryingExec();
    expect(run("echo", ["hi"])).toBe("hi\n");
    const heard: string[] = [];
    expect(run("false", [], (w) => heard.push(w))).toBeUndefined();
    expect(run("finisher-no-such-command", [], (w) => heard.push(w))).toBeUndefined();
    expect(heard).toEqual(["exit 1", "ENOENT"]);
  });
});

describe("the host seams (hostTrust)", () => {
  const st = (o: Partial<TrustStat> = {}): TrustStat => ({ uid: UID, gid: 20, mode: 0o755, dev: 1, ino: 7, ctimeMs: 9, isDirectory: () => false, isSymbolicLink: () => false, ...o });
  test("macOS: membership of gid 80 by number, ACLs by fin-node's pathAcl, kept until the status changes; an unreadable ACL refuses", () => {
    const calls: string[] = [];
    const run = (cmd: string, args: readonly string[]) => {
      calls.push([cmd, ...args].join(" "));
      if (args[0] === "getuuid") return "4143C2DD-54A3-428A-AEBD-D59CD5BD63EE\n";
      if (args[0] === "checkmembership") return args[2] === String(UID) ? "user is a member of the group\n" : "user is not a member of the group\n";
      if (args[0] === "getid") return args[2] === "DDDDDDDD-0000-0000-0000-000000000050" ? "gid: 80\n" : undefined;
      return undefined;
    };
    const reads: string[] = [];
    const read = (p: string): PathAclRead => ({ dev: 1, ino: p === "/x" ? 7 : p.length, entries: entriesOf(p) });
    const entriesOf = (p: string): PathAclEntry[] => {
      reads.push(p);
      if (p === "/unreadable") throw new Error("the ACL of /unreadable cannot be read: Permission denied");
      return [{ tag: 1, qualifier: "4143C2DD-54A3-428A-AEBD-D59CD5BD63EE", perms: 1 << 2 }, { tag: 1, qualifier: "DDDDDDDD-0000-0000-0000-000000000050", perms: 1 << 2 }];
    };
    const h = hostTrust("darwin", UID, run, read);
    expect(h.admin!.member(UID)).toBe(true);
    expect(h.admin!.member(STRANGER)).toBe(false);
    expect(h.admin!.member(UID)).toBe(true);
    expect(calls.filter((c) => c.includes("checkmembership"))).toEqual([`dsmemberutil checkmembership -u ${UID} -g 80`, `dsmemberutil checkmembership -u ${STRANGER} -g 80`]);
    expect(h.acl!("/x", st())).toMatchObject([{ kind: "user", id: UID, allow: true, perms: ["write"] }, { kind: "group", id: 80, allow: true, perms: ["write"] }]);
    h.acl!("/x", st());
    expect(reads).toEqual(["/x"]);
    expect(calls.filter((c) => c.includes("getid"))).toEqual(["dsmemberutil getid -X DDDDDDDD-0000-0000-0000-000000000050"]);
    h.acl!("/x", st({ ctimeMs: 10 }));
    expect(reads).toEqual(["/x", "/x"]);
    // An ACL that cannot be read: refused, and not kept.
    expect(h.acl!("/unreadable", st({ ino: 8 }))).toBeUndefined();
    expect(h.acl!("/unreadable", st({ ino: 8 }))).toBeUndefined();
    expect(reads.filter((p) => p === "/unreadable").length).toBe(2);
    const fs: TrustFs = { ...fsOf({ "/": [0, 0, 0o755, "d"], "/unreadable": [0, 0, 0o755, "f"] }), acl: (p, s) => h.acl!(p, s) };
    expect(checkedTarget("/unreadable", fs)).toEqual({ problem: "/unreadable: its access control list cannot be read" });
    // The ACL of another node than the one stat'ed (the path swapped in between): unread, refused.
    expect(h.acl!("/x", st({ ino: 70 }))).toBeUndefined();
    expect(hostTrust("darwin", UID, run, () => ({ dev: 2, ino: 7, entries: [] })).acl!("/y", st())).toBeUndefined();
  });

  test.skipIf(process.platform !== "darwin")("macOS, for real: no ACL is empty, a real grant is read and placed, a missing path is unreadable", () => {
    const dir = mkdtempSync(join(tmpdir(), "trust-acl-"));
    try {
      const f = join(dir, "f");
      writeFileSync(f, "");
      const h = hostTrust("darwin", process.getuid!());
      const stOf = (p: string) => lstatSync(p);
      expect(h.acl!(f, stOf(f))).toEqual([]);
      execFileSync("chmod", ["+a", "group:staff allow write,append", f]);
      expect(h.acl!(f, stOf(f))).toMatchObject([{ kind: "group", id: 20, allow: true, perms: ["write", "append"] }]);
      // The whole mask, exactly the bits granted; the node's own device and inode.
      const read = pathAcl(f);
      expect(read).toMatchObject({ dev: stOf(f).dev, ino: stOf(f).ino, entries: [{ tag: 1, perms: (1 << 2) | (1 << 5) }] });
      // A missing path, and a path that is another node than the one stat'ed: unread.
      expect(() => pathAcl(join(dir, "missing"))).toThrow();
      expect(h.acl!(join(dir, "missing"), { ...stOf(f), ino: 1 })).toBeUndefined();
      const g = join(dir, "g");
      writeFileSync(g, "");
      expect(h.acl!(g, { ...stOf(g), ino: stOf(f).ino })).toBeUndefined();
      // A link's own node, not its target's.
      const l = join(dir, "l");
      symlinkSync(f, l);
      expect(pathAcl(l)).toMatchObject({ ino: lstatSync(l).ino, entries: [] });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("Linux: getfacl -n, else ls's + refuses; links have no ACL of their own; no admin exception", () => {
    const with_ = hostTrust("linux", 1000, (cmd) => (cmd === "getfacl" ? "user::rwx\nuser:1001:rwx\ngroup::r-x\nmask::rwx\nother::r-x\n" : undefined));
    expect(with_.admin).toBeUndefined();
    expect(with_.acl!("/l/a", st({ ino: 70, gid: 1000 }))).toMatchObject([{ kind: "user", id: 1001 }, { kind: "group", id: 1000 }]);
    expect(with_.acl!("/l/link", st({ ino: 71, isSymbolicLink: () => true }))).toEqual([]);
    const lsOnly = (mode: string) => hostTrust("linux", 1000, (cmd) => (cmd === "ls" ? `${mode} 1 u u 1 Nov 30 07:34 /l/b\n` : undefined));
    expect(lsOnly("-rwxr-xr-x+").acl!("/l/b", st({ ino: 72 }))).toBeUndefined();
    expect(lsOnly("-rwxr-xr-x").acl!("/l/c", st({ ino: 73 }))).toEqual([]);
  });
});
