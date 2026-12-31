#![no_std]
#![no_main]

//! Bare-metal AArch64 LLM inference runtime for physical Nokia 7.2
//! (`DDV_sprout`, Qualcomm SDM660).
//!
//! Built strictly on verified physical Nokia 7.2 first-boot telemetry:
//! - Standard 64-byte PIE AArch64 `Image` self-relocating from ABL's load address
//! - `CurrentEL=1`, `M=0 C=0 I=0`, `x0=fdt_ptr`, `x1=x2=x3=0`
//! - Live `fb-console` on `0x9d40_0000` (`1080×2340`, `Xrgb8888`, `stride=4320`, `scale=2`)
//! - XPU-safe EL1 identity MMU + I/D-cache (Normal WB-WA for safe RAM banks,
//!   Normal Non-Cacheable for active splash framebuffer, UNMAPPED for all other
//!   static `/reserved-memory` carveouts and `< 0x8000_0000`)
//! - 64 MiB reclaiming `BoundedHeap` strictly inside upper Bank 1 (`>= 0x1_0000_0000`)
//! - Zero-copy GGUF loading from ABL `/chosen/linux,initrd-{start,end}` with
//!   `aarch64-neon` 64-token streaming generation, `CNTVCT_EL0` tok/s, peak heap,
//!   determinism check, and zero-leak reclamation verification.

extern crate alloc;

use alloc::vec::Vec;
use arm64_boot_contract::{
    validate_primary_entry, BootObjects, PhysicalRange, PrimaryEntryRegisters, Reservation,
    ReservationKind,
};
use arm64_feature_policy::decode_features;
use core::alloc::{GlobalAlloc, Layout};
use core::arch::{asm, global_asm};
use core::fmt::Write;
use core::panic::PanicInfo;
use core::ptr::{addr_of, read_unaligned};
use fb_console::{Color, FbConsole, FramebufferSpec, PixelFormat};
use fdt_memory_map::{parse_memory_description_with_policy, DynamicReservationPolicy};
use inference_core::{KvType, Model, NoHook, Session, SessionOptions};
use model_format::{Gguf, Limits};
use nokia_llm::heap::{recommended_heap_bytes, select_upper_bank_heap, BoundedHeap};
use nokia_llm::mmu::{enable_el1_mmu_and_caches, NOKIA_FB_BASE, NOKIA_FB_MAP_SIZE, SCTLR_MCI_MASK};
use nokia_llm::timer::{read_cntfrq_el0, read_cntvct_el0, ticks_to_us};
use platform_api::InlinePool;
use portable_runtime::{
    greedy_token, run_bounded_session_selected, verify_reclamation_cycle, FeatureGate, MemoryPlan,
    SelectedBackend,
};
use tokenizer::Tokenizer;

const FB_WIDTH: usize = 1080;
const FB_HEIGHT: usize = 2340;
const FB_TOP_MARGIN_PX: usize = 104; // clears Nokia 7.2 teardrop camera notch
const FB_STRIDE: usize = FB_WIDTH * 4; // verified tight 4320 bytes/row
const FB_BYTES: usize = FB_STRIDE * FB_HEIGHT;
const FB_TOP_MARGIN_BYTES: usize = FB_TOP_MARGIN_PX * FB_STRIDE;
const FB_SCALE: usize = 2; // 67 cols x 69 rows below notch margin
const MAX_FDT_BYTES: usize = 4 * 1024 * 1024;
const FDT_MAGIC: u32 = 0xd00d_feed;
const PROMPT_TEXT: &str = "Once upon a time";
const GENERATE_TOKENS: usize = 64; // prefill + 63 decode steps
const VERIFY_DECODE_STEPS: usize = 7; // 8 tokens for determinism & zero-leak check
const SYNTHETIC_GGUF: &[u8] = include_bytes!("../../../tests/fixtures/synthetic_qwen35.gguf");

#[global_allocator]
static HEAP: BoundedHeap = BoundedHeap::new();

unsafe extern "C" {
    static __image_start: u8;
    static __image_end: u8;
}

