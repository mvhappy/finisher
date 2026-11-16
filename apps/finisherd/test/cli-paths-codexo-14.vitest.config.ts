import { defineConfig } from "vitest/config";
export default defineConfig({ test: { include: ["apps/finisherd/test/agent-cli-paths-codexo-14.test.ts"], testTimeout: 60000, env: { FIN_NODE_BINARY_DIR: "/home/olhapi/wt-sp7e2-t7d/packages/fin-node", FIN_SECRETS: "file" } } });
