#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use arm64_boot_contract::{
    validate_primary_entry, BootObjects, PhysicalRange, PrimaryEntryRegisters,
};
use arm64_feature_policy::{
    common_features, decode_features, select_backend_for_pool, Backend as PolicyBackend,
};
use backend_aarch64::Aarch64;
use backend_scalar::Scalar;
use bmllm_qemu_memory_kernel::heap::BoundedHeap;
use bmllm_qemu_memory_kernel::mmu::enable_el1_mmu_and_caches;
use bmllm_qemu_memory_kernel::timer::{read_cntfrq_el0, read_cntvct_el0, ticks_to_us};
use compute::Backend as ComputeBackend;
use core::alloc::{GlobalAlloc, Layout};
use core::arch::global_asm;
use core::fmt::Write;
use core::panic::PanicInfo;
use core::ptr::{addr_of, read_unaligned, write_volatile};
use fdt_memory_map::parse_memory_description;
use inference_core::{KvType, Model, NoHook, Session, SessionOptions};
use model_format::{Gguf, Limits};
use platform_api::{CpuFeatures as PlatformCpuFeatures, InlinePool};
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
const DECODE_STEPS: usize = 4;
const GENERATED_COUNT: usize = DECODE_STEPS + 1;
const PARITY_MAX_ABS_DIFF: f32 = 1e-4;
const SYNTHETIC_GGUF: &[u8] = include_bytes!("../../../tests/fixtures/synthetic_qwen35.gguf");

