//! The uniforms of what is drawn one by one, the terrain's tiles and the
//! pavement's chunks. Each has a slot in a page, a buffer that many of them
//! share. All of them change in every frame, as the camera moves. One write
//! takes a page: a write of its own for each costs the processor more than
//! the draw.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// The bytes of a slot: where a uniform may start in a buffer on every
/// device (WebGPU's `minUniformBufferOffsetAlignment`).
pub const SLOT: usize = 256;

/// How many slots a page has: chosen, the tiles in sight in one or two.
const PAGE: usize = 256;

struct Page {
    buffer: wgpu::Buffer,
    /// What its slots hold, and which bytes of it the GPU does not have.
    bytes: Vec<u8>,
    new: std::ops::Range<usize>,
}

#[derive(Default)]
pub struct Slots {
    pages: Vec<Page>,
    /// The lowest first, so that the slots in use stay close together.
    free: BinaryHeap<Reverse<u32>>,
}

impl Slots {
    /// A slot of its own for something to draw.
    pub fn take(&mut self, device: &wgpu::Device) -> u32 {
        if self.free.is_empty() {
            let first = self.pages.len() * PAGE;
            self.free.extend((first..first + PAGE).map(|slot| Reverse(slot as u32)));
            self.pages.push(Page {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("uniforms"),
                    size: (PAGE * SLOT) as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                bytes: vec![0; PAGE * SLOT],
                new: 0..0,
            });
        }
        self.free.pop().expect("a page was added").0
    }

    pub fn give(&mut self, slot: u32) {
        self.free.push(Reverse(slot));
    }

    /// A slot as a bind group binds it.
    pub fn binding(&self, slot: u32) -> wgpu::BindingResource<'_> {
        let (page, at) = place(slot);
        wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.pages[page].buffer, offset: at as u64, size: wgpu::BufferSize::new(SLOT as u64) })
    }

    /// What a slot holds in the frame, for the GPU with the next `write`.
    pub fn set(&mut self, slot: u32, bytes: &[u8]) {
        assert!(bytes.len() <= SLOT, "{} bytes in a slot", bytes.len());
        let (page, at) = place(slot);
        let page = &mut self.pages[page];
        page.bytes[at..at + bytes.len()].copy_from_slice(bytes);
        page.new = if page.new.is_empty() { at..at + SLOT } else { page.new.start.min(at)..page.new.end.max(at + SLOT) };
    }

    /// Gives the GPU what was set since the last write.
    pub fn write(&mut self, queue: &wgpu::Queue) {
        for page in self.pages.iter_mut().filter(|page| !page.new.is_empty()) {
            let new = std::mem::take(&mut page.new);
            queue.write_buffer(&page.buffer, new.start as u64, &page.bytes[new]);
        }
    }
}

/// The page of a slot, and where in it the slot starts, bytes.
fn place(slot: u32) -> (usize, usize) {
    (slot as usize / PAGE, slot as usize % PAGE * SLOT)
}
