// The contracts' own tests (`pnpm --filter @finisher/contracts test`) start no process and need no
// binary, so they run without the root config's global setups (fin-node's build, the fresh
// binaries). The root `pnpm test` runs them too, under the root config.
import { defineConfig } from "vitest/config";

export default defineConfig({ test: { include: ["src/**/*.test.ts"] } });
