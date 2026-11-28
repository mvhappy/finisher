import { defineConfig } from "vitest/config";
export default defineConfig({ test: { env: { FIN_SECRETS: "file" }, include: ["apps/finisherd/test/agent-cli-paths-codexo-7.test.ts"] } });
