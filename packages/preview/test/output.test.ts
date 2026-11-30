// 6F Task 16 review B1: the worklet audio output (`audio/output.ts`) over a stubbed
// AudioContext, node and render-worker client. A start that a stop or a newer start overtook
// must neither load its plan into the worklet nor let it play. #810 (spec 6 §30.7): a stop holds
// the mixer (silence, its position held) and keeps the context running; the context is
// suspended only after `SUSPEND_AFTER_MS` held or when the page is hidden, and a resume or an
// output-device change re-anchors the clock.
import { describe, expect, it } from "vitest";
import { type AudioPage, SUSPEND_AFTER_MS, WorkletAudio } from "../src/audio/output.ts";
import { PLAYED, STATUS_BYTES, STATUS_WORDS } from "../src/audio/worklet.ts";

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

/** Event listeners by type, as an `EventTarget` keeps them. */
function target() {
  const on = new Map<string, Set<() => void>>();
  return {
    addEventListener: (t: string, f: () => void) => void (on.get(t) ?? on.set(t, new Set()).get(t)!).add(f),
    removeEventListener: (t: string, f: () => void) => void on.get(t)?.delete(f),
    fire: (t: string) => {
      for (const f of [...(on.get(t) ?? [])]) f();
    },
    count: () => [...on.values()].reduce((n, s) => n + s.size, 0),
  };
}

type Device = { kind: string; deviceId: string; groupId: string };

