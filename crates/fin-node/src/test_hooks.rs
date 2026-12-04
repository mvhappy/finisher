//! Test-only exports (feature `test-hooks`, enabled by the vitest build). Never shipped.

// napi-derive registers a free `#[napi] fn` only under `#[cfg(not(test))]`, so in the cfg(test)
// build that `cargo clippy --all-targets` compiles (despite `test = false`) the exported
// functions below have no caller. They are live in the real cdylib build; allow it for tests only.
#![cfg_attr(test, allow(dead_code))]

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use fin_core::CoreError;
use fin_probe::fixtures::{self, FixtureOpts, write_fixture_mp4};
use napi::bindgen_prelude::*;
use napi_derive::napi;

use crate::engine::{Engine, lock};
use crate::tasks::{Call, StoreTask};
use crate::{guarded, reject};

/// Faults an engine's threads pick up.
#[derive(Default)]
pub(crate) struct Hooks {
    tick_panic: AtomicBool,
    long_delay_ms: AtomicU64,
    /// The next long call held until released (`holdNextLongCallForTest`): 0 off, 1 armed,
    /// 2 holding, 3 released (#986: a hold that ends on an event, not on the clock).
    long_hold: std::sync::Arc<(std::sync::Mutex<u8>, std::sync::Condvar)>,
    /// Maintenance ticks run so far.
    ticks: AtomicU64,
    /// A write's folder phase held by `holdNextWritePhaseForTest`: (reached, released).
    phase: std::sync::Arc<(std::sync::Mutex<(bool, bool)>, std::sync::Condvar)>,
    /// The store's tick hooks, kept when a tick point is armed: probing or releasing a held
    /// tick never waits for the store mutex, so a tick that holds the mutex at its point (a
    /// regression) fails the test instead of blocking the JS thread (#1061).
    tick: std::sync::Mutex<Option<fin_store::TickHooks>>,
}

impl Hooks {
    /// A maintenance tick ran.
    pub(crate) fn ticked(&self) {
        self.ticks.fetch_add(1, Ordering::SeqCst);
    }

    /// Whether the next tick should panic (once).
    pub(crate) fn take_tick_panic(&self) -> bool {
        self.tick_panic.swap(false, Ordering::SeqCst)
    }

    /// Sleeps inside the next long call, while it has the store (once); or, when armed, holds
    /// it there until `releaseLongCallForTest`.
    pub(crate) fn long_call_delay(&self) {
        let ms = self.long_delay_ms.swap(0, Ordering::SeqCst);
        if ms > 0 {
            std::thread::sleep(Duration::from_millis(ms));
        }
        let (state, cv) = &*self.long_hold;
        let mut s = lock(state);
        if *s != 1 {
            return;
        }
        *s = 2;
        cv.notify_all();
        // A test that never releases would hang the pool: a minute is far past any test's own
        // timeout, and only a safety net (the order a test asserts comes from the release).
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while *s == 2 {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            s = cv
                .wait_timeout(s, left)
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
        *s = 0;
    }
}

#[napi]
impl Engine {
    /// Panics on the thread pool while holding the store, to test panic containment.
    #[napi(catch_unwind)]
    pub fn panic_for_test(&self) -> AsyncTask<StoreTask> {
        self.task(Call::Panic)
    }

    /// The next write's folder phase stops at `step` (`acquire`, `pass` or `fence`; U2 stage 3
    /// Task 10), without the store, until `releaseWritePhaseForTest`.
    #[napi(catch_unwind)]
    pub fn hold_next_write_phase_for_test(&self, step: String) -> Result<()> {
        let step = match step.as_str() {
            "acquire" => fin_store::PhaseStep::Acquire,
            "pass" => fin_store::PhaseStep::Pass,
            "fence" => fin_store::PhaseStep::Fence,
            other => {
                return Err(reject(CoreError::new(
                    "INVALID_OP",
                    format!("no write phase step {other:?}"),
                )));
            }
        };
        let gate = self.inner.hooks.phase.clone();
        *lock(&gate.0) = (false, false);
        crate::engine::with_store(&self.inner, |s| {
            s.on_next_write_phase_for_test(step, move || {
                let (m, cv) = &*gate;
                let mut g = lock(m);
                g.0 = true;
                cv.notify_all();
                while !g.1 {
                    g = cv.wait(g).unwrap_or_else(|p| p.into_inner());
                }
            });
            Ok(())
        })
    }

