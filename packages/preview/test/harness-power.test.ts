// #810: the capture-free power check (`harness/power.ts`, `specs/power.spec.ts`): `pmset -g
// assertions` parsed into each process's assertions, the audio-output ones picked out, and a
// timeline after the pause summed up as when the audio output's hold was let go.
import { describe, expect, it } from "vitest";
import { audioAssertions, parseAssertions, powerSummary } from "../harness/power.ts";

const PMSET = `Assertion status system-wide:
   BackgroundTask                 0
   PreventUserIdleSystemSleep     1
   PreventUserIdleDisplaySleep    0
Listed by owning process:
   pid 415(coreaudiod): [0x00001a2b0001943d] 00:00:21 PreventUserIdleSleep named: "com.apple.audio.BuiltInSpeakerDevice.context.preventuseridlesleep"
	Created for PID: 10342.
   pid 105(WindowServer): [0x00001a2b00019001] 00:10:00 UserIsActive named: "com.apple.iohideventsystem.queue.tickle serviceID:100000a1b name:AppleMultitouchDevice"
   pid 10342(Google Chrome for Testing): [0x00001a2b0001944e] 00:00:20 PreventUserIdleSystemSleep named: "Playing audio"
Kernel Assertions: 0x4=USB
   id=500  level=255 0x4=USB mod=11/30/26, 4:43 AM description=com.apple.usb.externaldevice.14100000 owner=AppleUSB20XHCIPort
Idle sleep preventers: IODisplayWrapper
`;

describe("pmset assertions", () => {
  it("each_process_assertion_is_read_with_its_type_name_and_creator", () => {
    const a = parseAssertions(PMSET);
    expect(a).toEqual([
      { pid: 415, process: "coreaudiod", type: "PreventUserIdleSleep", name: "com.apple.audio.BuiltInSpeakerDevice.context.preventuseridlesleep", createdFor: 10342 },
      { pid: 105, process: "WindowServer", type: "UserIsActive", name: "com.apple.iohideventsystem.queue.tickle serviceID:100000a1b name:AppleMultitouchDevice" },
      { pid: 10342, process: "Google Chrome for Testing", type: "PreventUserIdleSystemSleep", name: "Playing audio" },
    ]);
    expect(parseAssertions("")).toEqual([]);
  });

  it("the_audio_output_assertions_are_coreaudiods_and_any_named_for_audio", () => {
    expect(audioAssertions(parseAssertions(PMSET)).map((x) => x.pid)).toEqual([415, 10342]);
  });

  it("the_summary_says_how_long_the_hold_lasted_after_the_pause", () => {
    const held = (tS: number) => ({ tS, audio: [{ pid: 415, process: "coreaudiod", type: "PreventUserIdleSleep", name: "com.apple.audio.x" }] });
    const free = (tS: number) => ({ tS, audio: [] });
    // Held to 25 s, a blip at 27 s (another app), then free: released at the last free run's start.
    const s = powerSummary([held(0), held(1), held(25), free(26), held(27), free(28), free(70)]);
    expect(s).toEqual({ heldFromPause: true, lastHeldS: 27, releasedAtS: 28, line: "audio-out held from the pause until 27 s; released at 28 s" });
    expect(powerSummary([held(0), held(70)]).line).toBe("audio-out held from the pause through 70 s; never released");
    expect(powerSummary([free(0), free(70)]).line).toBe("audio-out not held after the pause");
  });
});
