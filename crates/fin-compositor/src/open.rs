//! Which adapter to open (spec §5.2, 6D), over an injectable enumerator so the order, the
//! retries and the probe are testable without a GPU or a clock.
//!
//! wgpu's `request_adapter(HighPerformance)` already preferred `DiscreteGpu`, and D3D12 reports
//! the iGPU as integrated (from the UMA flag), so the choice was deterministic *when both GPUs
//! were enumerated*. They are not always: wgpu-hal creates a D3D12 device per adapter while
//! enumerating and silently drops an adapter whose device creation fails, and under parallel
//! load a process sometimes enumerates no dGPU. Hence, here:
//!
//! - [`choose`]: one backend set at a time, in `FIN_GPU`'s order (D3D12 first on Windows); the
//!   first set with a GPU is chosen within ([`pick`]), a later set only when it has none.
//!   `adaptersSeen` counts every adapter enumerated.
//! - [`choose_pinned`]: `FIN_GPU_ADAPTER` names the adapter; missing, it is enumerated again
//!   after 100, 200, 400 and 800 ms, then `GPU_UNAVAILABLE {reason: adapterMissing}` (retried
//!   on a fresh worker like `GPU_DEVICE_LOST`). It never draws on another GPU.
//! - [`probe`]: the capability probe enumerates up to three times, 100 then 200 ms apart, and
//!   keeps the best choice (a discrete GPU before the backend set), so one bad enumeration
//!   cannot become the identity `finisherd` pins.
//! - [`open_device`]: under `auto` without a pin, a GPU that enumerates but gives no device (a
//!   confined worker denied its device nodes, #424) falls back to the software adapter of the
//!   same enumeration (`pick: softwareFallback`); an explicit choice or a pin fails as before.

use std::time::Duration;

use fin_core::CoreError;
use fin_core::events::payloads::{AdapterPick, AdapterPinSource};
use serde_json::json;

use crate::device::AdapterChoice;
use crate::pick::{AdapterFacts, Key, key, pick, pick_pinned};
use crate::pin::AdapterPin;

/// The waits before each re-enumeration of a missing pinned adapter.
pub const PIN_RETRY: [Duration; 4] = [
    Duration::from_millis(100),
    Duration::from_millis(200),
    Duration::from_millis(400),
    Duration::from_millis(800),
];

/// The waits before the capability probe's second and third enumerations: a drop correlated
/// with load (the probe often runs during the first media spawns) is not met three times in a
/// row.
pub const PROBE_WAIT: [Duration; 2] = [Duration::from_millis(100), Duration::from_millis(200)];

/// The capability probe's enumerations at most.
pub const PROBE_ATTEMPTS: usize = PROBE_WAIT.len() + 1;

/// The adapter to open, and how it was found.
#[derive(Debug)]
pub struct Found<A> {
    pub adapter: A,
    pub facts: AdapterFacts,
    /// Every adapter enumerated for this choice (the last attempt's, when pinned or probed).
    pub seen: u32,
    pub pick: AdapterPick,
    pub source: AdapterPinSource,
    /// The index in the backend order of the set it came from.
    pub set: usize,
    /// The best CPU adapter of the same enumeration, kept when `auto` without a pin chose a
    /// GPU: what [`open_device`] opens if the GPU gives no device.
    pub spare: Option<(AdapterFacts, A)>,
    /// Why the GPU first chosen gave no device, once [`open_device`] fell back to `spare`.
    pub fallback: Option<String>,
}

