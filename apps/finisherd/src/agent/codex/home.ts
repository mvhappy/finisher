// Where a Codex instance's `CODEX_HOME` is (plan 7E Task 10): the one place that decides it, so
// the adapter, its launch and the instance check's `codexHome` comparison agree.
//
// TODO(7E sign-in decision): as built in 7E-1 it is the session's own `provider/` directory (the
// session sandbox's `CODEX_HOME`, whose `auth.json` links the sign-in store). The owner decided on
// 2026-11-14 that Codex runs on the user's own signed-in default home (`~/.codex`, or the
// `CODEX_HOME` of finisherd's environment) instead; the rework that removes the 7E-1 isolation
// code points this function there. Nothing else may compute the path.
import { finError } from "../../errors.ts";

/** The `CODEX_HOME` an instance started with `env` (its session environment) runs on. */
export function codexHomeFor(env: Readonly<Record<string, string>>): string {
  const home = env.CODEX_HOME;
  if (home === undefined || home === "") throw finError("SANDBOX_ENV", "the Codex session environment has no CODEX_HOME", { harness: "codex", name: "CODEX_HOME" });
  return home;
}
