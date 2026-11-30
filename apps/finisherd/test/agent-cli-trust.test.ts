// The trust check's macOS admin exception and extended ACLs (#874, judge decisions of
// 2026-11-30): group write is trusted for gid 80 (matched by number, never by the name `admin`)
// only when the server's user is a member of it; an owner may be root, the server's user or an
// admin; any ACL entry that lets anyone outside root, the server's user and the trusted groups
// write, append, delete or chown refuses the path. Every folder up to `/`, every link hop and the
// file reached are checked. Everything runs through injected stat, ACL and group seams.
import { describe, expect, test } from "vitest";
import { ADMIN_GID, type AclEntry, checkedTarget, hostTrust, parseGetfacl, parseMacAcl, type TrustFs, type TrustStat } from "../src/agent/cli/trust.ts";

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

// Homebrew's layout on Apple silicon: `/opt/homebrew/bin` is `user:admin 775`, links into the Cellar.
const BREW: Record<string, Entry> = {
  "/": [0, 0, 0o755, "d"],
  "/opt": [0, 0, 0o755, "d"],
  "/opt/homebrew": [UID, ADMIN_GID, 0o755, "d"],
  "/opt/homebrew/bin": [UID, ADMIN_GID, 0o775, "d"],
  "/opt/homebrew/bin/codex": [UID, ADMIN_GID, 0o755, "l", "../Cellar/codex/1.0/bin/codex"],
  "/opt/homebrew/Cellar": [UID, ADMIN_GID, 0o775, "d"],
  "/opt/homebrew/Cellar/codex": [UID, ADMIN_GID, 0o755, "d"],
  "/opt/homebrew/Cellar/codex/1.0": [UID, ADMIN_GID, 0o755, "d"],
  "/opt/homebrew/Cellar/codex/1.0/bin": [UID, ADMIN_GID, 0o755, "d"],
  "/opt/homebrew/Cellar/codex/1.0/bin/codex": [UID, ADMIN_GID, 0o755, "f"],
};
const REAL = "/opt/homebrew/Cellar/codex/1.0/bin/codex";

describe("the macOS admin exception (gid 80, by number)", () => {
  test("gid_80_group_write_is_trusted_when_the_server_user_is_an_admin", () => {
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(BREW))).toMatchObject({ real: REAL });
    // Not a member: the same tree is refused at its first group-writable folder.
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(BREW, { admins: [OTHER_ADMIN] }))).toEqual({ problem: "/opt/homebrew/bin is writable by its group" });
    // No admin seam (Linux): gid 80 is an ordinary group.
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(BREW, { adminSeam: false }))).toEqual({ problem: "/opt/homebrew/bin is writable by its group" });
  });

  test("a_group_named_admin_with_another_gid_is_not_the_admin_group", () => {
    // A directory service may name another group `admin`: only the number counts.
    const renamed = Object.fromEntries(Object.entries(BREW).map(([p, e]) => [p, e[1] === ADMIN_GID ? ([e[0], 1080, e[2], e[3], e[4]] as Entry) : e]));
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(renamed))).toEqual({ problem: "/opt/homebrew/bin is writable by its group" });
  });

  test("an_owner_is_root_the_server_user_or_an_admin, never another user", () => {
    const by = (uid: number) => ({ ...BREW, [REAL]: [uid, ADMIN_GID, 0o755, "f"] as Entry });
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(by(0)))).toMatchObject({ real: REAL });
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(by(OTHER_ADMIN), { admins: [UID, OTHER_ADMIN] }))).toMatchObject({ real: REAL });
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(by(STRANGER), { admins: [UID, OTHER_ADMIN] }))).toEqual({ problem: `${REAL} is owned by another user (uid ${STRANGER})` });
    // Without the admin seam another admin is just another user (folders not group-writable here).
    const closed = { ...by(OTHER_ADMIN), "/opt/homebrew/bin": [UID, ADMIN_GID, 0o755, "d"] as Entry, "/opt/homebrew/Cellar": [UID, ADMIN_GID, 0o755, "d"] as Entry };
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(closed, { adminSeam: false }))).toEqual({ problem: `${REAL} is owned by another user (uid ${OTHER_ADMIN})` });
  });

  test("other_write_is_never_trusted_even_for_an_admin_folder", () => {
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf({ ...BREW, "/opt/homebrew/bin": [UID, ADMIN_GID, 0o777, "d"] }))).toEqual({ problem: "/opt/homebrew/bin is writable by other users" });
  });
});

