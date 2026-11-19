//! Test doubles for backend choice and `ENCODER_HUNG` (feature `testing`, never shipped), the AV1
//! test stream writer, the stateless decoders' fuzz bodies and the D3D11VA device fake.

pub mod av1_streams;
pub mod av1w;
pub mod d3d11va_fake;
pub mod fake;
pub mod fuzz;
