// The host facts `agent/cli/trust.ts`'s check reads that only a process can tell (#874, judge
// decisions of 2026-11-30): a path's extended ACL entries and, on macOS, who is in the admin group
// (gid 80, `dsmemberutil`). Answers are kept per path and status. See `trust.ts`'s module docs for
// what each entry means to the check. Every reader fails closed (review of f8ae69812): an ACL that
// cannot be read, or an entry that does not parse, is `undefined` (refused), never skipped. The
// directory's answers are kept across checks (`kept-answers.ts`; a failure is never kept).
// - **macOS**: fin-node's `pathAcl`, which opens the path's own node once and reads both its device
//   and inode and its ACL from that descriptor (`acl_get_fd_np`): it tells a node with no ACL from
//   one whose ACL cannot be read (`ls -le` prints nothing either way), and the node must be the one
//   the check stat'ed (review of ec8451e37), else the ACL is unread. Each entry's principal is its
//   UUID, placed by number and record type: the compatibility UUIDs carry the uid or gid, the
//   server user's own is its `GeneratedUID`, any other is asked of the directory
//   (`dsmemberutil getid -X`, which answers `uid: N` or `gid: N`); one it cannot place is unknown
//   (someone else).
// - **Linux**: `getfacl -n` (named entries and the owning group, masked to their effective rights;
//   `default:` entries only shape new files); a line that does not parse refuses. Without
//   `getfacl`, a path `ls` marks with an ACL (`+`) is refused.
import { execFileSync } from "node:child_process";
import { pathAcl, type PathAclEntry, type PathAclRead } from "@finisher/fin-node";
import { keptAnswers, MEMBERSHIP_KEEP_MS } from "./kept-answers.ts";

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
  /** The mode and kind, where known: a sticky folder's write is exempt on Linux (`hostTrust`). */
  readonly mode?: number;
  isDirectory?(): boolean;
  isSymbolicLink(): boolean;
}

/** The seams `hostTrust` fills (`trust.ts`'s `TrustFs.acl` and `admin`). */
export interface HostTrust {
  readonly acl?: (p: string, st: AclStat) => readonly AclEntry[] | undefined;
  readonly admin?: { readonly member: (uid: number) => boolean };
}

const USER_UUID = /^FFFFEEEE-DDDD-CCCC-BBBB-AAAA([0-9A-F]{8})$/i;
const GROUP_UUID = /^ABCDEFAB-CDEF-ABCD-EFAB-CDEF([0-9A-F]{8})$/i;
const UUID = /^[0-9A-F]{8}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{12}$/i;

/** An ACL principal placed by number and record type, or `undefined` (someone else). */
export type Principal = { readonly kind: "user" | "group"; readonly id: number } | undefined;

/** macOS `acl_perm_t` bits (fin-node's `PERM_BITS`) by the names `trust.ts` reads. */
const MAC_PERMS: readonly (readonly [number, string])[] = [
  [1 << 1, "read"], [1 << 2, "write"], [1 << 3, "execute"], [1 << 4, "delete"], [1 << 5, "append"], [1 << 6, "delete_child"], [1 << 7, "readattr"],
  [1 << 8, "writeattr"], [1 << 9, "readextattr"], [1 << 10, "writeextattr"], [1 << 11, "readsecurity"], [1 << 12, "writesecurity"], [1 << 13, "chown"], [1 << 20, "synchronize"],
];
const KNOWN_BITS = MAC_PERMS.reduce((a, [b]) => a | b, 0);
const ALLOW = 1;
const DENY = 2;

/**
 * A path's macOS ACL entries as `pathAcl` read them, placed by `place` (module docs); `undefined`
 * when any entry does not parse (a tag that is neither allow nor deny, no qualifier or one that is
 * no UUID, a permission bit Finisher does not know).
 */
export function macAclEntries(records: readonly PathAclEntry[], place: (uuid: string) => Principal): AclEntry[] | undefined {
  const out: AclEntry[] = [];
  for (const r of records) {
    // The whole mask: a bit past 32 is unknown too (JS's bitwise operators would drop it).
    const unknownBits = !Number.isSafeInteger(r.perms) || r.perms < 0 || r.perms > 0xffff_ffff || ((r.perms >>> 0) & ~KNOWN_BITS) !== 0;
    if ((r.tag !== ALLOW && r.tag !== DENY) || r.qualifier === null || !UUID.test(r.qualifier) || unknownBits) return undefined;
    const perms = MAC_PERMS.filter(([b]) => (r.perms & b) !== 0).map(([, n]) => n);
    const who = place(r.qualifier.toUpperCase());
    out.push({ ...(who ?? { kind: "unknown" as const }), allow: r.tag === ALLOW, perms, raw: `${r.qualifier} ${r.tag === ALLOW ? "allow" : "deny"} ${perms.join(",")}` });
  }
  return out;
}

