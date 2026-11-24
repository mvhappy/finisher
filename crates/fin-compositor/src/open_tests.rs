use std::cell::RefCell;
use std::collections::VecDeque;

use serde_json::json;
use wgpu::{Backend, Backends, DeviceType};

use super::*;
use crate::pick::tests::{
    AMD, MESA, MICROSOFT, NVIDIA, RADEON_IGPU, RX9070XT, dual_amd_dx12, facts,
};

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
            &mut |b| s.enumerate(b),
            &mut |_| {},
            &PROBE_WAIT,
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
        &mut |b| s.enumerate(b),
        &mut |_| {},
        &PROBE_WAIT,
    )
    .unwrap();
    assert_eq!((f.facts.device, s.calls().len()), (RADEON_IGPU, 3));
    // Only WARP: chosen, never pinned.
    let warp = vec![facts(Backend::Dx12, DeviceType::Cpu, MICROSOFT, 0x8c)];
    let s = Script::new(vec![warp]);
    let f = probe(
        AdapterChoice::Auto,
        &windows_auto(),
        &mut |b| s.enumerate(b),
        &mut |_| {},
        &PROBE_WAIT,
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
        &mut |b| s.enumerate(b),
        &mut |_| {},
        &PROBE_WAIT,
    )
    .unwrap_err();
    assert_eq!(e.details["reason"], json!("noAdapter"));
}

/// S2: the probe's enumerations are spaced (100 ms, then 200 ms), so a drop correlated with load
/// is not met three times back to back; a first-set discrete GPU still ends it without a wait.
#[test]
fn the_probe_waits_between_its_enumerations() {
    let cases: [(Vec<Vec<AdapterFacts>>, &[Duration]); 3] = [
        (vec![machine()], &[]),
        (vec![without_dgpu(machine()), machine()], &PROBE_WAIT[..1]),
        (vec![without_dgpu(machine())], &PROBE_WAIT),
    ];
    for (script, want) in cases {
        let s = Script::new(script);
        let mut slept = Vec::new();
        probe(
            AdapterChoice::Auto,
            &windows_auto(),
            &mut |b| s.enumerate(b),
            &mut |d| slept.push(d),
            &PROBE_WAIT,
        )
        .unwrap();
        assert_eq!(slept, want);
        assert_eq!(s.calls().len(), want.len() + 1);
    }
    assert_eq!(
        PROBE_WAIT,
        [Duration::from_millis(100), Duration::from_millis(200)]
    );
    assert_eq!(PROBE_ATTEMPTS, 3);
}

/// O2: a discrete GPU of a later set beats an integrated one of the first: an attempt whose
/// D3D12 enumeration kept only the iGPU cannot outrank one where D3D12 lost both GPUs and
/// Vulkan listed the dGPU.
#[test]
fn the_probe_ranks_a_discrete_gpu_before_the_backend_set() {
    let warp = facts(Backend::Dx12, DeviceType::Cpu, MICROSOFT, 0x8c);
    let igpu = facts(Backend::Dx12, DeviceType::IntegratedGpu, AMD, RADEON_IGPU);
    let vulkan = vec![
        facts(Backend::Vulkan, DeviceType::IntegratedGpu, AMD, RADEON_IGPU),
        facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, RX9070XT),
    ];
    let d3d12_igpu: Vec<AdapterFacts> = [vec![igpu, warp.clone()], vulkan.clone()].concat();
    let d3d12_warp: Vec<AdapterFacts> = [vec![warp], vulkan].concat();
    // One enumerate call per set: attempt 1 (D3D12: iGPU), attempt 2 (D3D12: WARP only, then
    // Vulkan: both GPUs), attempt 3 (D3D12: iGPU).
    let s = Script::new(vec![
        d3d12_igpu.clone(),
        d3d12_warp.clone(),
        d3d12_warp,
        d3d12_igpu,
    ]);
    let f = probe(
        AdapterChoice::Auto,
        &windows_auto(),
        &mut |b| s.enumerate(b),
        &mut |_| {},
        &PROBE_WAIT,
    )
    .unwrap();
    assert_eq!(
        (f.facts.backend, f.facts.device, f.set),
        (Backend::Vulkan, RX9070XT, 1)
    );
    assert_eq!(f.source, AdapterPinSource::Probe);
    assert_eq!(s.calls().len(), 4);
}

/// A Linux machine's Vulkan adapters: a discrete NVIDIA GPU and lavapipe.
fn nvidia_and_lavapipe() -> Vec<AdapterFacts> {
    vec![
        facts(Backend::Vulkan, DeviceType::DiscreteGpu, NVIDIA, 0x2684),
        facts(Backend::Vulkan, DeviceType::Cpu, MESA, 0),
    ]
}

