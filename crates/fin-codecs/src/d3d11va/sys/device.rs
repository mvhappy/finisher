//! DXGI's adapters and one D3D11 video device: profiles, formats and configs; the
//! decoder-bound texture array with its output views and the decoder made for it
//! (`decoder.rs`); the staging copy, its event query and the mapping.
//!
//! A `SysDevice` is used from one thread (its session's); its device is made without
//! multithread protection, unlike Media Foundation's.

use windows::Win32::Foundation::E_NOINTERFACE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_DECODER, D3D11_CPU_ACCESS_READ, D3D11_MAP, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_QUERY_DESC, D3D11_QUERY_EVENT, D3D11_TEX2D_VDOV, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11_VDOV_DIMENSION_TEXTURE2D,
    D3D11_VIDEO_DECODER_CONFIG, D3D11_VIDEO_DECODER_DESC, D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC_0, ID3D11Device, ID3D11DeviceContext, ID3D11Query,
    ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDecoder, ID3D11VideoDecoderOutputView,
    ID3D11VideoDevice,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_UNSUPPORTED;
use windows::core::{BOOL, GUID, Interface};

use fin_core::CoreError;

use super::super::download::check_slice;
use super::super::dxva::BufferKind;
use super::super::{
    AdapterInfo, ArrayPlan, DecoderConfigDesc, DeviceHost, Frames, Guid, Mapped, StagedLayout,
    Staging, VideoDevice, check_config_index, check_plan, device_lost, hr_error,
};
use super::decoder;
use crate::mf::sys as mfsys;
use crate::stateless::SurfaceFormat;

fn dxgi(format: SurfaceFormat) -> DXGI_FORMAT {
    match format {
        SurfaceFormat::Nv12 => DXGI_FORMAT_NV12,
        SurfaceFormat::P010 => DXGI_FORMAT_P010,
    }
}

fn err(e: windows::core::Error, call: &str) -> CoreError {
    hr_error(e.code().0, call)
}

/// DXGI on this machine.
#[derive(Debug, Clone, Copy, Default)]
pub struct SysHost;

impl DeviceHost for SysHost {
    type Device = SysDevice;

    fn adapters(&self) -> Result<Vec<AdapterInfo>, CoreError> {
        let all = mfsys::adapters().map_err(|hr| hr_error(hr, "EnumAdapters1"))?;
        Ok(all
            .into_iter()
            .map(|(_, a)| AdapterInfo {
                luid: a.luid,
                vendor_id: a.vendor_id,
                device_id: a.device_id,
                software: a.software,
                driver_major: a.driver_major,
            })
            .collect())
    }

    fn default_adapter(&self) -> Option<u64> {
        mfsys::default_luid()
    }

    fn open(&self, luid: u64) -> Result<Option<SysDevice>, CoreError> {
        let (device, context, _) = match mfsys::video_device(luid) {
            Ok(d) => d,
            // WARP refuses a video device (revision 5): the no-DXVA answer.
            Err(hr) if hr == DXGI_ERROR_UNSUPPORTED.0 => return Ok(None),
            Err(hr) => return Err(hr_error(hr, "D3D11CreateDevice")),
        };
        let video: ID3D11VideoDevice = match device.cast() {
            Ok(v) => v,
            Err(e) if e.code() == E_NOINTERFACE => return Ok(None),
            Err(e) => return Err(err(e, "QueryInterface(ID3D11VideoDevice)")),
        };
        let video_context: ID3D11VideoContext = match context.cast() {
            Ok(v) => v,
            Err(e) if e.code() == E_NOINTERFACE => return Ok(None),
            Err(e) => return Err(err(e, "QueryInterface(ID3D11VideoContext)")),
        };
        Ok(Some(SysDevice {
            device,
            context,
            video,
            video_context,
            array: None,
            decoder: None,
            frames: Frames::default(),
            query: None,
        }))
    }
}

/// The texture array, a decoder output view per slice, and the one-slice staging texture.
struct Array {
    texture: ID3D11Texture2D,
    /// `DecoderBeginFrame`'s target per slice: one per slice made, so its length is the
    /// array's slice count (`ArraySize`).
    views: Vec<ID3D11VideoDecoderOutputView>,
    staging: ID3D11Texture2D,
    /// What the staging texture holds: read only after a completed copy (#979).
    held: Staging,
    plan: ArrayPlan,
}