    /// Whether the write phase `holdNextWritePhaseForTest` set up has reached its step.
    #[napi(catch_unwind)]
    pub fn write_phase_held_for_test(&self) -> bool {
        lock(&self.inner.hooks.phase.0).0
    }

    /// Lets the held write phase go on.
    #[napi(catch_unwind)]
    pub fn release_write_phase_for_test(&self) {
        let (m, cv) = &*self.inner.hooks.phase;
        lock(m).1 = true;
        cv.notify_all();
    }

    /// Maintenance ticks run so far.
    #[napi(catch_unwind)]
    pub fn ticks_for_test(&self) -> f64 {
        self.inner.hooks.ticks.load(Ordering::SeqCst) as f64
    }

    /// Lets go of `branch`'s lease now (`Store::release_for_test`).
    #[napi(catch_unwind)]
    pub fn release_lease_for_test(&self, branch: String) -> Result<()> {
        crate::engine::with_store(&self.inner, |s| {
            s.release_for_test(&branch);
            Ok(())
        })
    }

    /// The bindings alive on `branch` now (`Store::bindings_for_test`).
    #[napi(catch_unwind)]
    pub fn bindings_for_test(&self, branch: String) -> Result<f64> {
        crate::engine::with_store(&self.inner, |s| Ok(s.bindings_for_test(&branch) as f64))
    }

    /// The next maintenance tick panics while holding the store.
    #[napi(catch_unwind)]
    pub fn panic_next_tick_for_test(&self) {
        self.inner.hooks.tick_panic.store(true, Ordering::SeqCst);
    }

    /// The next long call holds the store `ms` longer.
    #[napi(catch_unwind)]
    pub fn delay_next_long_call_for_test(&self, ms: u32) {
        self.inner
            .hooks
            .long_delay_ms
            .store(u64::from(ms), Ordering::SeqCst);
    }

    /// The next long call holds the store until `releaseLongCallForTest` (#986).
    #[napi(catch_unwind)]
    pub fn hold_next_long_call_for_test(&self) {
        *lock(&self.inner.hooks.long_hold.0) = 1;
    }

    /// Whether a long call is held now by `holdNextLongCallForTest`.
    #[napi(catch_unwind)]
    pub fn long_call_held_for_test(&self) -> bool {
        *lock(&self.inner.hooks.long_hold.0) == 2
    }

    /// Lets the held long call go on.
    #[napi(catch_unwind)]
    pub fn release_long_call_for_test(&self) {
        let (state, cv) = &*self.inner.hooks.long_hold;
        let mut s = lock(state);
        if *s == 2 {
            *s = 3;
        } else {
            *s = 0;
        }
        cv.notify_all();
    }

    /// Automatic work starts once the engine has been quiet for `ms` (instead of 30 s).
    #[napi(catch_unwind)]
    pub fn set_auto_idle_for_test(&self, ms: u32) {
        self.inner.auto.set_idle_for_test(u64::from(ms));
    }

    /// Each automatic backup from now on waits `ms` between its copy and its checks (cut short
    /// when cancelled).
    #[napi(catch_unwind)]
    pub fn pause_auto_backup_for_test(&self, ms: u32) {
        self.inner.auto.set_backup_pause_for_test(u64::from(ms));
    }

    /// Each in-session seed rebuild from now on waits `ms` once built, before it is swapped in
    /// (cut short when cancelled).
    #[napi(catch_unwind)]
    pub fn pause_auto_seed_rebuild_for_test(&self, ms: u32) {
        self.inner.auto.set_rebuild_pause_for_test(u64::from(ms));
    }

