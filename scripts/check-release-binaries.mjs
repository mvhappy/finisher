// The shipped-binary layer of the royalty-free rule (6B-2 plan Global Constraints, OD1/OD10):
// run by the CI job on the release artifacts (`--artifact <path>`, repeatable). Fails when
// - an artifact is missing (or none is named): a gate that finds nothing to check passes nothing;
// - a symbol whose demangled (or mangled) name mentions `cros_codecs::codec::h264` / `h265`
//   appears anywhere: `nm -C` on Linux and macOS, `llvm-pdbutil dump -publics` over the Windows
//   PDB. With the trimmed `third_party/cros-codecs` this cannot fire unless the copy regresses;
//   the owner keeps it (OD10);
// - on Linux, the ELF has a `DT_NEEDED` for `libva*`, `libgbm*` or `libdrm*` (libva is never
//   linked; Linux hardware decode is issue #18);
// - the symbol listing has no symbol containing `fin_` or `main` (empty or stripped: a gate that
//   sees nothing passes nothing).
// Each breach is RELEASE_BINARY. Tools: `--nm`, `--readelf`, `--pdbutil` name the programs.
import { existsSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { report } from "./walk.mjs";

// Demangled (`::`), legacy-mangled path (`11cros_codecs5codec4h264`), and its `..` form inside
// generic arguments (`$LT$cros_codecs..codec..h264`).
const H26X = /cros_codecs(?:::|\.\.|\d+)codec(?:::|\.\.|\d+)(h264|h265)/;
const FORBIDDEN_NEEDED = /^lib(?:va|gbm|drm)(?:[-.]|$)/;

/** `readelf -d` output → the `DT_NEEDED` library names. */
export function parseNeeded(readelf) {
  return [...readelf.matchAll(/\(NEEDED\)\s+Shared library: \[([^\]]+)\]/g)].map((m) => m[1]);
}

export function checkNeeded(path, needed) {
  return needed.filter((n) => FORBIDDEN_NEEDED.test(n)).map((n) => `RELEASE_BINARY: ${path} needs ${n} (libva is never linked: Linux hardware decode is issue #18)`);
}

// A listing with no symbol containing one of these is empty, stripped or not the binary's: it
// cannot prove the absence of an H.264 symbol. Every Rust binary Finisher ships has one: the
// executables define `main` (rustc emits the C entry point), and every crate's own code is
// named after it (`fin_workers::…`, `fin_node::…`, `fin_sandbox::…`: demangled, or mangled as
// `_ZN8fin_node…`), which `nm` lists as local symbols too. A release profile with
// `strip = "symbols"` fails here on purpose: there would be nothing to check.
const ANCHOR = /fin_|main/;

/** One breach per codec kind: the first symbol line naming it and how many do; one more for a listing with no anchor symbol. */
export function checkSymbols(path, listing, tool) {
  const hits = new Map();
  let anchored = false;
  for (const line of listing.split("\n")) {
    anchored ||= ANCHOR.test(line);
    const m = line.match(H26X);
    if (!m) continue;
    const h = hits.get(m[1]) ?? { first: line.trim().slice(0, 200), count: 0 };
    h.count += 1;
    hits.set(m[1], h);
  }
  const out = [...hits].map(([kind, h]) => `RELEASE_BINARY: ${path} holds a ${kind} symbol (${tool}): ${h.first}${h.count > 1 ? ` (+${h.count - 1} more)` : ""}`);
  if (!anchored) out.push(`RELEASE_BINARY: ${path} symbol listing (${tool}) has no \`fin_\` or \`main\` symbol: stripped or empty, nothing to check`);
  return out;
}

/** The PDB beside a Windows artifact: rustc names it after the crate, with `_` for `-`. */
export function pdbPath(path) {
  const m = path.match(/^(.*?)([^/\\]+)\.(?:exe|dll)$/i);
  return m ? `${m[1]}${m[2].replaceAll("-", "_")}.pdb` : `${path}.pdb`;
}

const run = (cmd, args) => spawnSync(cmd, args, { encoding: "utf8", maxBuffer: 1 << 30 });

function checkArtifact(path, { platform, nm, readelf, pdbutil }) {
  if (!existsSync(path)) return [`RELEASE_BINARY: ${path} is missing (the release job builds it before this check)`];
  if (platform === "win32") {
    const pdb = pdbPath(path);
    if (!existsSync(pdb)) return [`RELEASE_BINARY: ${pdb} is missing (the PDB of ${path}; build with debuginfo = "line-tables-only" or better)`];
    const r = run(pdbutil, ["dump", "-publics", pdb]);
    if (r.error || r.status !== 0) return [`RELEASE_BINARY: ${pdbutil} dump -publics ${pdb} failed: ${r.error?.message ?? r.stderr.trim()}`];
    return checkSymbols(path, r.stdout, "llvm-pdbutil");
  }
  let r = run(nm, ["-C", path]);
  if (r.status !== 0) r = run(nm, [path]); // an `nm` without demangling: the mangled names still match
  if (r.error || r.status !== 0) return [`RELEASE_BINARY: ${nm} ${path} failed: ${r.error?.message ?? r.stderr.trim()}`];
  const out = checkSymbols(path, r.stdout, "nm");
  if (platform === "linux") {
    const e = run(readelf, ["-d", path]);
    if (e.error || e.status !== 0) out.push(`RELEASE_BINARY: ${readelf} -d ${path} failed: ${e.error?.message ?? e.stderr.trim()}`);
    else out.push(...checkNeeded(path, parseNeeded(e.stdout)));
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const all = (flag) => args.flatMap((a, i) => (a === flag ? [args[i + 1]] : []));
  const one = (flag, dflt) => all(flag)[0] ?? dflt;
  const artifacts = all("--artifact");
  const opts = { platform: one("--platform", process.platform), nm: one("--nm", "nm"), readelf: one("--readelf", "readelf"), pdbutil: one("--pdbutil", "llvm-pdbutil") };
  report(artifacts.length ? artifacts.flatMap((a) => checkArtifact(a, opts)) : ["RELEASE_BINARY: no --artifact given (name the shipped binaries to check)"]);
}
