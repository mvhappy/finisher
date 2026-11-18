//! The boundary model file and its gradient-boosted tree evaluator (plan 8C Decision 25).
//!
//! # The file (`FINGBT1`, all integers and floats little-endian)
//!
//! | bytes | field |
//! |---|---|
//! | 8 | magic `FINGBT1\0` |
//! | 8 | `u64` feature-set hash: must equal [`FEATURE_SET_HASH`] |
//! | 2 | `u16` feature count: must equal [`FEATURE_COUNT`] |
//! | 1 | `u8` target: 0 start, 1 end ([`Boundary::code`]) |
//! | 1 | `u8` reserved, 0 |
//! | 4 | `f32` base score, ms |
//! | 4 | `u32` tree count, 1 … [`MAX_TREES`] |
//! | per tree | `u32` node count (1 … [`MAX_NODES`]), then that many 18-byte nodes |
//!
//! A node is `(feature u16, threshold f32, left u32, right u32, leaf f32)`. `feature` =
//! [`LEAF`] marks a leaf, whose `threshold`, `left` and `right` are 0 and whose `leaf` is its
//! value in ms; any other `feature` is a split (an index below [`FEATURE_COUNT`]) whose `leaf` is
//! 0. Children are indices into the same tree, each **greater** than its parent's (so a tree
//! cannot cycle), and every node but the root (node 0) is the child of exactly one split. Every
//! float is finite and none is −0.0 (it compares and sums exactly like +0.0, so +0.0 is the one
//! spelling). Nothing follows the last tree. Each rule has one refusal ([`ParseError`]);
//! one meaning per file, so the file's SHA-256 names the model.
//!
//! # Evaluation
//!
//! A split sends the vector **left when `x < threshold`** (`f32` against `f32`, XGBoost's
//! convention), else right. The prediction is the base score, then each tree's leaf in storage
//! order, summed in `f64` ([`Model::predict`]); the same file and features give the same bits on
//! every target (A0).

use fin_core::CoreError;

use super::features::{FEATURE_COUNT, FEATURE_SET_HASH, Features};
use super::{Boundary, failed};

/// The file's first eight bytes.
pub const MAGIC: [u8; 8] = *b"FINGBT1\0";
/// The `feature` value of a leaf.
pub const LEAF: u16 = u16::MAX;
/// The most trees a file holds.
pub const MAX_TREES: u32 = 4_096;
/// The most nodes one tree holds.
pub const MAX_NODES: u32 = 1 << 16;
/// Header bytes before the first tree.
const HEADER_LEN: usize = 28;
/// Bytes per node.
const NODE_LEN: usize = 18;

/// One tree node (the module docs give the encoding).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Node {
    pub feature: u16,
    pub threshold: f32,
    pub left: u32,
    pub right: u32,
    pub leaf: f32,
}

impl Node {
    /// A leaf of value `ms`.
    pub fn leaf(ms: f32) -> Node {
        Node {
            feature: LEAF,
            threshold: 0.0,
            left: 0,
            right: 0,
            leaf: ms,
        }
    }

    /// A split on `feature`: left when the value is below `threshold`.
    pub fn split(feature: u16, threshold: f32, left: u32, right: u32) -> Node {
        Node {
            feature,
            threshold,
            left,
            right,
            leaf: 0.0,
        }
    }

    fn is_leaf(&self) -> bool {
        self.feature == LEAF
    }
}

/// Why a model file is refused: one variant per rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// The first eight bytes are not [`MAGIC`].
    Magic,
    /// The file ends inside the header or a tree.
    Truncated,
    /// Bytes follow the last tree.
    Trailing,
    /// The feature-set hash is not [`FEATURE_SET_HASH`].
    FeatureHash,
    /// The feature count is not [`FEATURE_COUNT`].
    FeatureCount,
    /// The target byte is neither 0 nor 1, or the reserved byte is not 0.
    Target,
    /// No tree, or more than [`MAX_TREES`].
    TreeCount,
    /// A tree with no node, or more than [`MAX_NODES`].
    NodeCount,
    /// A split's feature is not below [`FEATURE_COUNT`].
    Feature,
    /// A base score, threshold or leaf is NaN or infinite.
    NotFinite,
    /// A base score, threshold or leaf is −0.0: it compares and sums exactly like +0.0, so only
    /// +0.0 is written.
    NegativeZero,
    /// A leaf with a threshold or children, or a split with a leaf value.
    NotCanonical,
    /// A child index is not inside its tree.
    ChildRange,
    /// A child index is not greater than its parent's (a back edge: the tree would cycle).
    Cycle,
    /// A node that is the child of two splits, or of none (other than the root).
    Shared,
}

