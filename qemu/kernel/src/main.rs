#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use arm64_boot_contract::{
    validate_primary_entry, BootObjects, PhysicalRange, PrimaryEntryRegisters, Reservation,
    ReservationKind,
};
use arm64_feature_policy::decode_features;
use backend_scalar::Scalar;
use bmllm_qemu_memory_kernel::heap::BoundedHeap;
use bmllm_qemu_memory_kernel::mmu::enable_el1_mmu_and_caches;
use bmllm_qemu_memory_kernel::timer::{read_cntfrq_el0, read_cntvct_el0};
use core::alloc::{GlobalAlloc, Layout};
use core::arch::global_asm;
use core::fmt::Write;
use core::panic::PanicInfo;
use core::ptr::{addr_of, read_unaligned, write_volatile};
use fdt_memory_map::parse_memory_description;
use inference_core::{KvType, Model, SessionOptions};
use model_format::{Gguf, Limits};
use platform_api::InlinePool;
use portable_runtime::{
    run_bounded_session, run_bounded_session_selected, verify_multistep_parity,
    verify_reclamation_cycle, FeatureGate, MemoryPlan, RunTelemetry, SelectedBackend,
    TimingTelemetry,
};
use tokenizer::Tokenizer;

const UART_BASE: usize = 0x0900_0000;
const UART_FR: usize = 0x18;
const UART_IBRD: usize = 0x24;
const UART_FBRD: usize = 0x28;
const UART_LCR_H: usize = 0x2c;
const UART_CR: usize = 0x30;
const MAX_FDT_BYTES: usize = 2 * 1024 * 1024;
const MIN_HEAP_BYTES: u64 = 64 * 1024 * 1024;
const MAX_HEAP_BYTES: u64 = 256 * 1024 * 1024;
const DECODE_STEPS: usize = 4;
const GENERATED_COUNT: usize = DECODE_STEPS + 1;
const REAL_MODEL_DECODE_STEPS_SMALL: usize = 23;
const REAL_MODEL_DECODE_STEPS_LARGE: usize = 15;
const REAL_MODEL_LARGE_THRESHOLD: u64 = 32 * 1024 * 1024;
const REAL_MODEL_PROMPT: &str = "Once upon a time";
const PARITY_MAX_ABS_DIFF: f32 = 1e-4;
const REAL_MODEL_PARITY_MAX_ABS_DIFF_SMALL: f32 = 5e-3;
const REAL_MODEL_PARITY_MAX_ABS_DIFF_LARGE: f32 = 1.0;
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
    let initrd_range = description.initrd();
    let platform_reservations =
        [initrd_range.map(|range| Reservation::resolved(ReservationKind::Firmware, range))];
    let extra_reservations = match platform_reservations[0] {
        Some(_) => &platform_reservations[..1],
        None => &[],
    };
    let mut resolved_reservations = [Reservation::unresolved(ReservationKind::Firmware); 1];
    let extra_slice: &[Reservation] = if let Some(res) = extra_reservations.first().and_then(|r| *r)
    {
        resolved_reservations[0] = res;
        &resolved_reservations[..1]
    } else {
        &[]
    };
    let plan = match MemoryPlan::<64>::from_fdt(fdt, objects, extra_slice) {
        Ok(plan) => plan,
        Err(_) => fail(&mut uart, "memory plan rejected QEMU FDT"),
    };
    writeln!(&mut uart, "FDT memory plan accepted").ok();
    let mut allocator = match plan.into_allocator::<64>() {
        Ok(allocator) => allocator,
        Err(_) => fail(&mut uart, "allocator rejected memory plan"),
    };
    let largest_free = allocator
        .free_regions()
        .iter()
        .map(|region| region.size)
        .max()
        .unwrap_or(0);
    // Scale bounded heap safely from the largest FDT-planned free extent:
    // at least 64 MiB, up to half of the largest free region (capped at
    // 256 MiB) and 4 KiB aligned.
    let heap_bytes = if largest_free / 2 >= MIN_HEAP_BYTES {
        ((largest_free / 2).min(MAX_HEAP_BYTES)) & !4095u64
    } else {
        MIN_HEAP_BYTES
    };
    let heap = match allocator.allocate(heap_bytes, 4096) {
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
        unsafe { HEAP.alloc(Layout::from_size_align(heap_bytes as usize + 1, 8).unwrap()) };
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
    let gate = FeatureGate::from_per_core(&per_core);
    let selected_backend = gate.select_backend();

    if let Some(initrd) = initrd_range {
        let in_ram = description
            .ram()
            .iter()
            .any(|bank| bank.contains(initrd).unwrap_or(false));
        if !in_ram {
            fail(&mut uart, "FDT initrd range lies outside mapped RAM");
        }
        let Ok(initrd_len) = usize::try_from(initrd.size) else {
            fail(&mut uart, "FDT initrd size overflows usize");
        };
        // SAFETY: `initrd` was reported by QEMU's FDT `/chosen/linux,initrd-*`,
        // verified inside FDT RAM (mapped Normal WB-WA by our EL1 MMU), and
        // excluded from `MemoryPlan`/`HEAP` via `extra_slice`.
        let model_bytes =
            unsafe { core::slice::from_raw_parts(initrd.base as *const u8, initrd_len) };
        run_real_model_smoke(
            &mut uart,
            initrd,
            model_bytes,
            heap_bytes,
            cntfrq_hz,
            &selected_backend,
        );
    }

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
    let session_opts = SessionOptions {
        context_len: 8,
        max_bytes: 16 * 1024 * 1024,
        kv_type: KvType::F32,
    };
    let baseline = HEAP.telemetry();
    if !baseline.conserved() {
        fail(&mut uart, "baseline heap conservation violated");
    }

    let (
        expected_tokens,
        first_generated,
        first_decoded_buf,
        first_decoded_len,
        parity_report,
        active_timing,
    ) = {
        let mut clock = read_cntvct_el0;
        let scalar_run = match run_bounded_session(
            &model,
            &tokenizer,
            session_opts,
            &[first, second],
            DECODE_STEPS,
            &Scalar,
            &pool,
            &mut clock,
        ) {
            Ok(outcome) => outcome,
            Err(_) => fail(&mut uart, "scalar bounded session failed"),
        };

        let (active_run, parity_report) = match &selected_backend {
            SelectedBackend::Aarch64Neon(neon_backend) => {
                let backend_name = selected_backend.name();
                if !backend_name.starts_with("aarch64-neon") {
                    fail(&mut uart, "NEON policy selected non-NEON backend");
                }
                writeln!(&mut uart, "selected-backend={backend_name}").ok();
                writeln!(&mut uart, "BACKEND SELECTION PASS").ok();

                let neon_run = match run_bounded_session(
                    &model,
                    &tokenizer,
                    session_opts,
                    &[first, second],
                    DECODE_STEPS,
                    neon_backend,
                    &pool,
                    &mut clock,
                ) {
                    Ok(outcome) => outcome,
                    Err(_) => fail(&mut uart, "neon bounded session failed"),
                };

                let parity =
                    match verify_multistep_parity(&scalar_run, &neon_run, PARITY_MAX_ABS_DIFF) {
                        Ok(report) => report,
                        Err(_) => fail(&mut uart, "scalar-vs-neon multi-step parity failed"),
                    };
                writeln!(
                    &mut uart,
                    "scalar-vs-neon parity steps={} prefill_max_diff={:.6e} decode_max_diff={:.6e} tokens={:?} decoded={:?}",
                    parity.decode_steps,
                    parity.prefill_max_diff,
                    parity.decode_max_diff,
                    neon_run.generated_tokens,
                    core::str::from_utf8(&neon_run.decoded).unwrap_or("<invalid utf8>")
                )
                .ok();
                writeln!(&mut uart, "SCALAR VS NEON MULTISTEP PARITY PASS").ok();
                writeln!(&mut uart, "SCALAR VS NEON PARITY PASS").ok();

                let Some(scalar_timing) = TimingTelemetry::from_ticks(
                    cntfrq_hz,
                    scalar_run.prefill_ticks,
                    scalar_run.decode_ticks,
                ) else {
                    fail(&mut uart, "scalar timer telemetry conversion failed");
                };
                let Some(neon_timing) = TimingTelemetry::from_ticks(
                    cntfrq_hz,
                    neon_run.prefill_ticks,
                    neon_run.decode_ticks,
                ) else {
                    fail(&mut uart, "neon timer telemetry conversion failed");
                };
                if scalar_timing.prefill_ticks == 0
                    && scalar_timing.decode_ticks == 0
                    && neon_timing.prefill_ticks == 0
                    && neon_timing.decode_ticks == 0
                {
                    fail(&mut uart, "CNTVCT_EL0 did not advance during inference");
                }
                writeln!(
                    &mut uart,
                    "timer cntfrq_hz={} scalar_prefill_us={} scalar_decode_us={} neon_prefill_us={} neon_decode_us={} scalar_prefill_ticks={} scalar_decode_ticks={} neon_prefill_ticks={} neon_decode_ticks={}",
                    neon_timing.cntfrq_hz,
                    scalar_timing.prefill_us,
                    scalar_timing.decode_us,
                    neon_timing.prefill_us,
                    neon_timing.decode_us,
                    scalar_timing.prefill_ticks,
                    scalar_timing.decode_ticks,
                    neon_timing.prefill_ticks,
                    neon_timing.decode_ticks
                )
                .ok();
                writeln!(&mut uart, "TIMER BENCHMARK PASS").ok();
                (neon_run, Some(parity))
            }
            SelectedBackend::Scalar(_) => {
                writeln!(&mut uart, "selected-backend=scalar").ok();
                writeln!(&mut uart, "BACKEND SELECTION PASS").ok();
                writeln!(
                    &mut uart,
                    "scalar-vs-neon parity skipped (NEON not advertised on all workers)"
                )
                .ok();
                (scalar_run, None)
            }
        };

        let Some(active_timing) = TimingTelemetry::from_ticks(
            cntfrq_hz,
            active_run.prefill_ticks,
            active_run.decode_ticks,
        ) else {
            fail(&mut uart, "active timer telemetry conversion failed");
        };

        if active_run.generated_tokens.len() != GENERATED_COUNT {
            fail(&mut uart, "unexpected generated token count");
        }
        let mut expected_tokens = [0u32; GENERATED_COUNT];
        expected_tokens.copy_from_slice(&active_run.generated_tokens);

        let mut first_decoded_vec = Vec::new();
        tokenizer.decode(&[expected_tokens[0]], &mut first_decoded_vec);
        let mut first_decoded_buf = [0u8; 32];
        let first_decoded_len = first_decoded_vec.len().min(first_decoded_buf.len());
        first_decoded_buf[..first_decoded_len]
            .copy_from_slice(&first_decoded_vec[..first_decoded_len]);

        (
            expected_tokens,
            expected_tokens[0],
            first_decoded_buf,
            first_decoded_len,
            parity_report,
            active_timing,
        )
    };

    let after_parity = HEAP.telemetry();

    // Two consecutive bounded sessions to verify deterministic reclamation
    // and bounded peak usage across repeated runs.
    let (s1_peak_live, s1_peak_block) = run_reclaim_session(
        &mut uart,
        &model,
        &tokenizer,
        session_opts,
        &[first, second],
        &expected_tokens,
        &selected_backend,
        &pool,
    );
    let after_s1 = HEAP.telemetry();

    let (s2_peak_live, s2_peak_block) = run_reclaim_session(
        &mut uart,
        &model,
        &tokenizer,
        session_opts,
        &[first, second],
        &expected_tokens,
        &selected_backend,
        &pool,
    );
    let after_s2 = HEAP.telemetry();

    let reclamation = match verify_reclamation_cycle(
        baseline,
        after_parity,
        after_s1,
        s1_peak_live,
        s1_peak_block,
        after_s2,
        s2_peak_live,
        s2_peak_block,
    ) {
        Ok(report) => report,
        Err(_) => fail(&mut uart, "heap reclamation zero-leak verification failed"),
    };

    let telemetry = RunTelemetry {
        backend_name: selected_backend.name(),
        timing: active_timing,
        parity: parity_report,
        reclamation,
    };

    writeln!(
        &mut uart,
        "heap-reclaim baseline_live={} s1_peak_live={} s2_peak_live={} s1_peak_block={} s2_peak_block={} after_s1_live={} after_s2_live={} free_bytes={} free_blocks={} allocs={} deallocs={}",
        telemetry.reclamation.baseline_live_bytes,
        telemetry.reclamation.session1_peak_live,
        telemetry.reclamation.session2_peak_live,
        telemetry.reclamation.session1_peak_block,
        telemetry.reclamation.session2_peak_block,
        telemetry.reclamation.after_session1_live,
        telemetry.reclamation.after_session2_live,
        telemetry.reclamation.free_bytes,
        telemetry.reclamation.free_blocks,
        telemetry.reclamation.alloc_count,
        telemetry.reclamation.dealloc_count
    )
    .ok();
    writeln!(&mut uart, "HEAP RECLAMATION ZERO-LEAK PASS").ok();

    writeln!(
        &mut uart,
        "synthetic inference prompt=[{first},{second}] generated={first_generated} decoded={:?} backend={}",
        core::str::from_utf8(&first_decoded_buf[..first_decoded_len]).unwrap_or("<invalid utf8>"),
        telemetry.backend_name
    )
    .ok();
    writeln!(&mut uart, "BMLLM QEMU MEMORY CONTRACT PASS").ok();
    park()
}

