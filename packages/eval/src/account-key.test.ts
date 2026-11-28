// The eval ledger's one account key (#831): finisherd takes a seeded key as its own, so the
// account hash `run.json` records is the same in every eval server of a ledger.
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { accountCheck, accountKey } from "../../../apps/finisherd/src/agent/cli/account.ts";
import { evalAccountKey, seedAccountKey } from "./account-key.ts";

const roots: string[] = [];
afterAll(() => {
  for (const r of roots) rmSync(r, { recursive: true, force: true });
});
const rootDir = (): string => {
  const r = mkdtempSync(join(tmpdir(), "fe-key-"));
  roots.push(r);
  return r;
};
const signedIn = { signedIn: true, label: "eval@example.invalid" } as Parameters<typeof accountCheck>[0];

describe("the eval account key", () => {
  it("ledger_key_stable: made once in the ledger, then the same on every read", () => {
    const ledger = join(rootDir(), "evals");
    const key = evalAccountKey(ledger);
    expect(evalAccountKey(ledger)).toBe(key);
    expect(readFileSync(join(ledger, "account.key"), "utf8")).toBe(key);
    if (process.platform !== "win32") expect(statSync(join(ledger, "account.key")).mode & 0o077).toBe(0);
  });

  it("ledger_key_malformed_refused: a file that is not a key is refused, not used", () => {
    const ledger = rootDir();
    writeFileSync(join(ledger, "account.key"), "nope\n");
    expect(() => evalAccountKey(ledger)).toThrow(/is not an account key/);
  });

  // Pins this module to finisherd's `accountKey` (`apps/finisherd/src/agent/cli/account.ts`): its
  // file name, folder and format. Were finisherd to read elsewhere or refuse the text, it would
  // make a random key of its own and this test would fail.
  it("seeded_key_is_finisherds: finisherd takes the seeded key as its own, so two servers hash an account alike", () => {
    const root = rootDir();
    const key = evalAccountKey(join(root, "evals"));
    const a = join(root, "a");
    const b = join(root, "b");
    seedAccountKey(a, key);
    seedAccountKey(b, key);
    expect(accountKey(a).toString("base64url")).toBe(key.trimEnd());
    expect(accountCheck(signedIn, accountKey(a), null).hash).toBe(accountCheck(signedIn, accountKey(b), null).hash);
    // Unseeded, a server's hash is its own (what #831 fixed).
    expect(accountCheck(signedIn, accountKey(join(root, "c")), null).hash).not.toBe(accountCheck(signedIn, accountKey(a), null).hash);
  });

  it("seed_keeps_existing: a server folder with a key of its own (a resumed run's) keeps it", () => {
    const root = rootDir();
    const own = accountKey(join(root, "s")).toString("base64url");
    seedAccountKey(join(root, "s"), evalAccountKey(join(root, "evals")));
    expect(accountKey(join(root, "s")).toString("base64url")).toBe(own);
  });
});
