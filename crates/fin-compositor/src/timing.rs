//! Composite GPU time (sub-project 6 spec §14 "Preview composite (GPU time per frame)", #860):
//! timestamp queries around one frame's composite, where the device has `TIMESTAMP_QUERY`
//! (`device::device_descriptor` asks for it when the adapter offers it; WebGPU's
//! `timestamp-query`).
//!
//! WebGPU writes timestamps only at pass boundaries, so a timed frame is bracketed by two passes
//! that draw nothing, in the frame's submission ([`GpuTimer::brackets`]): one just before the
//! frame, and one after it that loads and stores the frame's target (so it starts only once the
//! frame's output pass is done), each writing its beginning. Once that submission is done
//! (`on_submitted_work_done`), the next timed frame (or a take) resolves the pair into one of
//! [`GPU_TIMING_SLOTS`] mappable buffers and maps it; the time (ms) is then kept until
//! [`GpuTimer::take`]. On Metal (Apple M4, wgpu 30) a timestamp resolved before its command
//! buffer completed reads stale, and an end-of-pass write is not always resolved by the next
//! buffer: hence beginnings only, resolved late. A frame drawn while every slot is in flight is
//! not timed ([`GpuTimer::untimed`]). Nothing of this runs unless timing is on
//! (`Compositor::set_gpu_timing`): an untimed frame is submitted as before.
//!
//! Chromium may quantise timestamps (it does without its WebGPU developer features); a pair
//! whose end is not after its beginning is dropped (counted in `untimed`).

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::device::Gpu;

/// The frames that may be timed at once (each a 16-byte readback in flight).
pub const GPU_TIMING_SLOTS: usize = 8;

/// The most times kept before they are taken (the oldest are dropped past it).
const KEPT: usize = 20_000;

/// Each slot's place in the resolve buffer (`wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT`).
const STRIDE: u64 = wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT;

/// The reason timing cannot be turned on: the device has no `TIMESTAMP_QUERY`.
pub const NO_TIMESTAMP_QUERY: &str = "noTimestampQuery";

/// A slot's state: free, its frame submitted, that submission done, its readback mapping.
const FREE: u8 = 0;
const SUBMITTED: u8 = 1;
const DONE: u8 = 2;
const READING: u8 = 3;

struct Slot {
    read: wgpu::Buffer,
    state: Arc<AtomicU8>,
}

/// The timestamp queries, their buffers and the times measured.
pub(crate) struct GpuTimer {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    slots: Vec<Slot>,
    scratch: wgpu::TextureView,
    /// Nanoseconds per timestamp tick (1 on the web).
    period: f64,
    times: Arc<Mutex<Vec<f64>>>,
    untimed: Arc<AtomicU64>,
}

/// A frame being timed: the slot its pair goes to.
pub(crate) struct Armed {
    slot: usize,
}