#[allow(clippy::too_many_arguments)]
fn run_real_model_smoke(
    uart: &mut Uart,
    initrd: PhysicalRange,
    model_bytes: &[u8],
    heap_bytes: u64,
    cntfrq_hz: u64,
    selected_backend: &SelectedBackend,
) -> ! {
    let (decode_steps, parity_tol) = if initrd.size > REAL_MODEL_LARGE_THRESHOLD {
        (
            REAL_MODEL_DECODE_STEPS_LARGE,
            REAL_MODEL_PARITY_MAX_ABS_DIFF_LARGE,
        )
    } else {
        (
            REAL_MODEL_DECODE_STEPS_SMALL,
            REAL_MODEL_PARITY_MAX_ABS_DIFF_SMALL,
        )
    };
    let gguf = match Gguf::parse(model_bytes, &Limits::default()) {
        Ok(gguf) => gguf,
        Err(_) => fail(uart, "real-model GGUF parse failed"),
    };
    let tokenizer = match Tokenizer::from_gguf(&gguf) {
        Ok(tokenizer) => tokenizer,
        Err(_) => fail(uart, "real-model tokenizer load failed"),
    };
    let model = match Model::load(&gguf) {
        Ok(model) => model,
        Err(_) => fail(uart, "real-model load failed"),
    };
    writeln!(
        uart,
        "real-model initrd_base={:#x} bytes={} vocab={} layers={} dim={}",
        initrd.base, initrd.size, model.config.vocab_size, model.config.n_layers, model.config.dim
    )
    .ok();

    let mut prompt_tokens = Vec::new();
    if tokenizer
        .encode(REAL_MODEL_PROMPT, tokenizer.add_bos, 64, &mut prompt_tokens)
        .is_err()
        || prompt_tokens.is_empty()
    {
        fail(uart, "real-model prompt tokenization failed");
    }
    writeln!(
        uart,
        "real-model prompt={:?} prompt_tokens={:?}",
        REAL_MODEL_PROMPT, prompt_tokens
    )
    .ok();

    let pool = InlinePool;
    let session_opts = SessionOptions {
        context_len: 64,
        max_bytes: heap_bytes / 2,
        kv_type: KvType::F32,
    };

    let baseline = HEAP.telemetry();
    if !baseline.conserved() {
        fail(uart, "real-model baseline heap conservation violated");
    }

    HEAP.reset_peak_to_live();
    let (peak_live, peak_block) = {
        let mut clock = read_cntvct_el0;
        let scalar_run = match run_bounded_session(
            &model,
            &tokenizer,
            session_opts,
            &prompt_tokens,
            decode_steps,
            &Scalar,
            &pool,
            &mut clock,
        ) {
            Ok(outcome) => outcome,
            Err(_) => fail(uart, "real-model scalar session failed"),
        };

        let active_run = match selected_backend {
            SelectedBackend::Aarch64Neon(neon_backend) => {
                let backend_name = selected_backend.name();
                if !backend_name.starts_with("aarch64-neon") {
                    fail(uart, "NEON policy selected non-NEON backend");
                }
                writeln!(uart, "selected-backend={backend_name}").ok();
                writeln!(uart, "BACKEND SELECTION PASS").ok();

                let neon_run = match run_bounded_session(
                    &model,
                    &tokenizer,
                    session_opts,
                    &prompt_tokens,
                    decode_steps,
                    neon_backend,
                    &pool,
                    &mut clock,
                ) {
                    Ok(outcome) => outcome,
                    Err(_) => fail(uart, "real-model neon session failed"),
                };

                let parity = match verify_multistep_parity(&scalar_run, &neon_run, parity_tol) {
                    Ok(report) => report,
                    Err(err) => {
                        writeln!(
                            uart,
                            "real-model parity diagnostic err={err:?} scalar_tokens={:?} neon_tokens={:?}",
                            scalar_run.generated_tokens, neon_run.generated_tokens
                        )
                        .ok();
                        fail(uart, "real-model scalar-vs-neon parity failed")
                    }
                };
                writeln!(
                    uart,
                    "scalar-vs-neon parity steps={} prefill_max_diff={:.6e} decode_max_diff={:.6e} tokens_matched={}/{}",
                    parity.decode_steps,
                    parity.prefill_max_diff,
                    parity.decode_max_diff,
                    neon_run.generated_tokens.len(),
                    scalar_run.generated_tokens.len()
                )
                .ok();
                writeln!(uart, "SCALAR VS NEON MULTISTEP PARITY PASS").ok();
                writeln!(uart, "SCALAR VS NEON PARITY PASS").ok();

                let Some(scalar_timing) = TimingTelemetry::from_ticks(
                    cntfrq_hz,
                    scalar_run.prefill_ticks,
                    scalar_run.decode_ticks,
                ) else {
                    fail(uart, "real-model scalar timer conversion failed");
                };
                let Some(neon_timing) = TimingTelemetry::from_ticks(
                    cntfrq_hz,
                    neon_run.prefill_ticks,
                    neon_run.decode_ticks,
                ) else {
                    fail(uart, "real-model neon timer conversion failed");
                };
                if scalar_timing.decode_ticks == 0 || neon_timing.decode_ticks == 0 {
                    fail(uart, "real-model CNTVCT_EL0 did not advance during decode");
                }
                let decode_tokens_f = decode_steps as f64;
                let prefill_tokens_f = prompt_tokens.len() as f64;
                let freq_f = cntfrq_hz as f64;
                let scalar_decode_tok_s =
                    decode_tokens_f * freq_f / (scalar_timing.decode_ticks as f64);
                let neon_decode_tok_s =
                    decode_tokens_f * freq_f / (neon_timing.decode_ticks as f64);
                let neon_prefill_tok_s = if neon_timing.prefill_ticks > 0 {
                    prefill_tokens_f * freq_f / (neon_timing.prefill_ticks as f64)
                } else {
                    0.0
                };
                writeln!(
                    uart,
                    "timer cntfrq_hz={} scalar_prefill_us={} scalar_decode_us={} scalar_decode_tok_s={:.2} neon_prefill_us={} neon_decode_us={} neon_prefill_tok_s={:.2} neon_decode_tok_s={:.2}",
                    cntfrq_hz,
                    scalar_timing.prefill_us,
                    scalar_timing.decode_us,
                    scalar_decode_tok_s,
                    neon_timing.prefill_us,
                    neon_timing.decode_us,
                    neon_prefill_tok_s,
                    neon_decode_tok_s
                )
                .ok();
                writeln!(uart, "TIMER BENCHMARK PASS").ok();
                neon_run
            }
            SelectedBackend::Scalar(_) => {
                writeln!(uart, "selected-backend=scalar").ok();
                writeln!(uart, "BACKEND SELECTION PASS").ok();
                scalar_run
            }
        };

        writeln!(
            uart,
            "real-model generated_tokens={:?}",
            active_run.generated_tokens
        )
        .ok();
        writeln!(
            uart,
            "real-model generated_text=\"{}{}\"",
            REAL_MODEL_PROMPT,
            core::str::from_utf8(&active_run.decoded).unwrap_or("<invalid utf8>")
        )
        .ok();

        let snap = HEAP.telemetry();
        (snap.peak_live_bytes, snap.peak_block_bytes)
    };

    let after = HEAP.telemetry();
    if !after.conserved()
        || after.live_bytes != baseline.live_bytes
        || after.live_block_bytes != baseline.live_block_bytes
        || after.free_bytes != baseline.free_bytes
        || after.live_allocs() != baseline.live_allocs()
        || after.dealloc_count <= baseline.dealloc_count
    {
        fail(uart, "real-model heap failed zero-leak reclamation");
    }
    writeln!(
        uart,
        "heap-reclaim baseline_live={} peak_live={} peak_block={} after_live={} free_bytes={} free_blocks={} allocs={} deallocs={}",
        baseline.live_bytes,
        peak_live,
        peak_block,
        after.live_bytes,
        after.free_bytes,
        after.free_blocks,
        after.alloc_count,
        after.dealloc_count
    )
    .ok();
    writeln!(uart, "HEAP RECLAMATION ZERO-LEAK PASS").ok();
    writeln!(uart, "QEMU REAL MODEL INFERENCE PASS").ok();
    writeln!(uart, "BMLLM QEMU MEMORY CONTRACT PASS").ok();
    park()
}

#[allow(clippy::too_many_arguments)]
fn run_reclaim_session(
    uart: &mut Uart,
    model: &Model<'_>,
    tokenizer: &Tokenizer,
    opts: SessionOptions,
    prompt: &[u32],
    expected_tokens: &[u32; GENERATED_COUNT],
    selected: &SelectedBackend,
    pool: &InlinePool,
) -> (usize, usize) {
    HEAP.reset_peak_to_live();
    let mut clock = read_cntvct_el0;
    let outcome = match run_bounded_session_selected(
        model,
        tokenizer,
        opts,
        prompt,
        DECODE_STEPS,
        selected,
        pool,
        &mut clock,
    ) {
        Ok(outcome) => outcome,
        Err(_) => fail(uart, "repeated session execution failed"),
    };
    if outcome.generated_tokens.as_slice() != expected_tokens {
        fail(uart, "repeated session produced non-deterministic tokens");
    }
    let stats = HEAP.telemetry();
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
