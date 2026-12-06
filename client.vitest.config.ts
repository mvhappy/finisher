// The client and desktop tests (`pnpm test:client`, docs/engineering/testing-client.md): two
// projects that start no server and build nothing native, so a run is seconds. vitest.config.ts
// runs them beside the node project; this file alone is `pnpm test:client`'s config.
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

/** The packages whose tests these projects run. The node project collects none of their files. */
export const CLIENT_ROOTS = ["packages/ui", "packages/i18n", "packages/client-core", "apps/client", "apps/desktop"];

/** A test slower than this is named in the run's output (a report, not a failure). Root-only in vitest. */
export const SLOW_TEST_MS = 300;

const DOM_SETUP = fileURLToPath(new URL("scripts/client-test/dom-setup.ts", import.meta.url));

const under = (roots: readonly string[], ext: string) => roots.flatMap((r) => [`${r}/src/**/*.test.${ext}`, `${r}/test/**/*.test.${ext}`]);

/** The test practice as settings: what a client test may not do fails it here, not in review. */
const practice = {
  // A test asserts something: one that checks nothing fails.
  expect: { requireAssertions: true },
  // `.only` fails the test that carries it on every machine, not only in CI (vitest's default).
  allowOnly: false,
  // What a test replaces is put back before the next one: doubles, globals, environment values.
  restoreMocks: true,
  unstubGlobals: true,
  unstubEnvs: true,
  // Servers under test keep their secrets in files (scripts/check-test-secrets.mjs), here too.
  env: { FIN_SECRETS: "file" },
};

/**
 * The two client projects. `logic`: the globs of the tests with no page (`.test.ts`); `dom`: of the
 * component tests (`.test.tsx`), which get a page and fail on a console warning or error.
 */
export function clientProjects({ logic = under(CLIENT_ROOTS, "ts"), dom = under(CLIENT_ROOTS, "tsx") }: { logic?: string[]; dom?: string[] } = {}) {
  return [
    { test: { ...practice, name: "client", environment: "node", include: logic } },
    { test: { ...practice, name: "client-dom", environment: "happy-dom", include: dom, setupFiles: [DOM_SETUP] } },
  ];
}

export default defineConfig({ test: { slowTestThreshold: SLOW_TEST_MS, projects: clientProjects() } });
