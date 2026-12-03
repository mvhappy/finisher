# Running the test suites on Windows

How to run `cargo test`, `pnpm test`, `pnpm gates` and `pnpm e2e` on a Windows 11 machine so the results mean what they do on Linux and macOS (#205). The suites must run **non-elevated**, at medium integrity: an elevated token passes ACL and AppContainer checks that a normal user's process fails, and hides mistakes in the sandbox suites (`crates/fin-sandbox/tests/*_windows.rs` say so at their top).

## Why not straight from an SSH session

An OpenSSH session on Windows is elevated (High integrity) for an account in Administrators. `whoami /groups | findstr Mandatory` shows `High Mandatory Level` there and `Medium Mandatory Level` in a normal console. Anything started from the SSH session inherits that token, so start the run in the user's console session instead, through a Task Scheduler task with the limited run level:

```powershell
# Once: a task that runs a script in the logged-on user's session, not elevated.
$a = New-ScheduledTaskAction -Execute "powershell.exe" `
       -Argument '-NoProfile -ExecutionPolicy Bypass -File <scripts>\run-suites.ps1' `
       -WorkingDirectory '<checkout>'
$p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName fin-suites -Action $a -Principal $p -Force

# Each run: start it, then wait for it to finish and read its exit code.
Start-ScheduledTask -TaskName fin-suites
while ((Get-ScheduledTask -TaskName fin-suites).State -eq 'Running') { Start-Sleep 10 }
(Get-ScheduledTaskInfo -TaskName fin-suites).LastTaskResult
```

`-LogonType Interactive` needs the user logged on at the console (a locked screen is fine); the task then runs in that session, with its desktop, which the WER and desktop cases of `container_windows.rs` need. The script (kept outside the checkout) runs the suites and writes their output to a log file, since the task has no terminal: for example `cargo test -p fin-sandbox *> suites.log; exit $LASTEXITCODE`. Check the level once from inside it (`whoami /groups`).

A script of that kind, kept outside the checkout (it loads the Visual Studio build environment, which a scheduled task does not inherit, and puts cargo, Node and nasm on `PATH`):

```powershell
$ErrorActionPreference = "Continue"
$vc = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
cmd /c "`"$vc\VC\Auxiliary\Build\vcvars64.bat`" >nul && set" | ForEach-Object {
  if ($_ -match '^([^=]+)=(.*)$') { [Environment]::SetEnvironmentVariable($matches[1], $matches[2]) }
}
$env:PATH = "<node dir>;<nasm dir>;$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_TARGET_DIR = "<target dir outside the checkout>"
Set-Location "<checkout>"
$failed = 0
& {
  whoami /groups | Select-String "Mandatory Label"   # must say Medium
  cargo test -p fin-sandbox --features test-hooks --test escape_windows 2>&1
  if ($LASTEXITCODE -ne 0) { $script:failed = 1 }
  node scripts/sandbox-suite.mjs 2>&1
  if ($LASTEXITCODE -ne 0) { $script:failed = 1 }
} *> "<log file>"
exit $failed   # the task's LastTaskResult
```

## A clone made over SSH

A clone made from the elevated SSH session is owned by `BUILTIN\Administrators`, and git refuses it in the non-elevated session ("detected dubious ownership"). Mark it safe for the user once, from either session:

```powershell
git config --global --add safe.directory '<checkout>'
```

Use one checkout and one `CARGO_TARGET_DIR` outside it for the run (AGENTS.md, disk hygiene).

## What a non-elevated run skips or needs

- **File symlinks.** Without Developer Mode a non-elevated process has no `SeCreateSymbolicLinkPrivilege`: `apps/finisherd/test/chain.test.ts` skips its file-symlink cases with a notice instead of failing. Directory junctions need no privilege and are always tested. Turn on Developer Mode to run the symlink cases too.
- **Timing.** Latency budgets are asserted strictly only with `FIN_STRICT_TIMING=1` (README, Development). Leave it unset on a run beside other load: the timing cases (`control_store_budget`, `dispatch_p99_under_5ms_under_load`, the `engine.test` event-loop case) then assert a statistic with a generous bound. Windows' default timer tick is 15.6 ms, so a strict run there fails the event-loop case even on a quiet machine.
- **WER.** `FIN_REQUIRE_WER=1` makes the crash case of `container_windows.rs` fail, rather than skip its window and report checks, on a host where an unconfined crash starts no WerFault. Set it on a desktop machine with WER on.
- **TEMP's ACL.** `fin`'s credential tests refuse a credential file that is "not private" when the user's `TEMP` folder carries extra entries (seen with an inherited ACL that admits other SIDs). Point `TEMP` and `TMP` at a folder with an owner-only ACL for the run.
- **A hybrid GPU.** A host with a discrete and an integrated GPU can lose the discrete one from a worker's enumeration under load, and draw that worker's frames on the integrated one, with different pixels. `finisherd` pins its capability probe's choice for every media worker (`FIN_GPU_ADAPTER`); `fin-workers`' media tests do the same once per test process (`media_support::worker_env`, #494). Set `FIN_GPU_ADAPTER=<backend>:<vendor hex>:<device hex>` (`dx12:1002:7550`) for the run to keep one adapter across test binaries too. On such a host (RX 9070 XT and a Radeon iGPU) the discrete GPU stays in every enumeration only with a few GPU processes at once: run `fin-workers`' media tests with `-- --test-threads=4` (at the default count, one per core, a pinned look fails `GPU_UNAVAILABLE {reason: adapterMissing}`, as a production worker would before its fresh retry).
- **A hardware encoder that does not open.** On a host whose hardware H.264 encoder MFT is listed but fails to open (AMD's on a hybrid-GPU PC, from a non-interactive session), the capability probe leaves it out (`excluded`, `openFailed`) and exports and proxies use Microsoft's MFT. `fin-codecs`' `mf_encode` and `probe_mf` accept that exclusion with a notice; set `FIN_REQUIRE_HW_ENCODER=1` on a reference host to fail them instead (#493).
- **Build tools.** `fin-workers` and every workspace build need `nasm` and `cmake` on `PATH` (README, Development).
- **`cargo fmt --all --check`** can fail with `os error 206` (a command line over 32 KB) on Windows; run it per package there.

## Validation backlog

Runs owed on the Windows 11 x64 PC (a discrete and an integrated GPU), from closed Gitea issues (`was #N`). Each row only asks to run or check something; a failure found gets its own fix. Run them non-elevated as above, and re-check a row first: a later Windows round may have covered it. Rows that need more than one host are in `cross-host-test-runs.md`.

