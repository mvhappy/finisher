// Types of `test-hooks.js`: the native test hooks (`test-hooks` builds only).

/** @internal Present only in binaries built with the `test-hooks` feature (`build:test`). */
export declare const testHooks:
  | {
      /** A generated font: `sans`, `rtl`, `han`, `latinBold`, `big:<bytes>[:<seed>]`. */
      testFont(name: string): Buffer;
      /** Measures a `TextRequest` JSON with the shared measurer; returns the `Measured` JSON. */
      measure(serverData: string, requestJson: string): string;
      writeFixtureMp4(
        path: string,
        opts?: { seconds?: number; fps?: number; audio?: boolean; sampleRate?: number },
      ): void;
      /** Writes an export of `frames` frames as a render worker writes one (AV1 320x180 at 30000/1001 fps, Opus) to the new file `path`; returns the worker's report of it (#778). */
      writeExportFixture(path: string, frames: number): import("@finisher/core-types").ExportReport;
      /** macOS: the paths process `pid` holds open or mapped (`proc_pidinfo`); throws `IO_ERROR` when they cannot be read, and elsewhere. */
      heldPaths(pid: number): string[];
      /** While `hang` is true the stat of library root `root` blocks, as on a dead hard mount. */
      libraryProbeHang(root: string, hang: boolean): void;
      /** How many stats of library root `root` have started. */
      libraryProbeStarted(root: string): number;
      /** Writes a small `png`/`jpeg`/`webp` (64x48), `svg` (640x360), `dotlottie`, `cube`
       * (4³), `wav` (1 s, 48 kHz stereo; `wav:<seconds>`, 1–600, for longer), `m4a` (2 s,
       * 48 kHz stereo), `mp4-r90` (a portrait clip: 320x180 coded, a 90° `tkhd` matrix), or an
       * audio container: `flac`, `aiff`, `caf` (2 s, 48 kHz stereo), `ogg` (Vorbis silence,
       * 12,800 frames at 48 kHz) or `mp3` (200 frames at 48 kHz behind a Xing frame) fixture. */
      writeFixture(
        kind: "png" | "jpeg" | "webp" | "svg" | "dotlottie" | "cube" | "wav" | `wav:${number}` | "m4a" | "mp4-r90" | "flac" | "aiff" | "caf" | "ogg" | "mp3",
        path: string,
      ): void;
      /** Packs an unpacked plugin into a `.finpkg`; returns the archive's SHA-256. */
      packPlugin(src: string, out: string): string;
      /**
       * Builds a signed local-folder registry in `dir` (keys in `keysDir`, outside it) from
       * `{ packages?, advisories?, yanks?, maxStaleDays?, ageDays? }`: a package is
       * `"@pub/name@1.0.0"` (a content pack) or `{ id, version, kind?: "content" | "code",
       * permissions?, license?, fonts?: string[] }`; `ageDays`: signed as of that many days
       * ago. Returns `{ rootSha256, rootFile }` JSON.
       */
      /** The tree hash of the files under `dir`: what `build.rs` puts in `BUNDLED_PLUGINS`. */
      treeHash(dir: string): string;
      /** Every commit copy moves at most `bytesPerSecond` (0: no limit), process-wide (6E Task 13). */
      commitThrottle(bytesPerSecond: number): void;
      /** Every commit copy's writes fail with OS error `errno` (0: none), process-wide: a full disk (6E Task 13). */
      commitFail(errno: number): void;
      /** A cancelled commit copy leaves its temporary and closes its handle, process-wide, as a process killed mid-copy does (#942 review round 7). */
      commitAbandon(on: boolean): void;
      /** Every no-replace rename and hard link fails, process-wide, as on a volume with neither (6E Task 13 review). */
      commitNoLinks(on: boolean): void;
      /** `Engine.sweepMattes`' floor on `minAgeS`, process-wide: `seconds`, or the production floor (60) again when negative (#363). */
      matteSweepFloor(seconds: number): void;
      buildRegistry(dir: string, keysDir: string, specJson: string): string;
      /** Publishes more packages, yanks and advisories (the same spec) to a built registry. */
      publishToRegistry(dir: string, keysDir: string, specJson: string): void;
    }
  | undefined;
