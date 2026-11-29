// The CLI temporary directory of a Claude Code session (#189, judge decision 2026-11-29, option
// (a)): `CLAUDE_CODE_TMPDIR` moves out of server data, whose `Read` denies would otherwise refuse
// the CLI's file tools the files it puts there, to `<base>/fin-cli-<hash of server data>/<id>`
// (`base`: `$XDG_RUNTIME_DIR` on Linux when it is the user's own and private, else the OS
// temporary directory, resolved). Both levels private, never a link, owned by this user; one inside
// a deny-read root refuses; removed with the session; this server's parent swept at the start.
import { chmodSync, existsSync, lstatSync, mkdirSync, mkdtempSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { cliTmpBase, cliTmpDir, cliTmpParent, cliTmpOfTmpdir, ensureCliTmp, removeCliTmp, sweepCliTmp } from "../src/agent/cli-tmp.ts";
import { removeSessionDir } from "../src/agent/blobs.ts";

const POSIX = process.platform !== "win32";
const SID = "01JC8Z5Q3M4N6P7R8S9T0VWXYZ";
let tmp: string;
let base: string;
let data: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "cli-tmp-")));
  base = join(tmp, "base");
  data = join(tmp, "data");
  mkdirSync(base, { mode: 0o700 });
  mkdirSync(join(data, "agents"), { recursive: true, mode: 0o700 });
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

const caught = async (p: Promise<unknown>): Promise<FinError> => {
  try {
    await p;
  } catch (e) {
    return e as FinError;
  }
  throw new Error("expected a failure");
};

describe("where it is", () => {
  test("parent_named_by_server_data: fin-cli-<16 hex of the resolved path>, one per server", () => {
    const p = cliTmpParent(data, { base });
    expect(p).toMatch(new RegExp(`^${base}/fin-cli-[0-9a-f]{16}$`));
    expect(cliTmpParent(join(tmp, "other"), { base })).not.toBe(p);
    expect(cliTmpDir(data, SID, { base })).toBe(join(p, SID));
  });

  test("from_tmpdir: the session's TMPDIR names its server data and id", () => {
    expect(cliTmpOfTmpdir(join(data, "agents", SID, "tmp"), { base })).toBe(cliTmpDir(data, SID, { base }));
    expect(cliTmpOfTmpdir(join(data, "agents", "host-01ABCDEFGHJKMNPQRSTVWXYZ01", "tmp"), { base })).toBe(cliTmpDir(data, "host-01ABCDEFGHJKMNPQRSTVWXYZ01", { base }));
    expect(cliTmpOfTmpdir(join(data, "elsewhere", SID, "tmp"), { base })).toBeUndefined();
    expect(cliTmpOfTmpdir("", { base })).toBeUndefined();
  });

  test.skipIf(!POSIX)("base: XDG_RUNTIME_DIR on Linux only when it is this user's own and private", () => {
    const xdg = join(tmp, "xdg");
    mkdirSync(xdg, { mode: 0o700 });
    chmodSync(xdg, 0o700);
    expect(cliTmpBase("linux", { XDG_RUNTIME_DIR: xdg })).toBe(xdg);
    chmodSync(xdg, 0o755);
    expect(cliTmpBase("linux", { XDG_RUNTIME_DIR: xdg })).toBe(realpathSync(tmpdir()));
    chmodSync(xdg, 0o700);
    symlinkSync(xdg, join(tmp, "xdg-link"));
    expect(cliTmpBase("linux", { XDG_RUNTIME_DIR: join(tmp, "xdg-link") })).toBe(realpathSync(tmpdir()));
    expect(cliTmpBase("linux", { XDG_RUNTIME_DIR: "relative" })).toBe(realpathSync(tmpdir()));
    expect(cliTmpBase("darwin", { XDG_RUNTIME_DIR: xdg })).toBe(realpathSync(tmpdir()));
  });
});

describe.skipIf(!POSIX)("made, checked, removed", () => {
  test("ensure_makes_both_levels_private", async () => {
    const dir = await ensureCliTmp(data, SID, [], { base });
    expect(dir).toBe(cliTmpDir(data, SID, { base }));
    for (const p of [dir, cliTmpParent(data, { base })]) {
      expect(statSync(p).mode & 0o777).toBe(0o700);
      expect(lstatSync(p).isSymbolicLink()).toBe(false);
    }
    // Made private again.
    chmodSync(dir, 0o755);
    await ensureCliTmp(data, SID, [], { base });
    expect(statSync(dir).mode & 0o777).toBe(0o700);
  });

  test("a_link_at_the_parent_refuses: never followed", async () => {
    const elsewhere = join(tmp, "elsewhere");
    mkdirSync(elsewhere, { mode: 0o700 });
    symlinkSync(elsewhere, cliTmpParent(data, { base }));
    const e = await caught(ensureCliTmp(data, SID, [], { base }));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "cliTmpUnusable" } });
    expect(existsSync(join(elsewhere, SID))).toBe(false);
  });

  test("a_link_at_its_own_name_is_replaced: never followed", async () => {
    const parent = cliTmpParent(data, { base });
    mkdirSync(parent, { mode: 0o700 });
    const elsewhere = join(tmp, "elsewhere");
    mkdirSync(elsewhere, { mode: 0o700 });
    symlinkSync(elsewhere, join(parent, SID));
    const dir = await ensureCliTmp(data, SID, [], { base });
    expect(lstatSync(dir).isDirectory()).toBe(true);
    expect(existsSync(elsewhere)).toBe(true);
  });

  test("a_foreign_owned_parent_refuses", async () => {
    await ensureCliTmp(data, SID, [], { base });
    const e = await caught(ensureCliTmp(data, SID, [], { base, uid: (process.getuid?.() ?? 0) + 1 }));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "cliTmpUnusable" } });
    expect(e.message).toMatch(/owned/);
  });

  test("inside_a_deny_read_root_refuses", async () => {
    const e = await caught(ensureCliTmp(data, SID, [base], { base }));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "cliTmpUnusable" } });
    expect(e.message).toMatch(/denied reading/);
  });

  test("removed_with_the_session: removeSessionDir takes its CLI temporary directory too", async () => {
    const dir = await ensureCliTmp(data, SID, [], { base });
    writeFileSync(join(dir, "f"), "x");
    await removeSessionDir(join(data, "agents"), SID, { base });
    expect(existsSync(dir)).toBe(false);
    await removeCliTmp(data, SID, { base });
  });

  test("sweep_at_start: this server's parent emptied, another server's left", async () => {
    const mine = await ensureCliTmp(data, SID, [], { base });
    const theirs = await ensureCliTmp(join(tmp, "other"), SID, [], { base });
    await sweepCliTmp(data, { base });
    expect(existsSync(mine)).toBe(false);
    expect(existsSync(theirs)).toBe(true);
    // A link at the parent's name is removed, never followed.
    const elsewhere = join(tmp, "elsewhere");
    mkdirSync(join(elsewhere, "x"), { recursive: true });
    rmSync(cliTmpParent(data, { base }), { recursive: true, force: true });
    symlinkSync(elsewhere, cliTmpParent(data, { base }));
    await sweepCliTmp(data, { base });
    expect(existsSync(cliTmpParent(data, { base }))).toBe(false);
    expect(existsSync(join(elsewhere, "x"))).toBe(true);
  });
});
