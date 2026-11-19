//! A scripted DXGI/D3D11 video fake for `d3d11va`'s device logic (6B-2 Task 11), on every OS:
//! adapters with listed decoder profiles and formats, decoder configs up to a size, WARP's
//! refusal, an event query that completes, never completes or loses the device, and a staging
//! texture with a padded pitch filled with [`sample`]'s pattern. Every question asked is logged
//! ([`Query`]). The device is `Send`, as the `windows` crate's D3D11 interfaces are.

use std::sync::{Arc, Mutex, PoisonError};

use fin_core::CoreError;

use crate::d3d11va::{
    AdapterInfo, ArrayPlan, DXVA_NO_ENCRYPT, DecoderConfigDesc, DeviceHost, Guid, Mapped,
    VideoDevice, hr_error,
};
use crate::stateless::SurfaceFormat;

/// One question or command the fake received, with the adapter's LUID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Query {
    Open(u64),
    Profiles(u64),
    Format(u64, Guid, SurfaceFormat),
    Configs(u64, Guid, (u32, u32), SurfaceFormat),
    CreateArray(u64, ArrayPlan),
    DropArray(u64),
    CopyOut(u64, u32),
    Map(u64),
}

impl Query {
    /// The decoder profile the query names, if any.
    pub fn profile(&self) -> Option<Guid> {
        match self {
            Query::Format(_, g, _) | Query::Configs(_, g, ..) => Some(*g),
            Query::CreateArray(_, p) => Some(p.profile.guid()),
            _ => None,
        }
    }
}

/// One scripted adapter.
#[derive(Debug, Clone)]
pub struct FakeAdapter {
    pub info: AdapterInfo,
    pub profiles: Vec<(Guid, Vec<SurfaceFormat>)>,
    pub configs: Vec<DecoderConfigDesc>,
    pub max_size: (u32, u32),
    pub refuses_video: bool,
    pub copy_never_done: bool,
    pub removed_on_copy: bool,
}

impl FakeAdapter {
    /// A hardware GPU listing nothing yet, with one clear raw config up to 8192 × 4352.
    pub fn gpu(luid: u64, vendor_id: u32, device_id: u32) -> FakeAdapter {
        FakeAdapter {
            info: AdapterInfo {
                luid,
                vendor_id,
                device_id,
                software: false,
                driver_major: Some(32),
            },
            profiles: Vec::new(),
            configs: vec![DecoderConfigDesc {
                index: 0,
                bitstream_raw: 1,
                encryption: DXVA_NO_ENCRYPT,
                min_surfaces: 0,
            }],
            max_size: (8192, 4352),
            refuses_video: false,
            copy_never_done: false,
            removed_on_copy: false,
        }
    }

    /// WARP (Microsoft Basic Render Driver): refuses a video device.
    pub fn warp(luid: u64) -> FakeAdapter {
        let mut a = FakeAdapter::gpu(luid, 0x1414, 0x008c);
        a.info.software = true;
        a.refuses_video = true;
        a
    }

    pub fn listing(mut self, profile: Guid, formats: &[SurfaceFormat]) -> FakeAdapter {
        self.profiles.push((profile, formats.to_vec()));
        self
    }

    pub fn configs(mut self, configs: Vec<DecoderConfigDesc>) -> FakeAdapter {
        self.configs = configs;
        self
    }

    pub fn max_size(mut self, size: (u32, u32)) -> FakeAdapter {
        self.max_size = size;
        self
    }

    pub fn copy_never_done(mut self) -> FakeAdapter {
        self.copy_never_done = true;
        self
    }

    pub fn removed_on_copy(mut self) -> FakeAdapter {
        self.removed_on_copy = true;
        self
    }
}

#[derive(Debug, Default)]
struct State {
    log: Vec<Query>,
    arrays: Vec<ArrayPlan>,
    live: usize,
}

type Shared = Arc<Mutex<State>>;

