//! A scripted DXGI/D3D11 video fake for `d3d11va`'s device logic (6B-2 Task 11), on every OS:
//! adapters with listed decoder profiles and formats, decoder configs up to a size, WARP's
//! refusal, an event query that completes, never completes or loses the device, and a staging
//! texture with a padded pitch filled with [`sample`]'s pattern; the decoder's calls (Task 12):
//! `DecoderBeginFrame` answering `E_PENDING` a scripted number of times (or for good),
//! decoder buffers of a scripted size, a device lost at submission or at the frame's end.
//! Every question asked is logged ([`Query`]), each submission with its bytes. The device is
//! `Send`, as the `windows` crate's D3D11 interfaces are.

use std::sync::{Arc, Mutex, PoisonError};

use fin_core::CoreError;

use crate::d3d11va::dxva::BufferKind;
use crate::d3d11va::{
    AdapterInfo, ArrayPlan, DXVA_NO_ENCRYPT, DecoderConfigDesc, DeviceHost, Frames, Guid, Mapped,
    StagedLayout, Staging, VideoDevice, check_config_index, check_plan, hr_error,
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
    /// `CreateVideoDecoder`: the plan and the config's index.
    CreateDecoder(u64, ArrayPlan, u32),
    /// `DecoderBeginFrame` into a slice (also each `E_PENDING`).
    BeginFrame(u64, u32),
    /// `SubmitDecoderBuffers`: each buffer's type and bytes.
    Submit(u64, Vec<(BufferKind, Vec<u8>)>),
    EndFrame(u64),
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
    /// `DecoderBeginFrame` answers `E_PENDING` this many times before it starts a frame
    /// (`u32::MAX`: for good).
    pub pending_begins: u32,
    /// What `GetDecoderBuffer` gives, in bytes, per buffer.
    pub buffer_size: usize,
    pub removed_on_submit: bool,
    /// `DecoderEndFrame` answers `DXGI_ERROR_DEVICE_REMOVED` (after ending the frame).
    pub removed_on_end: bool,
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
            pending_begins: 0,
            buffer_size: 4 << 20,
            removed_on_submit: false,
            removed_on_end: false,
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

    pub fn pending_begins(mut self, n: u32) -> FakeAdapter {
        self.pending_begins = n;
        self
    }

    pub fn buffer_size(mut self, bytes: usize) -> FakeAdapter {
        self.buffer_size = bytes;
        self
    }

    pub fn removed_on_submit(mut self) -> FakeAdapter {
        self.removed_on_submit = true;
        self
    }

    pub fn removed_on_end(mut self) -> FakeAdapter {
        self.removed_on_end = true;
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

    /// Every submission's buffers, in order.
    pub fn submissions(&self) -> Vec<Vec<(BufferKind, Vec<u8>)>> {
        submissions(&self.state)
    }
}

fn submissions(s: &Shared) -> Vec<Vec<(BufferKind, Vec<u8>)>> {
    with(s, |s| {
        (s.log.iter())
            .filter_map(|q| match q {
                Query::Submit(_, b) => Some(b.clone()),
                _ => None,
            })
            .collect()
    })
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
        Ok(a.filter(|a| !a.refuses_video)
            .map(|a| FakeDevice::on(a.clone(), self.state.clone())))
    }
}

/// A fake video device (`Send`).
pub struct FakeDevice {
    adapter: FakeAdapter,
    state: Shared,
    array: Option<ArrayPlan>,
    polls: u32,
    decoder: bool,
    pending: u32,
    /// The begun frame, by the real device's rule.
    frames: Frames,
    /// What the staging texture holds, by the real device's rule.
    staging: Staging,
}

impl FakeDevice {
    fn on(adapter: FakeAdapter, state: Shared) -> FakeDevice {
        FakeDevice {
            pending: adapter.pending_begins,
            adapter,
            state,
            array: None,
            polls: 0,
            decoder: false,
            frames: Frames::default(),
            staging: Staging::Empty,
        }
    }

    /// A device outside any host (its own log).
    pub fn standalone(adapter: FakeAdapter) -> FakeDevice {
        FakeDevice::on(adapter, Shared::default())
    }

    /// Every submission's buffers on this device's log, in order.
    pub fn submissions(&self) -> Vec<Vec<(BufferKind, Vec<u8>)>> {
        submissions(&self.state)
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
        // As the real device: the old array, its decoder and frame go first, also on a refusal.
        self.decoder = false;
        self.frames.reset();
        self.staging = Staging::Empty;
        if self.array.take().is_some() {
            with(&self.state, |s| s.live -= 1);
        }
        check_plan(plan)?;
        with(&self.state, |s| {
            s.arrays.push(*plan);
            s.live += 1;
        });
        self.array = Some(*plan);
        Ok(())
    }