/// The chosen adapter gave no device ([`open_device`]).
#[derive(Debug)]
pub struct DeviceFailed<E> {
    /// The failed adapter's pin source (a pinned adapter's failure is retried on a fresh
    /// worker).
    pub source: AdapterPinSource,
    pub error: E,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn unavailable(choice: AdapterChoice, reason: &str, message: String) -> CoreError {
    CoreError::new("GPU_UNAVAILABLE", message)
        .with_details(json!({ "choice": format!("{choice:?}"), "reason": reason }))
        .with_fix("install a GPU driver, or Mesa's lavapipe (Linux) / WARP (Windows) for software rendering")
}

/// The adapter `choice` draws on, enumerating the sets of `order` one at a time: each set
/// less the backends of the sets before it, the first set with a GPU chosen within ([`pick`]),
/// and only when none has one, the best CPU adapter of all.
pub fn choose<A>(
    choice: AdapterChoice,
    order: &[wgpu::Backends],
    enumerate: &mut dyn FnMut(wgpu::Backends) -> Vec<(AdapterFacts, A)>,
) -> Result<Found<A>, CoreError> {
    let mut seen = 0;
    let mut earlier = wgpu::Backends::empty();
    let mut fallback: Vec<(AdapterFacts, A, usize)> = Vec::new();
    for (index, &set) in order.iter().enumerate() {
        let set = set - earlier;
        earlier |= set;
        if set.is_empty() {
            continue;
        }
        let listed = enumerate(set);
        seen += listed.len();
        let gpu = listed.iter().any(|(f, _)| !f.is_cpu());
        fallback.extend(listed.into_iter().map(|(f, a)| (f, a, index)));
        if gpu && choice != AdapterChoice::Software {
            fallback.retain(|(_, _, i)| *i == index);
            break;
        }
    }
    let facts: Vec<AdapterFacts> = fallback.iter().map(|(f, _, _)| f.clone()).collect();
    let Some(chosen) = pick(&facts, choice) else {
        return Err(if facts.is_empty() || choice != AdapterChoice::Software {
            unavailable(
                choice,
                "noAdapter",
                format!("no GPU adapter for {choice:?}"),
            )
        } else {
            unavailable(
                choice,
                "noSoftwareAdapter",
                format!("no software adapter among {seen} adapters"),
            )
        });
    };
    // `auto` keeps the software adapter as the spare for a GPU that gives no device.
    let spare = (choice == AdapterChoice::Auto && !facts[chosen.index].is_cpu())
        .then(|| pick(&facts, AdapterChoice::Software))
        .flatten()
        .map(|p| p.index);
    let mut listed: Vec<Option<(AdapterFacts, A, usize)>> =
        fallback.into_iter().map(Some).collect();
    let Some((facts, adapter, set)) = listed[chosen.index].take() else {
        unreachable!("pick returned an index of the list");
    };
    let spare = spare.and_then(|i| listed[i].take()).map(|(f, a, _)| (f, a));
    Ok(Found {
        adapter,
        facts,
        seen: count(seen),
        pick: chosen.reason,
        source: AdapterPinSource::None,
        set,
        spare,
        fallback: None,
    })
}

/// Opens `found`'s device with `open`. When that fails and `found` has a spare (a GPU chosen by
/// `auto` without a pin, a CPU adapter in the same enumeration), opens the spare instead: its
/// pick is `softwareFallback`, it is never pinned, and `fallback` says why the GPU failed. An
/// adapter without a spare (a named backend, a pin, `software`, or no CPU adapter at all), or a
/// spare that fails too, is the first adapter's error.
pub fn open_device<A, D, E: std::fmt::Display>(
    mut found: Found<A>,
    open: &mut dyn FnMut(&A) -> Result<D, E>,
) -> Result<(Found<A>, D), DeviceFailed<E>> {
    let error = match open(&found.adapter) {
        Ok(device) => return Ok((found, device)),
        Err(e) => e,
    };
    let source = found.source;
    let Some((facts, adapter)) = found.spare.take() else {
        return Err(DeviceFailed { source, error });
    };
    match open(&adapter) {
        Ok(device) => {
            let fallback = format!(
                "{:?} {:#06x}:{:#06x} gave no device: {error}",
                found.facts.backend, found.facts.vendor, found.facts.device
            );
            Ok((
                Found {
                    adapter,
                    facts,
                    pick: AdapterPick::SoftwareFallback,
                    source: AdapterPinSource::None,
                    fallback: Some(fallback),
                    ..found
                },
                device,
            ))
        }
        Err(_) => Err(DeviceFailed { source, error }),
    }
}

/// The adapter `pin` names, among the adapters of its backend (the caller checked that
/// `choice` holds it, [`crate::GpuRequest`]). Missing, it is enumerated again after each of
/// `delays`, then `GPU_UNAVAILABLE {reason: adapterMissing, wanted, seen, attempts}`, `seen`
/// being the last enumeration's identities (numeric ids, never names).
pub fn choose_pinned<A>(
    choice: AdapterChoice,
    pin: AdapterPin,
    enumerate: &mut dyn FnMut(wgpu::Backends) -> Vec<(AdapterFacts, A)>,
    sleep: &mut dyn FnMut(Duration),
    delays: &[Duration],
) -> Result<Found<A>, CoreError> {
    let set = wgpu::Backends::from(pin.backend);
    let mut last: Vec<AdapterFacts> = Vec::new();
    let mut attempts = 0;
    for wait in std::iter::once(None).chain(delays.iter().map(Some)) {
        if let Some(&d) = wait {
            sleep(d);
        }
        attempts += 1;
        let mut listed = enumerate(set);
        let facts: Vec<AdapterFacts> = listed.iter().map(|(f, _)| f.clone()).collect();
        if let Some(chosen) = pick_pinned(&facts, pin) {
            let (facts, adapter) = listed.swap_remove(chosen.index);
            return Ok(Found {
                adapter,
                facts,
                seen: count(listed.len() + 1),
                pick: chosen.reason,
                source: AdapterPinSource::Env,
                set: 0,
                spare: None,
                fallback: None,
            });
        }
        last = facts;
    }
    let seen: Vec<String> = last.iter().map(|f| AdapterPin::of(f).to_string()).collect();
    Err(CoreError::new(
        "GPU_UNAVAILABLE",
        format!(
            "the pinned adapter {pin} is not among the {} adapters of its backend after {attempts} enumerations ({choice:?})",
            seen.len()
        ),
    )
    .with_details(json!({
        "reason": "adapterMissing",
        "wanted": pin.to_string(),
        "seen": seen,
        "attempts": attempts,
    }))
    .with_fix("check that the GPU and its driver are installed; set FIN_GPU_ADAPTER to another adapter, or to none to choose without a pin"))
}

/// The best of up to `delays.len() + 1` [`choose`]s, waiting each of `delays` before the next
/// (a load-correlated drop is not met back to back): a GPU before a CPU adapter, a discrete GPU
/// before the backend set (a D3D12 iGPU never beats a Vulkan dGPU), then the set, then the
/// adapter's key. One enumeration that dropped the dGPU cannot win. A discrete GPU of the
/// first set ends it early. The result's source is `probe`, unless it is a CPU adapter (never
/// pinned).
pub fn probe<A>(
    choice: AdapterChoice,
    order: &[wgpu::Backends],
    enumerate: &mut dyn FnMut(wgpu::Backends) -> Vec<(AdapterFacts, A)>,
    sleep: &mut dyn FnMut(Duration),
    delays: &[Duration],
) -> Result<Found<A>, CoreError> {
    fn rank<A>(f: &Found<A>) -> (bool, bool, usize, Key<'_>) {
        let discrete = f.facts.device_type == wgpu::DeviceType::DiscreteGpu;
        (f.facts.is_cpu(), !discrete, f.set, key(&f.facts))
    }
    let mut best: Option<Found<A>> = None;
    let mut error = None;
    for wait in std::iter::once(None).chain(delays.iter().map(Some)) {
        if let Some(&d) = wait {
            sleep(d);
        }
        match choose(choice, order, enumerate) {
            Ok(f) => {
                if best.as_ref().is_none_or(|b| rank(&f) < rank(b)) {
                    best = Some(f);
                }
            }
            Err(e) => error = Some(e),
        }
        if best
            .as_ref()
            .is_some_and(|b| b.set == 0 && b.facts.device_type == wgpu::DeviceType::DiscreteGpu)
        {
            break;
        }
    }
    match (best, error) {
        (Some(mut f), _) => {
            // A CPU adapter is never pinned: it is what is left when no GPU is.
            if !f.facts.is_cpu() {
                f.source = AdapterPinSource::Probe;
            }
            Ok(f)
        }
        (None, Some(e)) => Err(e),
        (None, None) => Err(unavailable(
            choice,
            "noAdapter",
            format!("no GPU adapter for {choice:?}"),
        )),
    }
}

#[cfg(test)]
#[path = "open_tests.rs"]
mod tests;
