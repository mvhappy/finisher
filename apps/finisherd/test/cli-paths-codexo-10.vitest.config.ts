import { defineConfig } from "vitest/config";
export default defineConfig({ test: { env: { FIN_SECRETS: "file" }, include: ["apps/finisherd/test/agent-cli-paths-codexo-10.test.ts"] } });
