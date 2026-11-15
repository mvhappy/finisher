use std::cell::RefCell;
use std::collections::VecDeque;

use serde_json::json;
use wgpu::{Backend, Backends, DeviceType};

use super::*;
use crate::pick::tests::{AMD, MESA, MICROSOFT, RADEON_IGPU, RX9070XT, dual_amd_dx12, facts};

const RX: AdapterPin = AdapterPin {
    backend: Backend::Dx12,
    vendor: AMD,
    device: RX9070XT,
};

fn windows_auto() -> Vec<Backends> {
    vec![Backends::DX12, Backends::PRIMARY]
}

/// The reported machine on every backend: D3D12 (iGPU, dGPU, WARP) and Vulkan (iGPU, dGPU).
fn machine() -> Vec<AdapterFacts> {
    let mut all = dual_amd_dx12();
    all.push(facts(
        Backend::Vulkan,
        DeviceType::IntegratedGpu,
        AMD,
        RADEON_IGPU,
    ));
    all.push(facts(
        Backend::Vulkan,
        DeviceType::DiscreteGpu,
        AMD,
        RX9070XT,
    ));
    all
}

fn without_dgpu(list: Vec<AdapterFacts>) -> Vec<AdapterFacts> {
    list.into_iter().filter(|a| a.device != RX9070XT).collect()
}

/// An enumerator over scripted machines, one per call (the last repeats): each call lists the
/// script's adapters of the set asked for, and is recorded.
struct Script {
    machines: RefCell<VecDeque<Vec<AdapterFacts>>>,
    calls: RefCell<Vec<Backends>>,
}

impl Script {
    fn new(machines: Vec<Vec<AdapterFacts>>) -> Script {
        Script {
            machines: RefCell::new(machines.into()),
            calls: RefCell::new(Vec::new()),
        }
    }

    fn enumerate(&self, set: Backends) -> Vec<(AdapterFacts, AdapterFacts)> {
        self.calls.borrow_mut().push(set);
        let mut m = self.machines.borrow_mut();
        let list = if m.len() > 1 {
            m.pop_front().unwrap()
        } else {
            m.front().cloned().unwrap_or_default()
        };
        list.into_iter()
            .filter(|a| set.contains(Backends::from(a.backend)))
            .map(|a| (a.clone(), a))
            .collect()
    }

    fn calls(&self) -> Vec<Backends> {
        self.calls.borrow().clone()
    }
}

#[test]
fn auto_on_windows_enumerates_d3d12_alone_when_it_has_a_gpu() {
    let s = Script::new(vec![machine()]);
    let f = choose(AdapterChoice::Auto, &windows_auto(), &mut |b| {
        s.enumerate(b)
    })
    .unwrap();
    assert_eq!(s.calls(), [Backends::DX12], "Vulkan is never enumerated");
    assert_eq!((f.facts.backend, f.facts.device), (Backend::Dx12, RX9070XT));
    assert_eq!((f.seen, f.pick, f.set), (3, AdapterPick::PreferredType, 0));
    assert_eq!(f.source, AdapterPinSource::None);
}

#[test]
fn a_single_gpu_on_windows_is_only_one() {
    // One GPU and WARP on D3D12: `onlyOne` (it was unreachable with both sets in one list).
    let one = vec![
        facts(Backend::Dx12, DeviceType::DiscreteGpu, AMD, RX9070XT),
        facts(Backend::Dx12, DeviceType::Cpu, MICROSOFT, 0x8c),
        facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, RX9070XT),
    ];
    let s = Script::new(vec![one]);
    let f = choose(AdapterChoice::Auto, &windows_auto(), &mut |b| {
        s.enumerate(b)
    })
    .unwrap();
    assert_eq!((f.seen, f.pick), (2, AdapterPick::OnlyOne));
}

