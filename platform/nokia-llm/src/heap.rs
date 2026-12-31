//! Bounded, reclaiming free-list heap allocator and upper-Bank-1 arena
//! selector for physical Nokia 7.2 (`DDV_sprout`).

use crate::mmu::TWO_MIB;
use arm64_boot_contract::PhysicalRange;
use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::mem::{align_of, size_of};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, Ordering};

/// Start of Nokia 7.2's reservation-free upper RAM bank (`RAM[1]`).
pub const UPPER_BANK_BASE: u64 = 0x1_0000_0000;
/// Threshold above which `nokia-llm` allocates a 128 MiB Bank 1 heap instead of 64 MiB.
pub const LARGE_MODEL_THRESHOLD_BYTES: u64 = 32 * 1024 * 1024;
/// Default heap size for small models (`<= 32 MiB`, e.g. `stories15M-q4_0`).
pub const SMALL_MODEL_HEAP_BYTES: u64 = 64 * 1024 * 1024;
/// Scaled heap size for larger models (`> 32 MiB`, e.g. `SmolLM2-135M-Instruct-Q4_0`).
pub const LARGE_MODEL_HEAP_BYTES: u64 = 128 * 1024 * 1024;

/// Choose a bounded Bank 1 heap capacity based on the detected initrd GGUF size.
pub const fn recommended_heap_bytes(initrd_size: Option<u64>) -> u64 {
    match initrd_size {
        Some(sz) if sz > LARGE_MODEL_THRESHOLD_BYTES => LARGE_MODEL_HEAP_BYTES,
        _ => SMALL_MODEL_HEAP_BYTES,
    }
}

/// Select a 2 MiB-aligned arena of `heap_bytes` strictly inside upper Bank 1
/// (`>= 0x1_0000_0000`) and strictly within the whole-2 MiB-mapped ceiling of
/// the chosen free extent.
pub fn select_upper_bank_heap(
    free_regions: &[PhysicalRange],
    heap_bytes: u64,
) -> Option<PhysicalRange> {
    if heap_bytes == 0 || !heap_bytes.is_multiple_of(TWO_MIB) {
        return None;
    }
    for region in free_regions {
        let Ok(region_end) = region.end() else {
            continue;
        };
        if region_end <= UPPER_BANK_BASE {
            continue;
        }
        let start = region.base.max(UPPER_BANK_BASE);
        let aligned_start = align_up_u64(start, TWO_MIB)?;
        let mapped_end = region_end & !(TWO_MIB - 1);
        if aligned_start.checked_add(heap_bytes)? <= mapped_end {
            return Some(PhysicalRange::new(aligned_start, heap_bytes));
        }
    }
    None
}

fn align_up_u64(value: u64, align: u64) -> Option<u64> {
    let mask = align.checked_sub(1)?;
    value.checked_add(mask).map(|v| v & !mask)
}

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
        // SAFETY: Caller guarantees `[base, base + size)` is mapped, writable,
        // and exclusively owned memory inside upper Bank 1.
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
            // SAFETY: Every free-list node resides inside the initialized arena.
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
                        // SAFETY: `[alloc_end, block_end)` is a valid aligned suffix.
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
                        // SAFETY: `prev` is a valid free-list node.
                        unsafe { (*prev).next = replacement };
                    }

                    let header_ptr = (user_ptr - HEADER_SIZE) as *mut AllocHeader;
                    // SAFETY: Header sits immediately before `user_ptr` inside block.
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
        // SAFETY: `ptr` came from `alloc`, so `header_addr` holds its `AllocHeader`.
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
            // SAFETY: `curr` is a valid free-list node.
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

        // SAFETY: `node` is aligned inside the reclaimed block.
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
                // SAFETY: Coalesce adjacent left free block with `node`.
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
            // SAFETY: Every free-list node resides inside the arena.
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

pub struct BoundedHeap {
    locked: AtomicBool,
    inner: UnsafeCell<HeapInner>,
}

