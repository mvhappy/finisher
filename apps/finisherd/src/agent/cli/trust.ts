// Whether a CLI candidate may run (`locate.ts`'s trust check, POSIX; reviews of 014e68664 and
// e1c555581, judge decisions of 2026-11-30 on #874).
//
// The path is resolved one component at a time as the kernel does (`checkedTarget`): `/`, every
// folder passed through, every link followed and the file reached are each checked, so every hop
// of a link chain is, not only the canonical path. Each must be:
// - **owned** by root, the server's user or (macOS) a member of the admin group;
// - **not writable by other**, but for a folder with the sticky bit (the system temp folder: only an entry's owner
//   can rename or remove it);
// - **not writable by its group**, unless the group is trusted: the user's own private group (its
//   gid is the user's primary one, its member list names no one else and no other account has it
//   as its primary group, `sandbox/account-db.ts`), or on macOS the admin group, **gid 80 by
//   number** (never a group named `admin`), and only while the server's user is a member of it
//   (`dsmemberutil checkmembership`);
// - **free of extended ACL grants** to anyone else: an `allow` entry giving write, append, delete,
//   chown or the folder equivalents (add a file or folder, delete a child, change the ACL) to any
//   account but root and the server's user, or any group but a trusted one, refuses the path; so
//   does an ACL that cannot be read, or one with an entry that does not parse (`sandbox/acl.ts`
//   reads them; review of f8ae69812). macOS reads fin-node's `pathAcl` (`acl_get_link_np`), each
//   principal placed by number and record type (the compatibility UUIDs, the user's own
//   `GeneratedUID`, else `dsmemberutil getid -X`; any other is someone else), Linux `getfacl -n`
//   (named entries and the owning group, masked to their effective rights; `default:` entries
//   only shape new files; on a sticky folder write is dropped, as the mode check exempts it).
//   Without `getfacl`, a path `ls` marks with an ACL (`+`) is refused.
// A link's own mode means nothing; its owner and ACL are checked. Admins are trusted (spec 7
// §25.4): any admin account can replace a CLI in an admin-writable folder.
import { posix } from "node:path";
import { type AclEntry, ADMIN_GID } from "../../sandbox/acl.ts";

export { type AclEntry, ADMIN_GID, hostTrust, macAclEntries, macPrincipal, parseGetfacl } from "../../sandbox/acl.ts";

/** A path's own status, links not followed (`lstatSync`'s fields the check reads). */
export interface TrustStat {
  readonly uid: number;
  readonly gid?: number;
  readonly mode: number;
  readonly dev?: number;
  readonly ino?: number;
  readonly size?: number;
  readonly mtimeMs?: number;
  readonly ctimeMs?: number;
  isDirectory(): boolean;
  isSymbolicLink(): boolean;
}

/** What `checkedTarget` reads of a path (tests: a fake file system with owners). */
export interface TrustFs {
  readonly lstat: (p: string) => TrustStat;
  readonly readlink: (p: string) => string;
  /** The server's user (`process.getuid()`). */
  readonly uid: number;
  /** Whether group write by `gid` is trusted as the user's private group (`trustedGroups`); absent: none is. */
  readonly privateGroup?: (gid: number) => boolean;
  /** macOS: who is in the admin group (gid 80). Absent: no admin exception. */
  readonly admin?: { readonly member: (uid: number) => boolean };
  /** A path's extended ACL entries, `undefined` when they cannot be read. Absent: not checked. */
  readonly acl?: (p: string, st: TrustStat) => readonly AclEntry[] | undefined;
}

/** A candidate checked: the file it resolves to, and that file's identity then. */
export interface Checked {
  readonly real: string;
  readonly identity?: { readonly dev: number; readonly ino: number; readonly size: number; readonly mtimeMs: number; readonly ctimeMs: number };
}

const STICKY = 0o1000;
/** Links followed before a path is refused as a loop (Linux's `MAXSYMLINKS`). */
const MAX_LINKS = 40;
/** The rights that let someone replace, change or remove a file, or an entry of a folder. */
const WRITE = new Set(["write", "append", "delete", "delete_child", "add_file", "add_subdirectory", "writesecurity", "chown"]);

const adminTrusted = (fs: TrustFs) => fs.admin?.member(fs.uid) === true;

/** Whether group write (mode or ACL) by `gid` is trusted (module docs). */
function groupTrusted(fs: TrustFs, gid: number | undefined): boolean {
  if (gid === undefined) return false;
  return fs.privateGroup?.(gid) === true || (gid === ADMIN_GID && adminTrusted(fs));
}

