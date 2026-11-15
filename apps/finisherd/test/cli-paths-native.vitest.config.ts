// The CLI-home guard's native probes alone (`agent-cli-paths-native.test.ts`): no globalSetup, no
// fin-node build, so a run on a Windows PC or a Mac is cheap. From the repository root:
//   npx vitest run --config apps/finisherd/test/cli-paths-native.vitest.config.ts
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["apps/finisherd/test/agent-cli-paths-native.test.ts"],
    testTimeout: 60_000,
  },
});