#[global_allocator]
static HEAP: BoundedHeap = BoundedHeap::new();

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

    // SAFETY: Single-core QEMU virt EL1 entry; FDT-reported RAM banks contain
    // the running image, stack, page tables, and FDT blob, and UART_BASE is
    // mapped in L1[0] as Device-nGnRnE.
    let mmu_report = match unsafe { enable_el1_mmu_and_caches(description.ram(), UART_BASE as u64) }
    {
        Ok(report) => report,
        Err(_) => fail(&mut uart, "EL1 MMU and cache enable failed"),
    };
    writeln!(
        &mut uart,
        "mmu-cache el={} sctlr={:#x} mair={:#x} tcr={:#x} mapped_2m_blocks={}",
        mmu_report.el,
        mmu_report.sctlr_el1,
        mmu_report.mair_el1,
        mmu_report.tcr_el1,
        mmu_report.mapped_2m_blocks
    )
    .ok();
    writeln!(&mut uart, "MMU CACHE ENABLE PASS").ok();

    let cntfrq_hz = read_cntfrq_el0();
    if cntfrq_hz == 0 {
        fail(&mut uart, "CNTFRQ_EL0 reported zero frequency");
    }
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
    // SAFETY: `heap.range()` was carved exclusively from QEMU virt's
    // identity-mapped FDT free RAM by `PhysicalRegionAllocator` and is not
    // aliased by the kernel image, stack, or FDT blob.
    if !unsafe { HEAP.initialize(heap.range().base, heap.range().size) } {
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

    let (pfr0, isar0, isar1) = probe_cpu_id_registers();
    let decoded_features = decode_features(pfr0, isar0, isar1);
    writeln!(
        &mut uart,
        "cpu-id pfr0={pfr0:#x} isar0={isar0:#x} isar1={isar1:#x}"
    )
    .ok();
    writeln!(
        &mut uart,
        "cpu-features neon={} fp16={} dotprod={} i8mm={} sve={}",
        decoded_features.neon,
        decoded_features.fp16,
        decoded_features.dotprod,
        decoded_features.i8mm,
        decoded_features.sve
    )
    .ok();
    writeln!(&mut uart, "CPU FEATURE DECODE PASS").ok();

    let per_core = [decoded_features];
    let pool_features = common_features(&per_core);
    let selected_policy = select_backend_for_pool(&per_core);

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
    let pool = InlinePool;
    let baseline = HEAP.stats();
    if !baseline.conserved() {
        fail(&mut uart, "baseline heap conservation violated");
    }

    let (expected_tokens, first_generated, first_decoded_buf, first_decoded_len) = {
        let scalar_outcome = match run_multistep_inference(
            &model,
            &tokenizer,
            &[first, second],
            DECODE_STEPS,
            &Scalar,
            &pool,
        ) {
            Ok(outcome) => outcome,
            Err(message) => fail(&mut uart, message),
        };

        let active_outcome = match selected_policy {
            PolicyBackend::Aarch64Neon => {
                let platform_features = PlatformCpuFeatures {
                    neon: pool_features.neon,
                    fp16: pool_features.fp16,
                    dotprod: pool_features.dotprod,
                    i8mm: pool_features.i8mm,
                    sve: pool_features.sve,
                };
                let neon_backend = Aarch64::new(platform_features);
                let backend_name = neon_backend.name();
                if !backend_name.starts_with("aarch64-neon") {
                    fail(&mut uart, "NEON policy selected non-NEON backend");
                }
                writeln!(&mut uart, "selected-backend={backend_name}").ok();
                writeln!(&mut uart, "BACKEND SELECTION PASS").ok();

                let neon_outcome = match run_multistep_inference(
                    &model,
                    &tokenizer,
                    &[first, second],
                    DECODE_STEPS,
                    &neon_backend,
                    &pool,
                ) {
                    Ok(outcome) => outcome,
                    Err(message) => fail(&mut uart, message),
                };

                let Some(prefill_max_diff) =
                    max_abs_diff(&scalar_outcome.prefill_logits, &neon_outcome.prefill_logits)
                else {
                    fail(
                        &mut uart,
                        "scalar-vs-neon prefill logits shape/finite mismatch",
                    );
                };
                if prefill_max_diff > PARITY_MAX_ABS_DIFF {
                    fail(
                        &mut uart,
                        "scalar-vs-neon prefill logits exceeded tolerance",
                    );
                }
                if scalar_outcome.decode_step_logits.len() != DECODE_STEPS
                    || neon_outcome.decode_step_logits.len() != DECODE_STEPS
                {
                    fail(&mut uart, "scalar-vs-neon decode step count mismatch");
                }

                let mut decode_max_diff = 0.0f32;
                for step in 0..DECODE_STEPS {
                    let Some(step_diff) = max_abs_diff(
                        &scalar_outcome.decode_step_logits[step],
                        &neon_outcome.decode_step_logits[step],
                    ) else {
                        fail(&mut uart, "scalar-vs-neon decode step logits mismatch");
                    };
                    if step_diff > PARITY_MAX_ABS_DIFF {
                        fail(&mut uart, "scalar-vs-neon decode step exceeded tolerance");
                    }
                    if step_diff > decode_max_diff {
                        decode_max_diff = step_diff;
                    }
                }

                if neon_outcome.generated_tokens != scalar_outcome.generated_tokens
                    || neon_outcome.decoded != scalar_outcome.decoded
                {
                    fail(&mut uart, "scalar-vs-neon multi-step token mismatch");
                }

                writeln!(
                    &mut uart,
                    "scalar-vs-neon parity steps={} prefill_max_diff={prefill_max_diff:.6e} decode_max_diff={decode_max_diff:.6e} tokens={:?} decoded={:?}",
                    DECODE_STEPS,
                    neon_outcome.generated_tokens,
                    core::str::from_utf8(&neon_outcome.decoded).unwrap_or("<invalid utf8>")
                )
                .ok();
                writeln!(&mut uart, "SCALAR VS NEON MULTISTEP PARITY PASS").ok();
                writeln!(&mut uart, "SCALAR VS NEON PARITY PASS").ok();

                let (
                    Some(scalar_prefill_us),
                    Some(scalar_decode_us),
                    Some(neon_prefill_us),
                    Some(neon_decode_us),
                ) = (
                    ticks_to_us(scalar_outcome.prefill_ticks, cntfrq_hz),
                    ticks_to_us(scalar_outcome.decode_ticks, cntfrq_hz),
                    ticks_to_us(neon_outcome.prefill_ticks, cntfrq_hz),
                    ticks_to_us(neon_outcome.decode_ticks, cntfrq_hz),
                )
                else {
                    fail(&mut uart, "timer tick conversion overflowed");
                };
                if scalar_outcome.prefill_ticks == 0
                    && scalar_outcome.decode_ticks == 0
                    && neon_outcome.prefill_ticks == 0
                    && neon_outcome.decode_ticks == 0
                {
                    fail(&mut uart, "CNTVCT_EL0 did not advance during inference");
                }
                writeln!(
                    &mut uart,
                    "timer cntfrq_hz={cntfrq_hz} scalar_prefill_us={scalar_prefill_us} scalar_decode_us={scalar_decode_us} neon_prefill_us={neon_prefill_us} neon_decode_us={neon_decode_us} scalar_prefill_ticks={} scalar_decode_ticks={} neon_prefill_ticks={} neon_decode_ticks={}",
                    scalar_outcome.prefill_ticks,
                    scalar_outcome.decode_ticks,
                    neon_outcome.prefill_ticks,
                    neon_outcome.decode_ticks
                )
                .ok();
                writeln!(&mut uart, "TIMER BENCHMARK PASS").ok();
                neon_outcome
            }
            PolicyBackend::Scalar => {
                writeln!(&mut uart, "selected-backend=scalar").ok();
                writeln!(&mut uart, "BACKEND SELECTION PASS").ok();
                writeln!(
                    &mut uart,
                    "scalar-vs-neon parity skipped (NEON not advertised on all workers)"
                )
                .ok();
                scalar_outcome
            }
        };

        let mut first_decoded_vec = Vec::new();
        tokenizer.decode(
            &[active_outcome.generated_tokens[0]],
            &mut first_decoded_vec,
        );
        let mut first_decoded_buf = [0u8; 32];
        let first_decoded_len = first_decoded_vec.len().min(first_decoded_buf.len());
        first_decoded_buf[..first_decoded_len]
            .copy_from_slice(&first_decoded_vec[..first_decoded_len]);

        (
            active_outcome.generated_tokens,
            active_outcome.generated_tokens[0],
            first_decoded_buf,
            first_decoded_len,
        )
    };

    let after_parity = HEAP.stats();
    if !after_parity.conserved()
        || after_parity.live_bytes != baseline.live_bytes
        || after_parity.live_block_bytes != baseline.live_block_bytes
        || after_parity.free_bytes != baseline.free_bytes
        || after_parity.live_allocs() != baseline.live_allocs()
    {
        fail(
            &mut uart,
            "heap failed to reclaim parity session allocations",
        );
    }

    // Two consecutive bounded sessions to verify deterministic reclamation
    // and bounded peak usage across repeated runs.
    let (s1_peak_live, s1_peak_block) = run_reclaim_session(
        &mut uart,
        &model,
        &tokenizer,
        &[first, second],
        &expected_tokens,
        selected_policy,
        pool_features,
        &pool,
    );
    let after_s1 = HEAP.stats();
    if !after_s1.conserved()
        || after_s1.live_bytes != baseline.live_bytes
        || after_s1.live_block_bytes != baseline.live_block_bytes
        || after_s1.free_bytes != baseline.free_bytes
        || after_s1.live_allocs() != baseline.live_allocs()
        || after_s1.dealloc_count <= after_parity.dealloc_count
    {
        fail(&mut uart, "heap leak detected after session 1");
    }

    let (s2_peak_live, s2_peak_block) = run_reclaim_session(
        &mut uart,
        &model,
        &tokenizer,
        &[first, second],
        &expected_tokens,
        selected_policy,
        pool_features,
        &pool,
    );
    let after_s2 = HEAP.stats();
    if !after_s2.conserved()
        || after_s2.live_bytes != baseline.live_bytes
        || after_s2.live_block_bytes != baseline.live_block_bytes
        || after_s2.free_bytes != baseline.free_bytes
        || after_s2.live_allocs() != baseline.live_allocs()
        || after_s2.dealloc_count <= after_s1.dealloc_count
        || s1_peak_live != s2_peak_live
        || s1_peak_block != s2_peak_block
    {
        fail(
            &mut uart,
            "heap leak or non-deterministic peak after session 2",
        );
    }

    writeln!(
        &mut uart,
        "heap-reclaim baseline_live={} s1_peak_live={} s2_peak_live={} s1_peak_block={} s2_peak_block={} after_s1_live={} after_s2_live={} free_bytes={} free_blocks={} allocs={} deallocs={}",
        baseline.live_bytes,
        s1_peak_live,
        s2_peak_live,
        s1_peak_block,
        s2_peak_block,
        after_s1.live_bytes,
        after_s2.live_bytes,
        after_s2.free_bytes,
        after_s2.free_blocks,
        after_s2.alloc_count,
        after_s2.dealloc_count
    )
    .ok();
    writeln!(&mut uart, "HEAP RECLAMATION ZERO-LEAK PASS").ok();

    writeln!(
        &mut uart,
        "synthetic inference prompt=[{first},{second}] generated={first_generated} decoded={:?}",
        core::str::from_utf8(&first_decoded_buf[..first_decoded_len]).unwrap_or("<invalid utf8>")
    )
    .ok();
    writeln!(&mut uart, "BMLLM QEMU MEMORY CONTRACT PASS").ok();
    park()
}

