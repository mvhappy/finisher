// `FIN_TEST_HANG_SCALE` for the media workers a test-hooks build spawns (#1033). A test-hooks
// `fin-workers` multiplies its encoder and decoder sessions' hang deadlines (`ENCODER_HUNG`,
// `DECODER_HUNG`, so also the capability probe's clips) by it (#982, `crates/fin-workers/src/main.rs`),
// so a test's worker on a loaded host is not cut by the product's wall-clock watchdog: a proxy's
// encoder call has 4 s, and on a land check's 3-CPU scope one SVT-AV1 call took longer (#982's Linux
// capture). The Rust media tests pass it to the workers they start; `finisherd` clears a child's
// environment (`env.ts`), so the workers its own tests start ran at the product's deadline, and a
// `media.proxy` job failed `ENCODER_HUNG` beside other tests and passed alone. Only a test-hooks
// build of fin-node (`testHooks`) passes it, and only to the media family, whose workers run the
// sessions (the test family's `test.qos` reports the unscaled deadline its QoS gives); a release
// `finisherd` never does, and a release `fin-workers` never reads it. `vitest.config.ts` sets it.
import { testHooks } from "@finisher/fin-node";

/** The variable (`crates/fin-workers/src/main.rs` `test_hang_scale`). */
const HANG_SCALE_ENV = "FIN_TEST_HANG_SCALE";
/** The family it goes to (`MEDIA_FAMILY`, `kinds/media.look.ts`; not imported here, the runner stays free of the media kinds). */
export const HANG_SCALE_FAMILY = "media";

/**
 * What a process of `family` gets beside the family's own environment: `FIN_TEST_HANG_SCALE` from
 * `parent` in a test-hooks build, for the media family, when it is set; otherwise nothing.
 */
export function testHangScaleEnv(family: string, parent: NodeJS.ProcessEnv = process.env, testBuild: boolean = testHooks !== undefined): Record<string, string> {
  const value = parent[HANG_SCALE_ENV];
  return !testBuild || family !== HANG_SCALE_FAMILY || value === undefined ? {} : { [HANG_SCALE_ENV]: value };
}
