import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";
export default defineConfig({ test: { include: ["apps/finisherd/test/agent-cli-paths-codexo-16.test.ts", "apps/finisherd/test/agent-session-roots.test.ts"], testTimeout: 60_000, env: { FIN_NODE_BINARY_DIR: fileURLToPath(new URL("../../../packages/fin-node/test/native/", import.meta.url)), FIN_SECRETS: "file" } } });