/// One D3D11 video device. `Send` (the `windows` crate's interfaces are); the backend that
/// owns it is not (`D3d11va`'s marker).
pub struct SysDevice {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    array: Option<Array>,
    /// The decoder made for the array.
    decoder: Option<ID3D11VideoDecoder>,
    /// The decoder's begun frame: submissions and the end only inside one (#979).
    frames: Frames,
    query: Option<ID3D11Query>,
}

impl SysDevice {
    fn texture(
        &self,
        desc: &D3D11_TEXTURE2D_DESC,
        call: &str,
    ) -> Result<ID3D11Texture2D, CoreError> {
        let mut t = None;
        // SAFETY: a valid description, no initial data, a valid out-pointer.
        unsafe { self.device.CreateTexture2D(desc, None, Some(&mut t)) }
            .map_err(|e| err(e, call))?;
        t.ok_or_else(|| hr_error(windows::Win32::Foundation::E_POINTER.0, call))
    }

    /// The configs the device lists for a decoder described by `desc` (0 past its limits).
    fn config_count(&self, desc: &D3D11_VIDEO_DECODER_DESC) -> Result<u32, CoreError> {
        // SAFETY: a live video device and a valid description; a size past the decoder's
        // limits fails or answers 0.
        match unsafe { self.video.GetVideoDecoderConfigCount(desc) } {
            Ok(n) => Ok(n),
            Err(e) if device_lost(e.code().0) => Err(err(e, "GetVideoDecoderConfigCount")),
            Err(_) => Ok(0),
        }
    }

    /// The raw config `index` of a decoder described by `desc` (the decoder is made with it);
    /// `index` is checked against the device's count first.
    fn decoder_config(
        &self,
        desc: &D3D11_VIDEO_DECODER_DESC,
        index: u32,
        count: u32,
    ) -> Result<D3D11_VIDEO_DECODER_CONFIG, CoreError> {
        check_config_index(index, count)?;
        let mut cfg = D3D11_VIDEO_DECODER_CONFIG::default();
        // SAFETY: a live video device, a valid description and out-pointer; `index` below
        // `count`, the count the device gave for this description (checked above).
        unsafe { self.video.GetVideoDecoderConfig(desc, index, &mut cfg) }
            .map_err(|e| err(e, "GetVideoDecoderConfig"))?;
        Ok(cfg)
    }

    /// Writes the fake's pattern ([`crate::testing::d3d11va_fake::sample`]) into slice `slice`
    /// through a CPU-written staging texture (the bench's download rows).
    #[cfg(feature = "testing")]
    pub fn upload_pattern(&mut self, slice: u32) -> Result<(), CoreError> {
        use super::super::download::mapped_extent;
        use crate::testing::d3d11va_fake::sample;
        use windows::Win32::Graphics::Direct3D11::{D3D11_CPU_ACCESS_WRITE, D3D11_MAP_WRITE};
        let a = self
            .array
            .as_ref()
            .ok_or_else(|| CoreError::new("DECODE_FAILED", "no array"))?;
        let (plan, texture) = (a.plan, a.texture.clone());
        check_slice(slice, a.views.len())?;
        let desc = staging_desc(&plan, D3D11_CPU_ACCESS_WRITE.0 as u32);
        let upload = self.texture(&desc, "CreateTexture2D(upload)")?;
        let (data, pitch) = map(&self.context, &upload, D3D11_MAP_WRITE, "Map(upload)")?;
        let unmap = Unmap(&self.context, &upload);
        let bps = if plan.format == SurfaceFormat::P010 {
            2
        } else {
            1
        };
        let len = mapped_extent(plan.format, plan.width, plan.height, pitch)?;
        let rows = plan.height as usize + (plan.height as usize).div_ceil(2);
        for row in 0..rows {
            let (plane, y) = if row < plan.height as usize {
                (0, row)
            } else {
                (1, row - plan.height as usize)
            };
            for x in 0..plan.width {
                let s = sample(plan.format, slice, plane, x, y as u32).to_le_bytes();
                let at = row * pitch + x as usize * bps;
                debug_assert!(at + bps <= len);
                // SAFETY: `row < rows` and `(x + 1) × bps ≤ width × bps ≤ pitch`, so the
                // `bps` bytes at `at` lie inside the `len` bytes `mapped_extent` gave for this
                // mapping (live until `unmap` drops). The write-only mapping is written through
                // a raw pointer, never read and never borrowed as a slice; `s` is ours.
                unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), data.add(at), bps) };
            }
        }
        drop(unmap);
        // SAFETY: both textures are live, of one format and size; subresource `slice` (one
        // mip level a slice) is in the array (`check_slice`); the upload is unmapped.
        unsafe {
            self.context
                .CopySubresourceRegion(&texture, slice, 0, 0, 0, &upload, 0, None)
        };
        Ok(())
    }
}

