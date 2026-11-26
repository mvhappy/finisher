//! Steps 1–4 of one beat (module docs of [`super`]): server time, the shared fence pass, the
//! deadline in memory, and the beat written and read back.

use std::time::Instant;

use super::super::beat::{self, Beat};
use super::super::clock::lock;
use super::super::{LeaseLost, LostKind, names};
use super::{Failed, Shared, pass};
use crate::fsio;

/// One beat (module docs). Returns the monotonic instant it started, which a pass moves the
/// deadline to.
pub(super) fn beat(s: &Shared) -> Result<Instant, Failed> {
    let started = s.now();
    {
        let mut st = lock(&s.state);
        if st.fail_next > 0 {
            st.fail_next = st.fail_next.saturating_sub(1);
            return Err(Failed::Retry);
        }
    }
    // 1. Server time.
    let stamp = {
        let mut clock = lock(&s.clock);
        if clock.needs_probe(started) {
            let _ = clock.probe();
        }
        clock.now_server_ms(s.now())
    };
    let Some(stamp) = stamp else {
        return Err(Failed::Retry);
    };
    // 2. The shared fence pass.
    pass::step(s).map_err(|()| Failed::Retry)?;
    // 3. The deadline, in memory, right before writing.
    let previous = in_memory(s)?;
    let counter = lock(&s.state).counter;
    let n = if counter > 0 {
        counter
    } else {
        read_counter(s)
    } + 1;
    // 4. Write, then read back.
    if crate::reserved::no_links(&s.dir).is_err() {
        return Err(Failed::Retry);
    }
    let path = s.dir.join(names::beat(&s.own));
    let bytes = beat::encode(&Beat::new(&s.own, &s.run, n, stamp));
    if fsio::write_in_place_or_create(&path, &bytes).is_err() {
        return Err(Failed::Retry);
    }
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(f) = lock(&s.hooks).before_read_back.take() {
        f();
    }
    match fsio::read_uncached_once(&path)
        .ok()
        .and_then(|b| beat::decode(&b))
    {
        Some(b) if b.server_id == s.own && b.run != s.run => {
            return Err(Failed::Lost(twin(s, &b.run)));
        }
        Some(b) if b.server_id == s.own && b.beat >= n => {}
        // Torn, missing (deleted: the next beat creates it again) or an older beat of ours.
        _ => return Err(Failed::Retry),
    }
    // The deadline again, from the previous success: a beat finishing past it revives nothing.
    if s.now() >= previous + s.params.self_fence {
        s.deadline().map_err(Failed::Lost)?;
    }
    let mut st = lock(&s.state);
    if st.stop {
        return Err(Failed::Stopped);
    }
    st.lost
        .as_ref()
        .map_or(Ok(()), |l| Err(Failed::Lost(l.clone())))?;
    st.counter = n;
    st.last_ok = Some(started);
    Ok(started)
}

/// Step 3: not stopped, not fenced; the last success.
fn in_memory(s: &Shared) -> Result<Instant, Failed> {
    s.deadline().map_err(Failed::Lost)?;
    let st = lock(&s.state);
    if st.stop {
        return Err(Failed::Stopped);
    }
    Ok(st.last_ok.unwrap_or_else(|| s.now()))
}

/// The counter in our beat file (any run of ours), so a new run's beats count on.
fn read_counter(s: &Shared) -> u64 {
    fsio::read_uncached_once(&s.dir.join(names::beat(&s.own)))
        .ok()
        .and_then(|b| beat::decode(&b))
        .filter(|b| b.server_id == s.own)
        .map_or(0, |b| b.beat)
}

/// A read-back naming our device hash under another run: a live twin (module docs). The id
/// is marked shared so every store open under it refuses writes until the next open renews it.
fn twin(s: &Shared, run: &str) -> LeaseLost {
    if let Some(data) = &s.server_data {
        let _ = crate::server_id::mark_shared(data, &s.server_id);
    }
    LeaseLost::lost(
        LostKind::Twin,
        format!(
            "SERVER_ID_SHARED: the beat read back under another run ({run}): another live server uses this server's id; every branch lease is let go until the next open renews the id"
        ),
    )
}