- [ ] A fresh full run: `cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm test:gates`, `pnpm e2e`. The failure list of 2026-11-18 (56 cargo and 33 vitest failures, five failing gates, `git submodule update --depth 1` refused with "transport file not allowed") was never triaged and may be stale: re-run before fixing (was #234).
- [ ] 4A: SQLite `immutable=1` URI forms (drive letter, UNC, `\\?\`) and the backup fsync through a write handle; record in spec 4 §3.13 item 13 (was #234).
- [ ] 4A: `File::try_lock`/`lock_shared` for `lease.lock`, `db.lock` and `server-id.lock` (`dblock.rs`, `server_lock.rs`) on a local disk, the restart shortcut included; record in spec 4 §3.13 item 8 (was #39).
- [ ] 5A Task 14: a second account that squats the pipe (`PIPE_SQUATTED`, kept off the real pipe, private server data); `finisherd stop` by hand; the handshake's added p50/p99 to `fin view`; the checkpoint worker's WAL size under e2e load; spec 5 §4.17 (was #234).
- [ ] 5B Task 15: the full suites and every e2e scenario, `remote` included (was #234).
- [ ] 5B: a `FIN_TEST_KEYCHAIN=1` round trip on Credential Manager (the identity PEM under the 2,560-byte limit), the firewall prompt at the first non-loopback listen, the file store's owner-only ACL; spec 5 §5.11 (was #234).
- [ ] 5C: the job engine under Microsoft Defender for Endpoint with ASR rules on: does the spawn broker (a suspended process, `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`, handles duplicated into it) raise an alert? Change the design if it does; spec 5 §6.10, §6.12 (was #234).
- [ ] 5D: OneDrive online-only files and folders (and a Nextcloud client in virtual-file suffix mode, if available) stay online-only after scan and probe, and the catalog shows `cloudOnly` (was #234).
- [ ] 5D: `node apps/finisherd/scripts/library-budget.ts --json` warm, cold (reboot or re-attach a VHD) and with `FIN_TEST_SHARE`; watch the five-library search first page against 200 ms; record in spec 5 §7.8 (was #234).
- [ ] 5E Task 13 Step 1: the suites and e2e, `review` included; spec 5 §8.9 (was #234).
- [ ] 6A Task 16 (spec 6 §25.6): the full suites on the discrete GPU; compositor T0, a Windows `encode.json` entry and e2e `look` `t0.json` entries; UNC and 8.3 `outDir`, a copy commit with a live writer, `create_output` over a link through the kind; `driverMajor` on real drivers (was #234).
- [ ] 6B-1 (spec 6 §26.7 item 8): `gpu_tonemap_within_t1` on WARP/D3D12 and a hardware adapter, `nv12_and_p010_ingest_match_reference`, T0 at `RENDER_VERSION` 2 (`corpus_matches_the_t0_goldens_and_frame_ids_read_back`, `wide_gamut_softclip_t0`) (was #234).
- [ ] 6B-1 Task 21: spec 6 §26.5 rows 1–12 (suites with `FIN_REQUIRE_PLATFORM_CODECS=1`; AV1/H.264 YUV hashes against dav1d; proxy speeds, Media Foundation capability rows, warm and cold latency, the cache at 10,000 entries) and the cross-OS T3 comparison (was #234).
- [ ] 6B-2 Tasks 11–12 on the GPU bench (D3D11VA; `d3d11va/sys/` has never run): clippy `-D warnings` for `x86_64-pc-windows-msvc`, and for `x86_64-pc-windows-gnu` with `--features testing` (needs mingw); `FIN_REQUIRE_D3D11VA=1 cargo test -p fin-codecs --features testing --test d3d11va_device` (record `real_device_caps_recorded` by GPU class; WARP refuses with `DXGI_ERROR_UNSUPPORTED`) and `d3d11va::sys::tests`; `--test d3d11va_decode` T3 rows: VP9 against libvpx MD5s, AV1 against dav1d with film grain and global motion, AV1 superres, spatial layers, a sequence change mid-stream, a show-existing key frame, a VP9 size increase with references held, random access, real footage; then `FIN_BLESS_DXVA=1` rewrites `tests/golden/dxva/*.json` (was #553).
- [ ] 6B-2 bench, also record: E_PENDING / WASSTILLDRAWING, `bufferTooSmall`, the refused empty slot on intra, AV1 tile DataOffset on multi-group streams; whether NVIDIA needs AV1 `StatusReportFeedbackNumber` 0 (ours is a nonzero counter); what is taken from FFmpeg: one SubmitDecoderBuffers per picture, VP9 colour matrix and range only, surface alignment (VP9 16, AV1 128) (was #553).
- [ ] 6B-2 Tasks 13–14 on the bench: d3d11va VP9/AV1 rows before mf-ms before dav1d in `probe/mf.rs` (behind `d3d11va_rows_enabled()` until the bench passes them), `Gap::Vp9Extension` and `Gap::OtherDecodeAdapter` guidance, the LTSC text naming VP9, caps codes and generated TS, fixtures, `report_matches_this_machine`; `d3d11va_decode_under_profile` under the AppContainer worker profile (non-elevated console session), escape suite unchanged (was #665).
- [ ] 6C Task 23: the native reference-desktop mixer number (at least 100x; the D31-minimum at least 30x); re-run the `media-pcm`/`media-wave`/`media-listen` fixes and `media_pcm`, `media_wave`, `media_proxy`, `media_listen`, `audio_proxy_routing`, `cli_listen` (was #234).
- [ ] 6D GPU adapter pin (`FIN_GPU_ADAPTER=<backend>:<vendor>:<device>`): 20 runs of `cargo test -p fin-workers --features test-hooks --test media_look` pinned to the dGPU (57 looks a run, all `pinned=true` on it); the capability probe 5 times beside each of 20 runs (all on the dGPU, `pinSource=probe`); without a pin, a histogram of `device`/`adaptersSeen` and `parallel_opens_land_on_one_adapter` with and without the pin; 20 parallel `fin look` with no pin, all on the dGPU with identical frames; a pin per adapter (`pinSource: env`); a pin outside `FIN_GPU`'s backends (`GPU_UNAVAILABLE {reason: pinOutsideChoice}`); `FIN_GPU_ADAPTER=none`; the dGPU disabled while pinned (`adapterMissing`, one notice, no draw on the iGPU) and re-enabled; `FIN_GPU=software` ignores the pin (was #234).
- [ ] 6D: T1 rows of every new WGSL stage on D3D12 (FXC compiling each shader) and on WARP (`cargo test -p fin-compositor --test adjust --test blur --test effects_colour --test lut --test mask --test group --test frame_blend --test gpu -- within_t1 --nocapture --test-threads=1`, once with `FIN_GPU=dx12` and once with `FIN_GPU=software`); `fin-thorvg-sys` with MSVC x64, then `cargo test -p fin-graphics --features lottie` and the `media_lottie`/`media_template_check` worker tests; matte H.264 4:0:0 through Microsoft's H.264 MFT; grant tests for the new asset kinds once 7C's Windows profile is `READY` (was #234).
- [ ] 6D: a `layers` T0 entry for windows-x86_64 (`E2E_LAYERS_BLESS=1 node scripts/e2e.mjs layers`, the bless reviewed in its commit) (was #272).
- [ ] 6E Task 14: the Batch G confinement checklist in the plan's Task 14 as-built note, for an agent's export and a person's (both commit confined since #1057, spec 6 §9.1 step 6), then enable agent and person replace (was #234).
- [ ] 7C spike S9: the Windows capability SIDs; plan 7C Task 0 (was #164).
- [ ] 7C Task 9: the other per-container folders (`AC\INetCache`, …) and a Windows Error Reporting host that keeps reports (was #234).
- [ ] 7C Task 13: the escape-suite runner (`pnpm sandbox:suite`); Windows skips every case with Decision 27's reason today (was #234).
- [ ] 7C Task 16: the full suites and sandbox rows for agent, hook, worker and plugin, to fill `READY`; spec 7 §25 (was #234).
- [ ] 7D Task 13: Task 0 Steps 1–5, `pwsh.exe` in the container, its exit codes, `fin view` in the container and an outside write refused; whether the CLI sends `_meta["claudecode/toolUseId"]` (2.1.327 does on macOS, spec 7 §28.5) and `notifications/cancelled`; whether a timeout kills a `Start-Process` child (no job object) (was #234).
- [ ] 7E: re-run `fin-agent-fakes` `fake_codex*` and `fake_claude_loads`, and vitest `agent-codex-{probe,detect,models,protocol}` and `agent-cli-shared`; fix what still fails (was #234).
- [ ] 7E AM-Q6: `cargo test -p fin-node --test peer`, and vitest `agent-cli-lineage` (the real process table case) and `agent-process-approval` over the pipe (the orphan sweep now kills recorded Windows processes); measure `liveRecords` with many sessions; write a case for an inherited pipe handle (the Unix handoff case cannot run); a CLI grandchild whose middle process ended is not matched, since Windows does not re-parent (was #241).
- [ ] 7F Task 13: `FIN_REQUIRE_SERVER=1 cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm test:gates`, `pnpm e2e`; the launcher cases under `FIN_TEST_SANDBOX_READY=hook` in direct and AppContainer modes; the never-compiled `container_windows` and `node_windows` tests; a copied project-local program executing from the temp; hook latency p50/p95. Fixes land as `fix(hooks): windows validation` (was #234).
- [ ] Agent path rules natively: the `agent-path-rules` and `agent-child-harness` vitest suites (was #234).
- [ ] 8B Task 19: confinement, env allow-list, egress, tree edits and the spec 8 §15.4 timing budgets (was #234).
- [ ] 8C Batch H: the analysis and speech work (was #234).
- [ ] CTRL-2: the console's named-pipe identification level (`SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`) (was #234).
- [ ] Spike E4: the S3/S5 paths on the hybrid setup with the integrated GPU chosen in the per-app graphics setting: do decode, WebGPU and the compositor pick the right adapter; arch §27 (was #234).
- [ ] Spike: 240 fps phone footage decodes and plays with correct frame timing, and its proxies hold; arch §27 (was #234).