/// Unmaps subresource 0 of a texture mapped by [`map`] when dropped.
struct Unmap<'a>(&'a ID3D11DeviceContext, &'a ID3D11Texture2D);

impl Drop for Unmap<'_> {
    fn drop(&mut self) {
        // SAFETY: mapped by `map` (the guard is made only after it succeeded), unmapped once.
        unsafe { self.0.Unmap(self.1, 0) };
    }
}

/// Maps subresource 0 of a staging texture: its data pointer (non-null) and row pitch. The
/// caller makes the [`Unmap`] guard next.
fn map(
    ctx: &ID3D11DeviceContext,
    texture: &ID3D11Texture2D,
    kind: D3D11_MAP,
    call: &str,
) -> Result<(*mut u8, usize), CoreError> {
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: a live staging texture with the CPU access `kind` needs, subresource 0, a valid
    // out-pointer. A read map follows a completed copy (the event query), so it does not wait.
    unsafe { ctx.Map(texture, 0, kind, 0, Some(&mut m)) }.map_err(|e| err(e, call))?;
    if m.pData.is_null() {
        // SAFETY: mapped above; nothing else unmaps it.
        unsafe { ctx.Unmap(texture, 0) };
        return Err(hr_error(windows::Win32::Foundation::E_POINTER.0, call));
    }
    Ok((m.pData.cast::<u8>(), m.RowPitch as usize))
}

fn staging_desc(plan: &ArrayPlan, cpu: u32) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: plan.width,
        Height: plan.height,
        MipLevels: 1,
        ArraySize: 1,
        Format: dxgi(plan.format),
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: cpu,
        MiscFlags: 0,
    }
}

