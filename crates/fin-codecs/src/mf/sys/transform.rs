//! One MFT (`IMFTransform`) driven synchronously, and media types.
//!
//! Every call returns its `HRESULT` as a number; the three answers that are no error
//! (`MF_E_NOTACCEPTING`, `MF_E_TRANSFORM_NEED_MORE_INPUT`, `MF_E_TRANSFORM_STREAM_CHANGE`) are
//! enum values instead. An async MFT (a hardware encoder) is unlocked once and driven by its
//! events ([`Mft::event`]): `ProcessInput` only after `METransformNeedInput`, `ProcessOutput`
//! only after `METransformHaveOutput` (Task 7).

use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFMediaEventGenerator, IMFMediaType, IMFSample, IMFTransform,
    MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS, METransformDrainComplete, METransformHaveOutput,
    METransformNeedInput, MF_E_NOTACCEPTING, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_E_TRANSFORM_STREAM_CHANGE, MF_EVENT_FLAG_NO_WAIT, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_PIXEL_ASPECT_RATIO, MF_SA_D3D11_AWARE, MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK,
    MFT_MESSAGE_SET_D3D_MANAGER, MFT_MESSAGE_TYPE, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{GUID, Interface};

use super::com::{Hr, Mfplat};
use super::d3d::D3d;

fn hr(e: windows::core::Error) -> Hr {
    e.code().0
}

/// `MF_E_NO_EVENTS_AVAILABLE`: no event queued (a `NO_WAIT` read).
const MF_E_NO_EVENTS_AVAILABLE: Hr = 0xC00D_3E80_u32 as i32;

/// A media type being built or read.
pub(crate) struct MediaType(pub(super) IMFMediaType);

impl MediaType {
    pub(crate) fn new(mf: &Mfplat) -> Result<MediaType, Hr> {
        mf.media_type().map(MediaType)
    }

    pub(crate) fn set_guid(&self, key: &GUID, v: &GUID) -> Result<(), Hr> {
        // SAFETY: attribute writes on a live media type.
        unsafe { self.0.SetGUID(key, v) }.map_err(hr)
    }

    pub(crate) fn set_u32(&self, key: &GUID, v: u32) -> Result<(), Hr> {
        // SAFETY: as above.
        unsafe { self.0.SetUINT32(key, v) }.map_err(hr)
    }

    pub(crate) fn set_u64(&self, key: &GUID, v: u64) -> Result<(), Hr> {
        // SAFETY: as above.
        unsafe { self.0.SetUINT64(key, v) }.map_err(hr)
    }

    pub(crate) fn set_blob(&self, key: &GUID, v: &[u8]) -> Result<(), Hr> {
        // SAFETY: an attribute write on a live media type; the blob is copied.
        unsafe { self.0.SetBlob(key, v) }.map_err(hr)
    }

    /// Two 32-bit values packed high then low (`MF_MT_FRAME_SIZE`, ratios).
    pub(crate) fn set_pair(&self, key: &GUID, hi: u32, lo: u32) -> Result<(), Hr> {
        self.set_u64(key, (u64::from(hi) << 32) | u64::from(lo))
    }

    /// Size, frame rate and square pixels.
    pub(crate) fn set_video(&self, w: u32, h: u32, rate: (u32, u32)) -> Result<(), Hr> {
        self.set_pair(&MF_MT_FRAME_SIZE, w, h)?;
        if rate.0 > 0 && rate.1 > 0 {
            self.set_pair(&MF_MT_FRAME_RATE, rate.0, rate.1)?;
        }
        self.set_pair(&MF_MT_PIXEL_ASPECT_RATIO, 1, 1)
    }

    pub(crate) fn guid(&self, key: &GUID) -> Option<GUID> {
        // SAFETY: attribute read on a live media type.
        unsafe { self.0.GetGUID(key) }.ok()
    }

    pub(crate) fn u32(&self, key: &GUID) -> Option<u32> {
        // SAFETY: as above.
        unsafe { self.0.GetUINT32(key) }.ok()
    }

    /// A blob attribute's bytes (`MF_MT_MPEG_SEQUENCE_HEADER`).
    pub(crate) fn blob(&self, key: &GUID) -> Option<Vec<u8>> {
        // SAFETY: attribute reads on a live media type.
        let n = unsafe { self.0.GetBlobSize(key) }.ok()?;
        let mut v = vec![0u8; n as usize];
        let mut got = 0u32;
        // SAFETY: the buffer is the blob's size.
        unsafe { self.0.GetBlob(key, &mut v, Some(&mut got)) }.ok()?;
        v.truncate(got as usize);
        Some(v)
    }

    pub(crate) fn pair(&self, key: &GUID) -> Option<(u32, u32)> {
        // SAFETY: as above.
        let v = unsafe { self.0.GetUINT64(key) }.ok()?;
        Some(((v >> 32) as u32, v as u32))
    }
}

