//! The frozen prelude `stage_abi_1.wgsl` and the bindings the host declares after it (pl §10.4):
//! one rule, by the entry's role and counts, so the module a pack is validated as is the one the
//! compositor compiles.

use std::fmt::Write as _;

/// The prelude's bytes (frozen with stage ABI 1).
pub const PRELUDE: &str = include_str!("stage_abi_1.wgsl");

/// The prelude's header struct.
pub const HEADER_STRUCT: &str = "StageHeader";

/// The host's vertex entry, in the prelude.
pub const VERTEX_ENTRY: &str = "fin_stage_vs";

/// What a shader entry is, which fixes its picture inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageRole {
    /// `input` (the stage's input) and `chain` (the chain's input).
    Effect,
    /// `side_a` (outgoing) and `side_b` (incoming), by role.
    Transition,
    /// No picture input.
    Generator,
    /// `source`: the frame a pane's view runs over (fc §5.13; one `same` pass).
    View,
}

/// A host input picture: level 0 of the stage (an effect's input, a frame-sized side).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    Input,
    Chain,
    SideA,
    SideB,
    Source,
}

impl Picture {
    pub fn name(self) -> &'static str {
        match self {
            Picture::Input => "input",
            Picture::Chain => "chain",
            Picture::SideA => "side_a",
            Picture::SideB => "side_b",
            Picture::Source => "source",
        }
    }
}

impl StageRole {
    /// Its host pictures, bound from 1 in this order.
    pub fn pictures(self) -> &'static [Picture] {
        match self {
            StageRole::Effect => &[Picture::Input, Picture::Chain],
            StageRole::Transition => &[Picture::SideA, Picture::SideB],
            StageRole::Generator => &[],
            StageRole::View => &[Picture::Source],
        }
    }
}

/// What a binding holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    /// Binding 0: the header and the parameters.
    Block,
    Picture(Picture),
    /// The output of pass `i`.
    Pass(usize),
    /// Static texture `i`.
    Texture(usize),
    /// Asset input `i`.
    Asset(usize),
}

/// One host-declared binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub index: u32,
    pub name: String,
    pub bound: Bound,
}

/// The counts the bindings follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageShape {
    pub role: StageRole,
    pub params: usize,
    pub passes: usize,
    pub textures: usize,
    pub inputs: usize,
}

/// The block's name in WGSL.
pub const BLOCK: &str = "stage";

/// The bindings of `shape`, in index order.
pub fn bindings(shape: &StageShape) -> Vec<Binding> {
    let mut v = vec![Binding {
        index: 0,
        name: BLOCK.into(),
        bound: Bound::Block,
    }];
    let mut push = |name: String, bound: Bound| {
        let index = u32::try_from(v.len()).expect("a few bindings");
        v.push(Binding { index, name, bound });
    };
    for p in shape.role.pictures() {
        push(p.name().into(), Bound::Picture(*p));
    }
    for i in 0..shape.passes.saturating_sub(1) {
        push(format!("pass_{i}"), Bound::Pass(i));
    }
    for i in 0..shape.textures {
        push(format!("texture_{i}"), Bound::Texture(i));
    }
    for i in 0..shape.inputs {
        push(format!("asset_{i}"), Bound::Asset(i));
    }
    v
}

/// The WGSL the host declares after the prelude: binding 0's struct and every binding.
pub fn bindings_source(shape: &StageShape) -> String {
    let mut s = String::from("\nstruct StageBlock {\n    header: StageHeader,\n");
    if shape.params > 0 {
        let _ = writeln!(s, "    params: array<vec4f, {}>,", shape.params);
    }
    s.push_str("}\n\n");
    for b in bindings(shape) {
        let ty = match b.bound {
            Bound::Block => "var<uniform> stage: StageBlock".to_string(),
            _ => format!("var {}: texture_2d<f32>", b.name),
        };
        let _ = writeln!(s, "@group(0) @binding({}) {ty};", b.index);
    }
    s.push('\n');
    s
}

/// The module the host compiles for `source`, and the byte offset the pack's source starts at.
pub fn module_source(shape: &StageShape, source: &str) -> (String, usize) {
    let mut text = String::with_capacity(PRELUDE.len() + source.len() + 512);
    text.push_str(PRELUDE);
    text.push_str(&bindings_source(shape));
    let at = text.len();
    text.push_str(source);
    (text, at)
}