impl ParseError {
    /// The reason's wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            ParseError::Magic => "magic",
            ParseError::Truncated => "truncated",
            ParseError::Trailing => "trailing",
            ParseError::FeatureHash => "featureHash",
            ParseError::FeatureCount => "featureCount",
            ParseError::Target => "target",
            ParseError::TreeCount => "treeCount",
            ParseError::NodeCount => "nodeCount",
            ParseError::Feature => "feature",
            ParseError::NotFinite => "notFinite",
            ParseError::NegativeZero => "negativeZero",
            ParseError::NotCanonical => "notCanonical",
            ParseError::ChildRange => "childRange",
            ParseError::Cycle => "cycle",
            ParseError::Shared => "shared",
        }
    }

    /// As `ANALYSIS_FAILED {stage: "boundary", model, reason}` naming the model and the
    /// reason.
    pub fn into_error(self, at: &str) -> CoreError {
        failed(format!("model {at}: {}", self.as_str()))
            .with_detail("model", at)
            .with_detail("reason", self.as_str())
    }
}

/// A parsed, checked boundary model.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    target: Boundary,
    base: f32,
    trees: Vec<Vec<Node>>,
}

impl Model {
    /// A model from its parts, under the same rules as [`Model::parse`] (Task 24's converter
    /// and the tests build files this way).
    pub fn new(target: Boundary, base: f32, trees: Vec<Vec<Node>>) -> Result<Model, ParseError> {
        if !base.is_finite() {
            return Err(ParseError::NotFinite);
        }
        if is_negative_zero(base) {
            return Err(ParseError::NegativeZero);
        }
        if trees.is_empty() || trees.len() > MAX_TREES as usize {
            return Err(ParseError::TreeCount);
        }
        for tree in &trees {
            check_tree(tree)?;
        }
        Ok(Model {
            target,
            base,
            trees,
        })
    }

