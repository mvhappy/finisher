// `openNoFollow` (#861): Windows has no `O_NOFOLLOW`, so there the name is looked at after the open
// and the handle is kept only when the name still holds the file the handle has. The win32 path
// is plain Node, so it runs on every host; a link or another file put at the name between the open
// and the look (the race the check exists for) is put there from inside `open`.
import { linkSync, mkdtempSync, realpathSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

const fsSpy = vi.hoisted(() => ({ afterOpen: undefined as undefined | (() => void) }));
vi.mock("node:fs/promises", async (importOriginal) => {
  const real = await importOriginal<typeof import("node:fs/promises")>();
  const open = (async (...a: Parameters<typeof real.open>) => {
    const fh = await real.open(...a);
    fsSpy.afterOpen?.();
    return fh;
  }) as typeof real.open;
  return { ...real, default: { ...real, open }, open };
});

import { openNoFollow } from "../src/media/no-follow.ts";

let dir: string;
beforeEach(() => {
  dir = realpathSync(mkdtempSync(join(tmpdir(), "fin-no-follow-")));
});
afterEach(() => {
  fsSpy.afterOpen = undefined;
  rmSync(dir, { recursive: true, force: true });
});

async function readVia(path: string, platform: NodeJS.Platform): Promise<string | undefined> {
  const fh = await openNoFollow(path, platform);
  if (fh === undefined) return undefined;
  try {
    return await fh.readFile("utf8");
  } finally {
    await fh.close();
  }
}

describe("openNoFollow, the Windows check", () => {
  test("a regular file at the name is opened (the handle's file is the name's)", async () => {
    const file = join(dir, "font.ttf");
    writeFileSync(file, "bytes");
    expect(await readVia(file, "win32")).toBe("bytes");
    // A hard link is that file, on every OS.
    linkSync(file, join(dir, "hard.ttf"));
    expect(await readVia(join(dir, "hard.ttf"), "win32")).toBe("bytes");
  });

  test("a name that is a link once the file is open is refused", async () => {
    const file = join(dir, "font.ttf");
    const target = join(dir, "target.ttf");
    writeFileSync(file, "bytes");
    writeFileSync(target, "elsewhere");
    fsSpy.afterOpen = () => {
      unlinkSync(file);
      symlinkSync(target, file);
    };
    expect(await openNoFollow(file, "win32")).toBeUndefined();
  });

  test("another file renamed over the name once the file is open is refused", async () => {
    const file = join(dir, "font.ttf");
    const other = join(dir, "other.ttf");
    writeFileSync(file, "bytes");
    writeFileSync(other, "other");
    fsSpy.afterOpen = () => renameSync(other, file);
    expect(await openNoFollow(file, "win32")).toBeUndefined();
  });

  test("a name gone once the file is open is refused", async () => {
    const file = join(dir, "font.ttf");
    writeFileSync(file, "bytes");
    fsSpy.afterOpen = () => unlinkSync(file);
    expect(await openNoFollow(file, "win32")).toBeUndefined();
  });

  test("elsewhere the open alone decides: the same swap is not looked at", async () => {
    if (process.platform === "win32") return;
    const file = join(dir, "font.ttf");
    writeFileSync(file, "bytes");
    fsSpy.afterOpen = () => unlinkSync(file);
    expect(await readVia(file, process.platform)).toBe("bytes");
  });
});
