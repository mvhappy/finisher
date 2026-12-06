// The CLI trust check's directory answers kept across checks (`sandbox/kept-answers.ts`): a hit is
// not asked again, a failure or a malformed answer is never kept, every input is in the key, and an
// answer that can change expires. Through `hostTrust`, a fresh check reuses the last one's answers.
import { describe, expect, test } from "vitest";
import { hostTrust, keepDirectoryAnswer } from "../src/sandbox/acl.ts";
import { keepAccountAnswer } from "../src/sandbox/account-db.ts";
import { forgetChangeableAnswers, KEPT_ANSWERS, keptAnswers, MEMBERSHIP_KEEP_MS } from "../src/sandbox/kept-answers.ts";

const UUID = "4143C2DD-54A3-428A-AEBD-D59CD5BD63EE";

/** A fake run that counts each command line and answers from `answers` (else `undefined`). */
function counted(answers: (line: string) => string | undefined) {
  const calls: string[] = [];
  const run = (cmd: string, args: readonly string[]) => {
    const line = [cmd, ...args].join(" ");
    calls.push(line);
    return answers(line);
  };
  return { calls, run };
}

describe("keptAnswers", () => {
  test("a kept answer is reused, keyed by the whole command line", () => {
    const { calls, run } = counted((l) => `answer of ${l}`);
    const kept = keptAnswers(run, () => Infinity);
    expect(kept("dsmemberutil", ["getuuid", "-u", "501"])).toBe("answer of dsmemberutil getuuid -u 501");
    expect(kept("dsmemberutil", ["getuuid", "-u", "501"])).toBe("answer of dsmemberutil getuuid -u 501");
    expect(calls).toEqual(["dsmemberutil getuuid -u 501"]);
    // Another uid, gid or group is another answer: never the first one's.
    expect(kept("dsmemberutil", ["getuuid", "-u", "502"])).toBe("answer of dsmemberutil getuuid -u 502");
    expect(kept("dsmemberutil", ["checkmembership", "-u", "501", "-g", "80"])).toBe("answer of dsmemberutil checkmembership -u 501 -g 80");
    expect(kept("dsmemberutil", ["checkmembership", "-u", "501", "-g", "81"])).toBe("answer of dsmemberutil checkmembership -u 501 -g 81");
    expect(kept("dscl", [".", "-read", "/Groups/a", "GroupMembership"])).toBe("answer of dscl . -read /Groups/a GroupMembership");
    expect(kept("dscl", [".", "-read", "/Groups/b", "GroupMembership"])).toBe("answer of dscl . -read /Groups/b GroupMembership");
    // Arguments that join to the same text are still different command lines.
    expect(kept("dscl", [". -read", "/Groups/a"])).toBe("answer of dscl . -read /Groups/a");
    expect(calls).toHaveLength(7);
  });

  test("a failure is not kept: the next check asks again, and its answer is kept", () => {
    let fail = true;
    const { calls, run } = counted(() => (fail ? undefined : `${UUID}\n`));
    const kept = keptAnswers(run, () => Infinity);
    expect(kept("dsmemberutil", ["getuuid", "-u", "501"])).toBeUndefined();
    expect(kept("dsmemberutil", ["getuuid", "-u", "501"])).toBeUndefined();
    expect(calls).toHaveLength(2);
    fail = false;
    expect(kept("dsmemberutil", ["getuuid", "-u", "501"])).toBe(`${UUID}\n`);
    fail = true;
    expect(kept("dsmemberutil", ["getuuid", "-u", "501"])).toBe(`${UUID}\n`);
    expect(calls).toHaveLength(3);
  });

  test("an answer `keep` refuses is not kept; one that expired is asked again, and a failure then is no stale answer", () => {
    let now = 1_000;
    let answer: string | undefined = "user is a member of the group\n";
    const { calls, run } = counted(() => answer);
    const kept = keptAnswers(run, keepDirectoryAnswer, () => now);
    const membership = () => kept("dsmemberutil", ["checkmembership", "-u", "501", "-g", "80"]);
    expect(membership()).toBe("user is a member of the group\n");
    now += MEMBERSHIP_KEEP_MS - 1;
    expect(membership()).toBe("user is a member of the group\n");
    expect(calls).toHaveLength(1);
    now += 1;
    answer = undefined;
    expect(membership()).toBeUndefined();
    expect(membership()).toBeUndefined();
    expect(calls).toHaveLength(3);
    // A malformed answer is passed on (the caller refuses it) but not kept.
    answer = "something else\n";
    expect(membership()).toBe("something else\n");
    expect(membership()).toBe("something else\n");
    expect(calls).toHaveLength(5);
  });

  test("the rest of the arguments reach the run on a miss (acl.ts's `failed`)", () => {
    const heard: string[] = [];
    const kept = keptAnswers((_c: string, _a: readonly string[], failed?: (why: string) => void) => {
      failed?.("ETIMEDOUT");
      return undefined;
    }, () => Infinity);
    expect(kept("getfacl", ["-n", "/x"], (w) => heard.push(w))).toBeUndefined();
    expect(heard).toEqual(["ETIMEDOUT"]);
  });

  test("at most KEPT_ANSWERS are kept, the oldest dropped first", () => {
    const { calls, run } = counted((l) => l);
    const kept = keptAnswers(run, () => Infinity);
    for (let i = 0; i <= KEPT_ANSWERS; i++) kept("dsmemberutil", ["getid", "-X", String(i)]);
    kept("dsmemberutil", ["getid", "-X", String(KEPT_ANSWERS)]);
    expect(calls).toHaveLength(KEPT_ANSWERS + 1);
    kept("dsmemberutil", ["getid", "-X", "0"]);
    expect(calls).toHaveLength(KEPT_ANSWERS + 2);
  });
});