fn with<T>(s: &Shared, f: impl FnOnce(&mut State) -> T) -> T {
    f(&mut s.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The fake DXGI: adapters in order, an optional default, the shared log.
pub struct FakeHost {
    adapters: Vec<FakeAdapter>,
    default: Option<u64>,
    state: Shared,
}

impl FakeHost {
    pub fn new(adapters: Vec<FakeAdapter>) -> FakeHost {
        FakeHost {
            adapters,
            default: None,
            state: Shared::default(),
        }
    }

    /// The adapter a session naming none uses.
    pub fn with_default(mut self, luid: u64) -> FakeHost {
        self.default = Some(luid);
        self
    }

    pub fn log(&self) -> Vec<Query> {
        with(&self.state, |s| s.log.clone())
    }

    /// The adapters a video device was opened on, in order.
    pub fn opened(&self) -> Vec<u64> {
        self.log()
            .iter()
            .filter_map(|q| match q {
                Query::Open(l) => Some(*l),
                _ => None,
            })
            .collect()
    }

    /// Every texture array made, in order.
    pub fn arrays(&self) -> Vec<ArrayPlan> {
        with(&self.state, |s| s.arrays.clone())
    }

    /// Texture arrays alive now.
    pub fn live_arrays(&self) -> usize {
        with(&self.state, |s| s.live)
    }
}

impl DeviceHost for FakeHost {
    type Device = FakeDevice;

    fn adapters(&self) -> Result<Vec<AdapterInfo>, CoreError> {
        Ok(self.adapters.iter().map(|a| a.info).collect())
    }

    fn default_adapter(&self) -> Option<u64> {
        self.default
    }

    fn open(&self, luid: u64) -> Result<Option<FakeDevice>, CoreError> {
        with(&self.state, |s| s.log.push(Query::Open(luid)));
        let a = self.adapters.iter().find(|a| a.info.luid == luid);
        Ok(a.filter(|a| !a.refuses_video).map(|a| FakeDevice {
            adapter: a.clone(),
            state: self.state.clone(),
            array: None,
            polls: 0,
        }))
    }
}

/// A fake video device (`Send`).
pub struct FakeDevice {
    adapter: FakeAdapter,
    state: Shared,
    array: Option<ArrayPlan>,
    polls: u32,
}

impl FakeDevice {
    /// A device outside any host (its own log).
    pub fn standalone(adapter: FakeAdapter) -> FakeDevice {
        FakeDevice {
            adapter,
            state: Shared::default(),
            array: None,
            polls: 0,
        }
    }

    fn luid(&self) -> u64 {
        self.adapter.info.luid
    }

    fn log(&self, q: Query) {
        with(&self.state, |s| s.log.push(q));
    }
}

/// The fake's sample at (`x`, `y`) of `plane` (0 luma, 1 interleaved chroma) in slice
/// `slice`: 8-bit for NV12, a 10-bit value in the top bits (low 6 bits zero) for P010.
pub fn sample(format: SurfaceFormat, slice: u32, plane: u8, x: u32, y: u32) -> u16 {
    let v = x * 7 + y * 13 + slice * 31 + u32::from(plane) * 101;
    match format {
        SurfaceFormat::Nv12 => (v % 256) as u16,
        SurfaceFormat::P010 => ((v % 1024) << 6) as u16,
    }
}

/// The staging texture's bytes for `slice` of `plan`: a pitch past the row, padding 0xEE,
/// and P010 low bits a driver might leave set.
fn staging(plan: &ArrayPlan, slice: u32) -> (Vec<u8>, usize) {
    let bps = if plan.format == SurfaceFormat::P010 {
        2
    } else {
        1
    };
    let pitch = (plan.width as usize * bps).next_multiple_of(256) + 256;
    let rows = plan.height as usize + (plan.height as usize).div_ceil(2);
    let mut bytes = vec![0xEE; pitch * rows];
    for row in 0..rows {
        let (plane, y) = if row < plan.height as usize {
            (0, row)
        } else {
            (1, row - plan.height as usize)
        };
        for x in 0..plan.width {
            let at = row * pitch + x as usize * bps;
            let s = sample(plan.format, slice, plane, x, y as u32);
            if bps == 2 {
                bytes[at..at + 2].copy_from_slice(&(s | 0x15).to_le_bytes());
            } else {
                bytes[at] = s as u8;
            }
        }
    }
    (bytes, pitch)
}

impl VideoDevice for FakeDevice {
    fn profiles(&mut self) -> Result<Vec<Guid>, CoreError> {
        self.log(Query::Profiles(self.luid()));
        Ok(self.adapter.profiles.iter().map(|p| p.0).collect())
    }

    fn check_format(&mut self, profile: Guid, format: SurfaceFormat) -> Result<bool, CoreError> {
        self.log(Query::Format(self.luid(), profile, format));
        Ok(self
            .adapter
            .profiles
            .iter()
            .any(|(g, f)| *g == profile && f.contains(&format)))
    }

    fn configs(
        &mut self,
        profile: Guid,
        size: (u32, u32),
        format: SurfaceFormat,
    ) -> Result<Vec<DecoderConfigDesc>, CoreError> {
        self.log(Query::Configs(self.luid(), profile, size, format));
        let (mw, mh) = self.adapter.max_size;
        let listed = self.check_listed(profile, format);
        Ok(if listed && size.0 <= mw && size.1 <= mh {
            self.adapter.configs.clone()
        } else {
            Vec::new()
        })
    }

    fn create_array(&mut self, plan: &ArrayPlan) -> Result<(), CoreError> {
        self.log(Query::CreateArray(self.luid(), *plan));
        with(&self.state, |s| {
            s.arrays.push(*plan);
            s.live += 1;
        });
        self.array = Some(*plan);
        Ok(())
    }

    fn drop_array(&mut self) {
        self.log(Query::DropArray(self.luid()));
        if self.array.take().is_some() {
            with(&self.state, |s| s.live -= 1);
        }
    }

    fn copy_out(&mut self, slice: u32) -> Result<(), CoreError> {
        self.log(Query::CopyOut(self.luid(), slice));
        self.polls = 0;
        Ok(())
    }

    fn copy_done(&mut self) -> Result<bool, CoreError> {
        if self.adapter.removed_on_copy {
            return Err(hr_error(0x887A_0005_u32 as i32, "GetData"));
        }
        self.polls += 1;
        Ok(!self.adapter.copy_never_done && self.polls > 2)
    }

    fn read_staging(&mut self, read: &mut dyn FnMut(&Mapped<'_>)) -> Result<(), CoreError> {
        self.log(Query::Map(self.luid()));
        let plan = self
            .array
            .ok_or_else(|| CoreError::new("DECODE_FAILED", "no array"))?;
        let slice = with(&self.state, |s| {
            s.log.iter().rev().find_map(|q| match q {
                Query::CopyOut(_, k) => Some(*k),
                _ => None,
            })
        })
        .unwrap_or(0);
        let (bytes, pitch) = staging(&plan, slice);
        read(&Mapped {
            bytes: &bytes,
            pitch,
            height: plan.height,
        });
        Ok(())
    }

    fn removed(&mut self) -> Option<CoreError> {
        None
    }
}

impl FakeDevice {
    fn check_listed(&self, profile: Guid, format: SurfaceFormat) -> bool {
        self.adapter
            .profiles
            .iter()
            .any(|(g, f)| *g == profile && f.contains(&format))
    }
}

impl Drop for FakeDevice {
    fn drop(&mut self) {
        if self.array.take().is_some() {
            with(&self.state, |s| s.live -= 1);
        }
    }
}