const whom = (e: AclEntry) => (e.kind === "unknown" ? `an account Finisher cannot identify (${e.raw.trim()})` : `${e.kind} ${e.id}`);

/** Why `x` (with status `st`) is not to be trusted (module docs), else `undefined`. */
function nodeProblem(x: string, st: TrustStat, fs: TrustFs): string | undefined {
  if (st.uid !== fs.uid && st.uid !== 0 && fs.admin?.member(st.uid) !== true) return `${x} is owned by another user (uid ${st.uid})`;
  if (fs.acl !== undefined) {
    const entries = fs.acl(x, st);
    if (entries === undefined) return `${x}: its access control list cannot be read`;
    for (const e of entries) {
      if (!e.allow) continue;
      const writes = e.perms.filter((p) => WRITE.has(p));
      if (writes.length === 0) continue;
      const ok = e.kind === "user" ? e.id === 0 || e.id === fs.uid : e.kind === "group" ? groupTrusted(fs, e.id) : false;
      if (!ok) return `${x} has an access control entry that lets ${whom(e)} ${writes.join(", ")} it`;
    }
  }
  if (st.isSymbolicLink()) return undefined;
  const sticky = st.isDirectory() && (st.mode & STICKY) !== 0;
  if ((st.mode & 0o002) !== 0 && !sticky) return `${x} is writable by other users`;
  if ((st.mode & 0o020) !== 0 && !sticky && !groupTrusted(fs, st.gid)) return `${x} is writable by its group`;
  return undefined;
}

/**
 * The file `p` names, resolved one component at a time as the kernel does (module docs): every
 * folder passed through, every link followed and the file reached are checked, so no hop of the
 * traversal is left out. The file's identity is its status as checked.
 */
export function checkedTarget(p: string, fs: TrustFs): Checked | { readonly problem: string } {
  const stat = (x: string): TrustStat | { problem: string } => {
    try {
      return fs.lstat(x);
    } catch {
      return { problem: `${x} cannot be read` };
    }
  };
  if (!posix.isAbsolute(p)) return { problem: `${p} cannot be resolved` };
  const root = stat("/");
  if ("problem" in root) return root;
  const top = nodeProblem("/", root, fs);
  if (top !== undefined) return { problem: top };
  let cur = "/";
  let last: TrustStat = root;
  let links = 0;
  const todo = p.split("/");
  while (todo.length > 0) {
    const name = todo.shift()!;
    if (name === "" || name === ".") continue;
    if (name === "..") {
      // The parent of a folder passed through (checked on the way down, or `/`).
      if (!last.isDirectory()) return { problem: `${p} cannot be resolved` };
      cur = posix.dirname(cur);
      continue;
    }
    // Only a folder holds a next component.
    if (!last.isDirectory()) return { problem: `${p} cannot be resolved` };
    const next = posix.join(cur, name);
    const st = stat(next);
    if ("problem" in st) return st;
    const why = nodeProblem(next, st, fs);
    if (why !== undefined) return { problem: why };
    if (st.isSymbolicLink()) {
      if (++links > MAX_LINKS) return { problem: `${p} cannot be resolved (too many links)` };
      let target: string;
      try {
        target = fs.readlink(next);
      } catch {
        return { problem: `${next} cannot be read` };
      }
      todo.unshift(...target.split("/"));
      // `cur` stays: a relative target is read from the link's folder, an absolute one from `/`.
      if (target.startsWith("/")) [cur, last] = ["/", root];
      continue;
    }
    cur = next;
    last = st;
  }
  if (last.isDirectory()) return { problem: `${p} cannot be resolved` };
  const id =
    last.dev !== undefined && last.ino !== undefined && last.size !== undefined && last.mtimeMs !== undefined && last.ctimeMs !== undefined
      ? { dev: last.dev, ino: last.ino, size: last.size, mtimeMs: last.mtimeMs, ctimeMs: last.ctimeMs }
      : undefined;
  return { real: cur, ...(id === undefined ? {} : { identity: id }) };
}

/** Why the file at `p` (or a path on its way) is not to be trusted (module docs), else `undefined`. */
export function trustProblem(p: string, fs: TrustFs): string | undefined {
  const c = checkedTarget(p, fs);
  return "problem" in c ? c.problem : undefined;
}