#[test]
fn a_set_with_only_warp_gives_way_to_the_next_set() {
    let list = vec![
        facts(Backend::Dx12, DeviceType::Cpu, MICROSOFT, 0x8c),
        facts(Backend::Vulkan, DeviceType::IntegratedGpu, AMD, RADEON_IGPU),
    ];
    let s = Script::new(vec![list.clone()]);
    let f = choose(AdapterChoice::Auto, &windows_auto(), &mut |b| {
        s.enumerate(b)
    })
    .unwrap();
    // The second set is what the first did not hold: D3D12 is not enumerated twice.
    assert_eq!(
        s.calls(),
        [Backends::DX12, Backends::PRIMARY - Backends::DX12]
    );
    assert_eq!((f.facts.backend, f.set, f.seen), (Backend::Vulkan, 1, 2));
    assert_eq!(f.pick, AdapterPick::OnlyOne);
    // WARP alone is still an adapter, after every set was read.
    let s = Script::new(vec![list[..1].to_vec()]);
    let f = choose(AdapterChoice::Auto, &windows_auto(), &mut |b| {
        s.enumerate(b)
    })
    .unwrap();
    assert_eq!((f.facts.vendor, f.seen, f.set), (MICROSOFT, 1, 0));
}

#[test]
fn software_and_a_named_backend() {
    let lavapipe = facts(Backend::Vulkan, DeviceType::Cpu, MESA, 0);
    let gpu = facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, RX9070XT);
    let s = Script::new(vec![vec![gpu.clone(), lavapipe.clone()]]);
    let order = AdapterChoice::Software.backends();
    let f = choose(AdapterChoice::Software, &order, &mut |b| s.enumerate(b)).unwrap();
    assert_eq!(
        (f.facts, f.pick, f.seen),
        (lavapipe, AdapterPick::Software, 2)
    );
    let s = Script::new(vec![vec![gpu.clone()]]);
    let e = choose(AdapterChoice::Software, &order, &mut |b| s.enumerate(b)).unwrap_err();
    assert_eq!(e.details["reason"], json!("noSoftwareAdapter"));
    let vk = AdapterChoice::Backend(Backends::VULKAN);
    let f = choose(vk, &vk.backends(), &mut |b| s.enumerate(b)).unwrap();
    assert_eq!((f.facts, f.pick), (gpu, AdapterPick::Forced));
    let s = Script::new(vec![vec![]]);
    let e = choose(AdapterChoice::Auto, &windows_auto(), &mut |b| {
        s.enumerate(b)
    })
    .unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("GPU_UNAVAILABLE", &json!("noAdapter"))
    );
}

/// The failure as the reviewer traced it: the D3D12 set lost the dGPU. Without a pin the
/// iGPU is chosen, and the report says so (`adaptersSeen` 2, not 3).
#[test]
fn without_a_pin_a_dropped_dgpu_draws_on_the_igpu_and_reports_it() {
    let s = Script::new(vec![without_dgpu(machine())]);
    let f = choose(AdapterChoice::Auto, &windows_auto(), &mut |b| {
        s.enumerate(b)
    })
    .unwrap();
    assert_eq!((f.facts.device, f.seen), (RADEON_IGPU, 2));
    assert_eq!(f.facts.device_type, DeviceType::IntegratedGpu);
}

#[test]
fn a_present_pin_is_chosen_at_once() {
    let s = Script::new(vec![machine()]);
    let mut slept = Vec::new();
    let f = choose_pinned(
        AdapterChoice::Auto,
        RX,
        &mut |b| s.enumerate(b),
        &mut |d| slept.push(d),
        &PIN_RETRY,
    )
    .unwrap();
    assert_eq!(s.calls(), [Backends::DX12], "only the pin's backend");
    assert_eq!(AdapterPin::of(&f.facts), RX);
    assert_eq!(
        (f.pick, f.source, f.seen),
        (AdapterPick::Pinned, AdapterPinSource::Env, 3)
    );
    assert!(slept.is_empty());
}

