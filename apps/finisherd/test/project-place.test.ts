// Where a project made without a folder goes (#318, owner decision 2026-11-20): the first of
// `server.projectRoots`, a folder named after the project, made safe and de-duplicated.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect, Exit, Fiber } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { placeProject, safeFolderName } from "../src/project-place.ts";
import { DIR_LINK } from "./support/link-or-skip.ts";

let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-place-")));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

describe("safeFolderName", () => {
  test("keeps a plain name and makes the rest safe on every platform", () => {
    expect(safeFolderName("Summer Reel")).toBe("Summer Reel");
    expect(safeFolderName("a/b\\c:d*e?f\"g<h>i|j")).toBe("a-b-c-d-e-f-g-h-i-j");
    expect(safeFolderName("  trailing dots...  ")).toBe("trailing dots");
    expect(safeFolderName("line\nbreak\ttab")).toBe("line break tab");
    expect(safeFolderName("CON")).toBe("CON project");
    // The reserved stem is rewritten, before the extension.
    expect(safeFolderName("nul.txt")).toBe("nul project.txt");
    expect(safeFolderName("COM\u00b9")).toBe("COM\u00b9 project");
    expect(safeFolderName("lpt3.a.b")).toBe("lpt3 project.a.b");
    expect(safeFolderName("..")).toBe("Project");
    expect(safeFolderName("")).toBe("Project");
    expect(safeFolderName("x".repeat(300))).toHaveLength(100);
    // At a code point, within a byte budget that leaves room for " 99" (ext4: 255 bytes).
    const cjk = safeFolderName("\u6f22".repeat(90));
    expect(Buffer.byteLength(`${cjk} 99`)).toBeLessThanOrEqual(255);
    expect(safeFolderName("\u{1F600}".repeat(80)).endsWith("\u{1F600}")).toBe(true);
    // HFS+ counts decomposed UTF-16 units (255 at most).
    expect(`${safeFolderName("\u1f82".repeat(80))} 99`.normalize("NFD").length).toBeLessThanOrEqual(255);
  });
});

/** A fake `create`: a folder holding `finisher.project.json` is a project (key: its content). */
function fakeCreate(made: string[]) {
  return (dir: string, _name: string, _rate: string, idemKey?: string): Effect.Effect<{ projectId: string; rev: number }, FinError> =>
    Effect.suspend(() => {
      const file = join(dir, "finisher.project.json");
      if (existsSync(file)) {
        const key = (JSON.parse(readFileSync(file, "utf8")) as { key?: string }).key;
        if (idemKey !== undefined && key === idemKey) return Effect.succeed({ projectId: `p:${dir}`, rev: 0 });
        return Effect.fail(finError("PROJECT_EXISTS", `${dir} already holds a project`, { path: file }));
      }
      mkdirSync(dir, { recursive: true });
      writeFileSync(file, JSON.stringify({ key: idemKey }));
      made.push(dir);
      return Effect.succeed({ projectId: `p:${dir}`, rev: 0 });
    });
}

