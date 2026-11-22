import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import assert from "node:assert/strict";
import { ALLOW_FILE, loadAllow, parseAllow } from "./dep-age-allow.mjs";
import { findViolations } from "./check-crate-age.mjs";

const NOW = new Date("2026-11-22T12:00:00Z");
const DAY = 86_400_000;
const ago = (ms) => new Date(NOW.getTime() - ms).toISOString();
const fix = (o = {}) => ({ ecosystem: "cargo", name: "url", version: "2.5.9", advisory: "RUSTSEC-2026-0592", ...o });

test("parseAllow accepts the advisory id formats", () => {
  for (const advisory of ["RUSTSEC-2026-0592", "GHSA-27vj-qcqg-25rc", "PYSEC-2026-4217", "CVE-2026-12345", "GO-2026-4001"]) {
    assert.equal(parseAllow(JSON.stringify({ fixes: [fix({ advisory })] }))[0].advisory, advisory);
  }
});

test("parseAllow rejects malformed files and entries", () => {
  assert.throws(() => parseAllow("{}"), /"fixes" array/);
  assert.throws(() => parseAllow(JSON.stringify({ fixes: [fix({ advisory: "see issue 12" })] })), /not a GHSA/);
  assert.throws(() => parseAllow(JSON.stringify({ fixes: [fix({ ecosystem: "go" })] })), /ecosystem must be/);
  assert.throws(() => parseAllow(JSON.stringify({ fixes: [fix({ version: "" })] })), /"version"/);
});

test("loadAllow keys by ecosystem, PEP 503-normalising PyPI names", () => {
  const root = mkdtempSync(join(tmpdir(), "dep-age-allow-"));
  try {
    assert.equal(loadAllow(root, "cargo").size, 0, "no file: nothing allowed");
    mkdirSync(join(root, "scripts"));
    writeFileSync(join(root, ALLOW_FILE), JSON.stringify({ fixes: [fix(), fix({ ecosystem: "pypi", name: "Hydra_Core", version: "1.3.6", advisory: "PYSEC-2026-3850" })] }));
    assert.deepEqual([...loadAllow(root, "cargo")], [["url@2.5.9", "RUSTSEC-2026-0592"]]);
    assert.deepEqual([...loadAllow(root, "pypi")], [["hydra-core@1.3.6", "PYSEC-2026-3850"]]);
    assert.equal(loadAllow(root, "npm").size, 0);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("findViolations waives only the age of an allowed version", () => {
  const crates = [
    { name: "url", version: "2.5.9" },
    { name: "url2", version: "1.0.0" },
    { name: "nodate", version: "1.0.0" },
  ];
  const dates = { "url@2.5.9": ago(1 * DAY), "url2@1.0.0": ago(1 * DAY) };
  const allow = new Map([["url@2.5.9", "RUSTSEC-2026-0592"], ["nodate@1.0.0", "RUSTSEC-2026-0001"]]);
  const v = findViolations(crates, dates, NOW, 7, allow);
  assert.equal(v.length, 2);
  assert.match(v[0], /^url2 1\.0\.0: published/);
  assert.match(v[1], /^nodate 1\.0\.0: no publication date/, "an allowed version still needs a date");
});
