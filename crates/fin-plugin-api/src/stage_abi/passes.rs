//! Stage ABI 1's limits (pl §10.4): at most 8 passes, each `same` or `{"level": k}`, reading only
//! earlier passes (a DAG over the host's pictures and earlier passes, `stagePasses`) and never
//! finer than any picture it reads, so no pass upscales; the uniform block at most
//! [`MAX_STAGE_PARAMS`] `vec4f` slots (`stageUniform`); at most 4 static PNG textures, 8 or 16
//! bit, 4,096² each and 64 MiB decoded per entry (`stageTextures`); an effect's pad at most 512
//! timeline px per side (`stageBounds`).

use super::prelude::Bound;
use super::validate::StageProblem;
use crate::manifest::media::{EffectBounds, PackParam, PassSize};

/// The most passes an entry runs.
pub const MAX_PASSES: usize = 8;

/// The most parameters an entry declares: binding 0 is at most
/// `HEADER_BYTES + 16 × MAX_STAGE_PARAMS` (1,088) bytes.
pub const MAX_STAGE_PARAMS: usize = 64;

/// The most static textures an entry declares.
pub const MAX_TEXTURES: usize = 4;

/// The largest side of a static texture, in texels.
pub const MAX_TEXTURE_SIDE: u32 = 4096;

/// The most an entry's static textures take decoded, as RGBA of their bit depth.
pub const MAX_TEXTURE_BYTES: u64 = 64 * 1024 * 1024;

/// The largest pad an effect declares, in timeline px per side (a layer's chain sums its
/// effects' pads, capped at the same number).
pub const MAX_PAD: f64 = 512.0;

/// One pass as the rules see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassDecl {
    pub entry: String,
    pub size: PassSize,
}

/// The level below the stage's input a picture is at: the host's at 0, a pass's its own.
fn level_of(b: Bound, passes: &[PassDecl]) -> Option<u32> {
    match b {
        Bound::Picture(_) => Some(0),
        Bound::Pass(j) => passes.get(j).map(|p| p.size.level()),
        Bound::Block | Bound::Texture(_) | Bound::Asset(_) => None,
    }
}

/// The pass rules over what each pass reads (`reads[i]`, from `naga`'s analysis).
pub fn check_reads(passes: &[PassDecl], reads: &[Vec<Bound>]) -> Vec<StageProblem> {
    let mut out = Vec::new();
    for (i, (p, read)) in passes.iter().zip(reads).enumerate() {
        for b in read {
            if let Bound::Pass(j) = *b
                && j >= i
            {
                out.push(
                    StageProblem::new(
                        "stagePasses",
                        format!("/passes/{i}"),
                        format!(
                            "pass {} reads pass_{j}, which is not an earlier pass: the passes \
                             form a graph with a cycle",
                            p.entry
                        ),
                    )
                    .entry(&p.entry),
                );
                continue;
            }
            if let Some(level) = level_of(*b, passes)
                && p.size.level() < level
            {
                out.push(
                    StageProblem::new(
                        "stagePasses",
                        format!("/passes/{i}/size"),
                        format!(
                            "pass {} writes level {} but reads a picture at level {level}: a \
                             pass is never finer than what it reads",
                            p.entry,
                            p.size.level()
                        ),
                    )
                    .entry(&p.entry),
                );
            }
        }
    }
    out
}

/// The count limits: passes and parameters.
pub fn check_counts(passes: usize, params: usize) -> Vec<StageProblem> {
    let mut out = Vec::new();
    if passes == 0 || passes > MAX_PASSES {
        out.push(StageProblem::new(
            "stagePasses",
            "/passes",
            format!("{passes} passes; an entry runs 1 to {MAX_PASSES}"),
        ));
    }
    if params > MAX_STAGE_PARAMS {
        out.push(StageProblem::new(
            "stageUniform",
            "/params",
            format!(
                "{params} parameters: the uniform block holds at most {MAX_STAGE_PARAMS} \
                 (one vec4f each after the 64-byte header)"
            ),
        ));
    }
    out
}