struct MultiStepOutcome {
    prefill_logits: Vec<f32>,
    decode_step_logits: Vec<Vec<f32>>,
    generated_tokens: [u32; GENERATED_COUNT],
    decoded: Vec<u8>,
    prefill_ticks: u64,
    decode_ticks: u64,
}

#[allow(clippy::too_many_arguments)]
fn run_reclaim_session(
    uart: &mut Uart,
    model: &Model<'_>,
    tokenizer: &Tokenizer,
    prompt: &[u32],
    expected_tokens: &[u32; GENERATED_COUNT],
    policy: PolicyBackend,
    pool_features: arm64_feature_policy::CpuFeatures,
    pool: &InlinePool,
) -> (usize, usize) {
    HEAP.reset_peak_to_live();
    let outcome = match policy {
        PolicyBackend::Aarch64Neon => {
            let backend = Aarch64::new(PlatformCpuFeatures {
                neon: pool_features.neon,
                fp16: pool_features.fp16,
                dotprod: pool_features.dotprod,
                i8mm: pool_features.i8mm,
                sve: pool_features.sve,
            });
            run_multistep_inference(model, tokenizer, prompt, DECODE_STEPS, &backend, pool)
        }
        PolicyBackend::Scalar => {
            run_multistep_inference(model, tokenizer, prompt, DECODE_STEPS, &Scalar, pool)
        }
    };
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(message) => fail(uart, message),
    };
    if &outcome.generated_tokens != expected_tokens {
        fail(uart, "repeated session produced non-deterministic tokens");
    }
    let stats = HEAP.stats();
    (stats.peak_live_bytes, stats.peak_block_bytes)
}