impl GpuTimer {
    /// The queries on `gpu`'s device; [`NO_TIMESTAMP_QUERY`] when it has none.
    pub(crate) fn new(gpu: &Gpu) -> Result<GpuTimer, &'static str> {
        let device = gpu.device();
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return Err(NO_TIMESTAMP_QUERY);
        }
        #[allow(clippy::cast_possible_truncation)]
        let pairs = (2 * GPU_TIMING_SLOTS) as u32;
        let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("fin-compositor composite timing"),
            ty: wgpu::QueryType::Timestamp,
            count: pairs,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fin-compositor timing resolve"),
            size: STRIDE * GPU_TIMING_SLOTS as u64,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let slots = (0..GPU_TIMING_SLOTS)
            .map(|_| Slot {
                read: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("fin-compositor timing read"),
                    size: 16,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                state: Arc::new(AtomicU8::new(FREE)),
            })
            .collect();
        let scratch = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("fin-compositor timing bracket"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        Ok(GpuTimer {
            queries,
            resolve,
            slots,
            scratch,
            period: f64::from(gpu.queue().get_timestamp_period()),
            times: Arc::new(Mutex::new(Vec::new())),
            untimed: Arc::new(AtomicU64::new(0)),
        })
    }

    /// A free slot for the next frame, or `None` (counted untimed) when all are in flight.
    pub(crate) fn arm(&self) -> Option<Armed> {
        let slot = self.slots.iter().position(|s| {
            s.state
                .compare_exchange(FREE, SUBMITTED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        });
        if slot.is_none() {
            self.untimed.fetch_add(1, Ordering::Relaxed);
        }
        slot.map(|slot| Armed { slot })
    }

    /// The bracket submitted before the frame and the one after it, each a pass whose beginning
    /// is written: before, a 1×1 clear; after, a pass that loads and stores `target` (the frame's
    /// output pass wrote it, so it starts only once the frame is done).
    pub(crate) fn brackets(
        &self,
        device: &wgpu::Device,
        a: &Armed,
        target: &wgpu::Texture,
    ) -> [wgpu::CommandBuffer; 2] {
        let at = index(a.slot);
        let mut begin = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("timing begin"),
        });
        self.stamp(
            &mut begin,
            &self.scratch,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            at,
        );
        let mut end = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("timing end"),
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        self.stamp(&mut end, &view, wgpu::LoadOp::Load, at + 1);
        [begin.finish(), end.finish()]
    }

    /// A pass on `view` that draws nothing and writes timestamp `index` at its beginning.
    fn stamp(
        &self,
        enc: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        load: wgpu::LoadOp<wgpu::Color>,
        index: u32,
    ) {
        enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("timing"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                query_set: &self.queries,
                beginning_of_pass_write_index: Some(index),
                end_of_pass_write_index: None,
            }),
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }

    /// The frame of `a` was submitted: its slot is resolved once that work is done.
    pub(crate) fn submitted(&self, queue: &wgpu::Queue, a: Armed) {
        let state = Arc::clone(&self.slots[a.slot].state);
        queue.on_submitted_work_done(move || state.store(DONE, Ordering::Release));
    }

    /// Every slot whose frame is done resolved into its buffer (one submission) and mapped:
    /// its time is kept, the slot freed.
    pub(crate) fn resolve(&self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let done: Vec<usize> = (0..self.slots.len())
            .filter(|&i| {
                self.slots[i]
                    .state
                    .compare_exchange(DONE, READING, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            })
            .collect();
        if done.is_empty() {
            return;
        }
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("timing resolve"),
        });
        for &i in &done {
            let (at, offset) = (index(i), STRIDE * i as u64);
            enc.resolve_query_set(&self.queries, at..at + 2, &self.resolve, offset);
            enc.copy_buffer_to_buffer(&self.resolve, offset, &self.slots[i].read, 0, 16);
        }
        queue.submit([enc.finish()]);
        for &i in &done {
            self.read(i);
        }
    }

    /// Maps slot `i`'s resolved pair: its time kept (or counted untimed), the slot freed.
    fn read(&self, i: usize) {
        let slot = &self.slots[i];
        let read = slot.read.clone();
        let state = Arc::clone(&slot.state);
        let times = Arc::clone(&self.times);
        let untimed = Arc::clone(&self.untimed);
        let period = self.period;
        slot.read.map_async(wgpu::MapMode::Read, .., move |r| {
            let ms = r.ok().and_then(|()| {
                let pair = read.get_mapped_range(..).ok().map(|v| {
                    let tick =
                        |i: usize| u64::from_le_bytes(v[i..i + 8].try_into().unwrap_or([0; 8]));
                    (tick(0), tick(8))
                });
                read.unmap();
                pair.and_then(|(b, e)| elapsed_ms(b, e, period))
            });
            match ms {
                Some(ms) => {
                    let mut t = times
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if t.len() >= KEPT {
                        t.remove(0);
                    }
                    t.push(ms);
                }
                None => {
                    untimed.fetch_add(1, Ordering::Relaxed);
                }
            }
            state.store(FREE, Ordering::Release);
        });
    }

    /// The times measured since the last take (ms, in the order they landed).
    pub(crate) fn take(&self) -> Vec<f64> {
        std::mem::take(
            &mut *self
                .times
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// Frames drawn while timing was on that have no time (every slot in flight, or a pair
    /// whose end was not after its beginning).
    pub(crate) fn untimed(&self) -> u64 {
        self.untimed.load(Ordering::Relaxed)
    }
}

impl crate::gpu::Compositor {
    /// Times every frame drawn onto a target from now on (`on`), or none (the default). Turning
    /// it on is [`NO_TIMESTAMP_QUERY`] where `gpu`'s device has no timestamp queries; turning it
    /// off drops the times not taken yet. A device opened again needs it turned on again.
    pub fn set_gpu_timing(&mut self, gpu: &Gpu, on: bool) -> Result<(), &'static str> {
        if !on {
            self.timer = None;
            return Ok(());
        }
        if self.timer.is_none() {
            self.timer = Some(GpuTimer::new(gpu)?);
        }
        Ok(())
    }

    /// The composite GPU times (ms) landed since the last take; none while timing is off. The
    /// frames done since are resolved now, their times landing for a later take.
    pub fn take_gpu_times(&mut self, gpu: &Gpu) -> Vec<f64> {
        let Some(t) = self.timer.as_ref() else {
            return Vec::new();
        };
        t.resolve(gpu.device(), gpu.queue());
        t.take()
    }

    /// The frames drawn while timing was on that have no time ([`GpuTimer::untimed`]).
    pub fn gpu_untimed(&self) -> u64 {
        self.timer.as_ref().map_or(0, GpuTimer::untimed)
    }
}

/// Test hooks (feature `testing`).
#[cfg(feature = "testing")]
impl crate::gpu::Compositor {
    /// Holds every free timing slot as if its frame were in flight and never done: the frames
    /// drawn after find none free. Answers how many it took.
    pub fn hold_gpu_timing_slots_for_test(&mut self) -> usize {
        let Some(t) = self.timer.as_ref() else {
            return 0;
        };
        let free = t
            .slots
            .iter()
            .filter(|s| s.state.load(Ordering::Acquire) == FREE)
            .count();
        (0..free).filter_map(|_| t.arm()).count()
    }
}

#[allow(clippy::cast_possible_truncation)]
fn index(slot: usize) -> u32 {
    (2 * slot) as u32
}

/// The time between two ticks of `period` ns, in ms; `None` unless the end is after the
/// beginning.
#[allow(clippy::cast_precision_loss)]
fn elapsed_ms(begin: u64, end: u64, period: f64) -> Option<f64> {
    (end > begin).then(|| (end - begin) as f64 * period / 1e6)
}

#[cfg(test)]
mod tests {
    use super::elapsed_ms;

    #[test]
    fn elapsed_is_ticks_times_period_and_needs_the_end_after_the_beginning() {
        assert_eq!(elapsed_ms(1_000, 2_501_000, 1.0), Some(2.5));
        assert_eq!(elapsed_ms(10, 110, 2.0), Some(0.0002));
        assert_eq!(elapsed_ms(5, 5, 1.0), None);
        assert_eq!(elapsed_ms(9, 5, 1.0), None);
    }
}
