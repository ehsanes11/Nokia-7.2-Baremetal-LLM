//! Bounded, reclaiming free-list heap allocator for the QEMU `virt` image.
//!
//! Tracks exact live bytes, block bytes, peak usage, allocation/deallocation
//! counts, and free-list conservation (`live_block_bytes + free_bytes ==
//! capacity_bytes`). Coalesces adjacent free blocks on `dealloc` so repeated
//! inference sessions reclaim memory deterministically without leaking.
//!
//! This allocator assumes the caller provides an identity-mapped, exclusively
//! owned RAM arena (valid for QEMU `virt`; not established for Nokia hardware).

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::mem::{align_of, size_of};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, Ordering};

const MIN_BLOCK_ALIGN: usize = 16;
const HEADER_SIZE: usize = size_of::<AllocHeader>();
const HEADER_ALIGN: usize = align_of::<AllocHeader>();
const MIN_BLOCK_SIZE: usize = 32;

#[repr(C)]
#[derive(Clone, Copy)]
struct FreeBlock {
    size: usize,
    next: *mut FreeBlock,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AllocHeader {
    block_start: usize,
    block_size: usize,
    req_size: usize,
}

const _: () = {
    assert!(size_of::<FreeBlock>() <= MIN_BLOCK_SIZE);
    assert!(align_of::<FreeBlock>() <= MIN_BLOCK_ALIGN);
    assert!(HEADER_SIZE.is_multiple_of(HEADER_ALIGN));
    assert!(MIN_BLOCK_ALIGN.is_power_of_two());
    assert!(MIN_BLOCK_ALIGN.is_multiple_of(HEADER_ALIGN));
};

/// Snapshot of allocator state and conservation metrics.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HeapStats {
    pub capacity_bytes: usize,
    pub live_bytes: usize,
    pub live_block_bytes: usize,
    pub peak_live_bytes: usize,
    pub peak_block_bytes: usize,
    pub free_bytes: usize,
    pub free_blocks: usize,
    pub alloc_count: u64,
    pub dealloc_count: u64,
}

impl HeapStats {
    pub const fn live_allocs(self) -> u64 {
        self.alloc_count.saturating_sub(self.dealloc_count)
    }

    pub const fn conserved(self) -> bool {
        self.live_block_bytes.saturating_add(self.free_bytes) == self.capacity_bytes
    }
}

struct HeapInner {
    initialized: bool,
    arena_base: usize,
    arena_end: usize,
    capacity_bytes: usize,
    head: *mut FreeBlock,
    live_bytes: usize,
    live_block_bytes: usize,
    peak_live_bytes: usize,
    peak_block_bytes: usize,
    alloc_count: u64,
    dealloc_count: u64,
}

impl HeapInner {
    const fn new() -> Self {
        Self {
            initialized: false,
            arena_base: 0,
            arena_end: 0,
            capacity_bytes: 0,
            head: null_mut(),
            live_bytes: 0,
            live_block_bytes: 0,
            peak_live_bytes: 0,
            peak_block_bytes: 0,
            alloc_count: 0,
            dealloc_count: 0,
        }
    }

    unsafe fn init(&mut self, base: usize, size: usize) -> bool {
        if self.initialized {
            return false;
        }
        let Some(raw_end) = base.checked_add(size) else {
            return false;
        };
        let Some(aligned_base) = align_up(base, MIN_BLOCK_ALIGN) else {
            return false;
        };
        let aligned_end = raw_end & !(MIN_BLOCK_ALIGN - 1);
        if aligned_end <= aligned_base {
            return false;
        }
        let capacity = aligned_end - aligned_base;
        if capacity < MIN_BLOCK_SIZE {
            return false;
        }
        let head = aligned_base as *mut FreeBlock;
        // SAFETY: Caller guarantees `[base, base + size)` is writable,
        // exclusively owned memory, and `aligned_base` is `MIN_BLOCK_ALIGN`
        // aligned with at least `MIN_BLOCK_SIZE` bytes available.
        unsafe {
            head.write(FreeBlock {
                size: capacity,
                next: null_mut(),
            });
        }
        self.initialized = true;
        self.arena_base = aligned_base;
        self.arena_end = aligned_end;
        self.capacity_bytes = capacity;
        self.head = head;
        self.live_bytes = 0;
        self.live_block_bytes = 0;
        self.peak_live_bytes = 0;
        self.peak_block_bytes = 0;
        self.alloc_count = 0;
        self.dealloc_count = 0;
        true
    }