/**
 * Places a UUID (module docs): the compatibility UUIDs by their number, `self` as `uid`, any other
 * by `lookup` (`dsmemberutil getid -X <uuid>`'s answer, `uid: N` or `gid: N`); else `undefined`.
 */
export function macPrincipal(uuid: string, self: string | undefined, uid: number, lookup: (uuid: string) => string | undefined): Principal {
  const u = USER_UUID.exec(uuid);
  if (u !== null) return { kind: "user", id: parseInt(u[1]!, 16) };
  const g = GROUP_UUID.exec(uuid);
  if (g !== null) return { kind: "group", id: parseInt(g[1]!, 16) };
  if (self !== undefined && uuid.toUpperCase() === self.toUpperCase()) return { kind: "user", id: uid };
  if (!UUID.test(uuid)) return undefined;
  const m = /^(uid|gid): (\d+)$/.exec(lookup(uuid)?.trim() ?? "");
  return m === null ? undefined : { kind: m[1] === "uid" ? "user" : "group", id: Number(m[2]) };
}

/** The sticky bit: in such a folder only an entry's owner (or root) removes or renames it. */
const STICKY = 0o1000;

const RIGHTS = [["r", "read"], ["w", "write"], ["x", "execute"]] as const;
const rightsOf = (s: string) => RIGHTS.filter(([c], i) => s[i] === c).map(([, n]) => n);

/**
 * Linux `getfacl -n <path>`: named entries and the owning group (`gid`), at their effective rights;
 * `undefined` when a line is none of a comment, an entry (`user`, `group`, `mask`, `other`, each
 * maybe `default:`) or empty.
 */
