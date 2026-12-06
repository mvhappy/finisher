// The practice proofs' config (../practice.test.mjs): the client projects with their real settings,
// over the fixtures of this folder. Every fixture but the slow one fails for one setting.
import { defineConfig } from "vitest/config";
import { clientProjects, SLOW_TEST_MS } from "../../../client.vitest.config.ts";

export default defineConfig({ test: { slowTestThreshold: SLOW_TEST_MS, projects: clientProjects({ logic: ["*.fixture.ts"], dom: ["*.fixture.tsx"] }) } });
