import { defineConfig } from "vitest/config";
export default defineConfig({ test: { include: ["apps/finisherd/test/agent-cli-paths-codexo-15.test.ts"], testTimeout: 60_000 } });
