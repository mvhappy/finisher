# Validation runs owed on Linux

Runs owed on Linux hosts the shared VMs cannot stand in for (unprivileged user namespaces, a hardware Vulkan GPU, native aarch64, the x86_64 reference machine of spec 6 §14, Docker, a real desktop), from closed Gitea issues (`was #N`). Each row only asks to run or check something; a failure found gets its own fix. Re-check a row first: a later round may have covered it. Rows that need more than one host are in `cross-host-test-runs.md`.

## Validation backlog

- [ ] 4A: `File::try_lock`/`lock_shared` for `lease.lock`, `db.lock` and `server-id.lock` (`dblock.rs`, `server_lock.rs`) on a local disk, the restart shortcut included; record in spec 4 §3.13 item 8 (was #39).
- [ ] 4A: copy mount-root rules under `/mnt` and `/media`: a copy opened there is refused as `PROJECT_COPY`, and an unmounted original is handled; spec 4 §3.13 item 10 (was #40).
- [ ] 5B: Secret Service unlocked (round trip), locked (falls back to the file store without a prompt) and absent (headless); the wrapped file store under Docker with `FIN_SECRETS_KEY_FILE`; spec 5 §5.11 (was #77).
- [ ] 5B: finisherd in Docker with `FIN_LISTEN` and `server.remote.publicUrl`: remote pairing works; spec 5 §5.11 (was #80).
- [ ] 5C-1 Task 14: `kill -9` the finisherd host while the engine child runs `test.spawn` (none, setsid) and `test.hang`, also under `systemd-run --user -p Delegate=yes --wait` (expect nothing left) and inside the Docker image; record in spec 5 §6.11 (was #83).
- [ ] 5D Task 17: `FIN_REQUIRE_USERNS=1 cargo test -p fin-library --test mounts_unix` where unprivileged user namespaces may mount (AppArmor blocks them on the hosts used so far): `bind_mount_unmounted_is_offline`, `nested_mount_reported_and_crossed`, `identity_stable_across_remount` pass (was #93).
- [ ] 5D Task 17 Step 4: `node apps/finisherd/scripts/library-budget.ts --cold` with `FIN_TEST_SHARE` on a mounted SMB share and an NFS share; record in spec 5 §7.8 (was #95).
- [ ] 6A Task 9: a hardware Vulkan GPU (Intel iGPU or discrete, with a render node; the VMs list only llvmpipe, so `FIN_GPU=vulkan` lands on it), and a VRAM allocation failure on it (a job limit does not cap VRAM); spec 6 §25.5 (was #107).
- [ ] 6B-1 Task 21: re-measure the whole proxy job on an Intel iGPU (lavapipe's scale pass was about 95 % of it, 1.3–1.6x against the 10x budget), and the rows on a Landlock-disabled host; spec 6 §26.5 (was #111).
- [ ] 6C Task 23 on the x86_64 reference machine: the A0 corpus and every `fin-audio` golden hash match macOS; the mixer `perf` test (`fin-audio/tests/a0.rs`, `--release -- --ignored perf`) shows at least 100x (the VM reached 61–80x under load) (was #120).
- [ ] 6D on a hardware Vulkan adapter (AMD or NVIDIA), `FIN_GPU=vulkan`: `cargo test -p fin-compositor --test adjust --test blur --test effects_colour --test lut --test mask --test group --test frame_blend --test gpu -- within_t1 --nocapture --test-threads=1`; the `fin look` warm budget, at most 300 ms p95 per frame (`E2E_LAYERS_PERF=30 E2E_DEADLINE_MS=1200000 node scripts/e2e.mjs layers`); `cargo test --release -p fin-compositor --test perf -- --ignored --nocapture --test-threads=1`; record in spec 6 §28.4 (was #269).
- [ ] 6D: a `layers` T0 entry for linux-aarch64, if a host is available (`E2E_LAYERS_BLESS=1 node scripts/e2e.mjs layers`, the bless reviewed in its commit) (was #272).
- [ ] 6B-2: fin-vpx-sys and fin-codecs' vpx and probe tests on a native aarch64 host; only qemu-user has run them (was #588).
- [ ] 7C spike S9: a boot with Landlock disabled (B5's warn-and-run path); seccomp's io_uring and x32 refusal on a 6.2-series kernel; the init and budget-flag checks; plan 7C Task 0 (was #164).
- [ ] 7F hook latency under the launcher with user namespaces (`probeLauncher()` available): 200 runs direct and under the launcher, plus a `fin: true` hook; record in spec 7 §27.6; if p95 is over 100 ms, the `hook` row's latency gate (#190, #425) is missed and needs reopening (was #547).
- [ ] Arch §27 (S3b): vsync and present latency on a real desktop, Wayland and X11, and the S3b latency (was #200).