    fn drop_array(&mut self) {
        self.log(Query::DropArray(self.luid()));
        self.decoder = false;
        self.frames.reset();
        self.staging = Staging::Empty;
        if self.array.take().is_some() {
            with(&self.state, |s| s.live -= 1);
        }
    }

    fn copy_out(&mut self, slice: u32) -> Result<(), CoreError> {
        self.log(Query::CopyOut(self.luid(), slice));
        let count = self.array.map_or(0, |p| p.count);
        if slice as usize >= count {
            return Err(fake_error("CopySubresourceRegion past the array"));
        }
        self.polls = 0;
        self.staging.copying(slice);
        Ok(())
    }

    fn copy_done(&mut self) -> Result<bool, CoreError> {
        if self.adapter.removed_on_copy {
            return Err(hr_error(0x887A_0005_u32 as i32, "GetData"));
        }
        if self.staging.pending()? {
            return Ok(true);
        }
        self.polls += 1;
        let done = !self.adapter.copy_never_done && self.polls > 2;
        if done {
            self.staging.completed();
        }
        Ok(done)
    }

    fn read_staging(
        &mut self,
        slice: u32,
        read: &mut dyn FnMut(&Mapped<'_>),
    ) -> Result<(), CoreError> {
        self.log(Query::Map(self.luid()));
        let plan = self
            .array
            .ok_or_else(|| CoreError::new("DECODE_FAILED", "no array"))?;
        self.staging.check_read(slice)?;
        let (bytes, pitch) = staging(&plan, slice);
        let layout = StagedLayout::new(plan.format, plan.width, plan.height, pitch)?;
        read(&Mapped::from_bytes(&bytes, &layout)?);
        Ok(())
    }

    fn removed(&mut self) -> Option<CoreError> {
        None
    }

    fn create_decoder(
        &mut self,
        plan: &ArrayPlan,
        config: &DecoderConfigDesc,
    ) -> Result<(), CoreError> {
        self.log(Query::CreateDecoder(self.luid(), *plan, config.index));
        self.decoder = false;
        self.frames.reset();
        if self.array != Some(*plan) {
            return Err(fake_error("CreateVideoDecoder without its array"));
        }
        // The configs the device lists for this decoder's description (as `configs`).
        let (mw, mh) = self.adapter.max_size;
        let fits = plan.visible.0 <= mw && plan.visible.1 <= mh;
        let listed = fits && self.check_listed(plan.profile.guid(), plan.format);
        let count = if listed {
            self.adapter.configs.len()
        } else {
            0
        };
        check_config_index(config.index, count as u32)?;
        self.decoder = true;
        Ok(())
    }

    fn begin_frame(&mut self, slice: u32) -> Result<bool, CoreError> {
        self.log(Query::BeginFrame(self.luid(), slice));
        let count = self.array.map_or(0, |p| p.count);
        if !self.decoder || slice as usize >= count {
            return Err(fake_error("DecoderBeginFrame out of order"));
        }
        self.frames.check_begin()?;
        if self.pending > 0 {
            self.pending = self
                .pending
                .saturating_sub(u32::from(self.pending != u32::MAX));
            return Ok(false);
        }
        self.pending = self.adapter.pending_begins;
        self.frames.begun();
        Ok(true)
    }

    fn submit_buffers(&mut self, buffers: &[(BufferKind, &[u8])]) -> Result<(), CoreError> {
        self.frames.check_submit()?;
        if self.adapter.removed_on_submit {
            return Err(hr_error(0x887A_0005_u32 as i32, "SubmitDecoderBuffers"));
        }
        if let Some((k, b)) = buffers
            .iter()
            .find(|(_, b)| b.len() > self.adapter.buffer_size)
        {
            return Err(fake_error(&format!(
                "{k:?} of {} bytes does not fit",
                b.len()
            )));
        }
        let owned = buffers.iter().map(|(k, b)| (*k, b.to_vec())).collect();
        self.log(Query::Submit(self.luid(), owned));
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), CoreError> {
        self.log(Query::EndFrame(self.luid()));
        self.frames.end()?;
        if self.adapter.removed_on_end {
            return Err(hr_error(0x887A_0005_u32 as i32, "DecoderEndFrame"));
        }
        Ok(())
    }
}

/// A call the real driver would refuse (E_INVALIDARG).
fn fake_error(what: &str) -> CoreError {
    let mut e = hr_error(0x8007_0057_u32 as i32, "fake");
    e.details["fake"] = serde_json::json!(what);
    e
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
