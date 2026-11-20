// Twin files for the checks' verdict keys (owner decision 2026-11-17: `media.svgCheck` and
// `media.templateCheck` verdicts are keyed by the BLAKE3 of the whole file, not the probe's
// fingerprint). The fingerprint (`fin_probe::fingerprint_reader`) hashes the size, the mtime and,
// from 192 KiB on, only the first, middle and last 64 KiB: two files of one size and mtime whose
// bytes differ only between 64 KiB and the middle window share it. Each pair here does, and only
// the second file of a pair carries what a check refuses.
import { utimesSync, writeFileSync } from "node:fs";
import { crc32 } from "node:zlib";
import { lottieTemplate, zipStored } from "./dotlottie.ts";

/** The probe's sample window: the fingerprint reads 64 KiB at its head, middle and tail. */
const SAMPLE = 64 * 1024;
/** The mtime both files of a pair get (whole seconds: the same nanoseconds on every platform). */
const MTIME = 1_700_000_000;

/** Writes `a` and `b` at the paths with one mtime, after checking they differ only where the fingerprint does not read. */
function writeTwins(paths: readonly [string, string], a: Buffer, b: Buffer): void {
  if (a.length !== b.length || a.length < 3 * SAMPLE) throw new Error("twins must be one size, past the whole-file limit");
  const middle = Math.floor(a.length / 2) - SAMPLE / 2;
  for (let i = 0; i < a.length; i++) {
    if (a[i] !== b[i] && (i < SAMPLE || i >= middle)) throw new Error(`twins differ at ${i}, which the fingerprint reads`);
  }
  if (a.equals(b)) throw new Error("twins must differ");
  paths.forEach((path, i) => {
    writeFileSync(path, i === 0 ? a : b);
    utimesSync(path, MTIME, MTIME);
  });
}

/** `count` bytes of 'a' at `at` in `buf`, some turned to 'c', so that the CRC-32 of `buf` is `target` (CRC-32 is affine over GF(2)). */
function forgeCrc(buf: Buffer, at: number, count: number, target: number): void {
  const base = crc32(buf);
  const pivots: Array<{ v: number; m: bigint } | undefined> = new Array(32);
  for (let i = 0; i < count; i++) {
    buf[at + i] = (buf[at + i] as number) ^ 0x02;
    let v = (crc32(buf) ^ base) >>> 0;
    buf[at + i] = (buf[at + i] as number) ^ 0x02;
    let m = 1n << BigInt(i);
    for (let bit = 31; bit >= 0 && v !== 0; bit--) {
      if (((v >>> bit) & 1) === 0) continue;
      const p = pivots[bit];
      if (p === undefined) {
        pivots[bit] = { v, m };
        break;
      }
      v = (v ^ p.v) >>> 0;
      m ^= p.m;
    }
  }
  let want = (base ^ target) >>> 0;
  let flip = 0n;
  for (let bit = 31; bit >= 0; bit--) {
    if (((want >>> bit) & 1) === 0) continue;
    const p = pivots[bit];
    if (p === undefined) throw new Error("no CRC-32 fix in these bytes");
    want = (want ^ p.v) >>> 0;
    flip ^= p.m;
  }
  for (let i = 0; i < count; i++) if (((flip >> BigInt(i)) & 1n) === 1n) buf[at + i] = (buf[at + i] as number) ^ 0x02;
}

/**
 * Two dotLottie templates (about 320 KiB) with one fingerprint: the first passes the check, the
 * second carries the test-hooks marker `fin-test:templateCheck:<action>` (`crash` by default)
 * 96 KiB in, where the fingerprint does not read. Both are stored zips whose CRC-32 (in the head's
 * local header and the tail's central directory) is the same: the second's is forged by a run of
 * 'a'/'c' after the marker.
 */
export function templateTwins(paths: readonly [string, string], action = "crash"): void {
  const pass = "pass".padEnd(action.length, "0");
  const animation = (marked: string) =>
    Buffer.from(JSON.stringify(lottieTemplate("ok", { pad: "p".repeat(96 * 1024), mark: `fin-test:templateCheck:${marked}`, fix: "a".repeat(64), tail: "t".repeat(200 * 1024) })));
  const a = animation(pass);
  const b = animation(action);
  const fix = b.indexOf(`"fix":"`) + `"fix":"`.length;
  forgeCrc(b, fix, 64, crc32(a));
  const zip = (anim: Buffer) => {
    const manifest = { version: "1.0", generator: "finisherd tests", animations: [{ id: "main" }] };
    return zipStored([["manifest.json", JSON.stringify(manifest)], ["animations/main.json", anim.toString("latin1")]]);
  };
  writeTwins(paths, zip(a), zip(b));
}

/**
 * Two SVGs (about 320 KiB) with one fingerprint: the first is a plain square, the second has a
 * `<script>` (`SVG_UNSAFE`) 96 KiB in, where the fingerprint does not read.
 */
export function svgTwins(paths: readonly [string, string]): void {
  const script = "<script>x</script>";
  const svg = (middle: string) =>
    Buffer.from(
      `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32"><rect width="4" height="4" fill="#0f0"/><!--${"p".repeat(96 * 1024)}-->` +
        `${middle}<!--${"t".repeat(224 * 1024)}--></svg>`,
    );
  writeTwins(paths, svg("<g/>".padEnd(script.length, " ")), svg(script));
}