impl VideoDevice for SysDevice {
    fn profiles(&mut self) -> Result<Vec<Guid>, CoreError> {
        // SAFETY: a live video device.
        let n = unsafe { self.video.GetVideoDecoderProfileCount() };
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            // SAFETY: a live video device; `i` below its count.
            let g = unsafe { self.video.GetVideoDecoderProfile(i) }
                .map_err(|e| err(e, "GetVideoDecoderProfile"))?;
            out.push(Guid(g.to_u128()));
        }
        Ok(out)
    }

    fn check_format(&mut self, profile: Guid, format: SurfaceFormat) -> Result<bool, CoreError> {
        let g = GUID::from_u128(profile.0);
        // SAFETY: a live video device, a profile GUID and a format; a profile it lacks fails.
        match unsafe { self.video.CheckVideoDecoderFormat(&g, dxgi(format)) } {
            Ok(b) => Ok(b.as_bool()),
            Err(e) if device_lost(e.code().0) => Err(err(e, "CheckVideoDecoderFormat")),
            Err(_) => Ok(false),
        }
    }

    fn configs(
        &mut self,
        profile: Guid,
        size: (u32, u32),
        format: SurfaceFormat,
    ) -> Result<Vec<DecoderConfigDesc>, CoreError> {
        let desc = D3D11_VIDEO_DECODER_DESC {
            Guid: GUID::from_u128(profile.0),
            SampleWidth: size.0,
            SampleHeight: size.1,
            OutputFormat: dxgi(format),
        };
        let n = self.config_count(&desc)?;
        let mut out = Vec::with_capacity(n as usize);
        for index in 0..n {
            let c = self.decoder_config(&desc, index, n)?;
            out.push(DecoderConfigDesc {
                index,
                bitstream_raw: c.ConfigBitstreamRaw,
                encryption: Guid(c.guidConfigBitstreamEncryption.to_u128()),
                min_surfaces: c.ConfigMinRenderTargetBuffCount,
            });
        }
        Ok(out)
    }

    fn create_array(&mut self, plan: &ArrayPlan) -> Result<(), CoreError> {
        self.decoder = None;
        self.frames.reset();
        self.array = None;
        // Refused before anything is made: a count that would truncate, a picture past the
        // array (#979).
        let slices = check_plan(plan)?;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: plan.width,
            Height: plan.height,
            MipLevels: 1,
            ArraySize: slices,
            Format: dxgi(plan.format),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_DECODER.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let texture = self.texture(&desc, "CreateTexture2D(decoder array)")?;
        let mut views = Vec::with_capacity(slices as usize);
        for slice in 0..slices {
            let vdesc = D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC {
                DecodeProfile: GUID::from_u128(plan.profile.guid().0),
                ViewDimension: D3D11_VDOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VDOV { ArraySlice: slice },
                },
            };
            let mut v = None;
            // SAFETY: a live decoder-bound texture array, a view of one of its slices for a
            // profile the device lists, a valid out-pointer.
            unsafe {
                self.video
                    .CreateVideoDecoderOutputView(&texture, &vdesc, Some(&mut v))
            }
            .map_err(|e| err(e, "CreateVideoDecoderOutputView"))?;
            views.push(v.ok_or_else(|| {
                hr_error(
                    windows::Win32::Foundation::E_POINTER.0,
                    "CreateVideoDecoderOutputView",
                )
            })?);
        }
        let staging = self.texture(
            &staging_desc(plan, D3D11_CPU_ACCESS_READ.0 as u32),
            "CreateTexture2D(staging)",
        )?;
        if self.query.is_none() {
            let qdesc = D3D11_QUERY_DESC {
                Query: D3D11_QUERY_EVENT,
                MiscFlags: 0,
            };
            let mut q = None;
            // SAFETY: a live device, a valid description and out-pointer.
            unsafe { self.device.CreateQuery(&qdesc, Some(&mut q)) }
                .map_err(|e| err(e, "CreateQuery"))?;
            self.query = q;
        }
        self.array = Some(Array {
            texture,
            views,
            staging,
            held: Staging::Empty,
            plan: *plan,
        });
        Ok(())
    }

    fn drop_array(&mut self) {
        self.decoder = None;
        self.frames.reset();
        self.array = None;
    }

    fn copy_out(&mut self, slice: u32) -> Result<(), CoreError> {
        let (Some(a), Some(q)) = (self.array.as_mut(), self.query.as_ref()) else {
            return Err(CoreError::new("DECODE_FAILED", "no decoder surfaces"));
        };
        check_slice(slice, a.views.len())?;
        // SAFETY: both textures are live, of one format and size (the staging texture was made
        // from the array's plan); subresource `slice` (one mip level a slice) is in the array:
        // below the slices made (`check_slice` against the views, one a slice).
        unsafe {
            self.context
                .CopySubresourceRegion(&a.staging, 0, 0, 0, 0, &a.texture, slice, None)
        };
        // SAFETY: a live event query on this device's context.
        unsafe { self.context.End(q) };
        a.held.copying(slice);
        Ok(())
    }

    fn copy_done(&mut self) -> Result<bool, CoreError> {
        let (Some(a), Some(q)) = (self.array.as_mut(), self.query.as_ref()) else {
            return Err(CoreError::new("DECODE_FAILED", "no decoder surfaces"));
        };
        // No copy issued: no event to ask about. A completed one stays completed.
        if a.held.pending()? {
            return Ok(true);
        }
        let mut done = BOOL(0);
        // SAFETY: a live event query, ended after the copy (`held` is `Copying`); its data is
        // one BOOL, written only once the event completed (`S_FALSE` before, which leaves
        // `done` FALSE). Flags 0 flush the context.
        unsafe {
            self.context.GetData(
                q,
                Some(&mut done as *mut BOOL as *mut core::ffi::c_void),
                std::mem::size_of::<BOOL>() as u32,
                0,
            )
        }
        .map_err(|e| err(e, "GetData"))?;
        if done.as_bool() {
            a.held.completed();
        }
        Ok(done.as_bool())
    }

    fn read_staging(
        &mut self,
        slice: u32,
        read: &mut dyn FnMut(&Mapped<'_>),
    ) -> Result<(), CoreError> {
        let a = self
            .array
            .as_ref()
            .ok_or_else(|| CoreError::new("DECODE_FAILED", "no decoder surfaces"))?;
        // Only the completed copy of this slice (#979): a staging texture no copy wrote holds
        // nothing D3D11 initialised.
        a.held.check_read(slice)?;
        let (data, pitch) = map(&self.context, &a.staging, D3D11_MAP_READ, "Map(staging)")?;
        let _unmap = Unmap(&self.context, &a.staging);
        let layout = StagedLayout::new(a.plan.format, a.plan.width, a.plan.height, pitch)?;
        let mut rows = layout.rows().map(|r| {
            // SAFETY: a mapped NV12/P010 texture of `height` rows guarantees `height` luma rows
            // of `RowPitch` bytes then `height / 2` chroma rows of the same pitch (the layout
            // 6B-1's MF copy reads too), from a non-null pointer (`map`); `r` lies inside them
            // (`StagedLayout`: below its extent, checked against overflow and `isize::MAX`).
            // `r` is one row's `width` samples, which the completed full-slice copy
            // (`check_read`) wrote: the row padding past them, which D3D11 never writes, is
            // in no slice. The premise: bytes the GPU's copy wrote into the mapped memory are
            // initialised, whatever the source slice held (a slice never decoded into has
            // unspecified values, still bytes the copy wrote, never uninitialised memory to
            // Rust). Nothing writes the mapping while the slices live (the GPU's copy
            // completed); it lives until `_unmap` drops, after `read`.
            unsafe { std::slice::from_raw_parts(data.cast_const().add(r.start), r.len()) }
        });
        let luma = rows.by_ref().take(layout.luma_rows).collect();
        read(&Mapped::new(luma, rows.collect()));
        Ok(())
    }

    fn removed(&mut self) -> Option<CoreError> {
        // SAFETY: a live device.
        unsafe { self.device.GetDeviceRemovedReason() }
            .err()
            .map(|e| err(e, "GetDeviceRemovedReason"))
    }

    fn create_decoder(
        &mut self,
        plan: &ArrayPlan,
        config: &DecoderConfigDesc,
    ) -> Result<(), CoreError> {
        self.decoder = None;
        self.frames.reset();
        // The decoder writes the array's views: it is made for that array's plan only.
        if self.array.as_ref().map(|a| a.plan) != Some(*plan) {
            return Err(CoreError::new(
                "DECODE_FAILED",
                "the decoder is not for the texture array",
            ));
        }
        let desc = D3D11_VIDEO_DECODER_DESC {
            Guid: GUID::from_u128(plan.profile.guid().0),
            SampleWidth: plan.visible.0,
            SampleHeight: plan.visible.1,
            OutputFormat: dxgi(plan.format),
        };
        let count = self.config_count(&desc)?;
        let raw = self.decoder_config(&desc, config.index, count)?;
        self.decoder = Some(decoder::create(&self.video, &desc, &raw)?);
        Ok(())
    }

    fn begin_frame(&mut self, slice: u32) -> Result<bool, CoreError> {
        let (Some(dec), Some(a)) = (self.decoder.as_ref(), self.array.as_ref()) else {
            return Err(CoreError::new("DECODE_FAILED", "no decoder"));
        };
        self.frames.check_begin()?;
        let view = a
            .views
            .get(slice as usize)
            .ok_or_else(|| CoreError::new("DECODE_FAILED", "the surface is not in the array"))?;
        let begun = decoder::begin(&self.video_context, dec, view)?;
        if begun {
            self.frames.begun();
        }
        Ok(begun)
    }

    fn submit_buffers(&mut self, buffers: &[(BufferKind, &[u8])]) -> Result<(), CoreError> {
        let dec =
            (self.decoder.as_ref()).ok_or_else(|| CoreError::new("DECODE_FAILED", "no decoder"))?;
        // `GetDecoderBuffer` and the submission only inside a begun frame.
        self.frames.check_submit()?;
        decoder::submit(&self.video_context, dec, buffers)
    }

    fn end_frame(&mut self) -> Result<(), CoreError> {
        let dec =
            (self.decoder.as_ref()).ok_or_else(|| CoreError::new("DECODE_FAILED", "no decoder"))?;
        // The frame is over whatever `DecoderEndFrame` answers.
        self.frames.end()?;
        decoder::end(&self.video_context, dec)
    }
}
