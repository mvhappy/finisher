// The CLI-home guard's tests that need no fin-node (the native probes, the property test, the
// stubbed Windows/macOS branches, the identity inventory on this host's file system): no
// globalSetup, no fin-node build, so a run on a Windows PC or a Mac is cheap. The root `vitest.config.ts` will not do there: its globalSetup builds fin-node
// through cargo. Run on Linux, Windows (b3c9ddd5) and macOS (85a9a084). From the repository root:
//   npx vitest run --reporter=verbose --config apps/finisherd/test/cli-paths-native.vitest.config.ts
// (`--reporter=verbose` shows the notes of the cases a host skips: links it cannot make, short names.)
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    // Test servers keep their secrets in files, never in the OS keychain (6F Task 25).
    env: { FIN_SECRETS: "file" },
    // The guard's tests that need no fin-node: the native probes, the property test (on the host
    // OS), the stubbed Windows/macOS branches (review 7D-4) and the inventory (real files, this host).
    include: ["apps/finisherd/test/agent-cli-identity.test.ts", "apps/finisherd/test/agent-cli-identity-property.test.ts", "apps/finisherd/test/agent-cli-paths-native.test.ts", "apps/finisherd/test/agent-cli-paths.test.ts", "apps/finisherd/test/agent-cli-paths-platforms.test.ts", "apps/finisherd/test/agent-cli-inventory.test.ts"],
    testTimeout: 60_000,
  },
});
