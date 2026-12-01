// The key writer's default `KeyFs` is built explicitly (#228 B): a test that mocks `node:fs` with
// a strict factory (vitest throws on a missing export, as `cli-home-spy`'s `mockFs` does) must not
// make a Windows secret write throw "No protectSecret export is defined on the node:fs mock".
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, expect, test, vi } from "vitest";

const protect = vi.hoisted(() => vi.fn());
vi.mock("@finisher/fin-node", async (orig) => ({ ...(await orig<object>()), sandboxProtectSecret: protect }));
vi.mock("node:fs", async (orig) => {
  const m = await orig<typeof import("node:fs")>();
  return { ...m, default: m };
});

const { writeKeyFile } = await import("../src/auth/keys.ts");
const dir = mkdtempSync(join(tmpdir(), "fin-keys-real-fs-"));
afterAll(() => rmSync(dir, { recursive: true, force: true }));

test("a_windows_secret_write_under_a_strict_fs_mock_uses_sandbox_protect_secret", () => {
  const path = join(dir, "local.key");
  writeKeyFile(path, Buffer.alloc(32, 7), "win32", undefined, true);
  expect(protect).toHaveBeenCalledTimes(1);
  expect(protect.mock.calls[0]?.[0]).toMatch(/local\.key\.\d+\.[0-9a-f]{12}\.tmp$/);
  expect(readFileSync(path, "utf8")).toMatch(/^[A-Za-z0-9_-]{43}\n$/);
});