global_asm!(
    r#"
    .section .text.boot, "ax"
    .global _image_start
_image_start:
    b _entry
    .word 0
    .quad 0x80000               // text_offset (standard 512 KiB)
    .quad __image_size          // image_size (includes .bss)
    .quad 0x0a                  // LE, 4K pages, phys_placement anywhere in RAM
    .quad 0
    .quad 0
    .quad 0
    .word 0x644d5241            // ARM\x64 magic
    .word 0

    .global _entry
_entry:
    // Preserve ABL entry registers x0..x3 immediately.
    mov x19, x0
    mov x20, x1
    mov x21, x2
    mov x22, x3

    // Record actual runtime physical base of the image (linked at 0x0).
    adrp x23, _image_start
    add x23, x23, :lo12:_image_start

    // Zero .bss (page tables + 128 KiB stack + statics).
    adrp x0, __bss_start
    add x0, x0, :lo12:__bss_start
    adrp x1, __bss_end
    add x1, x1, :lo12:__bss_end
1:
    cmp x0, x1
    b.hs 2f
    str xzr, [x0], #8
    b 1b
2:

    // Set up 128 KiB internal stack inside .bss.
    adrp x0, __stack_top
    add x0, x0, :lo12:__stack_top
    mov sp, x0

    // Self-relocate R_AARCH64_RELATIVE (0x403) entries using runtime base x23.
    adrp x0, __rela_start
    add x0, x0, :lo12:__rela_start
    adrp x1, __rela_end
    add x1, x1, :lo12:__rela_end
    mov x24, xzr
    mov x5, #0x403
3:
    cmp x0, x1
    b.hs 5f
    ldp x2, x3, [x0]            // x2 = r_offset, x3 = r_info
    ldr x4, [x0, #16]           // x4 = r_addend
    add x0, x0, #24
    and x3, x3, #0xffffffff
    cmp x3, x5
    b.ne 3b
    add x6, x23, x2
    add x7, x23, x4
    str x7, [x6]
    add x24, x24, #1
    b 3b
5:
    dsb ish
    isb

    // Enable FP/SIMD at EL1 (verified CurrentEL=1 on Nokia 7.2 ABL).
    mrs x0, CurrentEL
    lsr x0, x0, #2
    and x0, x0, #3
    cmp x0, #1
    b.ne 6f
    mrs x1, cpacr_el1
    orr x1, x1, #(3 << 20)      // FPEN = 0b11
    msr cpacr_el1, x1
    isb
6:
    mov x0, x19
    mov x1, x20
    mov x2, x21
    mov x3, x22
    mov x4, x23
    mov x5, x24
    bl rust_main
7:
    wfe
    b 7b

    .section .bss.stack, "aw", %nobits
    .align 12
__stack_bottom:
    .skip 0x20000               // 128 KiB stack
__stack_top:
    "#
);

fn read_el_and_sctlr() -> (u64, u64) {
    let el_raw: u64;
    let sctlr: u64;
    // SAFETY: Reading `CurrentEL` and `SCTLR_EL1` is side-effect-free at EL1.
    unsafe {
        asm!("mrs {}, CurrentEL", out(reg) el_raw, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, sctlr_el1", out(reg) sctlr, options(nomem, nostack, preserves_flags));
    }
    ((el_raw >> 2) & 0x3, sctlr)
}

fn read_cpu_ids() -> (u64, u64, u64, u64) {
    let midr: u64;
    let pfr0: u64;
    let isar0: u64;
    let isar1: u64;
    // SAFETY: Reading architected EL1 CPU ID registers is side-effect-free.
    unsafe {
        asm!("mrs {}, midr_el1", out(reg) midr, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, id_aa64pfr0_el1", out(reg) pfr0, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, id_aa64isar0_el1", out(reg) isar0, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, id_aa64isar1_el1", out(reg) isar1, options(nomem, nostack, preserves_flags));
    }
    (midr, pfr0, isar0, isar1)
}

#[inline]
fn flush_fb_barrier() {
    // SAFETY: Data synchronization barrier so Normal-NC framebuffer writes are
    // globally visible to MDSS video-mode DMA immediately.
    unsafe {
        asm!("dsb sy", options(nostack, preserves_flags));
    }
}

fn fail(console: &mut FbConsole<'_>, reason: &str) -> ! {
    console.set_colors(Color::AMBER, Color::BLACK);
    writeln!(console, "\nFATAL: {reason}").ok();
    writeln!(console, "PARKED IN WFE - HOLD POWER TO REBOOT TO ANDROID").ok();
    flush_fb_barrier();
    park()
}

fn print_rate_x100(console: &mut FbConsole<'_>, label: &str, tokens: u64, us: u64) {
    if us == 0 {
        writeln!(console, "{label}: {tokens} tok in <1 us").ok();
        return;
    }
    // tok/s * 100 = tokens * 100_000_000 / us
    let rate_x100 = (u128::from(tokens) * 100_000_000u128) / u128::from(us);
    let whole = rate_x100 / 100;
    let frac = rate_x100 % 100;
    let ms_per_tok_x10 = (u128::from(us) * 10u128) / (u128::from(tokens.max(1)) * 1000u128);
    writeln!(
        console,
        "{label}: {whole}.{frac:02} tok/s ({}.{} ms/tok, {tokens} tok, {us} us)",
        ms_per_tok_x10 / 10,
        ms_per_tok_x10 % 10
    )
    .ok();
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main(
    x0: u64,
    x1: u64,
    x2: u64,
    x3: u64,
    image_base: u64,
    relocs_applied: u64,
) -> ! {
    // SAFETY: Verified physical Nokia 7.2 continuous-splash framebuffer at
    // `0x9d40_0000` (`1080×2340`, `Xrgb8888`, tight `stride = 4320`, 10,108,800 B
    // strictly inside 35 MiB `splash_region@9d400000`).
    let fb_slice = unsafe { core::slice::from_raw_parts_mut(NOKIA_FB_BASE as *mut u8, FB_BYTES) };
    // Clear the top camera-notch safe margin strip to black (`Xrgb8888` opaque black).
    for px in fb_slice[..FB_TOP_MARGIN_BYTES].chunks_exact_mut(4) {
        px.copy_from_slice(&[0, 0, 0, 0xFF]);
    }
    let spec = FramebufferSpec {
        width: FB_WIDTH,
        height: FB_HEIGHT - FB_TOP_MARGIN_PX,
        stride_bytes: FB_STRIDE,
        format: PixelFormat::Xrgb8888,
    };
    let mut console =
        match FbConsole::with_scale(&mut fb_slice[FB_TOP_MARGIN_BYTES..], spec, FB_SCALE) {
            Ok(c) => c,
            Err(_) => park(),
        };
    console.set_colors(Color::GREEN, Color::BLACK);
    console.clear();
    writeln!(
        &mut console,
        "NOKIA 7.2 BARE-METAL LLM RUNTIME (SDM660 / AARCH64)"
    )
    .ok();
    console.set_colors(Color::WHITE, Color::BLACK);
    let image_size = (addr_of!(__image_end) as u64).saturating_sub(addr_of!(__image_start) as u64);
    writeln!(
        &mut console,
        "IMG: base={image_base:#x} size={image_size:#x} relocs={relocs_applied}"
    )
    .ok();
    flush_fb_barrier();

    // 1. Verify CurrentEL=1 and M=0 C=0 I=0 before enabling MMU/caches.
    let (el, sctlr_entry) = read_el_and_sctlr();
    writeln!(
        &mut console,
        "ENTRY: EL={el} SCTLR={sctlr_entry:#x} x0={x0:#x}"
    )
    .ok();
    if el != 1 || (sctlr_entry & SCTLR_MCI_MASK) != 0 {
        fail(&mut console, "expected EL1 with M=0 C=0 I=0");
    }

    // 2. Validate x0..x3 handoff and parse live FDT with IgnoreReusableSharedDmaPool.
    let fdt_ptr = match validate_primary_entry(PrimaryEntryRegisters { x0, x1, x2, x3 }) {
        Ok(ptr) => ptr.address() as usize,
        Err(_) => fail(&mut console, "arm64-boot-contract rejected x0..x3"),
    };
    // SAFETY: Validated non-null 8-byte-aligned ABL FDT pointer (`0x8320_0000`).
    let fdt_magic = unsafe { u32::from_be(read_unaligned(fdt_ptr as *const u32)) };
    let fdt_size = unsafe { u32::from_be(read_unaligned((fdt_ptr + 4) as *const u32)) as usize };
    if fdt_magic != FDT_MAGIC || !(40..=MAX_FDT_BYTES).contains(&fdt_size) {
        fail(&mut console, "invalid live FDT header magic/size");
    }
    // SAFETY: Magic and bounded total size verified above.
    let fdt = unsafe { core::slice::from_raw_parts(fdt_ptr as *const u8, fdt_size) };
    let desc = match parse_memory_description_with_policy(
        fdt,
        DynamicReservationPolicy::IgnoreReusableSharedDmaPool,
    ) {
        Ok(d) => d,
        Err(_) => fail(&mut console, "fdt-memory-map rejected live FDT"),
    };
    if desc.reservations().iter().any(|r| r.range.is_none()) {
        fail(&mut console, "unknown non-reusable dynamic reservation");
    }
    writeln!(
        &mut console,
        "FDT: {} B, ram_banks={}, static_res={}, cma_pools={}",
        fdt_size,
        desc.ram().len(),
        desc.reservations().len(),
        desc.reusable_dynamic_pools().len()
    )
    .ok();
    flush_fb_barrier();

    // 3. Probe CPU ID registers and select NEON backend via arm64-feature-policy.
    let (midr, pfr0, isar0, isar1) = read_cpu_ids();
    let cpu_features = decode_features(pfr0, isar0, isar1);
    let gate = FeatureGate::from_per_core(&[cpu_features]);
    let selected_backend = gate.select_backend();
    writeln!(
        &mut console,
        "CPU: MIDR={midr:#010x} neon={} backend={}",
        u8::from(gate.common_features().neon),
        selected_backend.name()
    )
    .ok();
    flush_fb_barrier();

    // 4. Enable XPU-safe EL1 identity MMU + I/D-cache (Normal-NC for splash FB).
    let fb_map_range = PhysicalRange::new(NOKIA_FB_BASE, NOKIA_FB_MAP_SIZE);
    // SAFETY: Single-core EL1 bring-up with M=0 C=0 I=0 verified above; all
    // static carveouts outside active splash FB remain unmapped (`0`).
    let mmu =
        match unsafe { enable_el1_mmu_and_caches(desc.ram(), desc.reservations(), fb_map_range) } {
            Ok(report) => report,
            Err(_) => fail(&mut console, "EL1 MMU + cache enable failed"),
        };
    writeln!(
        &mut console,
        "MMU+CACHE ON: sctlr={:#x} wb_2m={} fb_nc_2m={} skip_res={}",
        mmu.sctlr_el1,
        mmu.stats.ram_wb_2m_blocks,
        mmu.stats.fb_nc_2m_blocks,
        mmu.stats.skipped_reserved_2m_blocks
    )
    .ok();
    flush_fb_barrier();

    // 5. Plan free RAM and initialize scaled 64/128 MiB BoundedHeap strictly in upper Bank 1.
    let objects = BootObjects {
        kernel_image: PhysicalRange::new(image_base, image_size),
        fdt_blob: PhysicalRange::new(fdt_ptr as u64, fdt_size as u64),
    };
    let initrd_opt = desc.initrd();
    let heap_bytes = recommended_heap_bytes(initrd_opt.map(|ir| ir.size));
    let mut extra_buf = [Reservation::unresolved(ReservationKind::Firmware); 1];
    let extra_slice: &[Reservation] = if let Some(ir) = initrd_opt {
        extra_buf[0] = Reservation::resolved(ReservationKind::Firmware, ir);
        &extra_buf[..1]
    } else {
        &[]
    };
    let plan = match MemoryPlan::<64>::from_fdt_with_policy(
        fdt,
        objects,
        extra_slice,
        DynamicReservationPolicy::IgnoreReusableSharedDmaPool,
    ) {
        Ok(p) => p,
        Err(_) => fail(&mut console, "MemoryPlan rejected live FDT"),
    };
    let Some(heap_range) = select_upper_bank_heap(plan.regions(), heap_bytes) else {
        fail(&mut console, "no heap extent available in upper Bank 1");
    };
    // SAFETY: `heap_range` is 2 MiB-aligned inside upper Bank 1 (`>= 0x1_0000_0000`),
    // excluded from all reservations/boot objects, and mapped Normal WB-WA.
    if !unsafe { HEAP.initialize(heap_range.base, heap_range.size) } {
        fail(&mut console, "BoundedHeap initialization failed");
    }
    let oversize = Layout::from_size_align((heap_range.size as usize) + 64, 16).unwrap();
    // SAFETY: Exhaustion check expects null without mutating live allocations.
    if !unsafe { HEAP.alloc(oversize) }.is_null() {
        fail(&mut console, "BoundedHeap failed exhaustion check");
    }
    writeln!(
        &mut console,
        "HEAP: base={:#x} size={} MiB (Bank 1, bounds=PASS)",
        heap_range.base,
        heap_range.size / (1024 * 1024)
    )
    .ok();
    flush_fb_barrier();

    let cntfrq_hz = read_cntfrq_el0();
    if cntfrq_hz == 0 {
        fail(&mut console, "CNTFRQ_EL0 reported 0 Hz");
    }

    // 6. Select zero-copy GGUF bytes from ABL `/chosen/linux,initrd` (or synthetic fallback).
    let (model_bytes, is_real_model): (&[u8], bool) = match initrd_opt {
        Some(ir) => {
            let Ok(ir_end) = ir.end() else {
                fail(&mut console, "initrd range overflow");
            };
            writeln!(
                &mut console,
                "INITRD: {:#x}..{:#x} ({} B)",
                ir.base, ir_end, ir.size
            )
            .ok();
            flush_fb_barrier();
            let inside_ram = desc
                .ram()
                .iter()
                .any(|b| b.end().is_ok_and(|be| ir.base >= b.base && ir_end <= be));
            let overlaps_res = desc.reservations().iter().any(|r| {
                r.range
                    .is_some_and(|rr| rr.end().is_ok_and(|re| ir.base < re && rr.base < ir_end))
            });
            if !inside_ram || overlaps_res {
                fail(&mut console, "initrd overlaps reserved or unmapped RAM");
            }
            let Ok(len) = usize::try_from(ir.size) else {
                fail(&mut console, "initrd size overflows usize");
            };
            // SAFETY: Verified inside non-reserved mapped RAM and excluded from HEAP.
            (
                unsafe { core::slice::from_raw_parts(ir.base as *const u8, len) },
                true,
            )
        }
        None => {
            writeln!(
                &mut console,
                "INITRD: none -> fallback synthetic_qwen35.gguf ({} B)",
                SYNTHETIC_GGUF.len()
            )
            .ok();
            (SYNTHETIC_GGUF, false)
        }
    };
    flush_fb_barrier();

    // 7. Parse GGUF, load tokenizer and model weights.
    let load_t0 = read_cntvct_el0();
    let gguf = match Gguf::parse(model_bytes, &Limits::default()) {
        Ok(g) => g,
        Err(_) => fail(&mut console, "GGUF parse failed"),
    };
    let tokenizer = match Tokenizer::from_gguf(&gguf) {
        Ok(t) => t,
        Err(_) => fail(&mut console, "Tokenizer::from_gguf failed"),
    };
    let model = match Model::load(&gguf) {
        Ok(m) => m,
        Err(_) => fail(&mut console, "Model::load failed"),
    };
    let load_us = ticks_to_us(read_cntvct_el0().saturating_sub(load_t0), cntfrq_hz).unwrap_or(0);
    writeln!(
        &mut console,
        "MODEL: vocab={} layers={} dim={} load={} us",
        model.config.vocab_size, model.config.n_layers, model.config.dim, load_us
    )
    .ok();
    flush_fb_barrier();

    let mut prompt_tokens = Vec::new();
    if is_real_model {
        if tokenizer
            .encode(PROMPT_TEXT, tokenizer.add_bos, 64, &mut prompt_tokens)
            .is_err()
            || prompt_tokens.is_empty()
        {
            fail(&mut console, "prompt tokenization failed");
        }
    } else {
        let Some(t1) = tokenizer.token_id("t1") else {
            fail(&mut console, "synthetic token t1 missing");
        };
        let Some(t2) = tokenizer.token_id("t2") else {
            fail(&mut console, "synthetic token t2 missing");
        };
        prompt_tokens.push(t1);
        prompt_tokens.push(t2);
    }

    let pool = InlinePool;
    let session_opts = SessionOptions {
        context_len: 128,
        max_bytes: heap_bytes / 2,
        kv_type: KvType::F32,
    };
    let baseline = HEAP.telemetry();
    if !baseline.conserved() {
        fail(&mut console, "baseline heap conservation failed");
    }

    // 8. Session 1: Stream 64 generated tokens live onto the Nokia 7.2 display!
    writeln!(
        &mut console,
        "\n--- LIVE GENERATION ({}) ---",
        selected_backend.name()
    )
    .ok();
    console.set_colors(Color::GREEN, Color::BLACK);
    if is_real_model {
        write!(&mut console, "{PROMPT_TEXT}").ok();
    } else {
        write!(&mut console, "[synthetic] ").ok();
    }
    flush_fb_barrier();

    let gen_count = if is_real_model { GENERATE_TOKENS } else { 8 };
    let decode_steps = gen_count - 1;
    let mut first_run_tokens = [0u32; GENERATE_TOKENS];
    let mut first_run_len = 0usize;

    HEAP.reset_peak_to_live();
    let (prefill_ticks, decode_ticks_total, s1_peak_live, s1_peak_block) = {
        let mut session = match Session::new(&model, session_opts) {
            Ok(s) => s,
            Err(_) => fail(&mut console, "Session::new failed"),
        };
        let mut hook = NoHook;
        let t0 = read_cntvct_el0();
        let prefill_res = match &selected_backend {
            SelectedBackend::Aarch64Neon(b) => session.prefill(&prompt_tokens, b, &pool, &mut hook),
            SelectedBackend::Scalar(b) => session.prefill(&prompt_tokens, b, &pool, &mut hook),
        };
        let t1 = read_cntvct_el0();
        if prefill_res.is_err() {
            fail(&mut console, "session.prefill failed");
        }
        let prefill_ticks = t1.saturating_sub(t0);
        let mut decode_ticks_total = 0u64;

        let Some(mut next_tok) = greedy_token(session.logits()) else {
            fail(&mut console, "non-finite prefill logits");
        };
        first_run_tokens[first_run_len] = next_tok;
        first_run_len += 1;

        let mut decoded = Vec::new();
        let mut printed_bytes = 0usize;
        tokenizer.decode(&first_run_tokens[..first_run_len], &mut decoded);
        if decoded.len() > printed_bytes {
            if let Ok(s) = core::str::from_utf8(&decoded[printed_bytes..]) {
                write!(&mut console, "{s}").ok();
                flush_fb_barrier();
            }
            printed_bytes = decoded.len();
        }

        for _ in 0..decode_steps {
            let dt0 = read_cntvct_el0();
            let dec_res = match &selected_backend {
                SelectedBackend::Aarch64Neon(b) => session.decode(next_tok, b, &pool, &mut hook),
                SelectedBackend::Scalar(b) => session.decode(next_tok, b, &pool, &mut hook),
            };
            let dt1 = read_cntvct_el0();
            if dec_res.is_err() {
                fail(&mut console, "session.decode failed");
            }
            decode_ticks_total = decode_ticks_total.saturating_add(dt1.saturating_sub(dt0));

            let Some(tok) = greedy_token(session.logits()) else {
                fail(&mut console, "non-finite decode logits");
            };
            next_tok = tok;
            first_run_tokens[first_run_len] = next_tok;
            first_run_len += 1;

            decoded.clear();
            tokenizer.decode(&first_run_tokens[..first_run_len], &mut decoded);
            if decoded.len() > printed_bytes {
                if let Ok(s) = core::str::from_utf8(&decoded[printed_bytes..]) {
                    write!(&mut console, "{s}").ok();
                    flush_fb_barrier();
                }
                printed_bytes = decoded.len();
            }
        }

        let peak = HEAP.telemetry();
        (
            prefill_ticks,
            decode_ticks_total,
            peak.peak_live_bytes,
            peak.peak_block_bytes,
        )
    };

    // 9. Determinism & 2-session zero-leak reclamation check (zero extra heap from stack token array).
    let verify_steps = VERIFY_DECODE_STEPS.min(decode_steps);
    let verify_count = verify_steps + 1;
    let prompt_len = prompt_tokens.len() as u64;
    let reclaim_base = HEAP.telemetry();

    HEAP.reset_peak_to_live();
    let (r1_pl, r1_pb, det_ok) = {
        let mut clock = read_cntvct_el0;
        let run1 = match run_bounded_session_selected(
            &model,
            &tokenizer,
            session_opts,
            &prompt_tokens,
            verify_steps,
            &selected_backend,
            &pool,
            &mut clock,
        ) {
            Ok(r) => r,
            Err(_) => fail(&mut console, "Reclaim session 1 failed"),
        };
        let matches =
            run1.generated_tokens.as_slice() == &first_run_tokens[..run1.generated_tokens.len()];
        let p = HEAP.telemetry();
        (p.peak_live_bytes, p.peak_block_bytes, matches)
    };
    let r_after1 = HEAP.telemetry();
    HEAP.reset_peak_to_live();
    let (r2_pl, r2_pb) = {
        let mut clock = read_cntvct_el0;
        if run_bounded_session_selected(
            &model,
            &tokenizer,
            session_opts,
            &prompt_tokens,
            verify_steps,
            &selected_backend,
            &pool,
            &mut clock,
        )
        .is_err()
        {
            fail(&mut console, "Reclaim session 2 failed");
        }
        let p = HEAP.telemetry();
        (p.peak_live_bytes, p.peak_block_bytes)
    };
    let r_after2 = HEAP.telemetry();
    let reclaim_res = verify_reclamation_cycle(
        baseline,
        reclaim_base,
        r_after1,
        r1_pl,
        r1_pb,
        r_after2,
        r2_pl,
        r2_pb,
    );

    // 10. Print telemetry summary.
    console.set_colors(Color::WHITE, Color::BLACK);
    writeln!(&mut console, "\n\n--- TELEMETRY (PHYSICAL SDM660) ---").ok();
    let prefill_us = ticks_to_us(prefill_ticks, cntfrq_hz).unwrap_or(0);
    let decode_us = ticks_to_us(decode_ticks_total, cntfrq_hz).unwrap_or(0);
    writeln!(&mut console, "CNTFRQ : {cntfrq_hz} Hz").ok();
    print_rate_x100(&mut console, "PREFILL", prompt_len, prefill_us);
    print_rate_x100(&mut console, "DECODE ", decode_steps as u64, decode_us);
    writeln!(
        &mut console,
        "HEAP   : peak_live={s1_peak_live} B peak_blk={s1_peak_block} B"
    )
    .ok();
    writeln!(
        &mut console,
        "RECLAIM: base={} after1={} after2={} free_blks={} ok={}",
        reclaim_base.live_bytes,
        r_after1.live_bytes,
        r_after2.live_bytes,
        r_after2.free_blocks,
        reclaim_res.is_ok()
    )
    .ok();
    writeln!(
        &mut console,
        "DETERMINISM ({verify_count}/{verify_count}): {}",
        if det_ok { "PASS" } else { "FAIL" }
    )
    .ok();

    if det_ok && reclaim_res.is_ok() {
        console.set_colors(Color::GREEN, Color::BLACK);
        writeln!(&mut console, "\nNOKIA 7.2 BARE-METAL LLM PASS").ok();
    } else {
        console.set_colors(Color::AMBER, Color::BLACK);
        writeln!(&mut console, "\nNOKIA 7.2 BARE-METAL LLM WARN").ok();
    }
    console.set_colors(Color::WHITE, Color::BLACK);
    writeln!(
        &mut console,
        "PARKED IN WFE - HOLD POWER TO REBOOT TO ANDROID"
    )
    .ok();
    flush_fb_barrier();
    park()
}

fn park() -> ! {
    loop {
        // SAFETY: Side-effect-free wait-for-event idle loop.
        unsafe {
            asm!("wfe", options(nomem, nostack, preserves_flags));
        }
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    park()
}
