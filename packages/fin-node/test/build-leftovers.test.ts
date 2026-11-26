// #420: an interrupted `napi build` leaves filesystem-transaction files beside its outputs; they
// are git-ignored, and the test build's global setup removes stale ones.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, existsSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, expect, test } from "vitest";
import { sweepLeftovers } from "./build.ts";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
let dir: string | undefined;
afterEach(() => dir !== undefined && rmSync(dir, { recursive: true, force: true }));

test("napi-rs leftovers under packages/ are git-ignored", () => {
  const ignored = (p: string) => {
    try {
      execFileSync("git", ["check-ignore", "-q", "--no-index", p], { cwd: root });
      return true;
    } catch {
      return false;
    }
  };
  expect(ignored("packages/.napi-rs-filesystem-reconciliation.abc.swp")).toBe(true);
  expect(ignored("packages/fin-node/test/.napi-rs-filesystem-reconciliation.abc.swp")).toBe(true);
  expect(ignored("packages/fin-node/test/native/.fin-node.linux-x64-gnu.node.u1.0.prepared.tmp")).toBe(true);
  expect(ignored("packages/fin-node/test/native/.napi-rs-filesystem-transaction.candidate.u1.swp/state.json")).toBe(true);
  expect(ignored("packages/fin-node/test/build.ts")).toBe(false);
});

test("stale leftovers are swept; fresh ones and other files stay", () => {
  dir = mkdtempSync(join(tmpdir(), "napi-left-"));
  const old = Date.now() / 1000 - 2 * 3600;
  const stale = join(dir, ".napi-rs-filesystem-transaction.candidate.u1.swp");
  mkdirSync(stale);
  writeFileSync(join(stale, "state.json"), "{}");
  utimesSync(stale, old, old);
  const prepared = join(dir, ".fin-node.x.node.u2.0.prepared.tmp");
  writeFileSync(prepared, "x");
  utimesSync(prepared, old, old);
  const fresh = join(dir, ".napi-rs-filesystem-reconciliation.h.swp");
  writeFileSync(fresh, "x");
  const other = join(dir, "fin-node.linux-x64-gnu.node");
  writeFileSync(other, "x");
  utimesSync(other, old, old);
  expect(sweepLeftovers([dir, join(dir, "missing")]).sort()).toEqual([prepared, stale].sort());
  expect([existsSync(stale), existsSync(prepared), existsSync(fresh), existsSync(other)]).toEqual([false, false, true, true]);
});
