// The skew features stay out of shipped builds (arch D49, #317). fin-core's `test-skew-additive`
// and `test-skew-breaking` make a build one synthetic model step newer; only
// `scripts/build-skew-next.mjs` builds one. A manifest, script, source or workflow that names
// either feature anywhere else is SKEW_FEATURE_OUTSIDE. The places that may: `crates/fin-core/`,
// `crates/fin-node/Cargo.toml` (it forwards them), the build script and this gate (with their
// tests), and the skew specs (`packages/preview/harness/skew*.ts`, `harness/specs/skew*.ts`).
// Docs are none of those and are not read. In the two manifests a feature may only be defined
// (`test-skew-<class> = [...]`); any other line naming it (a `default`, fin-core's self
// dev-dependency, which every `cargo test -p fin-core` would build) is SKEW_FEATURE_ENABLED.
// fin-core itself refuses to compile with both features.
import { readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg, walk } from "./walk.mjs";

const FEATURE = /\btest-skew-(?:additive|breaking)\b/;
const DEFINITION = /^\s*test-skew-(?:additive|breaking)\s*=/;
const MANIFESTS = new Set(["crates/fin-core/Cargo.toml", "crates/fin-node/Cargo.toml"]);
const ALLOWED = [
  /^crates\/fin-core\//,
  /^scripts\/(?:build-skew-next|check-skew-features)(?:\.test)?\.mjs$/,
  /^packages\/preview\/harness\/(?:specs\/)?skew[^/]*\.ts$/,
];
// Manifests, scripts, sources and workflows; not docs.
const READ = /\.(?:toml|json|jsonc|js|mjs|cjs|ts|mts|cts|tsx|rs|sh|bash|ps1|yml|yaml)$/;
const READ_NAMES = new Set(["Makefile", "justfile", "Justfile"]);

export function findings(root) {
  const out = [];
  for (const file of walk(root)) {
    if (!READ.test(file) && !READ_NAMES.has(basename(file))) continue;
    let text;
    try {
      text = readFileSync(join(root, file), "utf8");
    } catch {
      continue;
    }
    if (!FEATURE.test(text)) continue;
    const manifest = MANIFESTS.has(file);
    const allowed = manifest || ALLOWED.some((re) => re.test(file));
    text.split("\n").forEach((line, i) => {
      if (!FEATURE.test(line)) return;
      if (manifest && !DEFINITION.test(line))
        out.push(`SKEW_FEATURE_ENABLED: ${file}:${i + 1} turns a skew feature on; it may only be defined there (scripts/build-skew-next.mjs builds it)`);
      else if (!allowed)
        out.push(`SKEW_FEATURE_OUTSIDE: ${file}:${i + 1} names a skew feature; only scripts/build-skew-next.mjs builds one (arch D49, #317)`);
    });
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(findings(rootArg()));
