#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use arm64_boot_contract::{
    validate_primary_entry, BootObjects, PhysicalRange, PrimaryEntryRegisters,
};
use backend_scalar::Scalar;
use core::alloc::{GlobalAlloc, Layout};
use core::arch::global_asm;
use core::fmt::Write;
use core::panic::PanicInfo;
use core::ptr::{addr_of, read_unaligned, write_volatile};
use core::sync::atomic::{AtomicUsize, Ordering};
use fdt_memory_map::parse_memory_description;
use inference_core::{KvType, Model, NoHook, Session, SessionOptions};
use model_format::{Gguf, Limits};
use platform_api::InlinePool;
use portable_runtime::MemoryPlan;
use tokenizer::Tokenizer;

const UART_BASE: usize = 0x0900_0000;
const UART_FR: usize = 0x18;
const UART_IBRD: usize = 0x24;
const UART_FBRD: usize = 0x28;
const UART_LCR_H: usize = 0x2c;
const UART_CR: usize = 0x30;
const MAX_FDT_BYTES: usize = 2 * 1024 * 1024;
const HEAP_BYTES: u64 = 64 * 1024 * 1024;
const SYNTHETIC_GGUF: &[u8] = include_bytes!("../../../tests/fixtures/synthetic_qwen35.gguf");

struct BumpHeap {
    next: AtomicUsize,
    end: AtomicUsize,
}

impl BumpHeap {
    const fn new() -> Self {
        Self {
            next: AtomicUsize::new(0),
            end: AtomicUsize::new(0),
        }
    }

    fn initialize(&self, base: u64, size: u64) -> bool {
        let Ok(base) = usize::try_from(base) else {
            return false;
        };
        let Ok(size) = usize::try_from(size) else {
            return false;
        };
        let Some(end) = base.checked_add(size) else {
            return false;
        };
        if self
            .end
            .compare_exchange(0, end, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        self.next.store(base, Ordering::Release);
        true
    }
}

unsafe impl GlobalAlloc for BumpHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let limit = self.end.load(Ordering::Acquire);
        if limit == 0 {
            return core::ptr::null_mut();
        }
        let mask = layout.align() - 1;
        let mut current = self.next.load(Ordering::Relaxed);
        loop {
            let Some(aligned) = current.checked_add(mask).map(|v| v & !mask) else {
                return core::ptr::null_mut();
            };
            let Some(end) = aligned.checked_add(layout.size().max(1)) else {
                return core::ptr::null_mut();
            };
            if end > limit {
                return core::ptr::null_mut();
            }
            match self
                .next
                .compare_exchange_weak(current, end, Ordering::AcqRel, Ordering::Relaxed)
            {
                Ok(_) => return aligned as *mut u8,
                Err(observed) => current = observed,
            }
        }
    }

    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {
        // Bump storage is reclaimed only when the QEMU image exits. This
        // bounded smoke runtime performs one inference and then parks.
    }
}

#[global_allocator]
static HEAP: BumpHeap = BumpHeap::new();

global_asm!(
    r#"
    .section .text.boot, "ax"
    .global _image_start
_image_start:
    b _entry
    .word 0
    .quad 0x80000
    .quad __image_size
    .quad 0
    .quad 0
    .quad 0
    .quad 0
    .word 0x644d5241
    .word 0

    .global _entry
_entry:
    mov x19, x0
    mov x20, x1
    mov x21, x2
    mov x22, x3
    adrp x1, __stack_top
    add x1, x1, :lo12:__stack_top
    mov sp, x1
    mov x1, #0x300000
    msr cpacr_el1, x1
    isb
    mov x0, x19
    mov x1, x20
    mov x2, x21
    mov x3, x22
    bl rust_main
1:
    wfe
    b 1b

    .section .bss.stack, "aw", %nobits
    .align 12
__stack_bottom:
    .skip 0x10000
__stack_top:
    "#
);

struct Uart;

impl Uart {
    unsafe fn init() {
        // SAFETY: QEMU virt's PL011 register block is mapped at this fixed
        // address by the emulator for this QEMU-only image.
        unsafe {
            write_volatile(UART_BASE as *mut u32, 0);
            write_volatile((UART_BASE + UART_IBRD) as *mut u32, 13);
            write_volatile((UART_BASE + UART_FBRD) as *mut u32, 1);
            write_volatile((UART_BASE + UART_LCR_H) as *mut u32, 0x70);
            write_volatile((UART_BASE + UART_CR) as *mut u32, 0x301);
        }
    }

