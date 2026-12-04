//! Unit tests of the server clock ([`super`]): probe samples, the clock source.

use super::*;

#[test]
fn samples_must_advance_and_expire() {
    let tmp = tempfile::tempdir().unwrap();
    let fake = FakeClock::new();
    let mut c = ServerClock::new(tmp.path(), "s1", fake.clone());
    assert_eq!(c.now_server_ms(fake.now()), None);
    let p = c.probe().unwrap();
    assert!(p.advanced);
    assert_eq!(std::fs::metadata(&c.path).unwrap().len(), PROBE_LEN as u64);
    let t = fake.now();
    assert_eq!(c.now_server_ms(t), Some(p.sample.server_ms));
    fake.advance(Duration::from_secs(10));
    assert_eq!(
        c.now_server_ms(fake.now()),
        Some(p.sample.server_ms + 10_000)
    );
    assert!(!c.needs_probe(fake.now()));
    fake.advance(Duration::from_secs(20));
    assert!(c.needs_probe(fake.now()));
    fake.advance(Duration::from_secs(31));
    assert_eq!(c.now_server_ms(fake.now()), None, "older than 60 s");
    // Server time moves with the fake clock, so the next probe advances.
    let q = c.probe().unwrap();
    assert!(q.advanced);
    assert!(q.sample.server_ms - p.sample.server_ms >= 60_000);
}

#[test]
fn a_probe_that_does_not_advance_is_not_used() {
    let tmp = tempfile::tempdir().unwrap();
    let fake = FakeClock::new();
    let mut c = ServerClock::new(tmp.path(), "s1", fake.clone());
    let p = c.probe().unwrap();
    // Pretend the last sample came from the future: the next one cannot advance past it.
    c.last = Some(ProbeSample {
        server_ms: p.sample.server_ms + 1_000_000,
        ..p.sample
    });
    let q = c.probe().unwrap();
    assert!(!q.advanced);
    assert_eq!(c.last.unwrap().server_ms, p.sample.server_ms + 1_000_000);
    assert!(c.needs_probe(fake.now()), "retried at the next chance");
}

/// A fake clock's server time is its own now: the real time a probe took between its write and
/// the read of its mtime (a long fsync on a loaded host) does not make it lag, which past
/// `MAX_BEHIND` would reject the sample and leave the round uncounted (#1109).
#[test]
fn a_fake_server_time_ignores_how_long_a_probe_took() {
    let fake = FakeClock::new();
    fake.advance(Duration::from_secs(25));
    let now = fake.probe_server_ms(SystemTime::now());
    let written_late = SystemTime::now() - Duration::from_secs(2);
    assert_eq!(fake.probe_server_ms(written_late), now);
    fake.advance(Duration::from_secs(1));
    assert_eq!(fake.probe_server_ms(written_late), now + 1_000);
    assert_eq!(
        SystemClock.probe_server_ms(written_late),
        unix_ms(written_late)
    );
}

/// An mtime newer than the last sample but well below where server time should be by
/// now (a stale, delayed or client-set mtime) is not used; extrapolation continues.
#[test]
fn a_sample_far_below_the_extrapolation_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let fake = FakeClock::new();
    let mut c = ServerClock::new(tmp.path(), "s1", fake.clone());
    let p = c.probe().unwrap();
    // The last sample says server time was 10 s behind, 12 s ago: about 2 s ahead of
    // what the file shows now.
    let last = ProbeSample {
        server_ms: p.sample.server_ms - 10_000,
        rtt: Duration::ZERO,
        at: p.sample.at - Duration::from_secs(12),
    };
    c.last = Some(last);
    let q = c.probe().unwrap();
    assert!(!q.advanced, "{q:?}");
    assert_eq!(c.last, Some(last));
    assert_eq!(
        c.now_server_ms(q.sample.at),
        Some(last.server_ms + 12_000),
        "still extrapolated from the last good sample"
    );
    // Within the 1 s tolerance it is fine.
    c.last = Some(ProbeSample {
        at: p.sample.at - Duration::from_millis(10_500),
        ..last
    });
    assert!(c.probe().unwrap().advanced);
}

/// The NAS clock stepped back an hour: once the old sample is past its 60 s age it no
/// longer blocks new ones.
#[test]
fn an_expired_sample_does_not_block_a_clock_stepped_back() {
    let tmp = tempfile::tempdir().unwrap();
    let fake = FakeClock::new();
    let mut c = ServerClock::new(tmp.path(), "s1", fake.clone());
    let p = c.probe().unwrap();
    c.last = Some(ProbeSample {
        server_ms: p.sample.server_ms + 3_600_000,
        ..p.sample
    });
    assert!(!c.probe().unwrap().advanced, "younger than 60 s: refused");
    fake.advance(Duration::from_secs(61));
    let q = c.probe().unwrap();
    assert!(q.advanced, "{q:?}");
    assert_eq!(c.now_server_ms(q.sample.at), Some(q.sample.server_ms));
}

