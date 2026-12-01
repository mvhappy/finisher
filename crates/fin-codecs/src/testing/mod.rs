//! Test doubles for backend choice and `ENCODER_HUNG` (feature `testing`, never shipped), the AV1
//! test stream writer, the stateless decoders' fuzz bodies, hand-made VP9 packets, the D3D11VA
//! device fake and the DXVA filling over a recording backend.

pub mod av1_streams;
pub mod av1w;
pub mod d3d11va_fake;
pub mod dxva;
pub mod fake;
pub mod fuzz;
pub mod gate;
pub mod h264_script;
pub mod vp9;