export function parseGetfacl(text: string, gid: number | undefined): AclEntry[] | undefined {
  const out: AclEntry[] = [];
  for (const line of text.split("\n")) {
    if (line.trim() === "" || line.startsWith("#")) continue;
    if (/^(?:default:)?(?:mask|other)::[rwx-]{3}\s*$/.test(line) || /^default:(?:user|group):\d*:[rwx-]{3}\s*(?:#effective:[rwx-]{3})?\s*$/.test(line)) continue;
    const m = /^(user|group):(\d*):([rwx-]{3})\s*(?:#effective:([rwx-]{3}))?\s*$/.exec(line);
    if (m === null) return undefined;
    const [, kind, who, perms, effective] = m as unknown as [string, "user" | "group", string, string, string | undefined];
    // `user::` is the owner (checked as such); a named one, and the owning group, are the others.
    if (kind === "user" && who === "") continue;
    const id = who === "" ? gid : Number(who);
    out.push({ ...(id === undefined || !Number.isInteger(id) ? { kind: "unknown" as const } : { kind, id }), allow: true, perms: rightsOf(effective ?? perms), raw: line });
  }
  return out;
}

/** A command's output, else `undefined`; `failed`, when given, hears why (an errno code, or `exit <n>`). */
type Exec = (cmd: string, args: readonly string[], failed?: (why: string) => void) => string | undefined;
/** A path's own macOS node and ACL as read (fin-node's `pathAcl`); throws when it cannot be read. */
type ReadMacAcl = (p: string) => PathAclRead;
/** `execFileSync` with the options `exec` passes (a seam for tests). */
export type ExecSync = (cmd: string, args: readonly string[], opts: { encoding: "utf8"; timeout: number; stdio: ["ignore", "pipe", "ignore"]; maxBuffer: number }) => string;
/** Each try's limit. The runs block the event loop, so a second try is no longer than the first. */
export const EXEC_TIMEOUT_MS = 5_000;
/** The pause before trying again a run that could not start: an immediate try meets the same limit. */
export const EXEC_RESPAWN_PAUSE_MS = 200;
/** A run that stalled (`ETIMEDOUT`: a loaded host, or a command stuck on a mount) is tried again at once. */
const STALLED = "ETIMEDOUT";
/** A run that found no process, memory or descriptor to start is tried again after a pause. */
const UNSTARTED = new Set(["EAGAIN", "ENOMEM", "EMFILE", "ENFILE"]);
const pause = (ms: number) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
/**
 * A command's output, else `undefined`. A loaded host may stall `getfacl` past its limit or fail to
 * start it, which read as an unreadable ACL and refused a trusted CLI (agent-claude-auto under a
 * loaded presubmit): such a run is tried once more. A command that ran and failed, or is missing,
 * is not; and a second failure still answers `undefined`, which refuses.
 */
export function retryingExec(sync: ExecSync = execFileSync, wait: (ms: number) => void = pause): Exec {
  return (cmd, args, failed) => {
    let why = "";
    for (let tries = 0; tries < 2; tries++) {
      try {
        return sync(cmd, args, { encoding: "utf8", timeout: EXEC_TIMEOUT_MS, stdio: ["ignore", "pipe", "ignore"], maxBuffer: 1024 * 1024 });
      } catch (e) {
        const { code, status } = e as { code?: unknown; status?: unknown };
        why = typeof code === "string" ? code : typeof status === "number" ? `exit ${status}` : "failed";
        if (why === STALLED) continue;
        if (!UNSTARTED.has(why)) break;
        if (tries === 0) wait(EXEC_RESPAWN_PAUSE_MS);
      }
    }
    failed?.(why);
    return undefined;
  };
}

/**
 * How long `dsmemberutil`'s answer `out` is reused (`kept-answers.ts`): a uid's `GeneratedUID` and a
 * UUID's `uid: N` or `gid: N` for the process's lifetime (a record's identity does not change), a
 * membership answer for `MEMBERSHIP_KEEP_MS` (an admin can change it). Anything else, a malformed
 * answer, and every other command (an ACL is kept per path and status below) is not kept.
 */
export function keepDirectoryAnswer(cmd: string, args: readonly string[], out: string): number {
  if (cmd !== "dsmemberutil") return 0;
  const t = out.trim();
  if (args[0] === "getuuid") return UUID.test(t) ? Infinity : 0;
  if (args[0] === "getid") return /^(uid|gid): \d+$/.test(t) ? Infinity : 0;
  if (args[0] === "checkmembership") return /^user is (not )?a member of the group$/.test(t) ? MEMBERSHIP_KEEP_MS : 0;
  return 0;
}
const exec = keptAnswers(retryingExec(), keepDirectoryAnswer);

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
export function hostTrust(platform: NodeJS.Platform, uid: number, run: Exec = exec, readMacAcl: ReadMacAcl = pathAcl): HostTrust {
  if (platform === "darwin") {
    const self = run("dsmemberutil", ["getuuid", "-u", String(uid)])?.trim();
    const members = new Map<number, boolean>();
    const member = (u: number): boolean => {
      let a = members.get(u);
      if (a === undefined) members.set(u, (a = run("dsmemberutil", ["checkmembership", "-u", String(u), "-g", String(ADMIN_GID)])?.trim() === "user is a member of the group"));
      return a;
    };
    const placed = new Map<string, Principal>();
    const place = (uuid: string): Principal => {
      if (!placed.has(uuid)) placed.set(uuid, macPrincipal(uuid, self, uid, (u) => run("dsmemberutil", ["getid", "-X", u])));
      return placed.get(uuid);
    };
    const acl = keptReader((p, st) => {
      let read: PathAclRead;
      try {
        read = readMacAcl(p);
      } catch {
        return undefined;
      }
      // The ACL of the node the check stat'ed, or none read.
      if (st.dev === undefined || st.ino === undefined || read.dev !== st.dev || read.ino !== st.ino) return undefined;
      return macAclEntries(read.entries, place);
    });
    return { acl, admin: { member } };
  }
  if (platform === "linux") {
    const acl = keptReader((p, st) => {
      // A link has no ACL of its own on Linux (`getfacl` would read its target's).
      if (st.isSymbolicLink()) return [];
      let why: string | undefined;
      const t = run("getfacl", ["-n", "-p", "--", p], (w) => (why = w));
      if (t !== undefined) {
        const entries = parseGetfacl(t, st.gid);
        // A sticky folder (`/tmp`, whose owning group `getfacl` lists with write): there write
        // lets no one remove or rename another's entry, which POSIX ACLs cannot lift, the mode
        // check's own exemption (`agent/cli/trust.ts`). Without this every walk through `/tmp`
        // on a host with `getfacl` was refused ("lets group 0 write it", #228).
        if (entries === undefined || st.isDirectory?.() !== true || ((st.mode ?? 0) & STICKY) === 0) return entries;
        return entries.map((e) => ({ ...e, perms: e.perms.filter((p) => p !== "write") }));
      }
      // Only without `getfacl` (a runner that says nothing counts as one): an ACL `ls` shows (`+`
      // after the mode) cannot be read, so it refuses. A `getfacl` that failed otherwise refuses.
      if (why !== undefined && why !== "ENOENT") return undefined;
      const l = run("ls", ["-ld", "--", p]);
      if (l === undefined) return undefined;
      return /^\S{10}\+/.test(l) ? undefined : [];
    });
    return { acl };
  }
  return {};
}
