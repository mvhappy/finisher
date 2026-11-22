// vitest globalSetup: builds the release napi binary with the `test-hooks` feature into
// packages/fin-node/test/native/ (and, through copy-workers.mjs, `fin-workers` and
// `fin-sandbox-exec` beside it); vitest.config.ts points FIN_NODE_BINARY_DIR there. The other
// cargo-built binaries the tests run (`fin`, `fin-eval`, the agent fakes) are brought up to date
// by apps/finisherd/test/support/fresh-bins.ts, which runs after this one.
import { execFileSync } from "node:child_process";

export default function setup(): void {
  execFileSync("pnpm", ["--filter", "@finisher/fin-node", "build:test"], {
    stdio: "inherit",
    shell: process.platform === "win32",
  });
}
