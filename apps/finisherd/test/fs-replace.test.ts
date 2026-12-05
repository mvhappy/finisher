// A rename over a file another process holds open is refused on Windows until that handle closes
// (#228: `finisherd.json` replaced while a client read it failed the server's start).
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { writeServerInfo } from "../src/config.ts";
import { renameOverSync } from "../src/fs-replace.ts";

const held = (n: number, code = "EPERM") => {
  const calls: Array<[string, string]> = [];
  const rename = (from: string, to: string) => {
    calls.push([from, to]);
    if (calls.length <= n) throw Object.assign(new Error(`${code}: held`), { code });
  };
  return { calls, rename };
};

describe("renameOverSync", () => {
  test("windows_retries_a_held_target_until_it_is_released", () => {
    for (const code of ["EPERM", "EACCES", "EBUSY"]) {
      const r = held(3, code);
      renameOverSync("a.tmp", "a", "win32", r.rename);
      expect(r.calls, code).toHaveLength(4);
    }
  });

  test("windows_gives_up_after_its_bound_and_never_retries_another_error", () => {
    const stuck = held(Number.POSITIVE_INFINITY);
    expect(() => renameOverSync("a.tmp", "a", "win32", stuck.rename)).toThrow(/EPERM/);
    expect(stuck.calls).toHaveLength(21);
    const missing = held(1, "ENOENT");
    expect(() => renameOverSync("a.tmp", "a", "win32", missing.rename)).toThrow(/ENOENT/);
    expect(missing.calls).toHaveLength(1);
  });

  test("posix_never_retries", () => {
    const r = held(1);
    expect(() => renameOverSync("a.tmp", "a", "linux", r.rename)).toThrow(/EPERM/);
    expect(r.calls).toHaveLength(1);
  });
});

describe("writeServerInfo", () => {
  let dir: string;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "fs-replace-"));
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  test("replaces_finisherd_json_and_leaves_no_temp_file", () => {
    writeFileSync(join(dir, "finisherd.json"), "{}");
    const info = { pid: process.pid, wsPort: 1, socket: "s", envId: "e", diagnostics: { enabled: false } };
    writeServerInfo(dir, info);
    expect(JSON.parse(readFileSync(join(dir, "finisherd.json"), "utf8"))).toMatchObject(info);
    writeServerInfo(dir, { ...info, wsPort: 2 });
    expect(JSON.parse(readFileSync(join(dir, "finisherd.json"), "utf8"))).toMatchObject({ wsPort: 2 });
    expect(readdirSync(dir)).toEqual(["finisherd.json"]);
  });
});