    /// The next in-session seed rebuild's reconnect after its swap fails (#762): the store
    /// refuses every call, and its ticks fail with `DB_ERROR {reason: DISCONNECTED}`.
    #[napi(catch_unwind)]
    pub fn fail_next_seed_rebuild_reconnect_for_test(&self) {
        self.inner.auto.fail_next_reconnect_for_test();
    }

    /// The next maintenance reap of a running automatic backup waits, holding the backup's slot,
    /// until a long call has the store and the backup has finished (#762: the outcome the
    /// backup could not tell the store is kept for that call).
    #[napi(catch_unwind)]
    pub fn hold_next_backup_reap_for_test(&self) {
        self.inner.auto.hold_next_reap_for_test();
    }

    /// Where a reap armed by `holdNextBackupReapForTest` is: `armed`, `holding`, then `inOrder`
    /// (a long call took the store while the backup ran, and it finished meanwhile) or
    /// `outOfOrder`; `off` when none was armed.
    #[napi(catch_unwind)]
    pub fn backup_reap_hold_for_test(&self) -> String {
        self.inner.auto.reap_hold_for_test().to_owned()
    }

    /// `[started, reported]`: the automatic backups started, and the outcomes told to the store.
    #[napi(catch_unwind)]
    pub fn auto_backup_counts_for_test(&self) -> Vec<u32> {
        self.inner.auto.backup_counts_for_test()
    }

    /// Whether an in-session seed rebuild is running.
    #[napi(catch_unwind)]
    pub fn auto_seed_rebuild_running_for_test(&self) -> bool {
        self.inner.auto.rebuild_running()
    }

    /// Whether an automatic backup is running.
    #[napi(catch_unwind)]
    pub fn auto_backup_running_for_test(&self) -> bool {
        self.inner.auto.backup_running()
    }

    /// Records a rewind of the branch id `branch` from `from_rev` in the store, as an import
    /// would (no record is taken out and no event is sent): a generation read before it is
    /// judged against it. Returns the new generation's `n`.
    #[napi(catch_unwind)]
    pub fn record_rewind_for_test(&self, branch: String, from_rev: u32) -> Result<u32> {
        crate::engine::with_store(&self.inner, |s| {
            let n = s
                .record_rewind_for_test(&branch, u64::from(from_rev))
                .map_err(reject)?;
            Ok(u32::try_from(n).unwrap_or(u32::MAX))
        })
    }

    /// Emits a `rewound` event as the maintenance thread would for an import that took `branch`
    /// back to `from_rev` (the store's real rewinds are tested in fin-store).
    #[napi(catch_unwind)]
    pub fn emit_rewound_for_test(&self, branch: String, from_rev: u32) {
        let incarnation = match &*lock(&self.inner.state) {
            crate::engine::State::Open(s) => s.incarnation(),
            _ => String::new(),
        };
        let event = fin_store::StoreEvent::Rewound {
            branch,
            from_rev: u64::from(from_rev),
            quarantined: 1,
            own: false,
            generation: 1,
        };
        self.inner
            .events
            .emit(crate::maintenance::event_json(&event, Some(&incarnation)));
    }

    /// Forces two status refreshes to interleave: one computes the summary of the pins now
    /// and pauses (300 ms) before comparing and publishing it while `tx_json` is committed
    /// (as `Engine.commit` would, rescanning the pins), whose refresh runs on the jobs thread.
    /// The newer summary must be the last one published. Rejects with the commit's error.
    #[napi(catch_unwind)]
    pub fn font_publish_race_for_test(&self, tx_json: String) -> Result<()> {
        let tx: fin_core::Tx = serde_json::from_str(&tx_json)
            .map_err(|e| crate::reject(fin_core::CoreError::new("INVALID_TX", e.to_string())))?;
        let inner = self.inner.clone();
        let mut outcome = Ok(());
        self.inner.fonts.publish_race(|| {
            outcome = crate::engine::with_store(&inner, |s| {
                let c = s.commit(tx).map_err(crate::reject)?;
                inner.fonts.committed(s, &c);
                Ok(())
            });
        });
        outcome
    }