    /// Parses and checks a `FINGBT1` file.
    pub fn parse(bytes: &[u8]) -> Result<Model, ParseError> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(8)? != MAGIC {
            return Err(ParseError::Magic);
        }
        if r.u64()? != FEATURE_SET_HASH {
            return Err(ParseError::FeatureHash);
        }
        if usize::from(r.u16()?) != FEATURE_COUNT {
            return Err(ParseError::FeatureCount);
        }
        let target = Boundary::from_code(r.u8()?).ok_or(ParseError::Target)?;
        if r.u8()? != 0 {
            return Err(ParseError::Target);
        }
        let base = r.f32()?;
        let count = r.u32()?;
        if count == 0 || count > MAX_TREES {
            return Err(ParseError::TreeCount);
        }
        let mut trees = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let nodes = r.u32()?;
            if nodes == 0 || nodes > MAX_NODES {
                return Err(ParseError::NodeCount);
            }
            if r.left() < nodes as usize * NODE_LEN {
                return Err(ParseError::Truncated);
            }
            let mut tree = Vec::with_capacity(nodes as usize);
            for _ in 0..nodes {
                tree.push(Node {
                    feature: r.u16()?,
                    threshold: r.f32()?,
                    left: r.u32()?,
                    right: r.u32()?,
                    leaf: r.f32()?,
                });
            }
            trees.push(tree);
        }
        if r.left() != 0 {
            return Err(ParseError::Trailing);
        }
        Model::new(target, base, trees)
    }

    /// Parses a file, refusing it unless it is a `target` model; `name` labels the error.
    pub fn parse_for(bytes: &[u8], target: Boundary, name: &str) -> Result<Model, CoreError> {
        let model = Model::parse(bytes).map_err(|e| e.into_error(name))?;
        if model.target != target {
            return Err(ParseError::Target.into_error(name));
        }
        Ok(model)
    }

    /// The file's bytes (the inverse of [`Model::parse`]).
    pub fn to_bytes(&self) -> Vec<u8> {
        let nodes: usize = self.trees.iter().map(Vec::len).sum();
        let mut out = Vec::with_capacity(HEADER_LEN + 4 * self.trees.len() + NODE_LEN * nodes);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&FEATURE_SET_HASH.to_le_bytes());
        out.extend_from_slice(&(FEATURE_COUNT as u16).to_le_bytes());
        out.push(self.target.code());
        out.push(0);
        out.extend_from_slice(&self.base.to_le_bytes());
        out.extend_from_slice(&(self.trees.len() as u32).to_le_bytes());
        for tree in &self.trees {
            out.extend_from_slice(&(tree.len() as u32).to_le_bytes());
            for n in tree {
                out.extend_from_slice(&n.feature.to_le_bytes());
                out.extend_from_slice(&n.threshold.to_le_bytes());
                out.extend_from_slice(&n.left.to_le_bytes());
                out.extend_from_slice(&n.right.to_le_bytes());
                out.extend_from_slice(&n.leaf.to_le_bytes());
            }
        }
        out
    }

    /// Which boundary the model corrects.
    pub fn target(&self) -> Boundary {
        self.target
    }

    /// The number of trees.
    pub fn trees(&self) -> usize {
        self.trees.len()
    }

    /// The predicted offset in ms: the base score plus every tree's leaf, in storage order, in
    /// `f64`. Each walk ends: children only point forward.
    pub fn predict(&self, features: &Features) -> f64 {
        let mut sum = f64::from(self.base);
        for tree in &self.trees {
            let mut n = &tree[0];
            while !n.is_leaf() {
                let x = features.0[usize::from(n.feature)];
                n = &tree[if x < n.threshold { n.left } else { n.right } as usize];
            }
            sum += f64::from(n.leaf);
        }
        sum
    }
}

fn is_negative_zero(v: f32) -> bool {
    v.to_bits() == (-0.0f32).to_bits()
}

fn check_tree(tree: &[Node]) -> Result<(), ParseError> {
    if tree.is_empty() || tree.len() > MAX_NODES as usize {
        return Err(ParseError::NodeCount);
    }
    let mut parents = vec![0u8; tree.len()];
    for (i, n) in tree.iter().enumerate() {
        if !n.threshold.is_finite() || !n.leaf.is_finite() {
            return Err(ParseError::NotFinite);
        }
        // A split's threshold or a leaf's value (the other field must be +0.0: canonical).
        if is_negative_zero(if n.is_leaf() { n.leaf } else { n.threshold }) {
            return Err(ParseError::NegativeZero);
        }
        if n.is_leaf() {
            if n.threshold.to_bits() != 0 || n.left != 0 || n.right != 0 {
                return Err(ParseError::NotCanonical);
            }
            continue;
        }
        if usize::from(n.feature) >= FEATURE_COUNT {
            return Err(ParseError::Feature);
        }
        if n.leaf.to_bits() != 0 {
            return Err(ParseError::NotCanonical);
        }
        for c in [n.left, n.right] {
            let c = c as usize;
            if c >= tree.len() {
                return Err(ParseError::ChildRange);
            }
            if c <= i {
                return Err(ParseError::Cycle);
            }
            parents[c] += 1;
            if parents[c] > 1 {
                return Err(ParseError::Shared);
            }
        }
    }
    if parents.iter().skip(1).any(|&p| p != 1) {
        return Err(ParseError::Shared);
    }
    Ok(())
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn left(&self) -> usize {
        self.bytes.len() - self.at
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], ParseError> {
        if self.left() < n {
            return Err(ParseError::Truncated);
        }
        let s = &self.bytes[self.at..self.at + n];
        self.at += n;
        Ok(s)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ParseError> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }

    fn u8(&mut self) -> Result<u8, ParseError> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, ParseError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32, ParseError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64, ParseError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn f32(&mut self) -> Result<f32, ParseError> {
        Ok(f32::from_le_bytes(self.array()?))
    }
}
