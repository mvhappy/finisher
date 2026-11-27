//! A stage's passes and how both compositors run them (6D Decision 5): what each pass reads,
//! the size it writes, and the stage inputs bound after its picture. [`execute`] walks a
//! chain's passes once for either compositor, so the GPU (`scratch.rs`) and the reference
//! (`reference/stages.rs`) pick the same pictures, sizes and levels by construction.
//!
//! **Levels.** Every picture a pass writes lies some whole number of levels below the chain's
//! processed level `ℓ`: a [`PassOp::BoxDown`] one below its input, a
//! [`PassSize::Same`] pass at its input's, a [`PassSize::Level`]`(k)` pass at `k`. The chain's
//! last picture is at [`StageChain::level_delta`](super::StageChain::level_delta) levels
//! below `ℓ`, and the layer pass samples it at `L − ℓ − level_delta` (6D Decision 8's
//! large-radius blur: the blurred copy at `ℓ + k`, sampled back bilinearly).

use std::sync::Arc;

use fin_media::Size;

use super::matte::MattePicture;
use super::{Lut3d, Stage, StageShader};
use crate::matte_track::MatteKey;

/// What a pass does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassOp {
    /// A WGSL fragment entry (the stage ABI of [`crate::stages`]) and its reference twin.
    Shader(StageShader),
    /// The exact 2×2 box of its picture (the mip chain's, `mip.wgsl`), to `⌈w/2⌉ × ⌈h/2⌉`,
    /// one level down. Its uniforms, inputs and size are ignored.
    BoxDown,
}

/// Which picture a pass reads at binding 1 (or as a [`StageInput::Picture`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassInput {
    /// The previous pass's picture (the stage's input for its first pass).
    Previous,
    /// The picture pass `n` of this stage wrote (`n` before this pass).
    Pass(usize),
    /// The stage's input: the previous stage's picture (the chain's for the first stage).
    StageInput,
    /// The chain's input: the ingested picture at level `ℓ`.
    Original,
}

/// The size a shader pass writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassSize {
    /// Its binding-1 picture's size and level.
    Same,
    /// The processed picture's size `k` levels below `ℓ` (each `⌈w/2⌉ × ⌈h/2⌉`, stopping at
    /// 1 × 1; `Level(0)` is the processed size).
    Level(u32),
    /// This many texels at its binding-1 picture's level (the matte stage's alpha of a part
    /// picture, its grid extended over the display box, [`super::matte`]).
    Texels(Size),
}

/// What a pass's target holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum PassFormat {
    /// Premultiplied RGBA (`rgba16float`): a picture.
    #[default]
    Rgba,
    /// One value (`r16float`, read back as `(v, 0, 0, 1)`; the reference keeps it in every
    /// channel): a mask's alpha and its choke and feather passes, a quarter of the memory.
    Single,
}

impl PassFormat {
    /// Bytes a texel of a target of this format takes on the GPU.
    pub fn texel_bytes(self) -> u64 {
        match self {
            PassFormat::Rgba => 8,
            PassFormat::Single => 2,
        }
    }
}

/// What a pass reads after its picture, at bindings 2, 3, … in order: owned data the stage was
/// built with (the reference reads the same values), or another picture of the chain.
#[derive(Debug, Clone, PartialEq)]
pub enum StageInput {
    /// A 3D LUT: on the GPU an `rgba16float` `texture_3d<f32>` of `size³` texels (red
    /// fastest, alpha 1), read with `textureLoad`.
    Lut3d(Arc<Lut3d>),
    /// A matte: on the GPU an `r8unorm` `texture_2d<f32>` of its luma, read with
    /// `textureLoad`.
    Matte(Arc<MattePicture>),
    /// A picture of the chain (`texture_2d<f32>`, premultiplied).
    Picture(PassInput),
    /// A track matte's composite (arch D47): the frame-space picture of a track in the layer's
    /// timeline instance, made by the walk before the layer (`texture_2d<f32>`, premultiplied
    /// R′G′B′A at the instance's accumulation size), each compositor holding its own.
    Track(MatteKey),
}

/// One full-picture pass of a stage.
#[derive(Debug, Clone, PartialEq)]
pub struct StagePass {
    pub op: PassOp,
    /// At binding 0, padded to whole `vec4f`s; absent when empty.
    pub uniforms: Vec<f32>,
    /// The picture at binding 1.
    pub input: PassInput,
    /// Bindings 2, 3, …
    pub inputs: Vec<StageInput>,
    pub size: PassSize,
    /// What its target holds (a box-down pass: its picture's format).
    pub format: PassFormat,
}

impl StagePass {
    /// A shader pass over the previous picture, at its size, with no other input.
    pub fn new(shader: StageShader, uniforms: Vec<f32>) -> StagePass {
        StagePass {
            op: PassOp::Shader(shader),
            uniforms,
            input: PassInput::Previous,
            inputs: Vec::new(),
            size: PassSize::Same,
            format: PassFormat::Rgba,
        }
    }

