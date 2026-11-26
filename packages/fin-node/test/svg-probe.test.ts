// 6D Decision 13 (Task 14 review B1, owner decision 2026-11-15): fin-node parses no SVG. Its
// `probe` only sniffs that the bytes start with `<` (after white space and a byte-order mark),
// refuses a file over 256 MiB, takes the fingerprint and stages the exact bytes; the pre-pass
// (roxmltree, simplecss, the reference graph, text) runs only inside `media.svgCheck`'s worker.
// These are the review's worst inputs (`t14r4/gen/gen.py`): each cost the in-process pre-pass
// seconds and gigabytes; a sniff costs neither.
import { closeSync, ftruncateSync, mkdtempSync, openSync, readFileSync, rmSync, symlinkSync, writeFileSync, writeSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { blake3Hex, type FinNodeError, probe, stagedBlake3 } from "../index.js";

const H = '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">';
const times = (s: string, n: number) => s.repeat(n);

/** The review's measured blow-ups, smallest variant that cost the old pre-pass ≥ 1 s or ≥ 1 GB. */
const WORST: Record<string, () => string> = {
  // simplecss cloned 5,000 declarations into each of 20,000 rules: 4 GB.
  css_list_decls_20000x5000: () => `${H}<style>${Array(20_000).fill("g").join(",")}{${times("fill:red;", 5000)}}</style></svg>`,
  // 20,000 elements sharing an id, 20,000 `<use>`s of it: 400M edges, aborted at 2.8 GB.
  dupid_use_20000: () => `${H}<defs>${times('<g id="a"/>', 20_000)}</defs>${times('<use href="#a"/>', 20_000)}</svg>`,
  // one rule with 10,000 `url(#a)` on 10,000 elements: 2.8 GB, 7 s.
  rule_urls_10000x10000: () => `${H}<style>g{fill:${times("url(#a)", 10_000)}}</style><rect id="a"/>${times("<g/>", 10_000)}</svg>`,
  // simplecss's error positions: 100,000 declarations, 31 s.
  css_decls_100000: () => `${H}<style>g{${times("fill:red;", 100_000)}}</style><g/></svg>`,
  // roxmltree's namespace scopes: 20,000 declarations copied into 100 children, 50 s.
  many_ns_20000x100: () =>
    `<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" ${Array.from({ length: 20_000 }, (_, i) => `xmlns:p${i}="u${i}"`).join(" ")}>${times('<g xmlns:q="v"/>', 100)}</svg>`,
  // roxmltree's duplicate-attribute check: 100,000 attributes on one element, 15 s.
  many_attrs_100000: () => `${H}<g ${Array.from({ length: 100_000 }, (_, i) => `a${i}=""`).join(" ")}/></svg>`,
};

let dir: string;
beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "fin-node-svg-"));
});
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const maxRssMiB = () => process.resourceUsage().maxRSS / 1024;

describe("an SVG probe is a sniff", () => {
  test.each(Object.keys(WORST))("%s: fast, small, staged byte for byte", async (name) => {
    const path = join(dir, `${name}.svg`);
    const bytes = Buffer.from((WORST[name] as () => string)(), "utf8");
    writeFileSync(path, bytes);
    const stage = join(dir, `${name}.staged`);
    const before = maxRssMiB();
    const started = performance.now();
    const p = JSON.parse(await probe(path, stage)) as { kind: string; image?: unknown; size: number; fingerprint: string };
    const ms = performance.now() - started;
    const grew = maxRssMiB() - before;
    expect(p.kind).toBe("svg");
    // The size comes from the check, never from fin-node.
    expect(p.image).toBeUndefined();
    expect(p.size).toBe(bytes.length);
    expect(p.fingerprint).toMatch(/^fp2:/);
    expect(readFileSync(stage).equals(bytes)).toBe(true);
    // The old pre-pass took 1.3–50 s and up to 4 GB here; a sniff and a copy take milliseconds.
    // Wall-clock, so load-sensitive (the repository pattern, #281: 641 ms at load 9): 500 ms only
    // with `FIN_STRICT_TIMING=1` (a quiet machine), else 5 s, still far below the old pre-pass.
    expect(ms).toBeLessThan(process.env.FIN_STRICT_TIMING === "1" ? 500 : 5_000);
    expect(grew).toBeLessThan(48);
  });

  test("white space and a byte-order mark before the first `<`; without a stage nothing is written", async () => {
    const path = join(dir, "bom.svg");
    writeFileSync(path, `\u{feff} \r\n\t${H}</svg>`);
    expect(JSON.parse(await probe(path)).kind).toBe("svg");
    // Not XML at all: a `.cube` LUT or nothing.
    const text = join(dir, "x.txt");
    writeFileSync(text, "hello <svg/>");
    const e = (await probe(text).catch((x: unknown) => x)) as FinNodeError;
    expect(e.code).toBe("UNSUPPORTED_CONTAINER");
  });

  test("an SVG over 256 MiB is refused before it is read", async () => {
    const path = join(dir, "huge.svg");
    const fd = openSync(path, "w");
    writeSync(fd, H);
    ftruncateSync(fd, 256 * 1024 * 1024 + 1);
    closeSync(fd);
    const before = maxRssMiB();
    const e = (await probe(path, join(dir, "huge.staged")).catch((x: unknown) => x)) as FinNodeError;
    expect(e.code).toBe("UNSUPPORTED_CONTAINER");
    expect(String(e.details.reason)).toContain("too large");
    expect(maxRssMiB() - before).toBeLessThan(48);
  });
});

// 6D Decision 29 (owner, 2026-11-17): the checks' verdicts are keyed by the staged copy's BLAKE3.
describe("stagedBlake3", () => {
  test("is the whole file's BLAKE3, streamed; a missing file or a link is IO_ERROR", async () => {
    const path = join(dir, "staged.svg");
    // Past the probe's whole-file limit (192 KiB) and past one 1 MiB read.
    const bytes = Buffer.alloc((3 << 20) + 17);
    for (let i = 0; i < bytes.length; i++) bytes[i] = i % 251;
    writeFileSync(path, bytes);
    expect(await stagedBlake3(path)).toBe(blake3Hex(bytes));
    expect(((await stagedBlake3(join(dir, "missing")).catch((e: unknown) => e)) as FinNodeError).code).toBe("IO_ERROR");
    if (process.platform !== "win32") {
      symlinkSync(path, join(dir, "link.svg"));
      expect(((await stagedBlake3(join(dir, "link.svg")).catch((e: unknown) => e)) as FinNodeError).code).toBe("IO_ERROR");
    }
  });
});