describe("keepDirectoryAnswer", () => {
  test("identity mappings for the process's lifetime, membership briefly, anything else not at all", () => {
    expect(keepDirectoryAnswer("dsmemberutil", ["getuuid", "-u", "501"], `${UUID}\n`)).toBe(Infinity);
    expect(keepDirectoryAnswer("dsmemberutil", ["getuuid", "-u", "501"], "\n")).toBe(0);
    expect(keepDirectoryAnswer("dsmemberutil", ["getuuid", "-u", "501"], "Unable to find user\n")).toBe(0);
    expect(keepDirectoryAnswer("dsmemberutil", ["getid", "-X", UUID], "uid: 501\n")).toBe(Infinity);
    expect(keepDirectoryAnswer("dsmemberutil", ["getid", "-X", UUID], "gid: 80\n")).toBe(Infinity);
    expect(keepDirectoryAnswer("dsmemberutil", ["getid", "-X", UUID], "uid: \n")).toBe(0);
    expect(keepDirectoryAnswer("dsmemberutil", ["checkmembership", "-u", "501", "-g", "80"], "user is a member of the group\n")).toBe(MEMBERSHIP_KEEP_MS);
    expect(keepDirectoryAnswer("dsmemberutil", ["checkmembership", "-u", "501", "-g", "80"], "user is not a member of the group\n")).toBe(MEMBERSHIP_KEEP_MS);
    expect(keepDirectoryAnswer("dsmemberutil", ["checkmembership", "-u", "501", "-g", "80"], "Unable to find\n")).toBe(0);
    // An ACL is kept per path and status by `hostTrust`'s own reader, never by its command line.
    expect(keepDirectoryAnswer("getfacl", ["-n", "-p", "--", "/x"], "user::rwx\n")).toBe(0);
    expect(keepDirectoryAnswer("ls", ["-ld", "--", "/x"], "drwxr-xr-x 2 u u 0 /x\n")).toBe(0);
  });
});

describe("hostTrust with kept answers", () => {
  test("a fresh check reuses the last one's answers for the same uid, asks again for another, and asks again after a failure", () => {
    let up = false;
    const { calls, run } = counted((l) => {
      if (!up) return undefined;
      if (l.startsWith("dsmemberutil getuuid")) return `${UUID}\n`;
      if (l.startsWith("dsmemberutil checkmembership -u 501 ")) return "user is a member of the group\n";
      if (l.startsWith("dsmemberutil checkmembership")) return "user is not a member of the group\n";
      return undefined;
    });
    const kept = keptAnswers(run, keepDirectoryAnswer);
    const read = () => ({ dev: 1, ino: 1, entries: [] });
    // The directory did not answer: nothing trusted, nothing kept.
    expect(hostTrust("darwin", 501, kept, read).admin!.member(501)).toBe(false);
    up = true;
    const a = hostTrust("darwin", 501, kept, read);
    expect(a.admin!.member(501)).toBe(true);
    const b = hostTrust("darwin", 501, kept, read);
    expect(b.admin!.member(501)).toBe(true);
    expect(b.admin!.member(502)).toBe(false);
    hostTrust("darwin", 502, kept, read);
    expect(calls).toEqual([
      "dsmemberutil getuuid -u 501",
      "dsmemberutil checkmembership -u 501 -g 80",
      "dsmemberutil getuuid -u 501",
      "dsmemberutil checkmembership -u 501 -g 80",
      "dsmemberutil checkmembership -u 502 -g 80",
      "dsmemberutil getuuid -u 502",
    ]);
  });
});

describe("the account database's answers (review of aa4f20da0)", () => {
  test("only a well-formed answer for its command is kept: an odd one counts for one check", () => {
    const K = MEMBERSHIP_KEEP_MS;
    expect(keepAccountAnswer("dscl", [".", "-list", "/Users", "PrimaryGroupID"], "u 20\nroot 0\n")).toBe(K);
    expect(keepAccountAnswer("dscl", [".", "-list", "/Groups", "PrimaryGroupID"], "")).toBe(0);
    expect(keepAccountAnswer("dscl", [".", "-read", "/Groups/staff", "GroupMembership"], "GroupMembership: root u\n")).toBe(K);
    // An empty read would say "no members" (an exclusive group): never kept.
    expect(keepAccountAnswer("dscl", [".", "-read", "/Groups/staff", "GroupMembership"], "")).toBe(0);
    expect(keepAccountAnswer("getent", ["group", "1000"], "u:x:1000:\n")).toBe(K);
    // Another gid's line is not this gid's answer.
    expect(keepAccountAnswer("getent", ["group", "1000"], "v:x:1001:\n")).toBe(0);
    expect(keepAccountAnswer("getent", ["passwd"], "u:x:1000:1000::/home/u:/bin/sh\n")).toBe(K);
    expect(keepAccountAnswer("getent", ["passwd"], "garbage\n")).toBe(0);
    expect(keepAccountAnswer("id", ["-u"], "1000\n")).toBe(0);
  });

  test("a fresh detection forgets membership answers and keeps identity mappings", () => {
    const { calls, run } = counted((l) => (l.includes("getuuid") ? UUID : "user is a member of the group"));
    const kept = keptAnswers(run, keepDirectoryAnswer);
    const ask = () => [kept("dsmemberutil", ["getuuid", "-u", "501"]), kept("dsmemberutil", ["checkmembership", "-u", "501", "-g", "80"])];
    ask();
    ask();
    expect(calls).toHaveLength(2);
    forgetChangeableAnswers();
    ask();
    expect(calls).toEqual(["dsmemberutil getuuid -u 501", "dsmemberutil checkmembership -u 501 -g 80", "dsmemberutil checkmembership -u 501 -g 80"]);
  });
});