fn probe_cpu_id_registers() -> (u64, u64, u64) {
    let pfr0: u64;
    let isar0: u64;
    let isar1: u64;
    // SAFETY: This image is restricted to QEMU virt EL1 boot where reading
    // architected read-only ID_AA64* registers has no side effects.
    unsafe {
        core::arch::asm!(
            "mrs {}, id_aa64pfr0_el1",
            out(reg) pfr0,
            options(nomem, nostack, preserves_flags),
        );
        core::arch::asm!(
            "mrs {}, id_aa64isar0_el1",
            out(reg) isar0,
            options(nomem, nostack, preserves_flags),
        );
        core::arch::asm!(
            "mrs {}, id_aa64isar1_el1",
            out(reg) isar1,
            options(nomem, nostack, preserves_flags),
        );
    }
    (pfr0, isar0, isar1)
}

fn run_multistep_inference<B: ComputeBackend>(
    model: &Model<'_>,
    tokenizer: &Tokenizer,
    prompt: &[u32],
    decode_steps: usize,
    backend: &B,
    pool: &InlinePool,
) -> Result<MultiStepOutcome, &'static str> {
    if decode_steps != DECODE_STEPS {
        return Err("unexpected decode step count");
    }
    let mut session = Session::new(
        model,
        SessionOptions {
            context_len: 8,
            max_bytes: 16 * 1024 * 1024,
            kv_type: KvType::F32,
        },
    )
    .map_err(|_| "synthetic inference session failed")?;
    let mut hook = NoHook;
    let prefill_start = read_cntvct_el0();
    session
        .prefill(prompt, backend, pool, &mut hook)
        .map_err(|_| "synthetic prefill failed")?;
    let prefill_end = read_cntvct_el0();
    let prefill_ticks = prefill_end
        .checked_sub(prefill_start)
        .ok_or("CNTVCT_EL0 went backwards during prefill")?;
    let prefill_logits = session.logits().to_vec();
    if prefill_logits.is_empty() || !prefill_logits.iter().all(|v| v.is_finite()) {
        return Err("synthetic prefill produced non-finite logits");
    }

    let mut generated_tokens = [0u32; GENERATED_COUNT];
    let mut next_token = greedy_token(&prefill_logits);
    generated_tokens[0] = next_token;

    let mut decode_step_logits = Vec::with_capacity(decode_steps);
    let decode_start = read_cntvct_el0();
    for step in 0..decode_steps {
        session
            .decode(next_token, backend, pool, &mut hook)
            .map_err(|_| "synthetic decode failed")?;
        let step_logits = session.logits().to_vec();
        if step_logits.is_empty() || !step_logits.iter().all(|v| v.is_finite()) {
            return Err("synthetic decode produced non-finite logits");
        }
        next_token = greedy_token(&step_logits);
        generated_tokens[step + 1] = next_token;
        decode_step_logits.push(step_logits);
    }
    let decode_end = read_cntvct_el0();
    let decode_ticks = decode_end
        .checked_sub(decode_start)
        .ok_or("CNTVCT_EL0 went backwards during decode")?;

    let mut decoded = Vec::new();
    tokenizer.decode(&generated_tokens, &mut decoded);
    Ok(MultiStepOutcome {
        prefill_logits,
        decode_step_logits,
        generated_tokens,
        decoded,
        prefill_ticks,
        decode_ticks,
    })
}

fn max_abs_diff(lhs: &[f32], rhs: &[f32]) -> Option<f32> {
    if lhs.is_empty() || lhs.len() != rhs.len() {
        return None;
    }
    let mut max_diff = 0.0f32;
    for (&a, &b) in lhs.iter().zip(rhs.iter()) {
        if !a.is_finite() || !b.is_finite() {
            return None;
        }
        let diff = (a - b).abs();
        if diff > max_diff {
            max_diff = diff;
        }
    }
    Some(max_diff)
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