#[test]
fn a_missing_pin_is_enumerated_again_with_backoff_then_found() {
    let s = Script::new(vec![
        without_dgpu(machine()),
        without_dgpu(machine()),
        machine(),
    ]);
    let mut slept = Vec::new();
    let f = choose_pinned(
        AdapterChoice::Auto,
        RX,
        &mut |b| s.enumerate(b),
        &mut |d| slept.push(d),
        &PIN_RETRY,
    )
    .unwrap();
    assert_eq!(f.facts.device, RX9070XT);
    assert_eq!(slept, PIN_RETRY[..2]);
    assert_eq!(s.calls().len(), 3);
}

/// With a pin, a dGPU missing from every enumeration is refused: never the iGPU.
#[test]
fn a_pin_missing_from_every_attempt_is_adapter_missing() {
    let s = Script::new(vec![without_dgpu(machine())]);
    let mut slept = Vec::new();
    let e = choose_pinned(
        AdapterChoice::Auto,
        RX,
        &mut |b| s.enumerate(b),
        &mut |d| slept.push(d),
        &PIN_RETRY,
    )
    .unwrap_err();
    assert_eq!(slept, PIN_RETRY, "100, 200, 400 and 800 ms");
    assert_eq!(s.calls().len(), 5, "the first enumeration and four more");
    assert_eq!(e.code, "GPU_UNAVAILABLE");
    assert_eq!(
        e.details,
        json!({
            "reason": "adapterMissing",
            "wanted": "dx12:1002:7550",
            "seen": ["dx12:1002:13c0", "dx12:1414:8c"],
            "attempts": 5,
        })
    );
}

#[test]
fn the_probe_keeps_the_dgpu_when_one_enumeration_drops_it() {
    // The dGPU is missing from the first, the second or the third enumeration.
    for bad in 0..PROBE_ATTEMPTS {
        let script = (0..PROBE_ATTEMPTS)
            .map(|i| {
                if i == bad {
                    without_dgpu(machine())
                } else {
                    machine()
                }
            })
            .collect();
        let s = Script::new(script);
        let f = probe(
            AdapterChoice::Auto,
            &windows_auto(),
            PROBE_ATTEMPTS,
            &mut |b| s.enumerate(b),
        )
        .unwrap();
        assert_eq!(
            (f.facts.backend, f.facts.device),
            (Backend::Dx12, RX9070XT),
            "bad {bad}"
        );
        assert_eq!(f.source, AdapterPinSource::Probe);
        assert_eq!(f.seen, 3);
        // A discrete GPU of the first set ends the probe early.
        let want = if bad == 0 { 2 } else { 1 };
        assert_eq!(s.calls().len(), want, "bad {bad}");
    }
    // Without a discrete GPU the probe reads all three and keeps the best.
    let s = Script::new(vec![without_dgpu(machine())]);
    let f = probe(
        AdapterChoice::Auto,
        &windows_auto(),
        PROBE_ATTEMPTS,
        &mut |b| s.enumerate(b),
    )
    .unwrap();
    assert_eq!((f.facts.device, s.calls().len()), (RADEON_IGPU, 3));
    // Only WARP: chosen, never pinned.
    let warp = vec![facts(Backend::Dx12, DeviceType::Cpu, MICROSOFT, 0x8c)];
    let s = Script::new(vec![warp]);
    let f = probe(
        AdapterChoice::Auto,
        &windows_auto(),
        PROBE_ATTEMPTS,
        &mut |b| s.enumerate(b),
    )
    .unwrap();
    assert_eq!(
        (f.facts.vendor, f.source),
        (MICROSOFT, AdapterPinSource::None)
    );
    // No adapter at all: the error.
    let s = Script::new(vec![vec![]]);
    let e = probe(
        AdapterChoice::Auto,
        &windows_auto(),
        PROBE_ATTEMPTS,
        &mut |b| s.enumerate(b),
    )
    .unwrap_err();
    assert_eq!(e.details["reason"], json!("noAdapter"));
}
