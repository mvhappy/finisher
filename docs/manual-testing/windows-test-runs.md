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
