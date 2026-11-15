//! The adapter choice within one enumeration of one backend set (spec §5.2), as a pure function
//! of what wgpu listed. [`crate::open`] decides which sets are enumerated and in what order
//! (one at a time, the first with a GPU wins), and the pin; this orders the adapters of the set
//! it settled on by a total key, so equals never fall back on the driver's enumeration order.

use fin_core::events::payloads::AdapterPick;

use crate::device::AdapterChoice;
use crate::pin::AdapterPin;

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

impl AdapterFacts {
    /// A CPU adapter (lavapipe, WARP).
    pub fn is_cpu(&self) -> bool {
        self.device_type == wgpu::DeviceType::Cpu
    }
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
pub(crate) fn type_rank(t: wgpu::DeviceType) -> u8 {
    match t {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::Cpu => 4,
    }
}

/// The total order, smallest first: the device type, then PCI vendor id, device id, backend
/// and name.
pub(crate) type Key<'a> = (u8, u32, u32, u8, &'a str);

pub(crate) fn key(a: &AdapterFacts) -> Key<'_> {
    (
        type_rank(a.device_type),
        a.vendor,
        a.device,
        a.backend as u8,
        a.name.as_str(),
    )
}

/// The adapter `choice` draws on among `adapters`, one enumeration (`None`: none qualifies).
///
/// `software` keeps only CPU adapters. Otherwise a list with a GPU keeps only its GPUs (WARP
/// and lavapipe are the fallback, never a runner-up), and they are ordered by [`key`]. Two
/// adapters that both report `DiscreteGpu` (a driver can misreport an iGPU) fall to the PCI
/// vendor id, then the *lower* device id: a documented tie-break, not a guess at which is
/// faster. `FIN_GPU_ADAPTER` is what settles such a machine (`pick: pinned`).
pub fn pick(adapters: &[AdapterFacts], choice: AdapterChoice) -> Option<Pick> {
    let software = choice == AdapterChoice::Software;
    let any_gpu = adapters.iter().any(|a| !a.is_cpu());
    let mut ranked: Vec<(Key<'_>, usize)> = adapters
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            if software || !any_gpu {
                a.is_cpu()
            } else {
                !a.is_cpu()
            }
        })
        .map(|(i, a)| (key(a), i))
        .collect();
    ranked.sort();
    let (best, index) = *ranked.first()?;
    let reason = match (choice, ranked.get(1)) {
        (AdapterChoice::Software, _) => AdapterPick::Software,
        (AdapterChoice::Backend(_), _) => AdapterPick::Forced,
        (AdapterChoice::Auto, None) => AdapterPick::OnlyOne,
        (AdapterChoice::Auto, Some((next, _))) if best.0 != next.0 => AdapterPick::PreferredType,
        (AdapterChoice::Auto, Some(_)) => AdapterPick::TieBreak,
    };
    Some(Pick { index, reason })
}