describe("placeProject", () => {
  test("the first root, created if missing, a folder named after the project", async () => {
    const made: string[] = [];
    const roots = [join(tmp, "Finisher"), join(tmp, "Other")];
    const ref = await Effect.runPromise(placeProject(roots, "Reel", "30", undefined, fakeCreate(made)));
    expect(made).toEqual([join(tmp, "Finisher", "Reel")]);
    expect(ref.projectId).toBe(`p:${join(tmp, "Finisher", "Reel")}`);
  });

  test("taken names get ' 2' … ' 99'; a folder that is not a project is never used", async () => {
    const made: string[] = [];
    const root = join(tmp, "Finisher");
    mkdirSync(join(root, "Reel"), { recursive: true });
    writeFileSync(join(root, "Reel", "finisher.project.json"), JSON.stringify({ key: "other" }));
    mkdirSync(join(root, "Reel 2")); // someone's own folder
    await Effect.runPromise(placeProject([root], "Reel", "30", undefined, fakeCreate(made)));
    expect(made).toEqual([join(root, "Reel 3")]);
  });

  test("a retry with the same key finds the project it made", async () => {
    const made: string[] = [];
    const root = join(tmp, "Finisher");
    const a = await Effect.runPromise(placeProject([root], "Reel", "30", "k1", fakeCreate(made)));
    const b = await Effect.runPromise(placeProject([root], "Reel", "30", "k1", fakeCreate(made)));
    expect(b).toEqual(a);
    expect(made).toHaveLength(1);
  });

  test("other refusals are the caller's; no root, or every name taken, is refused", async () => {
    const root = join(tmp, "Finisher");
    const reused = (dir: string) => Effect.fail(finError("IDEM_KEY_REUSED", "reused", { idemKey: dir }));
    const exit = await Effect.runPromiseExit(placeProject([root], "Reel", "30", "k", reused));
    expect(Exit.isFailure(exit) && JSON.stringify(exit.cause)).toMatch(/IDEM_KEY_REUSED/);
    const none = await Effect.runPromiseExit(placeProject([], "Reel", "30", undefined, fakeCreate([])));
    expect(Exit.isFailure(none) && JSON.stringify(none.cause)).toMatch(/PROJECT_DIR_UNWRITABLE/);
    writeFileSync(join(tmp, "a-file"), "");
    const file = await Effect.runPromiseExit(placeProject([join(tmp, "a-file")], "Reel", "30", undefined, fakeCreate([])));
    expect(Exit.isFailure(file) && JSON.stringify(file.cause)).toMatch(/PROJECT_DIR_UNWRITABLE/);
    for (let i = 1; i <= 99; i++) mkdirSync(join(root, i === 1 ? "Full" : `Full ${i}`), { recursive: true });
    const full = await Effect.runPromiseExit(placeProject([root], "Full", "30", undefined, fakeCreate([])));
    expect(Exit.isFailure(full) && JSON.stringify(full.cause)).toMatch(/PROJECT_EXISTS/);
  });

  test("a link at a candidate, dangling or not, is taken; the root is used as its real path", async () => {
    const made: string[] = [];
    const real = join(tmp, "real");
    mkdirSync(join(real, "elsewhere"), { recursive: true });
    symlinkSync(real, join(tmp, "link"), DIR_LINK);
    symlinkSync(join(real, "elsewhere"), join(real, "Reel"), DIR_LINK);
    symlinkSync(join(tmp, "missing"), join(real, "Reel 2"), DIR_LINK);
    await Effect.runPromise(placeProject([join(tmp, "link")], "Reel", "30", undefined, fakeCreate(made)));
    expect(made).toEqual([join(real, "Reel 3")]);
  });

  test("placements wait for each other: a concurrent retry finds the first create's project", async () => {
    const made: string[] = [];
    const root = join(tmp, "Finisher");
    // As the store does: the folder first, its project file a moment later.
    const slow = (dir: string, name: string, rate: string, key?: string) =>
      existsSync(join(dir, "finisher.project.json"))
        ? fakeCreate(made)(dir, name, rate, key)
        : Effect.flatMap(Effect.sync(() => mkdirSync(dir, { recursive: true })), () => Effect.flatMap(Effect.sleep(50), () => fakeCreate(made)(dir, name, rate, key)));
    const [a, b] = await Promise.all([
      Effect.runPromise(placeProject([root], "Reel", "30", "k", slow)),
      Effect.runPromise(placeProject([root], "Reel", "30", "k", slow)),
    ]);
    expect(b).toEqual(a);
    expect(made).toEqual([join(root, "Reel")]);
  });

  test("a retry finds the project it made even when an earlier name was freed since", async () => {
    const made: string[] = [];
    const root = join(tmp, "Finisher");
    mkdirSync(join(root, "Reel"), { recursive: true }); // someone's folder: skipped
    const a = await Effect.runPromise(placeProject([root], "Reel", "30", "k", fakeCreate(made)));
    rmSync(join(root, "Reel"), { recursive: true });
    const b = await Effect.runPromise(placeProject([root], "Reel", "30", "k", fakeCreate(made)));
    expect(b).toEqual(a);
    expect(made).toEqual([join(root, "Reel 2")]);
  });

  test("a caller gone mid-create holds the next placement until the create settles", async () => {
    const made: string[] = [];
    const root = join(tmp, "Finisher");
    const slow = (dir: string, name: string, rate: string, key?: string) =>
      existsSync(join(dir, "finisher.project.json"))
        ? fakeCreate(made)(dir, name, rate, key)
        : Effect.flatMap(Effect.sync(() => mkdirSync(dir, { recursive: true })), () => Effect.flatMap(Effect.sleep(80), () => fakeCreate(made)(dir, name, rate, key)));
    const first = Effect.runFork(placeProject([root], "Reel", "30", "k", slow));
    await new Promise((r) => setTimeout(r, 20));
    // Its client went away: the create goes on (as the native one would) and keeps its place.
    void Effect.runPromise(Fiber.interrupt(first));
    const retry = await Effect.runPromise(placeProject([root], "Reel", "30", "k", slow));
    expect(made).toEqual([join(root, "Reel")]);
    expect(retry.projectId).toBe(`p:${join(root, "Reel")}`);
  });

  test.skipIf(process.platform === "win32" || process.getuid?.() === 0)("a root the server cannot search is unwritable, not 99 collisions", async () => {
    const root = join(tmp, "Locked");
    mkdirSync(root);
    chmodSync(root, 0o600);
    try {
      const exit = await Effect.runPromiseExit(placeProject([root], "Reel", "30", undefined, fakeCreate([])));
      expect(Exit.isFailure(exit) && JSON.stringify(exit.cause)).toMatch(/PROJECT_DIR_UNWRITABLE/);
    } finally {
      chmodSync(root, 0o700);
    }
  });

  test.skipIf(process.platform === "win32" || process.getuid?.() === 0)("an unreadable later candidate does not block a retry or a free name", async () => {
    const made: string[] = [];
    const root = join(tmp, "Finisher");
    const a = await Effect.runPromise(placeProject([root], "Reel", "30", "k", fakeCreate(made)));
    mkdirSync(join(root, "Reel 99", "inner"), { recursive: true });
    chmodSync(join(root, "Reel 99"), 0o000);
    try {
      expect(await Effect.runPromise(placeProject([root], "Reel", "30", "k", fakeCreate(made)))).toEqual(a);
      await Effect.runPromise(placeProject([root], "Reel", "30", undefined, fakeCreate(made)));
      expect(made).toEqual([join(root, "Reel"), join(root, "Reel 2")]);
    } finally {
      chmodSync(join(root, "Reel 99"), 0o700);
    }
  });
});
