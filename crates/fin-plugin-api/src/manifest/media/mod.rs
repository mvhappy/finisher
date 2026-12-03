//! The media interface contributions (pl §10, plan 8H Batches E and F): one module per kind.

mod codecs;

pub use codecs::{
    CodecBackendCaps, CodecBackendContribution, CodecChroma, MAX_BIT_DEPTH, SeekCost,
};
