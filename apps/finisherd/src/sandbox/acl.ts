// The host facts `agent/cli/trust.ts`'s check reads that only a process can tell (#874, judge
// decisions of 2026-11-30): a path's extended ACL entries (macOS `ls -led -n`, Linux `getfacl -n`)
// and, on macOS, who is in the admin group (gid 80, `dsmemberutil`). Parsers are pure; the
// readers run each tool without a shell, answers kept per path and status. See `trust.ts`'s
// module docs for what each entry means to the check.
import { execFileSync } from "node:child_process";

/** macOS's admin group. */
export const ADMIN_GID = 80;

/** One extended ACL entry: whom it names (`unknown`: an account Finisher cannot place), and what. */
export interface AclEntry {
  readonly kind: "user" | "group" | "unknown";
  readonly id?: number;
  readonly allow: boolean;
  /** macOS's names (`write`, `add_file`, …); Linux's `read`, `write`, `execute`. */
  readonly perms: readonly string[];
  readonly raw: string;
}

/** What a reader knows of a path's status (`lstatSync`'s). */
export interface AclStat {
  readonly gid?: number;
  readonly dev?: number;
  readonly ino?: number;
  readonly ctimeMs?: number;
  isSymbolicLink(): boolean;
}

/** The seams `hostTrust` fills (`trust.ts`'s `TrustFs.acl` and `admin`). */
export interface HostTrust {
  readonly acl?: (p: string, st: AclStat) => readonly AclEntry[] | undefined;
  readonly admin?: { readonly member: (uid: number) => boolean };
}

const USER_UUID = /^FFFFEEEE-DDDD-CCCC-BBBB-AAAA([0-9A-F]{8})$/i;
const GROUP_UUID = /^ABCDEFAB-CDEF-ABCD-EFAB-CDEF([0-9A-F]{8})$/i;

/** macOS `ls -led -n <path>`'s ACL lines (module docs); `self` is the server user's `GeneratedUID`. */
export function parseMacAcl(text: string, self: string | undefined, uid: number): AclEntry[] {
  const out: AclEntry[] = [];
  for (const line of text.split("\n")) {
    const m = /^\s*\d+:\s+(\S+)\s+(?:inherited\s+)?(allow|deny)\s+(\S+)\s*$/.exec(line);
    if (m === null) continue;
    const [, who, how, perms] = m as unknown as [string, string, string, string];
    const u = USER_UUID.exec(who);
    const g = GROUP_UUID.exec(who);
    const principal =
      u !== null ? { kind: "user" as const, id: parseInt(u[1]!, 16) } : g !== null ? { kind: "group" as const, id: parseInt(g[1]!, 16) } : self !== undefined && who.toUpperCase() === self.toUpperCase() ? { kind: "user" as const, id: uid } : { kind: "unknown" as const };
    out.push({ ...principal, allow: how === "allow", perms: perms.split(",").filter((p) => p !== ""), raw: line });
  }
  return out;
}

const RIGHTS = [["r", "read"], ["w", "write"], ["x", "execute"]] as const;
const rightsOf = (s: string) => RIGHTS.filter(([c], i) => s[i] === c).map(([, n]) => n);

/** Linux `getfacl -n <path>`: named entries and the owning group (`gid`), at their effective rights. */
export function parseGetfacl(text: string, gid: number | undefined): AclEntry[] {
  const out: AclEntry[] = [];
  for (const line of text.split("\n")) {
    const m = /^(user|group):([^:]*):([rwx-]{3})\s*(?:#effective:([rwx-]{3}))?\s*$/.exec(line);
    if (m === null) continue;
    const [, kind, who, perms, effective] = m as unknown as [string, "user" | "group", string, string, string | undefined];
    // `user::` is the owner (checked as such); a named one, and the owning group, are the others.
    if (kind === "user" && who === "") continue;
    const id = who === "" ? gid : Number(who);
    out.push({ ...(id === undefined || !Number.isInteger(id) ? { kind: "unknown" as const } : { kind, id }), allow: true, perms: rightsOf(effective ?? perms), raw: line });
  }
  return out;
}

type Exec = (cmd: string, args: readonly string[]) => string | undefined;
const exec: Exec = (cmd, args) => {
  try {
    return execFileSync(cmd, args, { encoding: "utf8", timeout: 5_000, stdio: ["ignore", "pipe", "ignore"], maxBuffer: 1024 * 1024 });
  } catch {
    return undefined;
  }
};

/** Answers kept per path and status (an ACL change moves `ctime`), at most `KEPT`. */
const KEPT = 4096;
const kept = new Map<string, readonly AclEntry[] | undefined>();
const keyOf = (p: string, st: AclStat) => (st.ino === undefined || st.ctimeMs === undefined ? undefined : `${p}\0${st.dev}\0${st.ino}\0${st.ctimeMs}`);

function keptReader(read: (p: string, st: AclStat) => readonly AclEntry[] | undefined): (p: string, st: AclStat) => readonly AclEntry[] | undefined {
  return (p, st) => {
    const k = keyOf(p, st);
    if (k !== undefined && kept.has(k)) return kept.get(k);
    const r = read(p, st);
    if (k !== undefined && r !== undefined) {
      if (kept.size >= KEPT) kept.delete(kept.keys().next().value!);
      kept.set(k, r);
    }
    return r;
  };
}

/** The real seams on `platform`: the ACL reader, and on macOS the admin group (module docs). */
export function hostTrust(platform: NodeJS.Platform, uid: number, run: Exec = exec): HostTrust {
  if (platform === "darwin") {
    const self = run("dsmemberutil", ["getuuid", "-u", String(uid)])?.trim();
    const members = new Map<number, boolean>();
    const member = (u: number): boolean => {
      let a = members.get(u);
      if (a === undefined) members.set(u, (a = run("dsmemberutil", ["checkmembership", "-u", String(u), "-g", String(ADMIN_GID)])?.trim() === "user is a member of the group"));
      return a;
    };
    const acl = keptReader((p) => {
      const t = run("/bin/ls", ["-led", "-n", "--", p]);
      return t === undefined ? undefined : parseMacAcl(t, self, uid);
    });
    return { acl, admin: { member } };
  }
  if (platform === "linux") {
    const acl = keptReader((p, st) => {
      // A link has no ACL of its own on Linux (`getfacl` would read its target's).
      if (st.isSymbolicLink()) return [];
      const t = run("getfacl", ["-n", "-p", "--", p]);
      if (t !== undefined) return parseGetfacl(t, st.gid);
      // No `getfacl`: an ACL `ls` shows (`+` after the mode) cannot be read, so it refuses.
      const l = run("ls", ["-ld", "--", p]);
      if (l === undefined) return undefined;
      return /^\S{10}\+/.test(l) ? undefined : [];
    });
    return { acl };
  }
  return {};
}