function parts(o: { resumeGate?: Promise<void>; suspendGate?: Promise<void>; state?: AudioContextState; devices?: Device[] } = {}) {
  const ctx = {
    ...target(),
    state: o.state ?? ("suspended" as AudioContextState),
    resumes: 0,
    suspends: 0,
    currentTime: 10,
    getOutputTimestamp: () => ({}),
    resume: async () => {
      ctx.resumes++;
      await o.resumeGate;
      ctx.state = "running";
    },
    suspend: async () => {
      ctx.suspends++;
      await o.suspendGate;
      ctx.state = "suspended";
    },
    close: async () => undefined,
  };
  const posted: Array<{ type: string; sample?: number }> = [];
  const node = { port: { postMessage: (m: { type: string; sample?: number }) => posted.push(m), onmessage: null as unknown }, connect: () => undefined, disconnect: () => undefined };
  const plans: Array<{ t: number; reply: ReturnType<typeof deferred<unknown>> }> = [];
  const client = {
    onWorklet: (_m: unknown) => undefined,
    request: (m: { rw: string; t?: number }) => {
      if (m.rw !== "audioPlan") return Promise.resolve(true);
      const reply = deferred<unknown>();
      plans.push({ t: m.t!, reply });
      return reply.promise;
    },
    send: () => undefined,
  };
  const doc = { ...target(), visibilityState: "visible" };
  /** What `enumerateDevices` lists (none given: the page has no `enumerateDevices`). */
  const list = { now: o.devices };
  const devices = { ...target(), ...(o.devices === undefined ? {} : { enumerateDevices: async () => list.now ?? [] }) };
  const timers = new Map<number, { f: () => void; ms: number }>();
  let id = 0;
  const page: AudioPage = {
    document: doc,
    mediaDevices: devices,
    setTimeout: (f, ms) => (timers.set(++id, { f, ms }), id),
    clearTimeout: (k) => void timers.delete(k as number),
  };
  const status = new SharedArrayBuffer(STATUS_BYTES);
  const head = new Int32Array(status, 0, STATUS_WORDS);
  const audio = WorkletAudio.over({ context: ctx as never, node: node as never, module: {} as WebAssembly.Module, status }, { client: client as never, target: () => ({ projectId: "p1", branch: "main", assets: {} }), page });
  /** The worklet plays `n` more frames. */
  const play = (n: number) => Atomics.add(head, PLAYED, n);
  /** Runs the timers due `ms` from now (all are one-shot). */
  const elapse = (ms: number) => {
    for (const [k, t] of [...timers]) {
      if (t.ms > ms) continue;
      timers.delete(k);
      t.f();
    }
  };
  /** The posted `hold` and `run` messages, in order. */
  const gates = () => posted.filter((m) => m.type === "hold" || m.type === "run").map((m) => m.type);
  /** A start whose plan lands and whose first quantum plays once it has resumed. */
  const started = async (sample = 48_000) => {
    const s = audio.start("{}", sample);
    await tick();
    plans.at(-1)!.reply.resolve([]);
    for (let i = 0; i < 5 && gates().at(-1) !== "run"; i++) await tick();
    play(128);
    return s;
  };
  return { ctx, posted, plans, audio, play, doc, devices, list, timers, elapse, gates, started };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

describe("worklet audio output", () => {
  it("a_stop_before_the_plan_lands_keeps_the_audio_stopped", async () => {
    const p = parts();
    const started = p.audio.start("{}", 48_000);
    await tick();
    p.audio.stop();
    p.plans[0]!.reply.resolve([]);
    expect(await started).toBeNaN();
    expect(p.posted.filter((m) => m.type === "plan")).toEqual([]);
    expect(p.ctx.resumes).toBe(0);
    // Held from the start (the context opens suspended) and never released.
    expect(p.gates()).toEqual(["hold"]);
  });

  it("a_newer_start_wins_over_an_older_one_answered_later", async () => {
    const p = parts();
    const older = p.audio.start("{}", 48_000);
    await tick();
    const newer = p.audio.start("{}", 96_000);
    await tick();
    // The newer start's plan lands first; the worklet plays it.
    p.plans[1]!.reply.resolve([]);
    await tick();
    p.play(128);
    expect(await newer).toBeCloseTo(10 - 128 / 48_000, 9);
    p.plans[0]!.reply.resolve([]);
    expect(await older).toBeNaN();
    expect(p.posted.filter((m) => m.type === "plan").map((m) => m.sample)).toEqual([96_000]);
    expect(p.ctx.resumes).toBe(1);
    expect(p.gates()).toEqual(["hold", "run"]);
  });
});

describe("a pause keeps the context running (#810)", () => {
  it("a_stop_holds_the_mixer_at_once_and_does_not_suspend", async () => {
    const p = parts();
    await p.started();
    p.audio.stop();
    // Silence from the next quantum on, the mixer's position held; the context runs on.
    expect(p.gates()).toEqual(["hold", "run", "hold"]);
    expect(p.ctx.suspends).toBe(0);
    expect(p.ctx.state).toBe("running");
    // A second stop (a pause after an end) posts nothing more.
    p.audio.stop();
    expect(p.gates()).toEqual(["hold", "run", "hold"]);
  });

  it("a_play_inside_the_grace_period_neither_resumes_nor_re_anchors", async () => {
    const p = parts();
    let reanchors = 0;
    p.audio.onReanchor(() => reanchors++);
    await p.started();
    expect(p.ctx.resumes).toBe(1);
    expect(reanchors).toBe(1);
    p.audio.stop();
    p.elapse(SUSPEND_AFTER_MS - 1);
    expect(p.ctx.suspends).toBe(0);
    expect(await p.started(96_000)).toBeCloseTo(10 - 128 / 48_000, 9);
    expect(p.ctx.resumes).toBe(1);
    expect(reanchors).toBe(1);
    expect(p.gates()).toEqual(["hold", "run", "hold", "run"]);
    // The play cancelled the pending suspend.
    expect(p.timers.size).toBe(0);
    p.elapse(SUSPEND_AFTER_MS);
    expect(p.ctx.suspends).toBe(0);
  });

  it("the_context_suspends_after_the_grace_period_and_resumes_and_re_anchors_on_play", async () => {
    // Under Chromium's 30 s of silence before its own switch to a fake sink (`SUSPEND_AFTER_MS`).
    expect(SUSPEND_AFTER_MS).toBe(25_000);
    const p = parts();
    let reanchors = 0;
    p.audio.onReanchor(() => reanchors++);
    await p.started();
    p.audio.stop();
    expect([...p.timers.values()].map((t) => t.ms)).toEqual([SUSPEND_AFTER_MS]);
    p.elapse(SUSPEND_AFTER_MS);
    await tick();
    expect(p.ctx.suspends).toBe(1);
    expect(p.ctx.state).toBe("suspended");
    await p.started(96_000);
    expect(p.ctx.resumes).toBe(2);
    expect(reanchors).toBe(2);
    expect(p.gates()).toEqual(["hold", "run", "hold", "run"]);
  });

  it("a_play_while_the_suspend_is_pending_waits_for_it_then_resumes", async () => {
    const gate = deferred<void>();
    const p = parts({ suspendGate: gate.promise });
    await p.started();
    p.audio.stop();
    p.elapse(SUSPEND_AFTER_MS);
    expect(p.ctx.suspends).toBe(1);
    const s = p.audio.start("{}", 96_000);
    await tick();
    p.plans[1]!.reply.resolve([]);
    await tick();
    // Still waiting on the suspend: no resume yet, still held.
    expect(p.ctx.resumes).toBe(1);
    expect(p.gates().at(-1)).toBe("hold");
    gate.resolve();
    for (let i = 0; i < 5 && p.gates().at(-1) !== "run"; i++) await tick();
    p.play(128);
    await s;
    expect(p.ctx.resumes).toBe(2);
    expect(p.ctx.state).toBe("running");
  });

  it("a_stop_during_a_resume_leaves_the_context_to_suspend_later", async () => {
    const gate = deferred<void>();
    const p = parts({ resumeGate: gate.promise });
    const s = p.audio.start("{}", 48_000);
    await tick();
    p.plans[0]!.reply.resolve([]);
    await tick();
    expect(p.ctx.resumes).toBe(1);
    p.audio.stop();
    gate.resolve();
    expect(await s).toBeNaN();
    expect(p.gates()).toEqual(["hold"]);
    expect(p.ctx.state).toBe("running");
    p.elapse(SUSPEND_AFTER_MS);
    await tick();
    expect(p.ctx.state).toBe("suspended");
  });
});

describe("page hide and device changes (#810)", () => {
  it("hiding_the_page_during_a_starts_resume_does_not_suspend_it", async () => {
    const gate = deferred<void>();
    const p = parts({ resumeGate: gate.promise });
    const s = p.audio.start("{}", 48_000);
    await tick();
    p.plans[0]!.reply.resolve([]);
    await tick();
    expect(p.ctx.resumes).toBe(1);
    // Hidden while the resume is under way: the start is committed, so the page plays on.
    p.doc.visibilityState = "hidden";
    p.doc.fire("visibilitychange");
    gate.resolve();
    for (let i = 0; i < 5 && p.gates().at(-1) !== "run"; i++) await tick();
    p.play(128);
    expect(await s).toBeCloseTo(10 - 128 / 48_000, 9);
    expect(p.ctx.suspends).toBe(0);
    expect(p.ctx.state).toBe("running");
  });

  it("a_context_given_running_is_suspended_after_the_grace_period_without_a_stop", async () => {
    const p = parts({ state: "running" });
    expect([...p.timers.values()].map((t) => t.ms)).toEqual([SUSPEND_AFTER_MS]);
    p.elapse(SUSPEND_AFTER_MS);
    await tick();
    expect(p.ctx.state).toBe("suspended");
  });

  it("hiding_the_page_while_paused_suspends_at_once", async () => {
    const p = parts();
    await p.started();
    p.audio.stop();
    p.doc.visibilityState = "hidden";
    p.doc.fire("visibilitychange");
    await tick();
    expect(p.ctx.suspends).toBe(1);
    expect(p.ctx.state).toBe("suspended");
    // Shown again: nothing until the next play, which resumes.
    p.doc.visibilityState = "visible";
    p.doc.fire("visibilitychange");
    expect(p.ctx.resumes).toBe(1);
    await p.started(96_000);
    expect(p.ctx.resumes).toBe(2);
  });

  it("hiding_the_page_while_playing_keeps_playing_and_a_pause_while_hidden_suspends_at_once", async () => {
    const p = parts();
    await p.started();
    p.doc.visibilityState = "hidden";
    p.doc.fire("visibilitychange");
    await tick();
    expect(p.ctx.suspends).toBe(0);
    expect(p.gates()).toEqual(["hold", "run"]);
    p.audio.stop();
    await tick();
    expect(p.gates()).toEqual(["hold", "run", "hold"]);
    expect(p.ctx.suspends).toBe(1);
    expect(p.ctx.state).toBe("suspended");
  });

  it("only_a_change_of_the_output_devices_re_anchors", async () => {
    const out = (id: string, group = id): Device => ({ kind: "audiooutput", deviceId: id, groupId: group });
    const p = parts({ devices: [out("default", "g1"), out("a", "g1"), { kind: "audioinput", deviceId: "m", groupId: "g3" }] });
    let n = 0;
    p.audio.onReanchor(() => n++);
    await tick();
    // A microphone plugged in: the outputs are the same.
    p.list.now = [...p.list.now!, { kind: "audioinput", deviceId: "m2", groupId: "g4" }];
    p.devices.fire("devicechange");
    await tick();
    expect(n).toBe(0);
    // Headphones become the default output.
    p.list.now = [out("default", "g2"), out("a", "g1"), out("b", "g2")];
    p.devices.fire("devicechange");
    await tick();
    expect(n).toBe(1);
    // Without the permission to list devices the ids are empty: every change re-anchors.
    p.list.now = [out("")];
    p.devices.fire("devicechange");
    await tick();
    expect(n).toBe(2);
    p.devices.fire("devicechange");
    await tick();
    expect(n).toBe(3);
  });

  it("an_output_device_change_re_anchors_the_clock", async () => {
    // No `enumerateDevices`: a device change may be an output's, so it re-anchors.
    const p = parts();
    const seen: string[] = [];
    const off = p.audio.onReanchor(() => seen.push("a"));
    p.devices.fire("devicechange");
    p.ctx.fire("sinkchange");
    await tick();
    expect(seen).toEqual(["a", "a"]);
    off();
    p.devices.fire("devicechange");
    await tick();
    expect(seen).toEqual(["a", "a"]);
  });

  it("close_drops_the_listeners_and_the_pending_suspend", async () => {
    const p = parts();
    await p.started();
    p.audio.stop();
    expect(p.timers.size).toBe(1);
    expect(p.doc.count() + p.devices.count() + p.ctx.count()).toBe(3);
    p.audio.close();
    expect(p.timers.size).toBe(0);
    expect(p.doc.count() + p.devices.count() + p.ctx.count()).toBe(0);
  });
});