describe("extended ACLs", () => {
  const grant = (kind: AclEntry["kind"], id: number | undefined, perms: string[], allow = true): AclEntry => ({ kind, ...(id === undefined ? {} : { id }), allow, perms, raw: `${kind}:${id} ${allow ? "allow" : "deny"} ${perms.join(",")}` });

  test("an_acl_write_grant_to_anyone_outside_root_the_user_and_admin_is_refused", () => {
    for (const perms of [["write"], ["append"], ["delete"], ["chown"], ["add_file"], ["delete_child"], ["add_subdirectory"], ["writesecurity"]]) {
      const r = checkedTarget("/opt/homebrew/bin/codex", fsOf(BREW, { acls: { "/opt/homebrew/bin": [grant("group", 20, perms)] } }));
      expect(r, perms[0]).toMatchObject({ problem: expect.stringMatching(/^\/opt\/homebrew\/bin has an access control entry that lets group 20 /) });
    }
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(BREW, { acls: { [REAL]: [grant("user", STRANGER, ["write"])] } }))).toMatchObject({ problem: expect.stringMatching(/lets user 503/) });
    // An entry naming no known account (another user's UUID) is someone else.
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(BREW, { acls: { [REAL]: [grant("unknown", undefined, ["write"])] } }))).toMatchObject({ problem: expect.stringMatching(/has an access control entry/) });
  });

  test("acl_entries_that_grant_no_write, deny, or name root, the user or admin are fine", () => {
    const fine = [grant("group", 20, ["read", "execute"]), grant("group", 12, ["delete"], false), grant("user", 0, ["write"]), grant("user", UID, ["write", "chown"]), grant("group", ADMIN_GID, ["add_file", "delete_child"])];
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(BREW, { acls: { "/opt/homebrew/bin": fine } }))).toMatchObject({ real: REAL });
    // The admin group is trusted only while the server's user is an admin.
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf({ ...BREW, "/opt/homebrew/bin": [UID, ADMIN_GID, 0o755, "d"] }, { admins: [], acls: { "/opt/homebrew/bin": [grant("group", ADMIN_GID, ["add_file"])] } }))).toMatchObject({ problem: expect.stringMatching(/lets group 80/) });
  });

  test("an_unreadable_acl_is_refused", () => {
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(BREW, { acls: { "/opt": undefined } }))).toEqual({ problem: "/opt: its access control list cannot be read" });
  });

  test("the_parent_chain: every folder up to /, each link hop and the target are checked", () => {
    const fs = fsOf(BREW);
    expect(checkedTarget("/opt/homebrew/bin/codex", fs)).toMatchObject({ real: REAL });
    expect(fs.aclAsked).toEqual(["/", "/opt", "/opt/homebrew", "/opt/homebrew/bin", "/opt/homebrew/bin/codex", "/opt/homebrew/Cellar", "/opt/homebrew/Cellar/codex", "/opt/homebrew/Cellar/codex/1.0", "/opt/homebrew/Cellar/codex/1.0/bin", REAL]);
    // A grant on any of them refuses: `/` itself, the link hop, a folder only the target's path passes.
    for (const p of ["/", "/opt/homebrew/bin/codex", "/opt/homebrew/Cellar/codex", REAL]) {
      expect(checkedTarget("/opt/homebrew/bin/codex", fsOf(BREW, { acls: { [p]: [grant("group", 20, ["write"])] } })), p).toMatchObject({ problem: expect.stringContaining(`${p} has an access control entry`) });
    }
    // A writable folder holding a middle hop: refused as before.
    expect(checkedTarget("/opt/homebrew/bin/codex", fsOf({ ...BREW, "/opt/homebrew/Cellar": [STRANGER, 20, 0o755, "d"] }, { admins: [UID] }))).toEqual({ problem: `/opt/homebrew/Cellar is owned by another user (uid ${STRANGER})` });
  });
});

