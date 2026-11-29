// #860 (6F Decision 18): the preview session's fonts. The project's pinned font files are fetched
// through `fonts.url`, checked against their SHA-256 and fed to every wasm `Session` handle
// (`setFonts`), so captions are measured; a record that pins a face fetches its file too.
import { afterEach, describe, expect, it, vi } from "vitest";
import { FONT_RETRY_MS, FontFiles, pinShas } from "../src/font-files.ts";
import { recordPinShas, SessionFonts } from "../src/session/fonts.ts";

const sha256 = async (b: Uint8Array): Promise<string> => Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", b as BufferSource)), (x) => x.toString(16).padStart(2, "0")).join("");

/** `fin-wasm`'s `FetchedFonts` as the session reads it. */
class FakeFetched {
  readonly files = new Map<string, Uint8Array>();
  insert(sha: string, bytes: Uint8Array): void {
    this.files.set(sha, bytes);
  }
  has(sha: string): boolean {
    return this.files.has(sha);
  }
}

class FakeHandle {
  readonly set: unknown[] = [];
  readonly applied: string[] = [];
  rev = 3;
  generation = undefined;
  setFonts(f: unknown): void {
    this.set.push(f);
  }
  apply(json: string): number {
    this.applied.push(json);
    return ++this.rev;
  }
}

async function fixture(o: { fetchBytes?: (url: string) => Promise<Uint8Array>; now?: () => number } = {}) {
  const inter = new TextEncoder().encode("inter font");
  const noto = new TextEncoder().encode("noto font");
  const files: Record<string, Uint8Array> = { [await sha256(inter)]: inter, [await sha256(noto)]: noto };
  const asked: string[] = [];
  let fetches = 0;
  const rpc = { fontsUrl: async (p: { sha256: string }) => (asked.push(p.sha256), { url: `/fonts/${p.sha256}`, expiresAt: 0 }) };
  const ff = new FontFiles({ rpc, projectId: "p1", branch: "main", fetchBytes: o.fetchBytes ?? (async (url) => (fetches++, files[url.split("/").pop()!]!)), ...(o.now === undefined ? {} : { now: o.now }) });
  const fetched = new FakeFetched();
  let changed = 0;
  const fonts = new SessionFonts({ files: ff, fonts: fetched, changed: () => void changed++ });
  return { inter, noto, interSha: await sha256(inter), notoSha: await sha256(noto), asked, fetches: () => fetches, fetched, fonts, changed: () => changed };
}

async function fixtureFiles(): Promise<Record<string, Uint8Array>> {
  const inter = new TextEncoder().encode("inter font");
  const noto = new TextEncoder().encode("noto font");
  return { [await sha256(inter)]: inter, [await sha256(noto)]: noto };
}

afterEach(() => void vi.useRealTimers());

