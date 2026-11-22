//! The DXVA filling over a recording backend (6B-2 Task 12; feature `testing`): what
//! `tests/dxva_fill.rs` compares with the golden dumps, the Windows T3 rows bless, and the
//! `dxva_fill` fuzz target checks. [`DxvaRecorder`] assembles each picture exactly as the
//! D3D11VA backend does ([`Assembler`]) and keeps it.
//!
//! **Golden dumps** (`tests/golden/dxva/<stream>.json`): `{stream, source, frames: [{picture,
//! ...}]}`, each frame the [`DxvaPicture`] of picture `picture` (decode order, from 0) in its
//! sparse form ([`sparse`]: zero, `false` and all-zero fields left out). `source` is `hand`
//! for frames written by hand from the DXVA specifications' semantics (the key frames, before
//! any bench run) and `bench` once a Windows GPU bench run decoded the stream T3-exact with
//! `FIN_BLESS_DXVA=1` ([`bless`]); only the frames a dump lists are compared.

use std::path::Path;
use std::time::Duration;

use fin_core::CoreError;
use serde_json::{Map, Value, json};

use crate::LocalDecoder;
use crate::d3d11va::dxva::{
    Assembled, Assembler, BITSTREAM_ALIGN, DxvaBytes, DxvaPicture, NO_PICTURE, PicParamsAv1,
    PicParamsVp9, SliceVpxShort, TileAv1,
};
use crate::frame::DecodedFrame;
use crate::stateless::av1::Av1Machine;
use crate::stateless::vp9::{Vp9Machine, Vp9Options};
use crate::stateless::{
    CodecMachine, Limits, PictureDesc, RecordingBackend, StatelessBackend, StatelessDecoder,
    SurfaceFormat, SurfaceId, Unit,
};
use crate::traits::BackendId;

/// A [`RecordingBackend`] that also assembles every picture's DXVA buffers.
#[derive(Default)]
pub struct DxvaRecorder {
    pub rec: RecordingBackend,
    asm: Assembler,
    /// Every picture ended, in decode order.
    pub pictures: Vec<Assembled>,
}

impl StatelessBackend for DxvaRecorder {
    fn alloc_surfaces(
        &mut self,
        format: SurfaceFormat,
        size: (u32, u32),
        count: usize,
    ) -> Result<Vec<SurfaceId>, CoreError> {
        self.rec.alloc_surfaces(format, size, count)
    }

    fn begin_picture(&mut self, pic: &PictureDesc<'_>) -> Result<(), CoreError> {
        self.asm.begin(pic)?;
        self.rec
            .begin_picture(pic)
            .inspect_err(|_| self.asm.abort())
    }

    fn submit(&mut self, unit: &Unit<'_>) -> Result<(), CoreError> {
        self.asm.add(unit)?;
        self.rec.submit(unit)
    }

    fn end_picture(&mut self) -> Result<(), CoreError> {
        let a = self.asm.finish();
        self.rec.end_picture()?;
        self.pictures.push(a?);
        Ok(())
    }

    fn download(&mut self, s: SurfaceId, deadline: Duration) -> Result<DecodedFrame, CoreError> {
        self.rec.download(s, deadline)
    }

    fn backend(&self) -> BackendId {
        self.rec.backend()
    }
}

fn record<M: CodecMachine + 'static>(
    make: impl FnMut() -> M + 'static,
    units: &[Vec<u8>],
) -> Result<Vec<Assembled>, CoreError> {
    let mut d = StatelessDecoder::new(
        make,
        DxvaRecorder::default(),
        Limits::default(),
        Duration::from_secs(1),
    );
    for (pts, u) in units.iter().enumerate() {
        d.send(u, pts as i64)?;
        while d.receive()?.is_some() {}
    }
    d.finish()?;
    while d.receive()?.is_some() {}
    Ok(std::mem::take(&mut d.backend_mut().pictures))
}

/// Every picture of a VP9 stream (its packets), with reference scaling (as D3D11VA).
pub fn vp9_pictures(packets: &[Vec<u8>]) -> Result<Vec<Assembled>, CoreError> {
    record(
        || Vp9Machine::new(Vp9Options { ref_scaling: true }),
        packets,
    )
}

/// Every picture of an AV1 stream (its temporal units).
pub fn av1_pictures(units: &[Vec<u8>]) -> Result<Vec<Assembled>, CoreError> {
    record(Av1Machine::new, units)
}