    unsafe fn alloc(&mut self, layout: Layout) -> *mut u8 {
        if !self.initialized {
            return null_mut();
        }
        let req_size = layout.size().max(1);
        let req_align = layout.align().max(HEADER_ALIGN);
        if !req_align.is_power_of_two() || req_size > self.capacity_bytes {
            return null_mut();
        }

        let mut prev: *mut FreeBlock = null_mut();
        let mut curr = self.head;
        while !curr.is_null() {
            // SAFETY: Every node in the free list points inside the initialized
            // arena and is aligned to `MIN_BLOCK_ALIGN`.
            let (block_size, next_block) = unsafe { ((*curr).size, (*curr).next) };
            let block_start = curr as usize;
            let Some(block_end) = block_start.checked_add(block_size) else {
                return null_mut();
            };

            let fits = block_start
                .checked_add(HEADER_SIZE)
                .and_then(|min_user| align_up(min_user, req_align))
                .and_then(|user_ptr| {
                    user_ptr
                        .checked_add(req_size)
                        .and_then(|raw_end| align_up(raw_end, MIN_BLOCK_ALIGN))
                        .map(|alloc_end| (user_ptr, alloc_end))
                });

            if let Some((user_ptr, alloc_end)) = fits {
                if alloc_end <= block_end {
                    let rem = block_end - alloc_end;
                    let (used_size, replacement) = if rem >= MIN_BLOCK_SIZE {
                        let suffix = alloc_end as *mut FreeBlock;
                        // SAFETY: `alloc_end` is `MIN_BLOCK_ALIGN`-aligned and
                        // `[alloc_end, block_end)` lies strictly inside the
                        // current free block with size `rem >= MIN_BLOCK_SIZE`.
                        unsafe {
                            suffix.write(FreeBlock {
                                size: rem,
                                next: next_block,
                            });
                        }
                        (alloc_end - block_start, suffix)
                    } else {
                        (block_size, next_block)
                    };

                    if prev.is_null() {
                        self.head = replacement;
                    } else {
                        // SAFETY: `prev` is a valid free-list node inside the arena.
                        unsafe { (*prev).next = replacement };
                    }

                    let header_ptr = (user_ptr - HEADER_SIZE) as *mut AllocHeader;
                    // SAFETY: `user_ptr >= block_start + HEADER_SIZE`,
                    // `user_ptr` is aligned to `req_align >= HEADER_ALIGN`,
                    // and `HEADER_SIZE` is a multiple of `HEADER_ALIGN`.
                    unsafe {
                        header_ptr.write(AllocHeader {
                            block_start,
                            block_size: used_size,
                            req_size,
                        });
                    }

                    self.live_bytes += req_size;
                    self.live_block_bytes += used_size;
                    if self.live_bytes > self.peak_live_bytes {
                        self.peak_live_bytes = self.live_bytes;
                    }
                    if self.live_block_bytes > self.peak_block_bytes {
                        self.peak_block_bytes = self.live_block_bytes;
                    }
                    self.alloc_count += 1;
                    return user_ptr as *mut u8;
                }
            }

            prev = curr;
            curr = next_block;
        }
        null_mut()
    }

