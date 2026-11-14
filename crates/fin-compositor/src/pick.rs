//! The adapter choice (spec §5.2), as a pure function of what wgpu enumerated. wgpu's own
//! `request_adapter(HighPerformance)` sorts by device type only, keeping the enumeration order
//! among equals, and that order is the driver's: a machine with two GPUs could draw on either
//! from one process to the next, and two GPUs differ in the last bit. [`pick`] orders every
//! adapter by a total key instead, so the same machine always draws on the same adapter.

use fin_core::events::payloads::AdapterPick;

use crate::device::AdapterChoice;

/// What the choice reads of an adapter (`wgpu::AdapterInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterFacts {
    pub backend: wgpu::Backend,
    pub device_type: wgpu::DeviceType,
    /// The PCI vendor id.
    pub vendor: u32,
    /// The PCI device id.
    pub device: u32,
    pub name: String,
}

impl From<&wgpu::AdapterInfo> for AdapterFacts {
    fn from(info: &wgpu::AdapterInfo) -> AdapterFacts {
        AdapterFacts {
            backend: info.backend,
            device_type: info.device_type,
            vendor: info.vendor,
            device: info.device,
            name: info.name.clone(),
        }
    }
}

/// The chosen adapter's index in the enumerated list, and why it won.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub index: usize,
    pub reason: AdapterPick,
}

/// Discrete first, then integrated, virtual, an unknown type and last a CPU adapter.
fn type_rank(t: wgpu::DeviceType) -> u8 {
    match t {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::Cpu => 4,
    }
}

/// The adapter `choice` draws on among `adapters` (`None`: no adapter qualifies, which is
/// `GPU_UNAVAILABLE`).
pub fn pick(adapters: &[AdapterFacts], choice: AdapterChoice) -> Option<Pick> {
    pick_in(adapters, choice, &choice.backends())
}

