// #860 (6F Decision 18): the preview session's fonts. The project's pinned font files are fetched
// through `fonts.url`, checked against their SHA-256 and fed to every wasm `Session` handle
// (`setFonts`), so captions are measured; a record that pins a face fetches its file too.
import { describe, expect, it } from "vitest";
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
    const ff = new FontFiles({ rpc: { fontsUrl: async (p: { sha256: string }) => ({ url: `/fonts/${p.sha256}`, expiresAt: 0 }) }, projectId: "p1", branch: "main", fetchBytes: async () => f.inter });
    const [a, b] = await Promise.all([ff.get(f.interSha), ff.get(f.interSha)]);
    expect(a).toEqual(f.inter);
    expect(b).toBe(a);
    expect(await ff.get(f.interSha)).toBe(a);
  });
});
