//! The texture pool (spec §5.1): intermediates keyed by (size, format, usage, mip levels),
//! handed out at most once per frame and recycled when the frame ends, so a steady sequence of
//! frames allocates nothing after its first. A texture no later pass of the frame reads may go
//! back early ([`Pool::release`], [`Pool::release_since`]); the next `acquire` may hand it out
//! again, and the passes keep their order in the frame's one encoder.
//!
//! **Memory** ([`crate::memory`]): the pool counts the bytes of every texture it owns (handed
//! out or free). What is handed out at once never passes the frame cap: an `acquire` past it
//! fails with `MEDIA_LIMIT {limit: gpuMemory, bytes, budget}` before anything is allocated (a
//! backstop: the walk refuses such draws first). When a frame ends, free textures are evicted
//! least recently used first until what the pool keeps is under the retained cap.

use std::collections::HashMap;

use fin_core::CoreError;
use serde_json::json;

/// What a pooled texture is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
    pub usage: wgpu::TextureUsages,
    pub mips: u32,
    /// The layers of a 3D texture (a LUT, `stage_inputs.rs`); 1 for every 2D one.
    pub depth: u32,
}

/// The textures the pool owns now and their bytes (base level ×4/3 for mipped ones), how many
/// it has made since it was created, and the most it handed out at once in the last frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PoolStats {
    pub textures: usize,
    pub bytes: u64,
    pub created: usize,
    pub peak: u64,
}

#[derive(Default)]
pub(crate) struct Pool {
    /// Free textures by key, each with the tick it was last used at.
    free: HashMap<Key, Vec<(wgpu::Texture, u64)>>,
    in_use: Vec<(Key, wgpu::Texture)>,
    stats: PoolStats,
    /// Bytes handed out now.
    live: u64,
    /// The frame cap (`None` before the first frame: unlimited).
    cap: Option<u64>,
    tick: u64,
}

fn bytes(k: &Key) -> u64 {
    let texel = k.format.block_copy_size(None).unwrap_or(4) as u64;
    let base = u64::from(k.width) * u64::from(k.height) * u64::from(k.depth.max(1)) * texel;
    if k.mips > 1 { base * 4 / 3 } else { base }
}

impl Pool {
    /// Starts a frame (or a scale) whose handed-out textures may not pass `cap` bytes at once.
    pub fn begin_frame(&mut self, cap: u64) {
        self.cap = Some(cap);
        self.stats.peak = self.live;
    }

    /// A texture for `key` no one else holds this frame; `MEDIA_LIMIT {limit: gpuMemory}`
    /// (nothing allocated) when it would take what is handed out past the frame cap.
    pub fn acquire(&mut self, device: &wgpu::Device, key: Key) -> Result<wgpu::Texture, CoreError> {
        let b = bytes(&key);
        if let Some(cap) = self.cap
            && self.live + b > cap
        {
            return Err(CoreError::new(
                "MEDIA_LIMIT",
                "the frame needs more GPU memory than its budget",
            )
            .with_details(json!({ "limit": "gpuMemory", "bytes": self.live + b, "budget": cap })));
        }
        let t = match self.free.get_mut(&key).and_then(Vec::pop) {
            Some((t, _)) => t,
            None => {
                self.stats.textures += 1;
                self.stats.created += 1;
                self.stats.bytes += b;
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("fin-compositor pool"),
                    size: wgpu::Extent3d {
                        width: key.width,
                        height: key.height,
                        depth_or_array_layers: key.depth.max(1),
                    },
                    mip_level_count: key.mips,
                    sample_count: 1,
                    dimension: if key.depth > 1 {
                        wgpu::TextureDimension::D3
                    } else {
                        wgpu::TextureDimension::D2
                    },
                    format: key.format,
                    usage: key.usage,
                    view_formats: &[],
                })
            }
        };
        self.live += b;
        self.stats.peak = self.stats.peak.max(self.live);
        self.in_use.push((key, t.clone()));
        Ok(t)
    }

    /// Returns `t` before the frame ends: no later pass of the frame may read it.
    pub fn release(&mut self, t: &wgpu::Texture) {
        if let Some(i) = self.in_use.iter().position(|(_, u)| u == t) {
            let (k, t) = self.in_use.remove(i);
            self.put_back(k, t);
        } else {
            debug_assert!(false, "released a texture the pool did not hand out");
        }
    }

    /// How many textures are handed out: a mark for [`Pool::release_since`]. **Invariant:** a
    /// mark is a position in the handed-out list, so nothing acquired before the mark may be
    /// released between a mark and its `release_since` (a draw's; group pops and transition
    /// closes release between draws, never inside one; a draw's own stage passes, acquired
    /// after its mark, may go back early, `scratch.rs`). Releasing an earlier texture there
    /// would shift the list and leave some of the draw's textures out until the frame ends: too
    /// little released, never a live texture.
    pub fn mark(&self) -> usize {
        self.in_use.len()
    }

    /// Returns every render target handed out since `mark` (no later pass reads them). A
    /// texture the queue writes (no render-attachment usage: an upload) stays out until the
    /// frame ends: queue writes run before the frame's passes, so it may not be written twice.
    pub fn release_since(&mut self, mark: usize) {
        let mut k = mark.min(self.in_use.len());
        while k < self.in_use.len() {
            if self.in_use[k]
                .0
                .usage
                .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
            {
                let (key, t) = self.in_use.remove(k);
                self.put_back(key, t);
            } else {
                k += 1;
            }
        }
    }

    fn put_back(&mut self, k: Key, t: wgpu::Texture) {
        self.live -= bytes(&k);
        self.tick += 1;
        self.free.entry(k).or_default().push((t, self.tick));
    }

    /// Returns every texture handed out since the last call, then evicts the least recently
    /// used free ones until the pool keeps at most `retained` bytes.
    pub fn end_frame(&mut self, retained: u64) {
        for (k, t) in std::mem::take(&mut self.in_use) {
            self.put_back(k, t);
        }
        if self.stats.bytes <= retained {
            return;
        }
        let mut by_age: Vec<(u64, Key)> = self
            .free
            .iter()
            .flat_map(|(k, ts)| ts.iter().map(move |(_, tick)| (*tick, *k)))
            .collect();
        by_age.sort_unstable_by_key(|(tick, _)| *tick);
        for (tick, k) in by_age {
            if self.stats.bytes <= retained {
                break;
            }
            let ts = self.free.get_mut(&k).expect("listed");
            if let Some(i) = ts.iter().position(|(_, t)| *t == tick) {
                ts.swap_remove(i);
                self.stats.textures -= 1;
                self.stats.bytes -= bytes(&k);
            }
        }
        self.free.retain(|_, ts| !ts.is_empty());
    }

    /// Drops every texture (after a lost device, whose textures are useless).
    pub fn clear(&mut self) {
        self.free.clear();
        self.in_use.clear();
        self.live = 0;
        self.stats = PoolStats {
            created: self.stats.created,
            ..PoolStats::default()
        };
    }

    pub fn stats(&self) -> PoolStats {
        self.stats
    }
}
