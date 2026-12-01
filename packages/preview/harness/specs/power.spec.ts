// #810 (spec 6 §30.7): the power check, without the glass capture (whose own audio capture holds
// the output). The real player plays the flash/beep timeline for 2 s in a visible Chromium
// window and pauses; then `pmset -g assertions` is read once a second for `FIN_POWER_SECONDS`
// (default 70), with the mixer's context state and the page's visibility beside each read. The
// player keeps its context running silent for `SUSPEND_AFTER_MS` (25 s) after a pause, then
// suspends it, so the audio output's assertion should go then; in the second test the page is
// hidden 5 s after the pause, so it should go at once. The hide is emulated in the page
// (`visibilityState` reads `hidden` and `visibilitychange` fires, so the player's own handler
// runs): under Playwright the page reported `visible` through every real hide tried on macOS
// (2026-11-30: the window minimised, a second tab in the same window in front, a popup, with
// `--disable-backgrounding-occluded-windows` dropped and focus emulation off), so the browser's
// own hidden signal is not what this checks. The hidden test fails unless the page saw
// `hidden` and the context was suspended within 2 s of it. Each test writes
// `timeline.ndjson` and `summary.json` to a folder of its own and prints a one-line summary.
// Record-only: it fails only when the page side did not run. Skipped unless `FIN_POWER=1` on
// macOS; `pnpm --filter @finisher/preview glass -- --power-check` runs it.
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { checkoutTarget } from "../../../../scripts/fetch-electron-ffmpeg.mjs";
import type {} from "../harness.ts";
import { flashBeepProject } from "../budgets.ts";
import { runFolder } from "../glass-run.ts";
import { audioAssertions, parseAssertions, type PowerSample, powerSummary } from "../power.ts";
import { expect, test } from "../fixtures.ts";

const POWER = process.env.FIN_POWER === "1";
const SECONDS = Number(process.env.FIN_POWER_SECONDS ?? "70");
/** When the page is hidden, s after the pause. */
const HIDE_AT_S = 5;

test.use({ visible: true });

test.describe("power after a pause", () => {
  test.skip(!POWER || process.platform !== "darwin", "the power check runs on a macOS host with FIN_POWER=1 (av-capture/README.md)");

  for (const hide of [false, true]) {
    test(hide ? "audio_out_released_when_the_page_is_hidden" : "audio_out_released_after_the_grace_period", async ({ opened, harness }, info) => {
      test.skip(info.project.name !== "chromium", "the power check runs in Chromium");
      test.setTimeout(SECONDS * 1000 + 240_000);
      const out = runFolder({ parent: process.env.FIN_GLASS_OUT, target: checkoutTarget(), shell: `${info.project.name}-power${hide ? "-hidden" : ""}`, at: new Date() });
      mkdirSync(out, { recursive: true });
      const p = await flashBeepProject(harness, { fps: "30" });
      const page = opened.page;
      await page.exposeFunction("__finTicket", () => harness.ticket());
      await page.evaluate((o) => window.__harness.budgets.mount(o), { ws: `${harness.origin.replace(/^http/, "ws")}/rpc`, projectId: p.projectId, timeline: p.timeline, width: 640, height: 360 });
      await page.bringToFront();
      const before = audioAssertions(parseAssertions(spawnSync("pmset", ["-g", "assertions"], { encoding: "utf8" }).stdout));
      const played = await page.evaluate(() => window.__harness.budgets.play(2));
      const pausedAt = Date.now();
      const samples: Array<PowerSample & { context: string; visibility: string }> = [];
      let hidden = false;
      try {
        for (let k = 0; k <= SECONDS; k++) {
          const wait = pausedAt + k * 1000 - Date.now();
          if (wait > 0) await new Promise((r) => setTimeout(r, wait));
          if (hide && !hidden && k >= HIDE_AT_S) {
            await page.evaluate(() => {
              Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "hidden" });
              Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
              document.dispatchEvent(new Event("visibilitychange"));
            });
            hidden = true;
          }
          const tS = (Date.now() - pausedAt) / 1000;
          const audio = audioAssertions(parseAssertions(spawnSync("pmset", ["-g", "assertions"], { encoding: "utf8" }).stdout));
          const st = await page.evaluate(() => window.__harness.budgets.audioState());
          samples.push({ tS: Math.round(tS * 10) / 10, audio, context: st.context, visibility: st.visibility });
        }
      } finally {
        if (hidden)
          await page
            .evaluate(() => {
              delete (document as { visibilityState?: unknown }).visibilityState;
              delete (document as { hidden?: unknown }).hidden;
              document.dispatchEvent(new Event("visibilitychange"));
            })
            .catch(() => undefined);
        await page.evaluate(() => window.__harness.budgets.close()).catch(() => undefined);
      }
      const summary = powerSummary(samples);
      const suspendedAt = samples.find((s) => s.context === "suspended")?.tS ?? null;
      const hiddenAt = samples.find((s) => s.visibility === "hidden")?.tS ?? null;
      const line = `power${hide ? " (hidden at +5 s, emulated in the page)" : ""}: ${summary.line}; context suspended at ${suspendedAt ?? "—"} s${hide ? `, page hidden at ${hiddenAt ?? "—"} s` : ""}`;
      writeFileSync(join(out, "timeline.ndjson"), samples.map((s) => JSON.stringify(s)).join("\n") + "\n");
      writeFileSync(join(out, "summary.json"), JSON.stringify({ ...summary, line, assertionsLine: summary.line, suspendedAt, hiddenAt, hide, beforePlay: before, played: played.played, userAgent: await page.evaluate(() => navigator.userAgent) }, null, 2));
      console.log(`${line}\npower: raw data in ${out}`);
      expect(played.played, "the player played").toBeGreaterThan(1);
      expect(samples.length).toBe(SECONDS + 1);
      // The hide path ran only if the page saw itself hidden and the player suspended at once.
      if (hide) {
        expect(hiddenAt, "the page never reported visibilityState hidden: the hide path was not exercised").not.toBeNull();
        expect(suspendedAt, "the context was not suspended on the hide").not.toBeNull();
        expect(suspendedAt!, "the context suspended on the hide, not at the grace period's end").toBeLessThanOrEqual(hiddenAt! + 2);
      }
    });
  }
});