/// What `ProcessOutput` gave.
pub(crate) enum Output {
    Sample(IMFSample),
    /// `MF_E_TRANSFORM_NEED_MORE_INPUT`.
    NeedMore,
    /// `MF_E_TRANSFORM_STREAM_CHANGE`: the output type must be set again.
    StreamChange,
}

/// An async MFT's event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Event {
    NeedInput,
    HaveOutput,
    DrainComplete,
    /// Any other event type (by number).
    Other(i32),
}

/// One MFT.
pub(crate) struct Mft {
    t: IMFTransform,
    /// An async MFT's event generator (after [`Mft::unlock_async`]).
    events: Option<IMFMediaEventGenerator>,
    /// The MFT allocates its output samples (D3D11 mode, most hardware MFTs).
    provides: bool,
    /// The size of an output sample's buffer when it does not.
    out_size: u32,
}

// SAFETY: the MFTs used are free-threaded objects of the multithreaded apartment (every thread
// that calls into one enters it first: `com::startup`), and `Mft` is used by one thread at a
// time (`&mut` through its decoder or encoder).
unsafe impl Send for Mft {}

impl Mft {
    /// Activates a found MFT.
    pub(crate) fn activate(a: &IMFActivate) -> Result<Mft, Hr> {
        // SAFETY: a live activation object; returns an owned transform.
        let t: IMFTransform = unsafe { a.ActivateObject() }.map_err(hr)?;
        Ok(Mft {
            t,
            events: None,
            provides: false,
            out_size: 0,
        })
    }