/// [`pick`] with the backend sets `order` in place of `choice.backends()` (the sets differ by
/// OS; the tests try each OS's).
///
/// The key, smallest first: a GPU before a CPU adapter (a set that only has WARP gives way to
/// the next set's GPU), the first set of `order` holding the backend, the device type, then
/// PCI vendor id, device id, backend and name, so equals never fall back on the enumeration
/// order. `software` keeps only CPU adapters.
pub fn pick_in(
    adapters: &[AdapterFacts],
    choice: AdapterChoice,
    order: &[wgpu::Backends],
) -> Option<Pick> {
    type Key<'a> = (bool, usize, u8, u32, u32, u8, &'a str);
    let mut ranked: Vec<(Key<'_>, usize)> = adapters
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            choice != AdapterChoice::Software || a.device_type == wgpu::DeviceType::Cpu
        })
        .filter_map(|(i, a)| {
            let set = order
                .iter()
                .position(|s| s.contains(wgpu::Backends::from(a.backend)))?;
            let cpu = a.device_type == wgpu::DeviceType::Cpu;
            let key = (
                cpu,
                set,
                type_rank(a.device_type),
                a.vendor,
                a.device,
                a.backend as u8,
                a.name.as_str(),
            );
            Some((key, i))
        })
        .collect();
    ranked.sort();
    let (best, index) = *ranked.first()?;
    let reason = match (choice, ranked.get(1)) {
        (AdapterChoice::Software, _) => AdapterPick::Software,
        (AdapterChoice::Backend(_), _) => AdapterPick::Forced,
        (AdapterChoice::Auto, None) => AdapterPick::OnlyOne,
        (AdapterChoice::Auto, Some((next, _))) => {
            // The first part of the key that differs from the runner-up's.
            if best.0 != next.0 {
                AdapterPick::PreferredType
            } else if best.1 != next.1 {
                AdapterPick::PreferredBackend
            } else if best.2 != next.2 {
                AdapterPick::PreferredType
            } else {
                AdapterPick::TieBreak
            }
        }
    };
    Some(Pick { index, reason })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::{Backend, Backends, DeviceType};

    const AMD: u32 = 0x1002;
    const NVIDIA: u32 = 0x10de;
    /// Mesa's lavapipe reports the Mesa vendor id.
    const MESA: u32 = 0x10005;
    /// WARP's PCI vendor id (Microsoft).
    const MICROSOFT: u32 = 0x1414;

    fn facts(backend: Backend, device_type: DeviceType, vendor: u32, device: u32) -> AdapterFacts {
        AdapterFacts {
            backend,
            device_type,
            vendor,
            device,
            name: format!("{backend:?} {device_type:?} {vendor:x}:{device:x}"),
        }
    }

    /// The reported machine: an RX 9070 XT and an AMD Radeon iGPU, both on D3D12 and Vulkan,
    /// and WARP.
    fn dual_amd() -> Vec<AdapterFacts> {
        vec![
            facts(Backend::Dx12, DeviceType::IntegratedGpu, AMD, 0x13c0),
            facts(Backend::Dx12, DeviceType::DiscreteGpu, AMD, 0x7550),
            facts(Backend::Dx12, DeviceType::Cpu, MICROSOFT, 0x8c),
            facts(Backend::Vulkan, DeviceType::IntegratedGpu, AMD, 0x13c0),
            facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, 0x7550),
        ]
    }

    fn windows_auto() -> Vec<Backends> {
        vec![Backends::DX12, Backends::PRIMARY]
    }

    #[test]
    fn discrete_wins_over_integrated_in_either_order() {
        let integrated = facts(Backend::Vulkan, DeviceType::IntegratedGpu, AMD, 0x13c0);
        let discrete = facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, 0x7550);
        let forward = [integrated.clone(), discrete.clone()];
        let backward = [discrete, integrated];
        let want = Pick {
            index: 1,
            reason: AdapterPick::PreferredType,
        };
        assert_eq!(pick(&forward, AdapterChoice::Auto), Some(want));
        assert_eq!(
            pick(&backward, AdapterChoice::Auto),
            Some(Pick { index: 0, ..want })
        );
    }

    #[test]
    fn the_reported_machine_draws_on_the_discrete_gpu_whatever_the_order() {
        let mut adapters = dual_amd();
        for rotation in 0..adapters.len() {
            adapters.rotate_left(1);
            for list in [adapters.clone(), adapters.iter().rev().cloned().collect()] {
                let p = pick_in(&list, AdapterChoice::Auto, &windows_auto()).unwrap();
                let chosen = &list[p.index];
                assert_eq!(
                    (chosen.backend, chosen.device_type, chosen.device),
                    (Backend::Dx12, DeviceType::DiscreteGpu, 0x7550),
                    "rotation {rotation}: {list:?}"
                );
                assert_eq!(p.reason, AdapterPick::PreferredType);
            }
        }
    }

    #[test]
    fn two_discrete_gpus_tie_break_on_vendor_then_device() {
        let a = facts(Backend::Vulkan, DeviceType::DiscreteGpu, NVIDIA, 0x2684);
        let b = facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, 0x7550);
        let c = facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, 0x744c);
        for list in [
            vec![a.clone(), b.clone(), c.clone()],
            vec![c.clone(), a.clone(), b.clone()],
            vec![b.clone(), c.clone(), a.clone()],
        ] {
            let p = pick(&list, AdapterChoice::Auto).unwrap();
            assert_eq!(
                list[p.index], c,
                "AMD before NVIDIA, then the lower device id"
            );
            assert_eq!(p.reason, AdapterPick::TieBreak);
        }
        // Equal ids and backend (one GPU, two drivers) fall to the name.
        let mut gl = c.clone();
        gl.name = "a".into();
        let mut vk = c;
        vk.name = "b".into();
        assert_eq!(
            pick(&[vk.clone(), gl.clone()], AdapterChoice::Auto)
                .unwrap()
                .index,
            1
        );
        assert_eq!(pick(&[gl, vk], AdapterChoice::Auto).unwrap().index, 0);
    }

    #[test]
    fn software_takes_the_cpu_adapter() {
        let lavapipe = facts(Backend::Vulkan, DeviceType::Cpu, MESA, 0);
        let gpu = facts(Backend::Vulkan, DeviceType::DiscreteGpu, NVIDIA, 0x2684);
        for list in [
            vec![gpu.clone(), lavapipe.clone()],
            vec![lavapipe.clone(), gpu.clone()],
        ] {
            let p = pick(&list, AdapterChoice::Software).unwrap();
            assert_eq!(list[p.index], lavapipe);
            assert_eq!(p.reason, AdapterPick::Software);
        }
        // WARP on the reported machine.
        let list = dual_amd();
        let p = pick_in(&list, AdapterChoice::Software, &[Backends::PRIMARY]).unwrap();
        assert_eq!(list[p.index].vendor, MICROSOFT);
        // No CPU adapter: none, though there is a GPU.
        assert_eq!(pick(&[gpu], AdapterChoice::Software), None);
    }

    #[test]
    fn integrated_without_a_discrete_gpu() {
        let list = [
            facts(Backend::Vulkan, DeviceType::Cpu, MESA, 0),
            facts(Backend::Vulkan, DeviceType::VirtualGpu, 0x1af4, 0x1050),
            facts(Backend::Vulkan, DeviceType::IntegratedGpu, 0x8086, 0x46a6),
        ];
        let p = pick(&list, AdapterChoice::Auto).unwrap();
        assert_eq!((p.index, p.reason), (2, AdapterPick::PreferredType));
        // Then virtual, then CPU.
        assert_eq!(pick(&list[..2], AdapterChoice::Auto).unwrap().index, 1);
        let p = pick(&list[..1], AdapterChoice::Auto).unwrap();
        assert_eq!((p.index, p.reason), (0, AdapterPick::OnlyOne));
    }

    #[test]
    fn no_adapter_is_none() {
        for choice in [
            AdapterChoice::Auto,
            AdapterChoice::Software,
            AdapterChoice::Backend(Backends::VULKAN),
        ] {
            assert_eq!(pick(&[], choice), None, "{choice:?}");
        }
    }

    #[test]
    fn the_backend_order_is_honoured() {
        let dx12_igpu = facts(Backend::Dx12, DeviceType::IntegratedGpu, AMD, 0x13c0);
        let vulkan_dgpu = facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, 0x7550);
        let warp = facts(Backend::Dx12, DeviceType::Cpu, MICROSOFT, 0x8c);
        // `auto` on Windows: a D3D12 GPU before any Vulkan one (FXC, spec §5.2)...
        let list = [vulkan_dgpu.clone(), dx12_igpu];
        let p = pick_in(&list, AdapterChoice::Auto, &windows_auto()).unwrap();
        assert_eq!((p.index, p.reason), (1, AdapterPick::PreferredBackend));
        // ...but a set with only WARP gives way to the next set's GPU.
        let list = [warp.clone(), vulkan_dgpu.clone()];
        let p = pick_in(&list, AdapterChoice::Auto, &windows_auto()).unwrap();
        assert_eq!((p.index, p.reason), (1, AdapterPick::PreferredType));
        // WARP alone is still an adapter.
        let p = pick_in(&[warp], AdapterChoice::Auto, &windows_auto()).unwrap();
        assert_eq!((p.index, p.reason), (0, AdapterPick::OnlyOne));
        // A named backend keeps to it, even over a better GPU elsewhere.
        let lavapipe = facts(Backend::Vulkan, DeviceType::Cpu, MESA, 0);
        let metal = facts(Backend::Metal, DeviceType::IntegratedGpu, 0x106b, 0);
        let list = [metal, lavapipe];
        let p = pick(&list, AdapterChoice::Backend(Backends::VULKAN)).unwrap();
        assert_eq!((p.index, p.reason), (1, AdapterPick::Forced));
        // Backends outside every set never qualify.
        assert_eq!(
            pick(&list[..1], AdapterChoice::Backend(Backends::DX12)),
            None
        );
    }
}