/// The clock source is chosen once: a suspend-aware source that fails later never mixes
/// in `Instant` (whose timeline lags by the total time asleep), and one unavailable at
/// start means `Instant` for the whole process.
#[test]
fn the_clock_source_is_chosen_once() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static T: AtomicU64 = AtomicU64::new(0);
    // A source far ahead of `Instant` (as after hours asleep); 0 means "failed".
    fn source() -> Option<Duration> {
        match T.load(Ordering::SeqCst) {
            0 => None,
            ms => Some(Duration::from_millis(ms)),
        }
    }
    T.store(3_600_000, Ordering::SeqCst);
    let t = Timeline::new(source);
    assert!(t.counts_sleep());
    let a = t.now();
    T.store(3_600_500, Ordering::SeqCst);
    let b = t.now();
    assert_eq!(b - a, Duration::from_millis(500));
    T.store(0, Ordering::SeqCst);
    let c = t.now();
    assert_eq!(
        c, b,
        "a failed read holds the last value, never Instant::now()"
    );
    T.store(3_601_000, Ordering::SeqCst);
    assert_eq!(t.now() - a, Duration::from_secs(1));
    T.store(3_600_100, Ordering::SeqCst);
    assert_eq!(t.now() - a, Duration::from_secs(1), "never backwards");

    T.store(0, Ordering::SeqCst);
    let i = Timeline::new(source);
    assert!(!i.counts_sleep());
    T.store(9_000_000, Ordering::SeqCst);
    let (x, y) = (i.now(), Instant::now());
    assert!(
        y.saturating_duration_since(x) < Duration::from_millis(50),
        "Instant throughout"
    );
}

/// The mtime the probe reads is the file server's, not one the client set in its own
/// cache. A Linux cifs mount with deferred close (`closetimeo`, default 1 s) stamps a file
/// it modified with the local clock at close if another handle was open on it meanwhile,
/// and answers `fstat` from that cache (measured on a Samba share: 3 s off the server's
/// mtime, spec §3.13 item 4), so a skewed client would read its own clock as server time.
/// On a share (`FIN_TEST_SHARE_DIR`, e.g. a directory on a cifs mount; skipped without
/// it): write and sync (the server sets the mtime then), wait 3 s, look at the file through
/// a second handle, close, then the probe's read must match what the server keeps, and,
/// independently of how either is read, lie near this host's wall clock right after the
/// sync and well before the close (the share's clock must be within 1 s of this host's).
#[test]
fn the_probe_reads_the_servers_mtime_on_a_share() {
    let Some(dir) = std::env::var_os("FIN_TEST_SHARE_DIR") else {
        eprintln!("skipped: FIN_TEST_SHARE_DIR is not set");
        return;
    };
    let dir = Path::new(&dir).join(format!("probe-mtime-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("f");
    std::fs::write(&path, b"x").unwrap();
    std::thread::sleep(Duration::from_secs(2));
    let (synced, closing) = {
        use std::io::Write;
        let mut f = OpenOptions::new().write(true).open(&path).unwrap();
        f.write_all(b"written, then held open").unwrap();
        f.sync_all().unwrap();
        let synced = SystemTime::now();
        std::thread::sleep(Duration::from_secs(3));
        let _ = fresh_mtime(&path).unwrap();
        (synced, SystemTime::now())
    };
    let probed = fresh_mtime(&path).unwrap();
    std::thread::sleep(Duration::from_secs(3));
    // What the server keeps (a plain stat would repeat cifs's cache while it holds a lease).
    #[cfg(target_os = "linux")]
    let kept = fsio::forced_statx_mtime(&File::open(&path).unwrap())
        .unwrap()
        .unwrap();
    #[cfg(not(target_os = "linux"))]
    let kept = fresh_mtime(&path).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let gap = unix_ms(probed) - unix_ms(kept);
    assert!(
        gap.abs() < 100,
        "the probe read an mtime {gap} ms off the server's"
    );
    let after_sync = unix_ms(probed) - unix_ms(synced);
    assert!(
        after_sync.abs() < 1_000,
        "the probe read an mtime {after_sync} ms off the wall clock at the sync"
    );
    let before_close = unix_ms(closing) - unix_ms(probed);
    assert!(
        before_close >= 2_000,
        "the probe read an mtime only {before_close} ms before the close"
    );
}

#[test]
fn the_system_clock_is_monotonic_and_keeps_time() {
    let (a, ia) = (SystemClock.now(), Instant::now());
    std::thread::sleep(Duration::from_millis(30));
    let (b, ib) = (SystemClock.now(), Instant::now());
    let (d, di) = (b - a, ib - ia);
    assert!(d >= Duration::from_millis(29), "{d:?}");
    // Awake, it runs at the rate of `Instant`.
    assert!(
        d.abs_diff(di) < Duration::from_millis(20),
        "{d:?} vs {di:?}"
    );
    let mut last = SystemClock.now();
    for _ in 0..1000 {
        let t = SystemClock.now();
        assert!(t >= last);
        last = t;
    }
}