/// An effect's `bounds`: a pad of 0 to 512, or a `number` parameter whose range is within it.
pub fn check_bounds(bounds: Option<&EffectBounds>, params: &[PackParam]) -> Vec<StageProblem> {
    let Some(b) = bounds else {
        return Vec::new();
    };
    let bad = |pointer: &str, what: String| vec![StageProblem::new("stageBounds", pointer, what)];
    match (b.pad, &b.pad_param) {
        (Some(pad), None) if (0.0..=MAX_PAD).contains(&pad) => Vec::new(),
        (Some(pad), None) => bad(
            "/bounds/pad",
            format!("pad {pad}: 0 to {MAX_PAD} timeline px per side"),
        ),
        (None, Some(name)) => {
            let range = params
                .iter()
                .find(|p| &p.name == name && p.ty == "number")
                .and_then(|p| match (p.min, p.max) {
                    (
                        Some(crate::manifest::media::PackParamBound::Number(lo)),
                        Some(crate::manifest::media::PackParamBound::Number(hi)),
                    ) => Some((lo, hi)),
                    _ => None,
                });
            match range {
                Some((lo, hi)) if lo >= 0.0 && hi <= MAX_PAD => Vec::new(),
                Some((lo, hi)) => bad(
                    "/bounds/padParam",
                    format!("{name} ranges {lo} to {hi}: a pad is 0 to {MAX_PAD}"),
                ),
                None => bad(
                    "/bounds/padParam",
                    format!("{name} is not a number parameter of this entry"),
                ),
            }
        }
        _ => bad(
            "/bounds",
            "bounds names exactly one of `pad` and `padParam`".into(),
        ),
    }
}

/// A PNG's size and bit depth, from its IHDR chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PngInfo {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
}

impl PngInfo {
    /// Its bytes decoded to RGBA at its bit depth (`None`: more than a `u64` holds).
    pub fn decoded_bytes(&self) -> Option<u64> {
        u64::from(self.width)
            .checked_mul(u64::from(self.height))?
            .checked_mul(4)?
            .checked_mul(u64::from(self.bit_depth / 8))
    }
}

/// What reading a package file gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRead {
    /// Not in the package: the files rule reports it.
    Missing,
    /// In the package, but its bytes could not be read (`fileUnreadable`).
    Unreadable,
    Bytes(Vec<u8>),
}

/// Why a static texture is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PngProblem {
    /// Not a well-formed 8- or 16-bit, non-indexed, still PNG of at most 4,096² texels.
    Invalid(String),
    /// Well-formed, but it decodes to this many bytes, over what the entry has left.
    OverBudget(u64),
}

/// The decoder's own allowance for chunks before the image data (ICC profiles, text).
const PNG_METADATA_BYTES: u64 = 1 << 20;

/// `bytes`' chunk structure (PNG §5): the signature, then chunks of a length up to 2³¹−1, a
/// type of four ASCII letters and a CRC-32 that matches (ancillary chunks too, which `png`
/// skips silently when theirs is bad), IHDR first, IEND last with nothing after it. Returns
/// the IDAT chunks' data, concatenated: the zlib stream.
fn png_chunks(bytes: &[u8]) -> Result<Vec<u8>, String> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    let mut rest = bytes.strip_prefix(SIGNATURE).ok_or("no PNG signature")?;
    let mut zlib = Vec::new();
    let mut first = true;
    loop {
        if rest.len() < 12 {
            return Err("it ends before IEND".into());
        }
        let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]);
        let ty = &rest[4..8];
        if len > 0x7fff_ffff || !ty.iter().all(u8::is_ascii_alphabetic) {
            return Err("a malformed chunk header".into());
        }
        let len = len as usize;
        let Some(crc) = rest.get(8 + len..12 + len) else {
            return Err("it ends inside a chunk".into());
        };
        let name = String::from_utf8_lossy(ty);
        if crc32fast::hash(&rest[4..8 + len]).to_be_bytes() != crc {
            return Err(format!("the {name} chunk's CRC does not match"));
        }
        if first != (ty == b"IHDR") {
            return Err("IHDR is not the first chunk, once".into());
        }
        first = false;
        if ty == b"IDAT" {
            zlib.extend_from_slice(&rest[8..8 + len]);
        }
        rest = &rest[12 + len..];
        if ty == b"IEND" {
            return if rest.is_empty() {
                Ok(zlib)
            } else {
                Err("bytes after IEND".into())
            };
        }
    }
}

