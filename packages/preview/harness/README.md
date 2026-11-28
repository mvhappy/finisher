# Preview harness

Playwright drives the engine in headless Chromium (SwiftShader-backed WebGPU on Linux CI): the
page, its runner and the rows land with 6F Task 20. Browser rows skip with a notice where an
API is missing; `FIN_REQUIRE_BROWSER_GPU=1` and `FIN_REQUIRE_HW_DECODE=1` make them fail.
`FIN_REQUIRE_HW_DECODE=1` is the H.264 hardware-decode switch of the host rows; on the sampling row
(`specs/sampling.spec.ts`, 6F Task 21) it means "the decode the row needs", which is AV1
(`VideoDecoder.isConfigSupported`), and `FIN_REQUIRE_BROWSER_GPU=1` there requires both WebGPU and that
decode.

Playwright and its browsers are test tooling, never shipped. Test data is generated in code.

`specs/h264.spec.ts` is the host row of spec §12's *(verify)* (6F Tasks 24–25): a frame-id clip
the OS encoder makes at run time (VideoToolbox, Media Foundation; skipped where there is none) is
decoded by WebCodecs in each shell, and the decoder that ran is read from Chromium's media log.
Build `make_fixture` first (`cargo build --release -p fin-codecs --features testing --example make_fixture`).

## The client-path run (#317, arch D49)

`specs/client-path.spec.ts` is the headless run of the real client path: a page that uses only
the shipped pieces (`rpc/ws-client.ts`, `PreviewSession`, the wasm `Session`) connects over a
ticketed WebSocket, creates a project without a folder and opens it by id, follows it
(`ops.subscribe` and `patches.subscribe`), commits three edits of its own while `fin` makes a
fourth, checks its state hash against a fresh snapshot and its frame plans against
`media.previewFrames`, draws its frame (the shipped player on the run's own session: at three
times a presented frame whose frame id is `fin look`'s, and a picture that changed with the
edit step's trim), and survives a dropped socket (`fin undo` and one more `fin` edit made
while it is away, one more after it is back). The steps are `gate-steps.json`'s, run in its
order; the spec fails unless every one ran. Nothing in it skips: a step that cannot run fails.

- The page side is `client-path.ts` (`window.__harness.clientPath`, loaded on its first call);
  the fixture project is `project.ts` (a video track and a generated clip, by RPC as `fin`
  talks); `fixtures.ts` gives the server a project root of the run's own and runs `fin`.
- The drawn half is `client-frame.ts`: `mountOnSession` puts the player on the run's session
  (closing it keeps the session), and the canvas is read back by drawing its placeholder onto a
  2D canvas of the page, so no compositing of the page is needed (Electron's hidden window has
  none). Frame ids are read with `scripts/e2e/look-lib.mjs` `readFrameId`. Until 6F Task 9's
  compositor provider lands, the engine's picture is the server-frames provider's.
- The `pending` step (#321, arch D50) is `client-pending.ts`: a `PendingQueue` on the run's
  session edits while the page holds both the commit's reply and its record on the stream (the
  session's `ops.subscribe` goes through `holdable`), so the changed plan hash and the changed
  canvas can only be the core's prediction; a `fin` edit lands before the release, and after it
  the state equals a fresh snapshot's. The player the edit step mounted stays up for the
  `presence` step.
- The `presence` step (#321, arch D50) is `client-presence.ts` and `presence-agent.ts`: a second
  harness page (another person's client, its own connection, session and core) drags the clip's
  edge, and this page's frame hash shows the drag and reverts on the drop while its committed and
  queue hashes stay put (its canvas does too once the compositor provider draws, 6F Task 9: the
  server-frames provider draws committed state only, so until then the step asserts the canvas
  keeps the committed picture and records an annotation); that page's playhead and selection are listed here; an
  agent session of the scripted `fake` harness (its turn trims the clip with `fin` on its own
  branch and waits while `presence-agent.json` is in the project folder) is listed with its
  `focus`, then leaves; and no file of the server's data or the project holds the probe id the
  selection carried. The server runs with the test-hooks fin-node (`FIN_TEST_HOOKS=1`,
  `fixtures.ts` `fakeAgent`). This step unmounts the player.
- It needs the wasm and preview builds (`pnpm --filter @finisher/preview build`), `fin` and
  fin-node with its media worker built (`cargo build --release -p fin`,
  `pnpm --filter @finisher/fin-node build`) and a GPU adapter for the frame job (SwiftShader or
  lavapipe on Linux). The run uses the release `fin` of `CARGO_TARGET_DIR` (else `target/`)
  only, never a debug build. The `presence` step needs the test-hooks fin-node too
  (`pnpm --filter @finisher/fin-node build:test`). The clip is made by `fin-codecs`' `make_fixture`, run with
  `cargo run --release`: build it first (`cargo build --release -p fin-codecs --features testing
  --example make_fixture`), as a cold build can outlast the test's 420 s.
- Run it: `pnpm --filter @finisher/preview harness client-path` (Chromium and both Electron
  shells; add `--project chromium` for one). With a `--` before the filter, pnpm hands it to
  Playwright after its own `--` and every spec runs.
- Folders: the run's project root goes under `FIN_PREVIEW_TARGET` (else the OS temp dir); the
  server data gets a short temp folder of its own, as its socket (`run/fin.sock`) must fit
  `sun_path` (103 bytes on macOS). A `TMPDIR` too deep even for that fails with a hint.
  The open-codecs ffmpeg, the swapped Electron copy and Playwright's results go under
  `FIN_PREVIEW_TARGET` too, else under `preview/` of the cache root (`CARGO_TARGET_DIR`, else the
  user cache dir; `scripts/cache-root.mjs`), never inside the checkout; in the user cache dir
  the copy and the results get a folder per checkout.
- Hosts (#593): macOS and Windows run the Chromium and Electron rows; the open-codecs Electron
  row runs on Linux, macOS (6F Task 24) and Windows (Task 25). On macOS the
  headless shell needs `--enable-gpu` for Metal WebGPU (`fixtures.ts` `gpuArgs` passes it); on
  Windows it needs `--enable-gpu` and Dawn's `use_dxc` off (the shell ships no `dxcompiler.dll`),
  and the Electron window is shown, inactive (a hidden one gets one frame a second once it draws a
  canvas). Harness servers keep their secrets in files (`FIN_SECRETS=file`, `run-env.ts`
  `serverEnv`), never in the OS keychain. On Windows the skew rows read the checkout's history: a
  checkout on a volume owned by Administrators needs `safe.directory` there, as git refuses its
  "dubious ownership" in an unelevated session. On Windows the server data's temp folder inherits
  its parent's access: a TEMP that grants another account or an AppContainer capability (some
  sandboxing tools add such entries) makes finisherd refuse it (`SERVER_DATA_UNSAFE`), as it
  would its own server data; point TEMP at a folder only you can open. The run's folders are
  removed with retries: a stopped server's files can stay locked for a moment. The checkout
  needs its submodules (`git submodule update --init --depth 1`) for the release `fin`.
