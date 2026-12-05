// `readBytesOnce` without `O_NOFOLLOW` (Windows: Node's constant is undefined, so `open` follows a
// link; Windows CI run 47472138143 loaded a linked Metal archive). The flag is taken away here as
// Windows does, so the check runs on every host: a link at the name is refused before the open,
// and a link, another file or nothing put at the name between the open and the look after it (from
// inside `openSync`) is refused too, never read and never `absent`.
import { createHash } from "node:crypto";
import { linkSync, mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { tryFileLink } from "./support/link-or-skip.ts";

const fsSpy = vi.hoisted(() => ({ afterOpen: undefined as undefined | (() => void) }));
vi.mock("node:fs", async (importOriginal) => {
  const real = await importOriginal<typeof import("node:fs")>();
  const constants = { ...real.constants, O_NOFOLLOW: undefined } as unknown as typeof real.constants;
  const openSync = ((...a: Parameters<typeof real.openSync>) => {
    const fd = real.openSync(...a);
    fsSpy.afterOpen?.();
    return fd;
  }) as typeof real.openSync;
  return { ...real, constants, openSync, default: { ...real, constants, openSync } };
});

const { readBytesOnce } = await import("../src/agent/file-cache.ts");
const { SHADER_CACHE_DIR, ShaderCache } = await import("../src/media/shader-cache.ts");
const { METAL_ARCHIVE } = await import("../src/media/shader-cache-metal.ts");

let dir: string;
beforeEach(() => {
  dir = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-cache-link-")));
});
afterEach(() => {
  fsSpy.afterOpen = undefined;
  rmSync(dir, { recursive: true, force: true });
});

describe("readBytesOnce without O_NOFOLLOW", () => {
  test("a regular file or a hard link to it reads; over the cap or absent does not", () => {
    const file = join(dir, "trust.json");
    writeFileSync(file, "bytes");
    expect(readBytesOnce(file)).toEqual({ bytes: Buffer.from("bytes") });
    linkSync(file, join(dir, "hard.json"));
    expect(readBytesOnce(join(dir, "hard.json"))).toEqual({ bytes: Buffer.from("bytes") });
    expect(readBytesOnce(file, 4)).toEqual({ error: "larger than 4 bytes" });
    expect(readBytesOnce(join(dir, "absent.json"))).toEqual({ absent: true });
    expect(readBytesOnce(join(dir, "absent", "x.json"))).toEqual({ absent: true });
  });

  test("a directory is not a regular file", () => {
    mkdirSync(join(dir, "d"));
    expect(readBytesOnce(join(dir, "d"))).toEqual({ error: "not a regular file" });
  });

  test("a link to a regular file is refused, never opened", (ctx) => {
    const target = join(dir, "target.json");
    writeFileSync(target, "elsewhere");
    let opened = false;
    fsSpy.afterOpen = () => (opened = true);
    if (!tryFileLink(target, join(dir, "link.json"))) return ctx.skip();
    expect(readBytesOnce(join(dir, "link.json"))).toEqual({ error: "not a regular file" });
    expect(opened).toBe(false);
  });

  test("a name that is a link once the file is open is refused", (ctx) => {
    const file = join(dir, "trust.json");
    const target = join(dir, "target.json");
    writeFileSync(file, "bytes");
    writeFileSync(target, "elsewhere");
    let linked = true;
    fsSpy.afterOpen = () => {
      unlinkSync(file);
      linked = tryFileLink(target, file);
    };
    const read = readBytesOnce(file);
    if (!linked) return ctx.skip();
    expect(read).toEqual({ error: "not a regular file" });
  });

  test("another file renamed over the name once the file is open is refused", () => {
    const file = join(dir, "trust.json");
    const other = join(dir, "other.json");
    writeFileSync(file, "bytes");
    writeFileSync(other, "other");
    fsSpy.afterOpen = () => renameSync(other, file);
    expect(readBytesOnce(file)).toEqual({ error: "not a regular file" });
  });

  test("a name gone once the file is open is an error, not absent", () => {
    const file = join(dir, "trust.json");
    writeFileSync(file, "bytes");
    fsSpy.afterOpen = () => unlinkSync(file);
    const read = readBytesOnce(file);
    expect("error" in read).toBe(true);
  });
});

describe("the Metal archive without O_NOFOLLOW", () => {
  const ARCHIVE = Buffer.concat([Buffer.from([0xcb, 0xfe, 0xba, 0xbe]), Buffer.from("archive body")]);
  const GEN = "g-1-00112233";

  /** A published generation whose archive is `place`d (written, or linked from elsewhere). */
  function published(place: (file: string) => boolean): string | undefined {
    const sd = join(dir, "sd");
    const root = join(sd, SHADER_CACHE_DIR);
    mkdirSync(join(root, GEN), { recursive: true });
    const sha256 = createHash("sha256").update(ARCHIVE).digest("hex");
    writeFileSync(join(root, "current.json"), JSON.stringify({ version: 1, generation: GEN, dbs: [], metal: METAL_ARCHIVE, sha256 }));
    return place(join(root, GEN, METAL_ARCHIVE)) ? sd : undefined;
  }
  const load = (serverData: string) => new ShaderCache({ serverData, warm: true, platform: "darwin", osBuild: "26A434" }).current();

  test("a regular archive is loaded", () => {
    const sd = published((f) => (writeFileSync(f, ARCHIVE), true));
    expect(load(sd!)?.generation).toBe(GEN);
  });

  test("a linked archive is not loaded", (ctx) => {
    const elsewhere = join(dir, "elsewhere.metallib");
    writeFileSync(elsewhere, ARCHIVE);
    const sd = published((f) => tryFileLink(elsewhere, f));
    if (sd === undefined) return ctx.skip();
    expect(load(sd)).toBeUndefined();
  });
});