    /// The next tick stops in its folder I/O, outside the store mutex: `import` (after the
    /// scan, before the apply), `export` (a segment encoded, before its write) or a point in
    /// the automatic compaction step (`compactList`, `compactRead`, `compactWrite`,
    /// `compactSnapshotWrite`, `compactDelete`), until `releaseTickForTest`.
    #[napi(catch_unwind)]
    pub fn hang_next_tick_for_test(&self, point: String) -> Result<()> {
        let point = tick_point(&point)?;
        self.armed_tick_hooks()?.hang(point);
        Ok(())
    }

    /// The next tick panics in its folder I/O, outside the store mutex (a point as for
    /// `hangNextTickForTest`).
    #[napi(catch_unwind)]
    pub fn panic_next_tick_io_for_test(&self, point: String) -> Result<()> {
        let point = tick_point(&point)?;
        self.armed_tick_hooks()?.panic_at(point);
        Ok(())
    }

    /// Whether a tick is stopped at the point `hangNextTickForTest` armed (false when none was
    /// armed). Never takes the store mutex.
    #[napi(catch_unwind)]
    pub fn tick_hung_for_test(&self) -> bool {
        lock(&self.inner.hooks.tick)
            .as_ref()
            .is_some_and(fin_store::TickHooks::is_hung)
    }

    /// Lets the stopped tick go on (nothing when no point was armed). Never takes the store
    /// mutex.
    #[napi(catch_unwind)]
    pub fn release_tick_for_test(&self) {
        if let Some(h) = &*lock(&self.inner.hooks.tick) {
            h.release();
        }
    }

    /// What the last long call or close that stopped a running seed rebuild found it had done:
    /// `cancelled`, `built`, `failed`, `reported` (it told the store itself), or `none`.
    #[napi(catch_unwind)]
    pub fn auto_seed_rebuild_stop_for_test(&self) -> String {
        self.inner.auto.rebuild_stop_for_test().to_owned()
    }

    /// The grace period between compaction's phases is `ms` (instead of 10 min or 24 h).
    #[napi(catch_unwind)]
    pub fn set_compaction_grace_for_test(&self, ms: u32) -> Result<()> {
        match &mut *lock(&self.inner.state) {
            crate::engine::State::Open(s) => {
                s.set_compaction_grace_for_test(Duration::from_millis(u64::from(ms)));
                Ok(())
            }
            other => Err(reject(other.unavailable())),
        }
    }