/// Reads `bytes` as a PNG whole, within `budget` decoded bytes: its chunks ([`png_chunks`]),
/// its IHDR as the PNG spec has it (length 13, sizes 1 to 2³¹−1, a legal colour type and depth,
/// methods 0), the image data's zlib stream inflated end to end with its Adler-32 (which `png`
/// leaves unchecked once it has the pixels), and the image decoded, each only once its decoded
/// size is known to fit. 8 or 16 bits per channel, not indexed, not animated.
pub fn read_png(bytes: &[u8], budget: u64) -> Result<PngInfo, PngProblem> {
    let invalid = |why: String| PngProblem::Invalid(format!("not a valid PNG: {why}"));
    let zlib = png_chunks(bytes).map_err(invalid)?;
    let bad = |e: png::DecodingError| PngProblem::Invalid(format!("not a valid PNG: {e}"));
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.ignore_checksums(false);
    d.set_transformations(png::Transformations::IDENTITY);
    d.set_limits(png::Limits {
        bytes: usize::try_from(budget.saturating_add(PNG_METADATA_BYTES)).unwrap_or(usize::MAX),
    });
    let mut r = d.read_info().map_err(bad)?;
    let i = r.info();
    let info = PngInfo {
        width: i.width,
        height: i.height,
        bit_depth: i.bit_depth as u8,
    };
    if i.animation_control.is_some() {
        return Err(PngProblem::Invalid(
            "an animated PNG: a texture is one image".into(),
        ));
    }
    if !matches!(info.bit_depth, 8 | 16) || i.color_type == png::ColorType::Indexed {
        return Err(PngProblem::Invalid(format!(
            "{}-bit or indexed: a texture is 8 or 16 bits per channel",
            info.bit_depth
        )));
    }
    if info.width.max(info.height) > MAX_TEXTURE_SIDE || info.width.min(info.height) == 0 {
        return Err(PngProblem::Invalid(format!(
            "{}×{}: a texture is 1 to {MAX_TEXTURE_SIDE} texels a side",
            info.width, info.height
        )));
    }
    let decoded = info.decoded_bytes().unwrap_or(u64::MAX);
    if decoded > budget {
        return Err(PngProblem::OverBudget(decoded));
    }
    // The stream inflates to the filtered rows: at most the decoded bytes plus a filter byte
    // per row of each of Adam7's 7 passes.
    let limit = decoded
        .saturating_add(8 * (u64::from(info.height) + 8))
        .min(usize::MAX as u64) as usize;
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&zlib, limit).map_err(|e| {
        invalid(format!(
            "its image data does not inflate whole: {:?}",
            e.status
        ))
    })?;
    drop(zlib);
    let size = r
        .output_buffer_size()
        .ok_or_else(|| PngProblem::Invalid("not a valid PNG: its size overflows".into()))?;
    let mut buf = vec![0; size];
    r.next_frame(&mut buf).map_err(bad)?;
    r.finish().map_err(bad)?;
    Ok(info)
}

/// The static textures' count, checked before any is read.
pub fn check_texture_count(count: usize) -> Vec<StageProblem> {
    if count > MAX_TEXTURES {
        return vec![StageProblem::new(
            "stageTextures",
            "/textures",
            format!("{count} textures; at most {MAX_TEXTURES}"),
        )];
    }
    Vec::new()
}

/// The static textures `files`, read with `read` one at a time and each checked and dropped
/// before the next is read; together they decode to at most [`MAX_TEXTURE_BYTES`]. A missing
/// file is the files rule's.
pub fn check_textures(files: &[&str], read: &dyn Fn(&str) -> FileRead) -> Vec<StageProblem> {
    let mut out = check_texture_count(files.len());
    if !out.is_empty() {
        return out;
    }
    let mut total = 0u64;
    for (i, file) in files.iter().enumerate() {
        let pointer = format!("/textures/{i}/file");
        let bytes = match read(file) {
            FileRead::Missing => continue,
            FileRead::Unreadable => {
                out.push(StageProblem::new(
                    "fileUnreadable",
                    pointer,
                    format!("{file} is in the package but cannot be read"),
                ));
                continue;
            }
            FileRead::Bytes(b) => b,
        };
        match read_png(&bytes, MAX_TEXTURE_BYTES - total) {
            Ok(info) => total += info.decoded_bytes().unwrap_or(0),
            Err(PngProblem::Invalid(why)) => {
                out.push(StageProblem::new("stageTextures", pointer, why));
            }
            Err(PngProblem::OverBudget(n)) => {
                out.push(StageProblem::new(
                    "stageTextures",
                    "/textures",
                    format!(
                        "{} bytes decoded or more; an entry's textures take at most \
                         {MAX_TEXTURE_BYTES}",
                        total.saturating_add(n)
                    ),
                ));
                break;
            }
        }
    }
    out
}