    /// This pass writing a single value (`PassFormat::Single`).
    pub fn single(self) -> StagePass {
        StagePass {
            format: PassFormat::Single,
            ..self
        }
    }

    /// The box of the previous picture, one level down.
    pub fn box_down() -> StagePass {
        StagePass {
            op: PassOp::BoxDown,
            ..StagePass::new(BOX_SHADER, Vec::new())
        }
    }

    /// This pass reading `input` at binding 1.
    pub fn reading(self, input: PassInput) -> StagePass {
        StagePass { input, ..self }
    }

    /// This pass with `input` bound after the ones it has.
    pub fn with(mut self, input: StageInput) -> StagePass {
        self.inputs.push(input);
        self
    }

    /// This pass writing `size`.
    pub fn at(self, size: PassSize) -> StagePass {
        StagePass { size, ..self }
    }

    /// The shader this pass runs (`None` for a box-down).
    pub fn shader(&self) -> Option<StageShader> {
        match self.op {
            PassOp::Shader(s) => Some(s),
            PassOp::BoxDown => None,
        }
    }
}

/// Never run: a box-down pass's placeholder shader.
const BOX_SHADER: StageShader = StageShader {
    module: "stage box-down",
    source: "",
    entry: "fs_main",
};

/// The size `k` levels below `processed` (`⌈w/2⌉ × ⌈h/2⌉` each, stopping at 1 × 1).
pub fn level_size(processed: Size, k: u32) -> Size {
    let (mut w, mut h) = (processed.width.max(1), processed.height.max(1));
    for _ in 0..k {
        if w == 1 && h == 1 {
            break;
        }
        w = w.div_ceil(2);
        h = h.div_ceil(2);
    }
    Size::new(w, h)
}

/// A pass input as a compositor reads it.
pub(crate) enum Bound<'a, T> {
    Lut3d(&'a Arc<Lut3d>),
    Matte(&'a Arc<MattePicture>),
    /// Another picture of the chain (the matte stage's alpha, read by its apply pass).
    #[cfg_attr(all(target_os = "wasi", not(feature = "reference")), allow(dead_code))]
    Picture(&'a T),
    /// A track matte's composite, which the compositor looks up by its key.
    #[cfg_attr(all(target_os = "wasi", not(feature = "reference")), allow(dead_code))]
    Track(&'a MatteKey),
}

/// One pass to run: the stage and pass, the picture at binding 1, the inputs after it and the
/// size to write.
pub(crate) struct Step<'a, T> {
    /// The reference picks the pass's twin by it.
    #[cfg_attr(not(feature = "reference"), allow(dead_code))]
    pub stage: &'a Stage,
    pub pass: &'a StagePass,
    pub src: &'a T,
    pub inputs: Vec<Bound<'a, T>>,
    pub size: Size,
}

/// A picture of the chain and its level below `ℓ`.
type At<T> = (T, u32);

fn pick<'a, T>(
    sel: PassInput,
    outs: &'a [At<T>],
    start: &'a At<T>,
    original: &'a At<T>,
) -> &'a At<T> {
    match sel {
        PassInput::Previous => outs.last().unwrap_or(start),
        PassInput::Pass(n) => {
            assert!(n < outs.len(), "a pass reads pass {n} before it ran");
            &outs[n]
        }
        PassInput::StageInput => start,
        PassInput::Original => original,
    }
}

/// Runs every pass of `stages` from `input` (the picture at level `ℓ`, `processed` texels):
/// `run` makes each pass's picture of the size it is given. The last picture and its level
/// below `ℓ`.
pub(crate) fn execute<T: Clone>(
    stages: &[Stage],
    input: T,
    processed: Size,
    size_of: impl Fn(&T) -> Size,
    mut run: impl FnMut(Step<'_, T>) -> T,
) -> (T, u32) {
    let original = (input, 0u32);
    let mut cur = original.clone();
    for stage in stages {
        let start = cur;
        let mut outs: Vec<At<T>> = Vec::with_capacity(stage.passes.len());
        for pass in &stage.passes {
            let (src, level) = pick(pass.input, &outs, &start, &original);
            let (size, at) = match (pass.op, pass.size) {
                (PassOp::BoxDown, _) => (level_size(size_of(src), 1), level + 1),
                (PassOp::Shader(_), PassSize::Same) => (size_of(src), *level),
                (PassOp::Shader(_), PassSize::Level(k)) => (level_size(processed, k), k),
                (PassOp::Shader(_), PassSize::Texels(s)) => (s, *level),
            };
            let inputs = pass
                .inputs
                .iter()
                .map(|i| match i {
                    StageInput::Lut3d(l) => Bound::Lut3d(l),
                    StageInput::Matte(m) => Bound::Matte(m),
                    StageInput::Track(k) => Bound::Track(k),
                    StageInput::Picture(sel) => {
                        Bound::Picture(&pick(*sel, &outs, &start, &original).0)
                    }
                })
                .collect();
            let out = run(Step {
                stage,
                pass,
                src,
                inputs,
                size,
            });
            outs.push((out, at));
        }
        cur = outs.pop().unwrap_or(start);
    }
    cur
}