    /// Whether the maintenance thread runs.
    #[napi(catch_unwind)]
    pub fn maintenance_running_for_test(&self) -> bool {
        lock(&self.inner.maintenance)
            .as_ref()
            .is_some_and(|m| m.running())
    }
}

/// `import`, `export`, or a compaction step's `compactList`, `compactRead`, `compactWrite` (a
/// pack's fence), `compactSnapshotWrite` (a new snapshot's fence: phase 1 and the seed
/// supersede, #695), `compactDelete` (`fin_store::TickPoint`).
fn tick_point(point: &str) -> Result<fin_store::TickPoint> {
    match point {
        "import" => Ok(fin_store::TickPoint::ImportRead),
        "export" => Ok(fin_store::TickPoint::ExportWrite),
        "compactList" => Ok(fin_store::TickPoint::CompactList),
        "compactRead" => Ok(fin_store::TickPoint::CompactRead),
        "compactWrite" => Ok(fin_store::TickPoint::CompactWrite),
        "compactSnapshotWrite" => Ok(fin_store::TickPoint::CompactSnapshotWrite),
        "compactDelete" => Ok(fin_store::TickPoint::CompactDelete),
        other => Err(reject(CoreError::new(
            "INVALID_OP",
            format!("no tick point {other:?}"),
        ))),
    }
}

impl Engine {
    /// The store's tick hooks, kept for `tickHungForTest` and `releaseTickForTest` (arming
    /// happens before the tick runs, so taking the store mutex here waits for no hold).
    fn armed_tick_hooks(&self) -> Result<fin_store::TickHooks> {
        let hooks = match &*lock(&self.inner.state) {
            crate::engine::State::Open(s) => s.tick_hooks(),
            other => return Err(reject(other.unavailable())),
        };
        *lock(&self.inner.hooks.tick) = Some(hooks.clone());
        Ok(hooks)
    }
}

/// A generated test font (`fin-testfonts`): `sans` (Latin + Cyrillic), `rtl` (Hebrew), `han`,
/// `latinBold`, or `big:<bytes>` (a font padded to that size; `big:<bytes>:<seed>` varies it).
#[napi(catch_unwind)]
pub fn test_font_for_test(name: String) -> Result<Buffer> {
    let mut parts = name.split(':');
    let bytes = match (parts.next(), parts.next(), parts.next()) {
        (Some("sans"), None, _) => fin_testfonts::test_sans(),
        (Some("rtl"), None, _) => fin_testfonts::test_rtl(),
        (Some("han"), None, _) => fin_testfonts::test_han(),
        (Some("latinBold"), None, _) => fin_testfonts::build(&fin_testfonts::LATIN_BOLD),
        (Some("big"), Some(n), seed) => {
            let size: usize = n.parse().map_err(|_| Error::from_reason("bad size"))?;
            let mut b = fin_testfonts::test_big(size);
            if let Some(seed) = seed.and_then(|s| s.parse::<u8>().ok()) {
                let last = b.len() - 1;
                b[last] ^= seed;
            }
            b
        }
        _ => return Err(Error::from_reason(format!("unknown test font {name}"))),
    };
    Ok(bytes.into())
}

/// Measures a `TextRequest` (JSON) with the shared measurer of `server_data`; resolves to
/// the `Measured` JSON.
#[napi(catch_unwind)]
pub fn measure_for_test(server_data: String, request_json: String) -> Result<String> {
    let req: fin_core::TextRequest = serde_json::from_str(&request_json)
        .map_err(|e| crate::reject(fin_core::CoreError::new("INVALID_OP", e.to_string())))?;
    let m = crate::fonts::for_server(Path::new(&server_data)).measurer();
    crate::encode(&m.measure(&req).map_err(crate::reject)?)
}

/// Writes an export of `frames` frames as a render worker writes one (AV1 320x180 at
/// 30000/1001 fps, Opus with its priming) to the new file `path`; returns the worker's report of
/// it (`ExportReport` JSON; #778).
#[napi(catch_unwind)]
pub fn write_export_fixture_for_test(path: String, frames: u32) -> Result<String> {
    guarded(
        || crate::encode(&fixtures::write_export_mp4(Path::new(&path), frames)),
        || {},
    )
}

/// Writes a small MP4 (320x180 video at `fps`, optional stereo AAC audio) to `path`.
#[napi(catch_unwind)]
pub fn write_fixture_mp4_for_test(
    path: String,
    seconds: u32,
    fps: u32,
    audio: bool,
    sample_rate: u32,
) -> Result<()> {
    let opts = FixtureOpts {
        seconds,
        fps,
        audio,
        sample_rate,
    };
    guarded(
        || {
            write_fixture_mp4(Path::new(&path), opts);
            Ok(())
        },
        || {},
    )
}

/// Writes a small fixture of `kind` to `path`: `png`, `jpeg` and `webp` (64x48), `svg`
/// (640x360), `dotlottie` (the fixtures' sample template), `cube` (an identity 4³ LUT), `wav`
/// (1 s of 48 kHz stereo PCM; `wav:<seconds>` for longer), `m4a` (2 s of 48 kHz stereo AAC,
/// no video), `mp4-r90` (a portrait clip: 320x180 coded, rotated 90°), or one of the audio
/// containers `flac`, `aiff`, `caf` (2 s of 48 kHz stereo 16-bit), `ogg` (Vorbis silence,
/// 12,800 frames at 48 kHz) and `mp3` (200 silent 48 kHz frames behind a Xing frame).
#[napi(catch_unwind)]
pub fn write_fixture_for_test(kind: String, path: String) -> Result<()> {
    let path = Path::new(&path);
    guarded(
        || {
            let wav_seconds = kind
                .strip_prefix("wav:")
                .and_then(|n| n.parse::<u32>().ok());
            match kind.as_str() {
                _ if wav_seconds.is_some_and(|s| (1..=600).contains(&s)) => {
                    let seconds = wav_seconds.unwrap_or(1);
                    fixtures::write_wav(path, 48_000, 2, 48_000 * seconds);
                }
                "png" => fixtures::write_png(path, 64, 48),
                "jpeg" => fixtures::write_jpeg(path, 64, 48),
                "webp" => fixtures::write_webp(path, 64, 48),
                "svg" => fixtures::write_svg(path, 640, 360),
                "dotlottie" => fixtures::write_dotlottie(path, &fixtures::sample_lottie(), true),
                "cube" => fixtures::write_cube(path, 4),
                "wav" => fixtures::write_wav(path, 48_000, 2, 48_000),
                // A portrait phone clip: 2 s of 320x180 at 25 fps, a 90° `tkhd` matrix.
                "mp4-r90" => fixtures::write_fixture_mp4_rotated(
                    path,
                    FixtureOpts::default(),
                    fin_media::Rotation::R90,
                ),
                "m4a" => fixtures::write_m4a(
                    path,
                    FixtureOpts {
                        seconds: 2,
                        fps: 25,
                        audio: true,
                        sample_rate: 48_000,
                    },
                ),
                "flac" | "aiff" | "caf" | "ogg" | "mp3" => {
                    use fixtures::audio::{aiff, caf, flac, mp3, ogg};
                    let pcm: Vec<f32> = (0..2 * 96_000)
                        .map(|i| (0.25 * (i as f64 * 0.05).sin()) as f32)
                        .collect();
                    let bytes = match kind.as_str() {
                        "flac" => flac::flac(&pcm, 2, 48_000, 16, 4096),
                        "aiff" => aiff::aiff(&pcm, 2, 48_000, 16),
                        "caf" => caf::caf(&pcm, 2, 48_000, caf::CafFormat::I16Be),
                        "ogg" => ogg::vorbis_silence(2, 48_000, 101),
                        _ => mp3::mp3(2, 200, true),
                    };
                    std::fs::write(path, bytes).map_err(|e| {
                        reject(CoreError::new(
                            "INTERNAL",
                            format!("writing the fixture: {e}"),
                        ))
                    })?;
                }
                other => {
                    return Err(reject(CoreError::new(
                        "INTERNAL",
                        format!("no fixture kind {other:?}"),
                    )));
                }
            }
            Ok(())
        },
        || {},
    )
}

/// Packs the unpacked plugin in `src` into `out` (`fin-registry`'s reproducible packer, the
/// manifest's executables marked); resolves to the archive's SHA-256.
#[allow(clippy::disallowed_methods)] // a test plugin source directory (test-hooks builds only)
#[napi(catch_unwind)]
pub fn pack_plugin_for_test(src: String, out: String) -> Result<String> {
    let src = Path::new(&src);
    let executables = std::fs::read(src.join(fin_plugin_api::MANIFEST_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<fin_plugin_api::Manifest>(&b).ok())
        .map(|m| m.executables())
        .unwrap_or_default();
    fin_registry::package::pack(src, &executables, Path::new(&out))
        .map(|info| info.sha256)
        .map_err(|e| crate::reject(fin_core::CoreError::new("INVALID_OP", e.to_string())))
}

/// The paths process `pid` holds open or mapped, on macOS (`proc_pidinfo`; the warm workers'
/// held-files check, 5C-1 Task 11 review L3). Throws `IO_ERROR` when they cannot be read, and
/// on other systems.
#[napi(catch_unwind)]
pub fn held_paths_for_test(pid: u32) -> Result<Vec<String>> {
    fin_jobhost::held_paths::held_paths(pid).map_err(|e| {
        reject(CoreError::new(
            "IO_ERROR",
            format!("the open files of process {pid}: {e}"),
        ))
    })
}
