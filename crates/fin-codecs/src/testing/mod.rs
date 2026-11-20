//! Test doubles for backend choice and `ENCODER_HUNG` (feature `testing`, never shipped), the AV1
//! test stream writer, the stateless decoders' fuzz bodies and hand-made VP9 packets.

pub mod av1_streams;
pub mod av1w;
pub mod fake;
pub mod fuzz;
pub mod vp9;
