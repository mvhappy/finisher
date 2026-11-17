//! The bump arena JS writes its inputs into and reads the outputs from (6F Decision 2): the
//! plan JSON, asset ids, the wants and stats records and the two output channels.
//!
//! [`Arena::alloc`] hands out 8-byte aligned regions that stay valid (never move) until
//! [`Arena::reset`]; a region that does not fit the current chunk opens a new one, so earlier
//! regions keep their addresses. Allocating may grow the wasm memory, which detaches every JS
//! view of it: JS re-creates its views after any call that can allocate (`fin_arena_alloc`,
//! `fin_mix_new`, `fin_mix_source`, `fin_mix_seek`) **and after any negative return from any
//! call**: an error path allocates (it formats the message `fin_mix_error` gives). Only a
//! successful `fin_mix_wants`, `fin_mix_wants_max`, `fin_mix_window`, `fin_mix_render` or
//! `fin_mix_stats` keeps the views valid.

/// The smallest chunk the arena opens.
const CHUNK: usize = 64 * 1024;
const ALIGN: usize = 8;

/// Chunks of `u64` words (so every chunk starts 8-byte aligned) and the bytes used of the last.
#[derive(Default)]
pub struct Arena {
    chunks: Vec<Vec<u64>>,
    used: usize,
}

impl Arena {
    /// A region of `len` bytes (zeroed when its chunk is new), valid until [`Arena::reset`].
    pub fn alloc(&mut self, len: usize) -> *mut u8 {
        let len = len.max(1).next_multiple_of(ALIGN);
        let fits = self
            .chunks
            .last()
            .is_some_and(|c| self.used + len <= c.len() * ALIGN);
        if !fits {
            self.chunks.push(vec![0u64; len.max(CHUNK) / ALIGN]);
            self.used = 0;
        }
        let chunk = self.chunks.last_mut().expect("a chunk was just opened");
        let ptr = chunk.as_mut_ptr().cast::<u8>().wrapping_add(self.used);
        self.used += len;
        ptr
    }

    /// Forgets every region: the first chunk is kept for reuse, the others are freed.
    pub fn reset(&mut self) {
        self.chunks.truncate(1);
        self.used = 0;
    }
}