describe("session fonts", () => {
  it("pinned_fonts_are_fed_to_the_session", async () => {
    const f = await fixture();
    const project = { fonts: { pins: { k0: { family: "Inter", sha256: f.interSha }, k1: { family: "Noto", sha256: f.notoSha } } } };
    expect(pinShas(project.fonts).sort()).toEqual([f.interSha, f.notoSha].sort());
    const h1 = new FakeHandle();
    await f.fonts.attach(h1, pinShas(project.fonts));
    expect([...f.fetched.files.keys()].sort()).toEqual([f.interSha, f.notoSha].sort());
    expect(f.fetched.files.get(f.interSha)).toEqual(f.inter);
    // Set at once (a measurer over what is held), then again with the files in, and the drawn state is said to have changed.
    expect(h1.set.length).toBeGreaterThanOrEqual(2);
    expect(h1.set.at(-1)).toBe(f.fetched);
    expect(f.changed()).toBe(1);
    // A new handle (a re-snapshot) is given the fonts held, with no fetch.
    const h2 = new FakeHandle();
    await f.fonts.attach(h2, pinShas(project.fonts));
    expect(h2.set).toEqual([f.fetched]);
    expect(f.asked).toHaveLength(2);
    expect(f.changed()).toBe(1);
  });

  it("a_record_that_pins_a_font_fetches_it_for_the_current_handle", async () => {
    const f = await fixture();
    // `track`: the handle a snapshot made, given the fonts and watched for records that pin one.
    const h = f.fonts.track(new FakeHandle(), []);
    await f.fonts.idle();
    expect(f.asked).toEqual([]);
    const record = { rev: 4, bindings: {}, diff: {}, tx: { ops: [{ op: "font.pin", key: "k0", pin: { family: "Inter", sha256: f.interSha } }, { op: "font.repin", key: "k1", pin: { family: "Noto", sha256: f.notoSha } }, { op: "clip.insert" }] } };
    expect(recordPinShas(JSON.stringify(record))).toEqual([f.interSha, f.notoSha]);
    expect(h.apply(JSON.stringify(record))).toBe(4);
    await f.fonts.idle();
    expect(h.applied).toHaveLength(1);
    expect(f.asked).toEqual([f.interSha, f.notoSha]);
    expect(h.set.at(-1)).toBe(f.fetched);
    expect(f.fetched.has(f.notoSha)).toBe(true);
    // A record with no pin fetches nothing.
    h.apply(JSON.stringify({ rev: 5, tx: { ops: [{ op: "clip.insert" }] } }));
    await f.fonts.idle();
    expect(f.asked).toHaveLength(2);
  });

  it("bytes_that_are_not_the_pins_are_refused_and_not_asked_again_at_once", async () => {
    let now = 1_000;
    const f = await fixture({ now: () => now, fetchBytes: async () => new TextEncoder().encode("something else") });
    const h = new FakeHandle();
    await f.fonts.attach(h, [f.interSha]);
    expect(f.fetched.files.size).toBe(0);
    expect(f.changed()).toBe(0);
    await f.fonts.want([f.interSha]);
    expect(f.asked).toHaveLength(1);
    now += FONT_RETRY_MS;
    await f.fonts.want([f.interSha]);
    expect(f.asked).toHaveLength(2);
  });

  it("font_files_share_one_fetch_and_hold_the_bytes", async () => {
    const f = await fixture();
    let urls = 0;
    let fetches = 0;
    const ff = new FontFiles({ rpc: { fontsUrl: async (p: { sha256: string }) => (urls++, { url: `/fonts/${p.sha256}`, expiresAt: 0 }) }, projectId: "p1", branch: "main", fetchBytes: async () => (fetches++, f.inter) });
    const [a, b] = await Promise.all([ff.get(f.interSha), ff.get(f.interSha)]);
    expect(a).toEqual(f.inter);
    expect(b).toBe(a);
    expect(await ff.get(f.interSha)).toBe(a);
    // One mint and one fetch for the two concurrent asks and the later one.
    expect(urls).toBe(1);
    expect(fetches).toBe(1);
  });

  it("an_asset_update_that_moves_pins_fetches_the_new_file", async () => {
    // `asset.update` re-points every pin naming the asset at the new file's face (OD11): its op
    // stays `asset.update`, and the diff records each moved `font/<key>`'s `sha256`. So do an
    // undo and a revert through it (the inverse carries the previous file and `pins`).
    const f = await fixture();
    const h = f.fonts.track(new FakeHandle(), []);
    await f.fonts.idle();
    const moved = { kind: "font", id: "k0", change: "param", op: 0, path: "sha256" };
    const update = (sha: string, changes: unknown[]) => JSON.stringify({ rev: 4, bindings: {}, diff: { changes, shifts: [] }, tx: { ops: [{ op: "asset.update", id: "a1", kind: "font", location: { path: "x.ttf" }, fingerprint: "fp2:x", font: { sha256: sha, size: 9, format: "ttf", faces: [] } }] } });
    expect(recordPinShas(update(f.interSha, [moved]))).toEqual([f.interSha]);
    h.apply(update(f.interSha, [moved]));
    await f.fonts.idle();
    expect(f.asked).toEqual([f.interSha]);
    expect(f.fetched.has(f.interSha)).toBe(true);
    // An undo: the inverse's `pins` as they were.
    const undo = JSON.stringify({ rev: 5, bindings: {}, diff: { changes: [moved], shifts: [] }, tx: { ops: [{ op: "asset.update", id: "a1", kind: "font", font: { sha256: f.notoSha }, pins: { k0: { family: "Noto", sha256: f.notoSha } } }] } });
    expect(recordPinShas(undo)).toEqual([f.notoSha]);
    // An update that moved no pin (the diff records none) fetches nothing.
    expect(recordPinShas(update(f.notoSha, [{ kind: "asset", id: "a1", change: "param", op: 0, path: "fingerprint" }]))).toEqual([]);
  });

  it("a_failed_fetch_is_tried_again_after_font_retry_ms", async () => {
    vi.useFakeTimers();
    let fail = true;
    const f = await fixture({ now: () => Date.now(), fetchBytes: async (url) => (fail ? Promise.reject(new Error("offline")) : (await fixtureFiles())[url.split("/").pop()!]!) });
    const h = new FakeHandle();
    await f.fonts.attach(h, [f.interSha]);
    expect(f.asked).toHaveLength(1);
    expect(f.fetched.files.size).toBe(0);
    fail = false;
    await vi.advanceTimersByTimeAsync(FONT_RETRY_MS - 1);
    expect(f.asked).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1);
    await f.fonts.idle();
    expect(f.asked).toHaveLength(2);
    expect(f.fetched.has(f.interSha)).toBe(true);
    expect(h.set.at(-1)).toBe(f.fetched);
    expect(f.changed()).toBe(1);
    // Held now: no more tries.
    await vi.advanceTimersByTimeAsync(FONT_RETRY_MS * 2);
    expect(f.asked).toHaveLength(2);
  });

  it("a_closed_session_tries_no_fetch_again", async () => {
    vi.useFakeTimers();
    const f = await fixture({ now: () => Date.now(), fetchBytes: async () => Promise.reject(new Error("offline")) });
    await f.fonts.attach(new FakeHandle(), [f.interSha]);
    f.fonts.close();
    await vi.advanceTimersByTimeAsync(FONT_RETRY_MS * 3);
    expect(f.asked).toHaveLength(1);
  });

  it("a_fetch_that_lands_after_close_sets_nothing_on_the_closed_handle", async () => {
    const files = await fixtureFiles();
    let land: (() => void) | undefined;
    const f = await fixture({ fetchBytes: (url) => new Promise((ok) => (land = () => ok(files[url.split("/").pop()!]!))) });
    const h = new FakeHandle();
    const done = f.fonts.attach(h, [f.interSha]);
    await vi.waitFor(() => expect(land).toBeDefined());
    f.fonts.close();
    land!();
    await done;
    expect(h.set).toHaveLength(1); // attach's own
    expect(f.changed()).toBe(0);
  });

  it("a_fetch_past_the_limit_is_aborted_and_not_asked_again_for_a_while", async () => {
    vi.useFakeTimers();
    let signal: AbortSignal | undefined;
    let asked = 0;
    const ff = new FontFiles({ rpc: { fontsUrl: async (p: { sha256: string }) => (asked++, { url: `/fonts/${p.sha256}` }) }, projectId: "p1", branch: "main", fetchMs: 1_000, fetchBytes: (_url, s) => ((signal = s), new Promise<Uint8Array>(() => undefined)) });
    const got = ff.get("a".repeat(64));
    await vi.advanceTimersByTimeAsync(999);
    expect(signal?.aborted).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(await got).toBeUndefined();
    expect(signal?.aborted).toBe(true);
    // Within the retry window: not asked again.
    expect(await ff.get("a".repeat(64))).toBeUndefined();
    expect(asked).toBe(1);
  });

  it("a_mint_past_the_limit_is_given_up_on", async () => {
    vi.useFakeTimers();
    const ff = new FontFiles({ rpc: { fontsUrl: () => new Promise<{ url: string }>(() => undefined) }, projectId: "p1", branch: "main", fetchMs: 1_000 });
    const got = ff.get("a".repeat(64));
    await vi.advanceTimersByTimeAsync(1_000);
    expect(await got).toBeUndefined();
  });

  it("an_attach_after_close_sets_nothing_and_fetches_nothing", async () => {
    const f = await fixture({});
    f.fonts.close();
    const h = new FakeHandle();
    await f.fonts.attach(h, [f.interSha]);
    expect(h.set).toHaveLength(0);
    expect(f.asked).toHaveLength(0);
  });
});