    unsafe fn dealloc(&mut self, ptr: *mut u8) {
        if !self.initialized || ptr.is_null() {
            return;
        }
        let user_addr = ptr as usize;
        let Some(header_addr) = user_addr.checked_sub(HEADER_SIZE) else {
            return;
        };
        if header_addr < self.arena_base
            || user_addr > self.arena_end
            || !header_addr.is_multiple_of(HEADER_ALIGN)
        {
            return;
        }
        // SAFETY: `ptr` was produced by `alloc` inside this arena, so
        // `header_addr` holds the `AllocHeader` written immediately before `ptr`.
        let header = unsafe { (header_addr as *const AllocHeader).read() };
        let Some(block_end) = header.block_start.checked_add(header.block_size) else {
            return;
        };
        if header.block_start < self.arena_base
            || block_end > self.arena_end
            || header.block_size < MIN_BLOCK_SIZE
            || !header.block_start.is_multiple_of(MIN_BLOCK_ALIGN)
        {
            return;
        }

        self.live_bytes = self.live_bytes.saturating_sub(header.req_size);
        self.live_block_bytes = self.live_block_bytes.saturating_sub(header.block_size);
        self.dealloc_count += 1;

        let mut prev: *mut FreeBlock = null_mut();
        let mut curr = self.head;
        while !curr.is_null() && (curr as usize) < header.block_start {
            prev = curr;
            // SAFETY: `curr` is a valid free-list node inside the arena.
            curr = unsafe { (*curr).next };
        }

        let node = header.block_start as *mut FreeBlock;
        let mut merged_size = header.block_size;
        let mut merged_next = curr;

        if !curr.is_null() && block_end == curr as usize {
            // SAFETY: `curr` is the immediately adjacent right free block.
            let right = unsafe { curr.read() };
            merged_size += right.size;
            merged_next = right.next;
        }

        // SAFETY: `node` is `MIN_BLOCK_ALIGN`-aligned inside the reclaimed block.
        unsafe {
            node.write(FreeBlock {
                size: merged_size,
                next: merged_next,
            });
        }

        if prev.is_null() {
            self.head = node;
        } else {
            // SAFETY: `prev` is a valid free-list node preceding `node`.
            let prev_end = (prev as usize) + unsafe { (*prev).size };
            if prev_end == header.block_start {
                // SAFETY: `prev` is immediately adjacent to `node`; coalesce them.
                unsafe {
                    (*prev).size += merged_size;
                    (*prev).next = merged_next;
                }
            } else {
                // SAFETY: Link `node` after `prev`.
                unsafe {
                    (*prev).next = node;
                }
            }
        }
    }

    fn stats(&self) -> HeapStats {
        let mut free_bytes = 0usize;
        let mut free_blocks = 0usize;
        let mut curr = self.head;
        while !curr.is_null() {
            // SAFETY: Every node in the free list resides inside the arena.
            let block = unsafe { curr.read() };
            free_bytes = free_bytes.saturating_add(block.size);
            free_blocks += 1;
            curr = block.next;
        }
        HeapStats {
            capacity_bytes: self.capacity_bytes,
            live_bytes: self.live_bytes,
            live_block_bytes: self.live_block_bytes,
            peak_live_bytes: self.peak_live_bytes,
            peak_block_bytes: self.peak_block_bytes,
            free_bytes,
            free_blocks,
            alloc_count: self.alloc_count,
            dealloc_count: self.dealloc_count,
        }
    }

    fn reset_peak_to_live(&mut self) {
        self.peak_live_bytes = self.live_bytes;
        self.peak_block_bytes = self.live_block_bytes;
    }
}

/// Spinlock-guarded bounded reclaiming heap implementing `GlobalAlloc`.
pub struct BoundedHeap {
    locked: AtomicBool,
    inner: UnsafeCell<HeapInner>,
}

// SAFETY: All access to `inner` is serialized by the `locked` spinlock.
unsafe impl Sync for BoundedHeap {}

impl Default for BoundedHeap {
    fn default() -> Self {
        Self::new()
    }
}

impl BoundedHeap {
    pub const fn new() -> Self {
        Self {
            locked: AtomicBool::new(false),
            inner: UnsafeCell::new(HeapInner::new()),
        }
    }

    fn with_lock<R>(&self, f: impl FnOnce(&mut HeapInner) -> R) -> R {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        // SAFETY: Spinlock acquisition guarantees exclusive mutable access.
        let result = f(unsafe { &mut *self.inner.get() });
        self.locked.store(false, Ordering::Release);
        result
    }

    /// Initialize the heap with an exclusively owned, writable memory interval.
    ///
    /// # Safety
    /// The caller must guarantee that `[base, base + size)` is mapped,
    /// writable, and not aliased by any other live reference for the lifetime
    /// of this allocator.
    pub unsafe fn initialize(&self, base: u64, size: u64) -> bool {
        let Ok(base) = usize::try_from(base) else {
            return false;
        };
        let Ok(size) = usize::try_from(size) else {
            return false;
        };
        // SAFETY: Caller upheld the exclusive writable arena contract.
        self.with_lock(|inner| unsafe { inner.init(base, size) })
    }

    pub fn stats(&self) -> HeapStats {
        self.with_lock(|inner| inner.stats())
    }

    pub fn telemetry(&self) -> portable_runtime::HeapTelemetry {
        let s = self.stats();
        portable_runtime::HeapTelemetry {
            capacity_bytes: s.capacity_bytes,
            live_bytes: s.live_bytes,
            live_block_bytes: s.live_block_bytes,
            peak_live_bytes: s.peak_live_bytes,
            peak_block_bytes: s.peak_block_bytes,
            free_bytes: s.free_bytes,
            free_blocks: s.free_blocks,
            alloc_count: s.alloc_count,
            dealloc_count: s.dealloc_count,
        }
    }

