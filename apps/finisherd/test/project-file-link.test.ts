// #503 (review should-fix a): `finisher.project.json` is read without following a link on every
// platform. Windows has no `O_NOFOLLOW` (Node's constant is undefined there), so a read that
// relied on it followed a linked file, and a stale folder could appear to name a project. This
// test takes the flag away as Windows does; the read must still refuse the link (it is read
// bounded through fin-node's `readBeneath`, decided on the open handle).
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, expect, test, vi } from "vitest";

vi.mock("node:fs", async (importOriginal) => {
  const real = await importOriginal<typeof import("node:fs")>();
  const constants = { ...real.constants, O_NOFOLLOW: undefined } as unknown as typeof real.constants;
  return { ...real, constants, default: { ...real, constants } };
});

const { projectFileIn, projectIdIn, PROJECT_FILE_MAX } = await import("../src/chain/resolve.ts");
const A = "01aaaaaaaaaaaaaaaaaaaaaaaa";
let tmp: string;

beforeAll(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-project-file-")));
});
afterAll(() => rmSync(tmp, { recursive: true, force: true }));

test("a_linked_project_file_names_no_project_without_o_nofollow", async (ctx) => {
  const real = join(tmp, "real");
  const stale = join(tmp, "stale");
  mkdirSync(real);
  mkdirSync(stale);
  writeFileSync(join(real, "finisher.project.json"), JSON.stringify({ id: A, name: "Film" }));
  expect(await projectFileIn(real)).toEqual({ id: A, name: "Film" });
  try {
    symlinkSync(join(real, "finisher.project.json"), join(stale, "finisher.project.json"));
  } catch {
    return ctx.skip(); // No file symlink privilege (Windows without Developer Mode).
  }
  expect(await projectIdIn(stale)).toBeUndefined();
  expect(await projectFileIn(stale)).toBeUndefined();
  // Still bounded, and a folder through a link still reads (only the file itself is not followed).
  writeFileSync(join(real, "finisher.project.json"), JSON.stringify({ id: A, pad: "x".repeat(PROJECT_FILE_MAX) }));
  expect(await projectIdIn(real)).toBeUndefined();
  writeFileSync(join(real, "finisher.project.json"), JSON.stringify({ id: A }));
  symlinkSync(real, join(tmp, "dirlink"), process.platform === "win32" ? "junction" : "dir");
  expect(await projectIdIn(join(tmp, "dirlink"))).toBe(A);
});