/// The adapter `pin` names among `adapters` (`None`: it is not there). Two adapters of one
/// identity (two identical cards) fall to [`key`].
pub fn pick_pinned(adapters: &[AdapterFacts], pin: AdapterPin) -> Option<Pick> {
    let index = adapters
        .iter()
        .enumerate()
        .filter(|(_, a)| pin.matches(a))
        .min_by(|(_, a), (_, b)| key(a).cmp(&key(b)))?
        .0;
    Some(Pick {
        index,
        reason: AdapterPick::Pinned,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use wgpu::{Backend, Backends, DeviceType};

    pub const AMD: u32 = 0x1002;
    pub const NVIDIA: u32 = 0x10de;
    /// Mesa's lavapipe reports the Mesa vendor id.
    pub const MESA: u32 = 0x10005;
    /// WARP's PCI vendor id (Microsoft).
    pub const MICROSOFT: u32 = 0x1414;
    /// The reported machine's RX 9070 XT and Radeon iGPU.
    pub const RX9070XT: u32 = 0x7550;
    pub const RADEON_IGPU: u32 = 0x13c0;

    pub fn facts(
        backend: Backend,
        device_type: DeviceType,
        vendor: u32,
        device: u32,
    ) -> AdapterFacts {
        AdapterFacts {
            backend,
            device_type,
            vendor,
            device,
            name: format!("{backend:?} {device_type:?} {vendor:x}:{device:x}"),
        }
    }

    /// The reported machine's D3D12 set: the iGPU, the RX 9070 XT and WARP.
    pub fn dual_amd_dx12() -> Vec<AdapterFacts> {
        vec![
            facts(Backend::Dx12, DeviceType::IntegratedGpu, AMD, RADEON_IGPU),
            facts(Backend::Dx12, DeviceType::DiscreteGpu, AMD, RX9070XT),
            facts(Backend::Dx12, DeviceType::Cpu, MICROSOFT, 0x8c),
        ]
    }

    #[test]
    fn discrete_wins_over_integrated_in_either_order() {
        let integrated = facts(Backend::Vulkan, DeviceType::IntegratedGpu, AMD, RADEON_IGPU);
        let discrete = facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, RX9070XT);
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
        let mut adapters = dual_amd_dx12();
        for rotation in 0..adapters.len() {
            adapters.rotate_left(1);
            for list in [adapters.clone(), adapters.iter().rev().cloned().collect()] {
                let p = pick(&list, AdapterChoice::Auto).unwrap();
                assert_eq!(
                    (list[p.index].device_type, list[p.index].device),
                    (DeviceType::DiscreteGpu, RX9070XT),
                    "rotation {rotation}: {list:?}"
                );
                assert_eq!(p.reason, AdapterPick::PreferredType);
            }
        }
    }

    /// The failure the reviewer traced (wgpu-hal's D3D12 enumeration drops an adapter whose
    /// device creation fails): without the RX 9070 XT the set's best is the iGPU, and the
    /// report says so (over nothing but WARP, which is no runner-up, it is `onlyOne`).
    #[test]
    fn a_dropped_discrete_gpu_leaves_the_igpu_and_says_so() {
        let list: Vec<AdapterFacts> = dual_amd_dx12()
            .into_iter()
            .filter(|a| a.device != RX9070XT)
            .collect();
        let p = pick(&list, AdapterChoice::Auto).unwrap();
        assert_eq!(list[p.index].device, RADEON_IGPU);
        assert_eq!(p.reason, AdapterPick::OnlyOne, "WARP is no runner-up");
        // The pin refuses instead of drawing on the iGPU.
        let pin = AdapterPin {
            backend: Backend::Dx12,
            vendor: AMD,
            device: RX9070XT,
        };
        assert_eq!(pick_pinned(&list, pin), None);
        let all = dual_amd_dx12();
        let p = pick_pinned(&all, pin).unwrap();
        assert_eq!(
            (all[p.index].device, p.reason),
            (RX9070XT, AdapterPick::Pinned)
        );
    }

    /// Both report `DiscreteGpu` (a misreported iGPU): PCI vendor id, then the lower device id
    /// wins, whatever the order. On the reported machine that would be the iGPU (0x13c0 <
    /// 0x7550), which is why the host pins the probe's choice.
    #[test]
    fn two_discrete_gpus_tie_break_on_vendor_then_the_lower_device_id() {
        let a = facts(Backend::Vulkan, DeviceType::DiscreteGpu, NVIDIA, 0x2684);
        let b = facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, RX9070XT);
        let c = facts(Backend::Vulkan, DeviceType::DiscreteGpu, AMD, RADEON_IGPU);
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
        let p = pick(&[vk.clone(), gl.clone()], AdapterChoice::Auto).unwrap();
        assert_eq!(p.index, 1);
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
        let list = dual_amd_dx12();
        let p = pick(&list, AdapterChoice::Software).unwrap();
        assert_eq!(list[p.index].vendor, MICROSOFT);
        // No CPU adapter: none, though there is a GPU.
        assert_eq!(pick(&[gpu], AdapterChoice::Software), None);
    }

    #[test]
    fn integrated_without_a_discrete_gpu_and_cpu_only_as_a_fallback() {
        let list = [
            facts(Backend::Vulkan, DeviceType::Cpu, MESA, 0),
            facts(Backend::Vulkan, DeviceType::VirtualGpu, 0x1af4, 0x1050),
            facts(Backend::Vulkan, DeviceType::IntegratedGpu, 0x8086, 0x46a6),
        ];
        let p = pick(&list, AdapterChoice::Auto).unwrap();
        assert_eq!((p.index, p.reason), (2, AdapterPick::PreferredType));
        // A virtual GPU over lavapipe, which is no runner-up.
        let p = pick(&list[..2], AdapterChoice::Auto).unwrap();
        assert_eq!((p.index, p.reason), (1, AdapterPick::OnlyOne));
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
}