// SAFETY: Spinlock serializes all mutable access to `inner`.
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
        // SAFETY: Spinlock grants exclusive mutable access.
        let result = f(unsafe { &mut *self.inner.get() });
        self.locked.store(false, Ordering::Release);
        result
    }

    /// Initialize the heap with an exclusively owned, mapped, writable arena.
    ///
    /// # Safety
    /// Caller must guarantee `[base, base + size)` is mapped Normal WB-WA RAM
    /// not aliased by any other live reference.
    pub unsafe fn initialize(&self, base: u64, size: u64) -> bool {
        let Ok(base) = usize::try_from(base) else {
            return false;
        };
        let Ok(size) = usize::try_from(size) else {
            return false;
        };
        // SAFETY: Caller upheld exclusive writable arena contract.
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

// SAFETY: `alloc` returns aligned pointers strictly within the arena or null;
// `dealloc` reclaims pointers from matching `alloc` calls under spinlock.
unsafe impl GlobalAlloc for BoundedHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: Arena initialized before allocation.
        self.with_lock(|inner| unsafe { inner.alloc(layout) })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        // SAFETY: `ptr` came from a matching `alloc` call.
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

    #[test]
    fn selects_64mib_heap_strictly_inside_upper_bank_1() {
        let free = [
            PhysicalRange::new(0x8000_0000, 0x560_0000),
            PhysicalRange::new(0x9f80_0000, 0x6080_0000),
            PhysicalRange::new(0x1_0000_0000, 0xfd8c_0000),
        ];
        let heap = select_upper_bank_heap(&free, SMALL_MODEL_HEAP_BYTES).unwrap();
        assert_eq!(
            heap,
            PhysicalRange::new(0x1_0000_0000, SMALL_MODEL_HEAP_BYTES)
        );

        let large_heap = select_upper_bank_heap(&free, LARGE_MODEL_HEAP_BYTES).unwrap();
        assert_eq!(
            large_heap,
            PhysicalRange::new(0x1_0000_0000, LARGE_MODEL_HEAP_BYTES)
        );
        assert_eq!(recommended_heap_bytes(None), SMALL_MODEL_HEAP_BYTES);
        assert_eq!(
            recommended_heap_bytes(Some(19_077_344)),
            SMALL_MODEL_HEAP_BYTES
        );
        assert_eq!(
            recommended_heap_bytes(Some(91_893_088)),
            LARGE_MODEL_HEAP_BYTES
        );

        // Reject if only Bank 0 is available.
        let bank0_only = [PhysicalRange::new(0x9f80_0000, 0x6080_0000)];
        assert_eq!(select_upper_bank_heap(&bank0_only, 64 * 1024 * 1024), None);

        // Respect unmapped 2 MiB ceiling tail (`0x1_fd80_0000` vs `0x1_fd8c_0000`).
        let tiny_tail = [PhysicalRange::new(0x1_fd60_0000, 0x002c_0000)];
        assert_eq!(
            select_upper_bank_heap(&tiny_tail, TWO_MIB),
            Some(PhysicalRange::new(0x1_fd60_0000, TWO_MIB))
        );
        assert_eq!(select_upper_bank_heap(&tiny_tail, 2 * TWO_MIB), None);
    }

    #[test]
    fn bounded_heap_allocates_and_reclaims_without_leak() {
        let backing = vec![0u64; 1024];
        let heap = BoundedHeap::new();
        assert!(unsafe { heap.initialize(backing.as_ptr() as u64, (backing.len() * 8) as u64) });
        let l1 = Layout::from_size_align(512, 32).unwrap();
        let l2 = Layout::from_size_align(1024, 64).unwrap();
        let p1 = unsafe { heap.alloc(l1) };
        let p2 = unsafe { heap.alloc(l2) };
        assert!(!p1.is_null() && !p2.is_null());
        unsafe {
            heap.dealloc(p1, l1);
            heap.dealloc(p2, l2);
        }
        let s = heap.stats();
        assert_eq!(s.live_bytes, 0);
        assert_eq!(s.free_blocks, 1);
        assert!(s.conserved());
    }
}