describe("ACL readers", () => {
  const ME = "4143C2DD-54A3-428A-AEBD-D59CD5BD63EE";
  test("macOS ls -lend: well-known UUIDs map to numbers, the user's own UUID to its uid, others are unknown", () => {
    const text = [
      "-rw-r--r--+ 1 501  0  0 Nov 30 07:34 /x/f",
      " 0: FFFFEEEE-DDDD-CCCC-BBBB-AAAA00000000 deny delete",
      " 1: ABCDEFAB-CDEF-ABCD-EFAB-CDEF0000000C allow chown",
      " 2: ABCDEFAB-CDEF-ABCD-EFAB-CDEF00000050 inherited allow write,append",
      ` 3: ${ME} allow add_file,delete_child,file_inherit`,
      " 4: 11111111-2222-3333-4444-555555555555 allow write",
      "",
    ].join("\n");
    expect(parseMacAcl(text, ME, UID).map(({ raw: _, ...e }) => e)).toEqual([
      { kind: "user", id: 0, allow: false, perms: ["delete"] },
      { kind: "group", id: 12, allow: true, perms: ["chown"] },
      { kind: "group", id: 80, allow: true, perms: ["write", "append"] },
      { kind: "user", id: UID, allow: true, perms: ["add_file", "delete_child", "file_inherit"] },
      { kind: "unknown", allow: true, perms: ["write"] },
    ]);
    expect(parseMacAcl("drwxr-xr-x  3 0  0  96 Aug  8  2025 /opt\n", ME, UID)).toEqual([]);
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
    expect(parseGetfacl(text, 1000).map(({ raw: _, ...e }) => e)).toEqual([
      { kind: "user", id: 1001, allow: true, perms: ["read", "execute"] },
      { kind: "user", id: 1002, allow: true, perms: ["read", "write", "execute"] },
      { kind: "group", id: 1000, allow: true, perms: ["read", "execute"] },
      { kind: "group", id: 27, allow: true, perms: ["read", "write"] },
    ]);
  });

  test("Linux: a named group's write follows the private-group rule", () => {
    const linux: Record<string, Entry> = { "/": [0, 0, 0o755, "d"], "/home": [0, 0, 0o755, "d"], "/home/u": [1000, 1000, 0o755, "d"], "/home/u/codex": [1000, 1000, 0o755, "f"] };
    const fs = (privateGroup: (g: number) => boolean, acl: AclEntry[]): TrustFs => ({ ...fsOf(linux, { adminSeam: false, acls: { "/home/u": acl } }), uid: 1000, privateGroup });
    const named = parseGetfacl("group:1000:rwx\n", 1000);
    expect(checkedTarget("/home/u/codex", fs((g) => g === 1000, named))).toMatchObject({ real: "/home/u/codex" });
    expect(checkedTarget("/home/u/codex", fs(() => false, named))).toMatchObject({ problem: expect.stringMatching(/lets group 1000/) });
    expect(checkedTarget("/home/u/codex", fs(() => true, parseGetfacl("user:1001:-w-\n", 1000)))).toMatchObject({ problem: expect.stringMatching(/lets user 1001/) });
  });
});

describe("the host seams (hostTrust)", () => {
  const st = (o: Partial<TrustStat> = {}): TrustStat => ({ uid: UID, gid: 20, mode: 0o755, dev: 1, ino: 7, ctimeMs: 9, isDirectory: () => false, isSymbolicLink: () => false, ...o });
  test("macOS: membership of gid 80 by number, ACLs by ls -led -n, kept until the status changes", () => {
    const calls: string[] = [];
    const run = (cmd: string, args: readonly string[]) => {
      calls.push([cmd, ...args].join(" "));
      if (args[0] === "getuuid") return "4143C2DD-54A3-428A-AEBD-D59CD5BD63EE\n";
      if (args[0] === "checkmembership") return args[2] === String(UID) ? "user is a member of the group\n" : "user is not a member of the group\n";
      return "-rwxr-xr-x+ 1 501 20 1 Nov 30 07:34 /x\n 0: 4143C2DD-54A3-428A-AEBD-D59CD5BD63EE allow write\n";
    };
    const h = hostTrust("darwin", UID, run);
    expect(h.admin!.member(UID)).toBe(true);
    expect(h.admin!.member(STRANGER)).toBe(false);
    expect(h.admin!.member(UID)).toBe(true);
    expect(calls.filter((c) => c.includes("checkmembership"))).toEqual([`dsmemberutil checkmembership -u ${UID} -g 80`, `dsmemberutil checkmembership -u ${STRANGER} -g 80`]);
    expect(h.acl!("/x", st())).toMatchObject([{ kind: "user", id: UID, allow: true, perms: ["write"] }]);
    h.acl!("/x", st());
    expect(calls.filter((c) => c.startsWith("/bin/ls"))).toEqual(["/bin/ls -led -n -- /x"]);
    h.acl!("/x", st({ ctimeMs: 10 }));
    expect(calls.filter((c) => c.startsWith("/bin/ls")).length).toBe(2);
    // An ls that fails: unreadable (refused), and not kept.
    expect(hostTrust("darwin", UID, () => undefined).acl!("/y", st())).toBeUndefined();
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
