import { expect, test } from "vitest";
import catalogue from "../errors.json" with { type: "json" };
import { exitCodeOf } from "./error-catalogue.ts";
import { JOB_ERROR_CODES } from "./jobs.ts";

test("job_error_codes_match_fin_exit_classes", () => {
  for (const [code, exit] of Object.entries(JOB_ERROR_CODES)) expect(exitCodeOf(code), code).toBe(exit);
});

test("fin_job_codes_are_all_in_job_error_codes", () => {
  // The other direction: every job code of the error catalogue is in the contracts' list: the
  // jobs feature's rows, the job host's and workers' by name, a job that ended without
  // succeeding (a plugin job's too) and the watch limits jobs.watch shares with the server.
  const named = ["PLUGIN_CRASHED", "PLUGIN_TIMEOUT", "PLUGIN_PROTOCOL", "PLUGIN_OUTPUT_INVALID", "PLUGIN_COMMAND_FAILED", "WAIT_TIMEOUT", "WATCH_LAGGING", "TOO_MANY_WATCHES"];
  const jobs = new Set([...catalogue.codes.filter((c) => c.feature === "jobs" || /^(JOB|JOBHOST|WORKER)_/.test(c.code)).map((c) => c.code), ...named]);
  expect(jobs.size).toBeGreaterThan(15);
  for (const code of jobs) expect(Object.keys(JOB_ERROR_CODES), code).toContain(code);
});