/// A device opener that refuses every GPU (as a confined worker's NVIDIA driver does with
/// `/dev/nvidia*` denied) and records what it was asked to open.
fn gpu_denied(
    asked: &RefCell<Vec<DeviceType>>,
) -> impl FnMut(&AdapterFacts) -> Result<u32, String> + '_ {
    move |a: &AdapterFacts| {
        asked.borrow_mut().push(a.device_type);
        if a.is_cpu() {
            Ok(a.device)
        } else {
            Err(format!("no device on {:#x}", a.vendor))
        }
    }
}

/// #424: under `auto` without a pin, a GPU that enumerates but gives no device falls back to
/// the software adapter of the same enumeration, and the pick says so (`softwareFallback`).
#[test]
fn auto_falls_back_to_software_when_the_gpu_gives_no_device() {
    let s = Script::new(vec![nvidia_and_lavapipe()]);
    let found = choose(AdapterChoice::Auto, &[Backends::PRIMARY], &mut |b| {
        s.enumerate(b)
    })
    .unwrap();
    assert_eq!(found.facts.vendor, NVIDIA);
    let asked = RefCell::new(Vec::new());
    let (f, device) = open_device(found, &mut gpu_denied(&asked)).unwrap();
    assert_eq!(*asked.borrow(), [DeviceType::DiscreteGpu, DeviceType::Cpu]);
    assert_eq!((f.facts.vendor, device), (MESA, 0));
    assert_eq!(f.pick, AdapterPick::SoftwareFallback);
    assert_eq!(f.source, AdapterPinSource::None);
    assert_eq!(f.seen, 2);
    let note = f.fallback.as_deref().unwrap();
    assert!(note.contains("no device on 0x10de"), "{note}");
}

/// The probe's GPU (`pinSource: probe`) that gives no device falls back too, and the software
/// adapter it lands on is never pinned.
#[test]
fn a_probed_gpu_that_gives_no_device_falls_back_unpinned() {
    let s = Script::new(vec![nvidia_and_lavapipe()]);
    let found = probe(
        AdapterChoice::Auto,
        &[Backends::PRIMARY],
        &mut |b| s.enumerate(b),
        &mut |_| {},
        &PROBE_WAIT,
    )
    .unwrap();
    assert_eq!(found.source, AdapterPinSource::Probe);
    let asked = RefCell::new(Vec::new());
    let (f, _) = open_device(found, &mut gpu_denied(&asked)).unwrap();
    assert_eq!(
        (f.facts.vendor, f.pick, f.source),
        (MESA, AdapterPick::SoftwareFallback, AdapterPinSource::None)
    );
}

/// An explicit choice keeps failing: a named backend or a pin never draws on another adapter,
/// and `auto` with no software adapter has nothing to fall back to.
#[test]
fn explicit_choices_and_a_missing_software_adapter_do_not_fall_back() {
    let nvidia = AdapterPin {
        backend: Backend::Vulkan,
        vendor: NVIDIA,
        device: 0x2684,
    };
    let s = Script::new(vec![nvidia_and_lavapipe()]);
    let forced = choose(
        AdapterChoice::Backend(Backends::VULKAN),
        &[Backends::VULKAN],
        &mut |b| s.enumerate(b),
    )
    .unwrap();
    let pinned = choose_pinned(
        AdapterChoice::Auto,
        nvidia,
        &mut |b| s.enumerate(b),
        &mut |_| {},
        &PIN_RETRY,
    )
    .unwrap();
    let gpu_only = Script::new(vec![vec![nvidia_and_lavapipe()[0].clone()]]);
    let alone = choose(AdapterChoice::Auto, &[Backends::PRIMARY], &mut |b| {
        gpu_only.enumerate(b)
    })
    .unwrap();
    for (name, found, source) in [
        ("forced", forced, AdapterPinSource::None),
        ("pinned", pinned, AdapterPinSource::Env),
        ("no software adapter", alone, AdapterPinSource::None),
    ] {
        let asked = RefCell::new(Vec::new());
        let e = open_device(found, &mut gpu_denied(&asked)).unwrap_err();
        assert_eq!(*asked.borrow(), [DeviceType::DiscreteGpu], "{name}");
        assert_eq!(e.source, source, "{name}");
        assert!(
            e.error.contains("no device on 0x10de"),
            "{name}: {}",
            e.error
        );
    }
}
