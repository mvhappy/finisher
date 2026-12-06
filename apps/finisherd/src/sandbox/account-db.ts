// Whether a group is the server user's alone (review of e1c555581, `agent/cli/locate.ts`'s trust check): its
// gid is the user's primary one, its member list names no one else, and no other account has it as
// its primary group (an empty member list does not prove that: another account's primary group is
// not listed among its members). Read from the account database: on Linux `getent group <gid>` and
// `getent passwd` (else `/etc/group` and `/etc/passwd`), on macOS the local directory (`dscl .`).
// Whatever cannot be established is not exclusive: the check then refuses group write.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { keptAnswers, MEMBERSHIP_KEEP_MS } from "./kept-answers.ts";

/** What the check reads of the account database (tests: a fake one). */
export interface AccountDb {
  /** The member names `/etc/group` (or its source) lists for `gid`; `undefined` when unknown. */
  readonly members: (gid: number) => readonly string[] | undefined;
  /** Every account whose primary group is `gid`; `undefined` when they cannot be listed. */
  readonly primaryOf: (gid: number) => readonly string[] | undefined;
}

/** Whether `gid` is `user`'s alone (module docs). */
export function exclusiveGroup(gid: number, user: string, db: AccountDb): boolean {
  const members = db.members(gid);
  const primary = db.primaryOf(gid);
  if (members === undefined || primary === undefined) return false;
  // The user is listed among the accounts the listing found, or the listing is not the whole one.
  return primary.includes(user) && primary.every((u) => u === user) && members.every((u) => u === user);
}

/** `group(5)` lines' members by gid. */
export function readGroups(text: string): Map<number, string[]> {
  const out = new Map<number, string[]>();
  for (const line of text.split("\n")) {
    const [, , id, list] = line.split(":");
    const n = Number(id);
    if (id === undefined || id === "" || !Number.isInteger(n)) continue;
    out.set(n, (list ?? "").split(",").map((u) => u.trim()).filter((u) => u !== ""));
  }
  return out;
}

/** `passwd(5)` lines' account names by primary gid. */
export function readPrimaries(text: string): Map<number, string[]> {
  const out = new Map<number, string[]>();
  for (const line of text.split("\n")) {
    const [name, , , id] = line.split(":");
    const n = Number(id);
    if (name === undefined || name === "" || id === undefined || id === "" || !Number.isInteger(n)) continue;
    out.set(n, [...(out.get(n) ?? []), name]);
  }
  return out;
}

/** `dscl . -list <kind> PrimaryGroupID` lines (`name gid`) as names by gid. */
export function readDsclList(text: string): Map<number, string[]> {
  const out = new Map<number, string[]>();
  for (const line of text.split("\n")) {
    const m = /^(\S+)\s+(\d+)\s*$/.exec(line);
    if (m === null) continue;
    const n = Number(m[2]);
    out.set(n, [...(out.get(n) ?? []), m[1]!]);
  }
  return out;
}

type Run = (cmd: string, args: readonly string[]) => string | undefined;

/**
 * How long the account database's answer `out` is reused (`kept-answers.ts`): `MEMBERSHIP_KEEP_MS`
 * when it is well formed for its command, else not at all, so a one-off odd answer (an empty
 * `GroupMembership` read would say "no members") counts for one check only, as before.
 */
export function keepAccountAnswer(cmd: string, args: readonly string[], out: string): number {
  const line = [cmd, ...args].join(" ");
  if (/^dscl \. -list \/(Users|Groups) PrimaryGroupID$/.test(line)) return readDsclList(out).size > 0 ? MEMBERSHIP_KEEP_MS : 0;
  if (cmd === "dscl" && args[1] === "-read" && args[3] === "GroupMembership") return /^GroupMembership:/m.test(out) ? MEMBERSHIP_KEEP_MS : 0;
  if (cmd === "getent" && args[0] === "group" && args.length === 2) return readGroups(out).has(Number(args[1])) ? MEMBERSHIP_KEEP_MS : 0;
  if (cmd === "getent" && args[0] === "passwd" && args.length === 1) return readPrimaries(out).size > 0 ? MEMBERSHIP_KEEP_MS : 0;
  return 0;
}

/**
 * The real runs. Each check builds a fresh `accountDb`, so their well-formed answers are kept
 * across checks for `MEMBERSHIP_KEEP_MS` (`keepAccountAnswer`); a run that failed or answered
 * oddly is not kept, and the next check asks again.
 */
const run: Run = keptAnswers(
  (cmd, args) => {
    try {
      return execFileSync(cmd, args, { encoding: "utf8", timeout: 5_000, stdio: ["ignore", "pipe", "ignore"], maxBuffer: 16 * 1024 * 1024 });
    } catch {
      return undefined;
    }
  },
  keepAccountAnswer,
);

const file = (p: string): string | undefined => {
  try {
    return readFileSync(p, "utf8");
  } catch {
    return undefined;
  }
};

/** The account database of `platform` (module docs); `exec` and `read` are tests' seams. */
export function accountDb(platform: NodeJS.Platform, o: { exec?: Run; read?: (p: string) => string | undefined } = {}): AccountDb {
  const exec = o.exec ?? run;
  const read = o.read ?? file;
  if (platform === "darwin") {
    let users: Map<number, string[]> | undefined | null = null;
    let groups: Map<number, string[]> | undefined | null = null;
    const list = (kind: string) => {
      const t = exec("dscl", [".", "-list", kind, "PrimaryGroupID"]);
      return t === undefined ? undefined : readDsclList(t);
    };
    return {
      primaryOf: (gid) => {
        if (users === null) users = list("/Users");
        return users === undefined ? undefined : (users.get(gid) ?? []);
      },
      members: (gid) => {
        if (groups === null) groups = list("/Groups");
        const name = groups?.get(gid)?.[0];
        if (name === undefined) return undefined;
        const t = exec("dscl", [".", "-read", `/Groups/${name}`, "GroupMembership"]);
        // A group without the key prints nothing on stdout (its error goes to stderr): no members.
        if (t === undefined) return undefined;
        const m = /^GroupMembership:(.*)$/m.exec(t);
        return m === null ? [] : m[1]!.trim().split(/\s+/).filter((u) => u !== "");
      },
    };
  }
  let passwd: Map<number, string[]> | undefined | null = null;
  return {
    members: (gid) => {
      const t = exec("getent", ["group", String(gid)]) ?? read("/etc/group");
      return t === undefined ? undefined : readGroups(t).get(gid);
    },
    primaryOf: (gid) => {
      if (passwd === null) {
        const t = exec("getent", ["passwd"]) ?? read("/etc/passwd");
        passwd = t === undefined ? undefined : readPrimaries(t);
      }
      return passwd === undefined ? undefined : (passwd.get(gid) ?? []);
    },
  };
}
