// Codex's version syntax and order (#874, review of e1c555581): Semantic Versioning 2.0.0, as
// `codex --version` (`codex-cli <v>`) and `initialize`'s `userAgent` (`<originator>/<v> (…)`)
// print it: `x.y.z`, an optional `-prerelease` and an optional `+build`, no leading zeros in a
// number. The order is semver's: build metadata is ignored, a prerelease sorts before its
// release, so `0.168.0-alpha.1` is newer than a `0.167.0` pin (it runs, with the notice) and
// `0.167.0-alpha.1` older (refused).

const NUM = String.raw`(?:0|[1-9]\d*)`;
const PRE_ID = String.raw`(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)`;
const BUILD_ID = String.raw`[0-9A-Za-z-]+`;
/** One version, captured whole. */
export const SEMVER = String.raw`${NUM}\.${NUM}\.${NUM}(?:-${PRE_ID}(?:\.${PRE_ID})*)?(?:\+${BUILD_ID}(?:\.${BUILD_ID})*)?`;
const WHOLE = new RegExp(`^${SEMVER}$`);

/** Whether `v` is a version (module docs). */
export const isCodexVersion = (v: string): boolean => WHOLE.test(v);

interface Parts {
  readonly core: readonly [bigint, bigint, bigint];
  readonly pre: readonly string[];
}

function parts(v: string): Parts {
  const noBuild = v.split("+", 1)[0]!;
  const dash = noBuild.indexOf("-");
  const core = (dash < 0 ? noBuild : noBuild.slice(0, dash)).split(".").map((n) => BigInt(n));
  const pre = dash < 0 ? [] : noBuild.slice(dash + 1).split(".");
  return { core: [core[0] ?? 0n, core[1] ?? 0n, core[2] ?? 0n], pre };
}

const numeric = (id: string) => /^\d+$/.test(id);

/** Semver's order of `a` against `b`: negative when `a` is older, 0 when equal (build ignored). */
export function compareCodexVersions(a: string, b: string): number {
  const [pa, pb] = [parts(a), parts(b)];
  for (let n = 0; n < 3; n++) {
    if (pa.core[n]! !== pb.core[n]!) return pa.core[n]! < pb.core[n]! ? -1 : 1;
  }
  // A release is newer than any of its prereleases.
  if (pa.pre.length === 0 || pb.pre.length === 0) return pa.pre.length === pb.pre.length ? 0 : pa.pre.length === 0 ? 1 : -1;
  for (let n = 0; n < Math.min(pa.pre.length, pb.pre.length); n++) {
    const [x, y] = [pa.pre[n]!, pb.pre[n]!];
    if (x === y) continue;
    if (numeric(x) && numeric(y)) return BigInt(x) < BigInt(y) ? -1 : 1;
    // A numeric identifier sorts before an alphanumeric one; two alphanumerics in ASCII order.
    if (numeric(x) !== numeric(y)) return numeric(x) ? -1 : 1;
    return x < y ? -1 : 1;
  }
  return Math.sign(pa.pre.length - pb.pre.length);
}
