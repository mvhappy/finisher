// The contracts' own tests (`pnpm --filter @finisher/contracts test`) start no process and need no
// binary, so they run without the root config's global setups (fin-node's build, the fresh
// binaries). The root `pnpm test` runs them too, under the root config. `FIN_STRICT_ERRORS=1` is
// the tests' switch (strict payload and error checks), as the root config sets it.
import { defineConfig } from "vitest/config";

export default defineConfig({ test: { include: ["src/**/*.test.ts"], env: { FIN_SECRETS: "file", FIN_STRICT_ERRORS: "1" } } });