    /// Creates an MFT by CLSID (in-process COM server).
    pub(crate) fn create(clsid: &GUID) -> Result<Mft, Hr> {
        // SAFETY: a CLSID constant and no aggregation; returns an owned transform.
        let t: IMFTransform =
            unsafe { CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER) }.map_err(hr)?;
        Ok(Mft {
            t,
            events: None,
            provides: false,
            out_size: 0,
        })
    }

    /// The MFT's `ICodecAPI` (an encoder's properties), if it has one.
    pub(crate) fn codec_api(&self) -> Option<super::props::CodecApi> {
        self.t.cast().ok().map(super::props::CodecApi)
    }

    /// Unlocks an async MFT for use (`MF_TRANSFORM_ASYNC_UNLOCK`) and takes its event
    /// generator; after this, [`Self::event`] says when to feed and when to read it.
    pub(crate) fn unlock_async(&mut self) -> Result<(), Hr> {
        // SAFETY: a live transform; its attribute store exists for an async MFT.
        let attrs = unsafe { self.t.GetAttributes() }.map_err(hr)?;
        // SAFETY: attribute write on a live store.
        unsafe { attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1) }.map_err(hr)?;
        self.events = Some(self.t.cast().map_err(hr)?);
        Ok(())
    }

    /// Whether the MFT is asynchronous (`MF_TRANSFORM_ASYNC` on its attributes: every hardware
    /// MFT is, whatever its registration flags say).
    pub(crate) fn asynchronous(&self) -> bool {
        // SAFETY: a live transform; its attribute store may be absent.
        let Ok(attrs) = (unsafe { self.t.GetAttributes() }) else {
            return false;
        };
        // SAFETY: attribute read on a live store.
        unsafe { attrs.GetUINT32(&MF_TRANSFORM_ASYNC) }.unwrap_or(0) != 0
    }

    pub(crate) fn is_async(&self) -> bool {
        self.events.is_some()
    }

    /// The next event of an async MFT: `None` when `wait` is false and none is queued.
    pub(crate) fn event(&self, wait: bool) -> Result<Option<Event>, Hr> {
        let Some(g) = &self.events else {
            return Ok(None);
        };
        let flags = if wait {
            MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)
        } else {
            MF_EVENT_FLAG_NO_WAIT
        };
        // SAFETY: a live event generator; with `NO_WAIT` an empty queue is `MF_E_NO_EVENTS_AVAILABLE`.
        let e = match unsafe { g.GetEvent(flags) } {
            Ok(e) => e,
            Err(e) if !wait && e.code().0 == MF_E_NO_EVENTS_AVAILABLE => return Ok(None),
            Err(e) => return Err(hr(e)),
        };
        // SAFETY: a live event.
        let ty = unsafe { e.GetType() }.map_err(hr)? as i32;
        // SAFETY: as above; a failed event carries its status.
        let status = unsafe { e.GetStatus() }.map_err(hr)?;
        if status.is_err() {
            return Err(status.0);
        }
        Ok(Some(match ty {
            t if t == METransformNeedInput.0 => Event::NeedInput,
            t if t == METransformHaveOutput.0 => Event::HaveOutput,
            t if t == METransformDrainComplete.0 => Event::DrainComplete,
            t => Event::Other(t),
        }))
    }

    /// Whether the MFT takes a D3D11 device (`MF_SA_D3D11_AWARE`).
    pub(crate) fn d3d11_aware(&self) -> bool {
        // SAFETY: a live transform; its attribute store may be absent.
        let Ok(attrs) = (unsafe { self.t.GetAttributes() }) else {
            return false;
        };
        // SAFETY: attribute read on a live store.
        unsafe { attrs.GetUINT32(&MF_SA_D3D11_AWARE) }.unwrap_or(0) != 0
    }

    /// Gives the MFT `d3d`'s device manager.
    pub(crate) fn set_device(&self, d3d: &D3d) -> Result<(), Hr> {
        let raw = d3d.manager().as_raw() as usize;
        // SAFETY: the manager outlives the MFT's use of it (the decoder holds both and drops the
        // MFT first); the MFT takes its own reference.
        unsafe { self.t.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, raw) }.map_err(hr)
    }

    /// Re-reads the output stream's needs once the input type is set too (an encoder's buffer
    /// size is known only then).
    pub(crate) fn refresh_output_info(&mut self) -> Result<(), Hr> {
        // SAFETY: stream 0 once its types are set.
        let info = unsafe { self.t.GetOutputStreamInfo(0) }.map_err(hr)?;
        self.provides = info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0;
        self.out_size = info.cbSize;
        Ok(())
    }

    pub(crate) fn set_input(&self, ty: &MediaType) -> Result<(), Hr> {
        // SAFETY: stream 0, a live media type, no flags.
        unsafe { self.t.SetInputType(0, &ty.0, 0) }.map_err(hr)
    }

    /// The output type at `index` the MFT offers, `None` past the last.
    pub(crate) fn output_type(&self, index: u32) -> Option<MediaType> {
        // SAFETY: stream 0; an out-of-range index is `MF_E_NO_MORE_TYPES`.
        unsafe { self.t.GetOutputAvailableType(0, index) }
            .ok()
            .map(MediaType)
    }

    /// The output type in force.
    pub(crate) fn current_output(&self) -> Option<MediaType> {
        // SAFETY: stream 0.
        unsafe { self.t.GetOutputCurrentType(0) }
            .ok()
            .map(MediaType)
    }

    pub(crate) fn set_output(&mut self, ty: &MediaType) -> Result<(), Hr> {
        // SAFETY: stream 0, a live media type, no flags.
        unsafe { self.t.SetOutputType(0, &ty.0, 0) }.map_err(hr)?;
        // An encoder knows its buffer size only once its input type is set too
        // ([`Self::refresh_output_info`]).
        let _ = self.refresh_output_info();
        Ok(())
    }

    pub(crate) fn message(&self, m: MFT_MESSAGE_TYPE) -> Result<(), Hr> {
        // SAFETY: a message that takes no parameter.
        unsafe { self.t.ProcessMessage(m, 0) }.map_err(hr)
    }

    /// Feeds one sample: `false` when the MFT has output to give first (`MF_E_NOTACCEPTING`).
    pub(crate) fn input(&self, s: &IMFSample) -> Result<bool, Hr> {
        // SAFETY: stream 0, a live sample, no flags.
        match unsafe { self.t.ProcessInput(0, s, 0) } {
            Ok(()) => Ok(true),
            Err(e) if e.code() == MF_E_NOTACCEPTING => Ok(false),
            Err(e) => Err(hr(e)),
        }
    }

    /// One output sample, or why there is none.
    pub(crate) fn output(&self, mf: &Mfplat) -> Result<Output, Hr> {
        let given = if self.provides {
            None
        } else {
            let s = mf.sample()?;
            let b = mf.memory_buffer(self.out_size.max(1))?;
            // SAFETY: a live sample and buffer.
            unsafe { s.AddBuffer(&b) }.map_err(hr)?;
            Some(s)
        };
        let mut buf = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: std::mem::ManuallyDrop::new(given),
            dwStatus: 0,
            pEvents: std::mem::ManuallyDrop::new(None),
        }];
        let mut status = 0u32;
        // SAFETY: one buffer for stream 0 (ours or empty for the MFT to fill); both its fields
        // are taken back below, whatever the result.
        let r = unsafe { self.t.ProcessOutput(0, &mut buf, &mut status) };
        // SAFETY: each field is taken exactly once (the `ManuallyDrop`s are not used after).
        let (sample, events) = unsafe {
            (
                std::mem::ManuallyDrop::take(&mut buf[0].pSample),
                std::mem::ManuallyDrop::take(&mut buf[0].pEvents),
            )
        };
        drop(events);
        match r {
            Ok(()) => sample
                .map(Output::Sample)
                .ok_or(windows::Win32::Foundation::E_POINTER.0),
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(Output::NeedMore),
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => Ok(Output::StreamChange),
            Err(e) => Err(hr(e)),
        }
    }
}