/// What every assembled picture must hold, whatever the stream: the structures' sizes, the
/// bitstream padded, each slice or tile inside the data, a VP9 frame's headers inside the
/// frame, picture entries surfaces or none.
/// A finding of the `dxva_fill` fuzz target is a panic here.
pub fn check_assembled(a: &Assembled) {
    let buffers = a.buffers();
    let data = a.bitstream.len();
    assert_eq!(data % BITSTREAM_ALIGN, 0, "bitstream not padded");
    let entry_ok = |e: u8| e == NO_PICTURE || e <= 0x7E;
    match &a.picture {
        DxvaPicture::Vp9(b) => {
            assert_eq!(buffers[0].1.len(), PicParamsVp9::SIZE);
            assert_eq!(buffers[1].1.len(), SliceVpxShort::SIZE);
            let end =
                b.slice.bs_nal_unit_data_location as usize + b.slice.slice_bytes_in_buffer as usize;
            assert!(end <= data, "slice past the bitstream");
            let p = &b.pic;
            let headers = usize::from(p.uncompressed_header_size_byte_aligned)
                + usize::from(p.first_partition_size);
            assert!(
                headers <= b.slice.slice_bytes_in_buffer as usize,
                "headers past the frame: {headers} > {}",
                b.slice.slice_bytes_in_buffer
            );
            assert!(entry_ok(p.curr_pic) && p.curr_pic != NO_PICTURE);
            assert!(
                p.ref_frame_map
                    .iter()
                    .chain(&p.frame_refs)
                    .all(|&e| entry_ok(e))
            );
        }
        DxvaPicture::Av1 { pic, tiles } => {
            assert_eq!(buffers[0].1.len(), PicParamsAv1::SIZE);
            assert_eq!(buffers[1].1.len(), TileAv1::SIZE * tiles.len());
            assert!(!tiles.is_empty(), "a picture without tiles");
            for t in tiles {
                let end = t.data_offset as usize + t.data_size as usize;
                assert!(end <= data, "tile past the bitstream: {t:?}");
                assert_eq!(t.anchor_frame, NO_PICTURE);
            }
            let count = usize::from(pic.tiles.cols) * usize::from(pic.tiles.rows);
            assert_eq!(tiles.len(), count, "tiles of the picture");
            assert!(entry_ok(pic.curr_pic_texture_index));
            assert!(pic.ref_frame_map_texture_index.iter().all(|&e| entry_ok(e)));
            assert!(
                pic.frame_refs
                    .iter()
                    .all(|r| r.index == NO_PICTURE || r.index < 8)
            );
            let g = &pic.film_grain;
            assert!(g.num_y_points <= 14 && g.num_cb_points <= 10 && g.num_cr_points <= 10);
        }
    }
}

fn zero_like(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(_) => false,
        Value::Array(a) => a.iter().all(zero_like),
        Value::Object(o) => o.values().all(zero_like),
    }
}

/// `v` without its zero, `false` and all-zero fields (array elements keep their places).
pub fn sparse(v: &Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            o.iter()
                .filter(|(_, x)| !zero_like(x))
                .map(|(k, x)| (k.clone(), sparse(x)))
                .collect::<Map<_, _>>(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(sparse).collect()),
        other => other.clone(),
    }
}

/// A picture's sparse JSON.
pub fn picture_json(index: usize, a: &Assembled) -> Value {
    let mut v = sparse(&serde_json::to_value(&a.picture).unwrap_or(Value::Null));
    if let Value::Object(o) = &mut v {
        o.insert("picture".into(), json!(index));
    }
    v
}

/// The frames of `golden` (a dump) that differ from `pictures`, as messages; a frame the dump
/// lists past the stream's pictures is one.
pub fn golden_mismatches(golden: &Value, pictures: &[Assembled]) -> Vec<String> {
    let mut out = Vec::new();
    let frames = golden["frames"].as_array().cloned().unwrap_or_default();
    if frames.is_empty() {
        out.push("the dump lists no frame".into());
    }
    for want in frames {
        let i = want["picture"].as_u64().unwrap_or(u64::MAX) as usize;
        let Some(a) = pictures.get(i) else {
            out.push(format!(
                "picture {i}: the stream has {} pictures",
                pictures.len()
            ));
            continue;
        };
        let got = picture_json(i, a);
        if got != want {
            out.push(format!("picture {i}:\n  want {want}\n  got  {got}"));
        }
    }
    out
}

/// Writes `pictures` as `stream`'s dump at `path`, every frame, `source: bench`: called only by
/// the Windows T3 rows after the stream decoded T3-exact, with `FIN_BLESS_DXVA=1`.
pub fn bless(path: &Path, stream: &str, pictures: &[Assembled]) -> std::io::Result<()> {
    let frames: Vec<Value> = (pictures.iter().enumerate())
        .map(|(i, a)| picture_json(i, a))
        .collect();
    let v = json!({ "stream": stream, "source": "bench", "frames": frames });
    let text = serde_json::to_string_pretty(&v).map_err(std::io::Error::other)?;
    std::fs::write(path, text + "\n")
}

/// `FIN_BLESS_DXVA=1`.
pub fn blessing() -> bool {
    std::env::var("FIN_BLESS_DXVA").as_deref() == Ok("1")
}