    fn byte(&mut self, byte: u8) {
        // SAFETY: The address is QEMU virt PL011's flag/data registers; the
        // kernel is only run on that emulator target.
        unsafe {
            while core::ptr::read_volatile((UART_BASE + UART_FR) as *const u32) & (1 << 5) != 0 {}
            write_volatile(UART_BASE as *mut u32, u32::from(byte));
        }
    }
}

impl Write for Uart {
    fn write_str(&mut self, value: &str) -> core::fmt::Result {
        for byte in value.bytes() {
            if byte == b'\n' {
                self.byte(b'\r');
            }
            self.byte(byte);
        }
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main(x0: u64, x1: u64, x2: u64, x3: u64) -> ! {
    // SAFETY: UART MMIO is part of this QEMU virt-only image.
    unsafe { Uart::init() };
    let mut uart = Uart;
    writeln!(&mut uart, "BMLLM QEMU memory-contract boot").ok();
    writeln!(
        &mut uart,
        "entry x0={x0:#x} x1={x1:#x} x2={x2:#x} x3={x3:#x}"
    )
    .ok();

    let fdt_pointer = match validate_primary_entry(PrimaryEntryRegisters { x0, x1, x2, x3 }) {
        Ok(pointer) => pointer.address() as usize,
        Err(_) => fail(&mut uart, "bad entry registers"),
    };

    // SAFETY: On this QEMU-only Linux Image-style entry, x0 points to QEMU's
    // RAM-resident DTB and the first 8 bytes are readable. The size field is
    // checked before forming the full slice. This does not establish Nokia
    // boot compatibility or map a handset physical address.
    let fdt_size =
        unsafe { u32::from_be(read_unaligned((fdt_pointer + 4) as *const u32)) as usize };
    if !(40..=MAX_FDT_BYTES).contains(&fdt_size) {
        fail(&mut uart, "invalid FDT size");
    }
    writeln!(&mut uart, "FDT size={fdt_size}").ok();
    // SAFETY: QEMU supplies a contiguous in-RAM DTB of the validated total
    // size; this kernel is entered with the QEMU virt MMU-off handoff.
    let fdt = unsafe { core::slice::from_raw_parts(fdt_pointer as *const u8, fdt_size) };
    writeln!(&mut uart, "FDT slice mapped").ok();
    let header = unsafe { core::slice::from_raw_parts(fdt_pointer as *const u32, 10) };
    writeln!(
        &mut uart,
        "FDT header totalsize={:#x} struct={:#x} strings={:#x} reserve={:#x} strings-size={:#x} struct-size={:#x}",
        u32::from_be(header[1]),
        u32::from_be(header[2]),
        u32::from_be(header[3]),
        u32::from_be(header[4]),
        u32::from_be(header[8]),
        u32::from_be(header[9])
    )
    .ok();
    let checksum = fdt
        .iter()
        .fold(0u64, |sum, byte| sum.wrapping_add(u64::from(*byte)));
    writeln!(&mut uart, "FDT checksum={checksum:#x}").ok();
    let description = match parse_memory_description(fdt) {
        Ok(description) => description,
        Err(_) => fail(&mut uart, "FDT parser rejected QEMU FDT"),
    };
    writeln!(
        &mut uart,
        "FDT parsed ram-regions={} reservations={}",
        description.ram().len(),
        description.reservations().len()
    )
    .ok();
    let image_start = addr_of!(__image_start) as u64;
    let image_end = addr_of!(__image_end) as u64;
    let objects = BootObjects {
        kernel_image: PhysicalRange::new(image_start, image_end - image_start),
        fdt_blob: PhysicalRange::new(fdt_pointer as u64, fdt_size as u64),
    };
    let plan = match MemoryPlan::<64>::from_fdt(fdt, objects, &[]) {
        Ok(plan) => plan,
        Err(_) => fail(&mut uart, "memory plan rejected QEMU FDT"),
    };
    writeln!(&mut uart, "FDT memory plan accepted").ok();
    let mut allocator = match plan.into_allocator::<64>() {
        Ok(allocator) => allocator,
        Err(_) => fail(&mut uart, "allocator rejected memory plan"),
    };
    let heap = match allocator.allocate(HEAP_BYTES, 4096) {
        Ok(allocation) => allocation,
        Err(_) => fail(&mut uart, "bounded model heap allocation failed"),
    };
    if !HEAP.initialize(heap.range().base, heap.range().size) {
        fail(&mut uart, "model heap initialization failed");
    }
    writeln!(
        &mut uart,
        "validated-free-regions={} model-heap={:#x} bytes={}",
        allocator.free_regions().len() + 1,
        heap.range().base,
        heap.range().size
    )
    .ok();
    // SAFETY: This checks the allocator's bound without dereferencing the
    // returned pointer. No other heap allocation has occurred before this.
    let oversize =
        unsafe { HEAP.alloc(Layout::from_size_align(HEAP_BYTES as usize + 1, 8).unwrap()) };
    if !oversize.is_null() {
        fail(&mut uart, "bounded heap accepted an oversized allocation");
    }
    writeln!(&mut uart, "bounded heap exhaustion check=PASS").ok();

    let gguf = match Gguf::parse(SYNTHETIC_GGUF, &Limits::default()) {
        Ok(gguf) => gguf,
        Err(_) => fail(&mut uart, "synthetic GGUF parse failed"),
    };
    let tokenizer = match Tokenizer::from_gguf(&gguf) {
        Ok(tokenizer) => tokenizer,
        Err(_) => fail(&mut uart, "synthetic tokenizer load failed"),
    };
    let Some(first) = tokenizer.token_id("t1") else {
        fail(&mut uart, "synthetic tokenizer lookup failed");
    };
    let Some(second) = tokenizer.token_id("t2") else {
        fail(&mut uart, "synthetic tokenizer lookup failed");
    };
    let model = match Model::load(&gguf) {
        Ok(model) => model,
        Err(_) => fail(&mut uart, "synthetic model load failed"),
    };
    let mut session = match Session::new(
        &model,
        SessionOptions {
            context_len: 8,
            max_bytes: 16 * 1024 * 1024,
            kv_type: KvType::F32,
        },
    ) {
        Ok(session) => session,
        Err(_) => fail(&mut uart, "synthetic inference session failed"),
    };
    let backend = Scalar;
    let pool = InlinePool;
    let mut hook = NoHook;
    if session
        .prefill(&[first, second], &backend, &pool, &mut hook)
        .is_err()
    {
        fail(&mut uart, "synthetic prefill failed");
    }
    let generated = greedy_token(session.logits());
    if session
        .decode(generated, &backend, &pool, &mut hook)
        .is_err()
    {
        fail(&mut uart, "synthetic decode failed");
    }
    let mut decoded = Vec::new();
    tokenizer.decode(&[generated], &mut decoded);
    writeln!(
        &mut uart,
        "synthetic inference prompt=[{first},{second}] generated={generated} decoded={:?}",
        core::str::from_utf8(&decoded).unwrap_or("<invalid utf8>")
    )
    .ok();
    writeln!(&mut uart, "BMLLM QEMU MEMORY CONTRACT PASS").ok();
    park()
}

fn greedy_token(logits: &[f32]) -> u32 {
    let mut best = 0usize;
    for index in 1..logits.len() {
        if logits[index] > logits[best] {
            best = index;
        }
    }
    best as u32
}

fn fail(uart: &mut Uart, message: &str) -> ! {
    writeln!(uart, "BMLLM QEMU MEMORY CONTRACT FAIL: {message}").ok();
    park()
}

fn park() -> ! {
    loop {
        // SAFETY: WFE only parks this QEMU boot CPU after all output is done.
        unsafe { core::arch::asm!("wfe", options(nomem, nostack, preserves_flags)) };
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    // SAFETY: This image is restricted to QEMU virt and the same UART used by
    // the boot diagnostics.
    unsafe { Uart::init() };
    let mut uart = Uart;
    let _ = writeln!(&mut uart, "BMLLM QEMU PANIC");
    park()
}

unsafe extern "C" {
    static __image_start: u8;
    static __image_end: u8;
    static __stack_top: u8;
}