    pub fn reset_peak_to_live(&self) {
        self.with_lock(|inner| inner.reset_peak_to_live());
    }
}

// SAFETY: `alloc` returns properly aligned pointers strictly within the
// initialized arena (or null on exhaustion), and `dealloc` reclaims blocks
// returned by `alloc` with exclusive spinlock synchronization.
unsafe impl GlobalAlloc for BoundedHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: Arena ownership is established by `initialize`.
        self.with_lock(|inner| unsafe { inner.alloc(layout) })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        // SAFETY: `ptr` came from a matching `alloc` call on this heap.
        self.with_lock(|inner| unsafe { inner.dealloc(ptr) })
    }
}

fn align_up(value: usize, align: usize) -> Option<usize> {
    let mask = align.checked_sub(1)?;
    value.checked_add(mask).map(|v| v & !mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate std;
    use std::vec;

    fn test_heap(bytes: usize) -> (BoundedHeap, std::vec::Vec<u64>) {
        let words = bytes.div_ceil(8);
        let backing = vec![0u64; words];
        let heap = BoundedHeap::new();
        let ok = unsafe { heap.initialize(backing.as_ptr() as u64, (words * 8) as u64) };
        assert!(ok);
        (heap, backing)
    }

    #[test]
    fn allocates_reclaims_and_coalesces_without_leak() {
        let (heap, _backing) = test_heap(8192);
        let initial = heap.stats();
        assert_eq!(initial.live_bytes, 0);
        assert_eq!(initial.free_blocks, 1);
        assert!(initial.conserved());

        let l1 = Layout::from_size_align(256, 16).unwrap();
        let l2 = Layout::from_size_align(512, 64).unwrap();
        let l3 = Layout::from_size_align(128, 8).unwrap();

        let p1 = unsafe { heap.alloc(l1) };
        let p2 = unsafe { heap.alloc(l2) };
        let p3 = unsafe { heap.alloc(l3) };
        assert!(!p1.is_null() && !p2.is_null() && !p3.is_null());
        assert_eq!((p1 as usize) % 16, 0);
        assert_eq!((p2 as usize) % 64, 0);
        assert_eq!((p3 as usize) % 8, 0);

        let mid = heap.stats();
        assert_eq!(mid.live_bytes, 256 + 512 + 128);
        assert_eq!(mid.peak_live_bytes, 256 + 512 + 128);
        assert_eq!(mid.live_allocs(), 3);
        assert!(mid.conserved());

        // Free out of order (middle, left, right) to exercise both-neighbor coalescing.
        unsafe {
            heap.dealloc(p2, l2);
            heap.dealloc(p1, l1);
            heap.dealloc(p3, l3);
        }

        let after = heap.stats();
        assert_eq!(after.live_bytes, 0);
        assert_eq!(after.live_block_bytes, 0);
        assert_eq!(after.free_bytes, initial.capacity_bytes);
        assert_eq!(after.free_blocks, 1);
        assert_eq!(after.live_allocs(), 0);
        assert_eq!(after.peak_live_bytes, 256 + 512 + 128);
        assert!(after.conserved());
    }

    #[test]
    fn rejects_oversized_and_allows_repeated_full_arena_cycles() {
        let (heap, _backing) = test_heap(4096);
        let initial = heap.stats();

        let oversize =
            unsafe { heap.alloc(Layout::from_size_align(initial.capacity_bytes + 1, 8).unwrap()) };
        assert!(oversize.is_null());
        assert_eq!(heap.stats().live_bytes, 0);
        assert!(heap.stats().conserved());

        let chunk = Layout::from_size_align(2048, 32).unwrap();
        for _ in 0..8 {
            heap.reset_peak_to_live();
            let ptr = unsafe { heap.alloc(chunk) };
            assert!(!ptr.is_null());
            assert_eq!((ptr as usize) % 32, 0);
            assert_eq!(heap.stats().peak_live_bytes, 2048);
            unsafe { heap.dealloc(ptr, chunk) };
            let s = heap.stats();
            assert_eq!(s.live_bytes, 0);
            assert_eq!(s.free_bytes, initial.capacity_bytes);
            assert_eq!(s.free_blocks, 1);
            assert!(s.conserved());
        }
    }
}
