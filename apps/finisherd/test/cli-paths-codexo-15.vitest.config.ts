import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";
// The test-hooks fin-node build, relative to the repository (as the root config names it).
export default defineConfig({ test: { include: ["apps/finisherd/test/agent-cli-paths-codexo-15.test.ts"], testTimeout: 60_000, env: { FIN_NODE_BINARY_DIR: fileURLToPath(new URL("../../../packages/fin-node/test/native/", import.meta.url)), FIN_SECRETS: "file" } } });
