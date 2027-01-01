#![no_std]
#![no_main]

//! Bare-metal AArch64 SMP LLM inference runtime for physical Nokia 7.2
//! (`DDV_sprout`, Qualcomm SDM660).
//!
//! Supported explicit build modes:
//! - `--features baremetal`: zero-copy GGUF from ABL `/chosen/linux,initrd`
//!   (up to ~34 MiB slot at `0x8340_0000..0x8560_0000`, e.g. `stories15M-q4_0`).
//! - `--features emmc-gpt-probe` (Stage A): strictly read-only PIO eMMC GPT
//!   probe on verified `/soc/sdhci@c0c4000` (`sdhc1`), verifying `EFI PART` and
//!   printing `system_a` LBA bounds before parking in `wfe`.
//! - `--features emmc-model-loader` (Stage B): reads a CRC32-verified `BMLLMGGF`
//!   GGUF image (e.g. `SmolLM2-135M-Instruct-Q4_0.gguf`, 91.89 MiB) from
//!   `system_a` into upper Bank 1 (`>= 0x1_1000_0000`), scales Bank 1 heap to
//!   128 MiB, and runs the 4-way 8-core SMP benchmark (`1x Silver`, `1x Gold`,
//!   `4x Gold L2`, `ALL 8 cores`).

extern crate alloc;

#[cfg(any(
    all(feature = "emmc-gpt-probe", feature = "emmc-model-loader"),
    all(feature = "emmc-gpt-probe", feature = "touch-probe"),
    all(feature = "emmc-model-loader", feature = "touch-probe"),
))]
compile_error!("enable at most one of `emmc-gpt-probe`, `emmc-model-loader`, or `touch-probe`");

#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use alloc::vec::Vec;
use arm64_boot_contract::{validate_primary_entry, PhysicalRange, PrimaryEntryRegisters};
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use arm64_boot_contract::{BootObjects, Reservation, ReservationKind};
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use arm64_feature_policy::CpuFeatures;
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use core::alloc::{GlobalAlloc, Layout};
use core::arch::{asm, global_asm};
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use core::cell::UnsafeCell;
use core::fmt::Write;
use core::panic::PanicInfo;
use core::ptr::{addr_of, read_unaligned};
use fb_console::{Color, FbConsole, FramebufferSpec, PixelFormat};
use fdt_memory_map::{parse_memory_description_with_policy, DynamicReservationPolicy};
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use inference_core::{KvType, Model, NoHook, Session, SessionOptions};
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use model_format::{Gguf, Limits};
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use nokia_llm::fdt_smp::parse_smp_topology;
#[cfg(feature = "touch-probe")]
use nokia_llm::ft8719::{
    is_known_ft8719_id, status_is_idle, TouchPoint, FTS_REG_CHIP_ID, FTS_REG_CHIP_ID2,
    FTS_REG_FW_VER,
};
#[cfg(any(feature = "emmc-gpt-probe", feature = "emmc-model-loader"))]
use nokia_llm::gpt::{find_partition_by_name, parse_gpt_header, SECTOR_BYTES};
#[cfg(not(any(
    feature = "emmc-gpt-probe",
    feature = "emmc-model-loader",
    feature = "touch-probe"
)))]
use nokia_llm::heap::recommended_heap_bytes;
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use nokia_llm::heap::select_upper_bank_heap;
use nokia_llm::heap::BoundedHeap;
#[cfg(feature = "emmc-model-loader")]
use nokia_llm::heap::LARGE_MODEL_HEAP_BYTES;
#[cfg(feature = "touch-probe")]
use nokia_llm::keyboard::{
    hit_test, key_rect, row_len, top_send_rect, KeyAction, KeyId, KeyRect, PromptBuffer,
    INPUT_BAR_H, INPUT_BAR_Y, INPUT_BOX_W, INPUT_BOX_X, KB_TOP_Y,
};
#[cfg(not(any(
    feature = "emmc-gpt-probe",
    feature = "emmc-model-loader",
    feature = "touch-probe"
)))]
use nokia_llm::mmu::enable_el1_mmu_and_caches;
#[cfg(any(
    feature = "emmc-gpt-probe",
    feature = "emmc-model-loader",
    feature = "touch-probe"
))]
use nokia_llm::mmu::enable_el1_mmu_and_caches_with_mmio_pages;
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use nokia_llm::mmu::TWO_MIB;
use nokia_llm::mmu::{NOKIA_FB_BASE, NOKIA_FB_MAP_SIZE, SCTLR_MCI_MASK};
#[cfg(feature = "touch-probe")]
use nokia_llm::mmu::{
    NOKIA_GCC_APCS_VOTE_PAGE, NOKIA_GCC_BLSP1_AHB_HALT_PAGE, NOKIA_GCC_QUP4_SPI_PAGE,
    NOKIA_SPI4_QUP_BASE, NOKIA_TLMM_GPIO12_PAGE, NOKIA_TLMM_GPIO13_PAGE, NOKIA_TLMM_GPIO14_PAGE,
    NOKIA_TLMM_GPIO15_PAGE, NOKIA_TLMM_GPIO66_PAGE, NOKIA_TLMM_GPIO67_PAGE,
};
#[cfg(any(feature = "emmc-gpt-probe", feature = "emmc-model-loader"))]
use nokia_llm::mmu::{NOKIA_SDHCI1_BASE, NOKIA_SDHCI1_CMDQ_BASE};
#[cfg(any(feature = "emmc-gpt-probe", feature = "emmc-model-loader"))]
use nokia_llm::model_store::parse_model_store_header;
#[cfg(feature = "emmc-model-loader")]
use nokia_llm::model_store::verify_model_payload;
#[cfg(feature = "touch-probe")]
use nokia_llm::qup_spi::QupSpi4Touch;
#[cfg(any(feature = "emmc-gpt-probe", feature = "emmc-model-loader"))]
use nokia_llm::sdhci::ReadOnlySdhci;
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use nokia_llm::smp::baremetal::{bring_up_secondaries, SMP_POOL};
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use nokia_llm::smp::MAX_WORKERS;
use nokia_llm::timer::read_cntfrq_el0;
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use nokia_llm::timer::{read_cntvct_el0, ticks_to_us};
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use platform_api::{InlinePool, WorkerPool};
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
use portable_runtime::{
    greedy_token, verify_reclamation_cycle, FeatureGate, HeapTelemetry, MemoryPlan, SelectedBackend,
};
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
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
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
const PROMPT_TEXT: &str = "Once upon a time";
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
const GENERATE_TOKENS_MAX: usize = 64;
#[cfg(feature = "emmc-model-loader")]
const GENERATE_TOKENS_ACTIVE: usize = 32; // fast 4-way benchmark on 135M+ models
#[cfg(not(any(
    feature = "emmc-gpt-probe",
    feature = "emmc-model-loader",
    feature = "touch-probe"
)))]
const GENERATE_TOKENS_ACTIVE: usize = 64;
#[cfg(feature = "emmc-model-loader")]
const EMMC_MODEL_BANK1_BASE: u64 = 0x1_1000_0000;
#[cfg(not(any(
    feature = "emmc-gpt-probe",
    feature = "emmc-model-loader",
    feature = "touch-probe"
)))]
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

    // Zero .bss (page tables + primary stack + statics).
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

    // Set up 128 KiB primary stack inside .bss.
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
    .skip 0x20000               // 128 KiB primary stack
__stack_top:
    "#
);

#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
struct BenchRun {
    tokens: [u32; GENERATE_TOKENS_MAX],
    token_count: usize,
    prefill_us: u64,
    decode_us: u64,
    peak_live: usize,
    peak_block: usize,
    after: HeapTelemetry,
}

/// Single-writer handoff slot used to return a `BenchRun` from a Gold core
/// running inside `SMP_POOL.exec_on_slot` back to Primary after Acquire join.
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
struct SyncResultSlot(UnsafeCell<Option<Result<BenchRun, &'static str>>>);

// SAFETY: Written exclusively by the single Gold driver core during
// `exec_on_slot`, and read exclusively by Primary after `exec_on_slot`'s
// Release/Acquire barrier completes.
#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
unsafe impl Sync for SyncResultSlot {}

#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
impl SyncResultSlot {
    const fn empty() -> Self {
        Self(UnsafeCell::new(None))
    }

    fn store(&self, val: Result<BenchRun, &'static str>) {
        // SAFETY: Exclusive write from the single active Gold driver core.
        unsafe {
            *self.0.get() = Some(val);
        }
    }

    fn take(self) -> Option<Result<BenchRun, &'static str>> {
        self.0.into_inner()
    }
}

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

#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
fn tok_per_sec_x100(tokens: u64, us: u64) -> u64 {
    if us == 0 {
        return 0;
    }
    ((u128::from(tokens) * 100_000_000u128) / u128::from(us)) as u64
}

#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
#[allow(clippy::too_many_arguments)]
fn print_bench_line(
    console: &mut FbConsole<'_>,
    label: &str,
    workers: usize,
    prompt_len: u64,
    decode_steps: u64,
    run: &BenchRun,
    base_decode_x100: u64,
    parity_ok: bool,
) {
    let pf_x100 = tok_per_sec_x100(prompt_len, run.prefill_us);
    let dc_x100 = tok_per_sec_x100(decode_steps, run.decode_us);
    let speedup_x100 = if base_decode_x100 > 0 {
        (u128::from(dc_x100) * 100u128 / u128::from(base_decode_x100)) as u64
    } else {
        100
    };
    writeln!(
        console,
        "{label} ({workers}c): pf={}.{:02} dec={}.{:02} tok/s ({}.{:02}x) match={}",
        pf_x100 / 100,
        pf_x100 % 100,
        dc_x100 / 100,
        dc_x100 % 100,
        speedup_x100 / 100,
        speedup_x100 % 100,
        if parity_ok { "OK" } else { "DIFF" }
    )
    .ok();
    flush_fb_barrier();
}

#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
#[allow(clippy::too_many_arguments)]
fn run_timed_generation<P: WorkerPool>(
    model: &Model<'_>,
    session_opts: SessionOptions,
    prompt_tokens: &[u32],
    gen_count: usize,
    selected_backend: &SelectedBackend,
    pool: &P,
    cntfrq_hz: u64,
) -> Result<BenchRun, &'static str> {
    let decode_steps = gen_count - 1;
    let mut tokens = [0u32; GENERATE_TOKENS_MAX];
    let mut token_count = 0usize;

    HEAP.reset_peak_to_live();
    let (prefill_ticks, decode_ticks, peak_live, peak_block) = {
        let mut session = Session::new(model, session_opts).map_err(|_| "Session::new failed")?;
        let mut hook = NoHook;
        let t0 = read_cntvct_el0();
        let prefill_res = match selected_backend {
            SelectedBackend::Aarch64Neon(b) => session.prefill(prompt_tokens, b, pool, &mut hook),
            SelectedBackend::Scalar(b) => session.prefill(prompt_tokens, b, pool, &mut hook),
        };
        let t1 = read_cntvct_el0();
        if prefill_res.is_err() {
            return Err("session.prefill failed");
        }
        let prefill_ticks = t1.saturating_sub(t0);

        let Some(mut next_tok) = greedy_token(session.logits()) else {
            return Err("non-finite prefill logits");
        };
        tokens[token_count] = next_tok;
        token_count += 1;

        let dt0 = read_cntvct_el0();
        for _ in 0..decode_steps {
            let dec_res = match selected_backend {
                SelectedBackend::Aarch64Neon(b) => session.decode(next_tok, b, pool, &mut hook),
                SelectedBackend::Scalar(b) => session.decode(next_tok, b, pool, &mut hook),
            };
            if dec_res.is_err() {
                return Err("session.decode failed");
            }
            let Some(tok) = greedy_token(session.logits()) else {
                return Err("non-finite decode logits");
            };
            next_tok = tok;
            tokens[token_count] = next_tok;
            token_count += 1;
        }
        let dt1 = read_cntvct_el0();

        let peak = HEAP.telemetry();
        (
            prefill_ticks,
            dt1.saturating_sub(dt0),
            peak.peak_live_bytes,
            peak.peak_block_bytes,
        )
    };
    let after = HEAP.telemetry();
    Ok(BenchRun {
        tokens,
        token_count,
        prefill_us: ticks_to_us(prefill_ticks, cntfrq_hz).unwrap_or(0),
        decode_us: ticks_to_us(decode_ticks, cntfrq_hz).unwrap_or(0),
        peak_live,
        peak_block,
        after,
    })
}

#[cfg(feature = "emmc-gpt-probe")]
fn run_emmc_gpt_probe(console: &mut FbConsole<'_>, cntfrq_hz: u64) -> ! {
    writeln!(console, "\n--- STAGE A: READ-ONLY EMMC GPT PROBE ---").ok();
    // SAFETY: `NOKIA_SDHCI1_BASE` (`0x0c0c_4000`) and `NOKIA_SDHCI1_CMDQ_BASE`
    // (`0x0c0c_5000`) were mapped as 4 KiB Device-nGnRnE pages.
    let raw_snap = unsafe { ReadOnlySdhci::peek_snapshot(NOKIA_SDHCI1_BASE) };
    let cqe_snap = unsafe { ReadOnlySdhci::peek_cqe_snapshot(NOKIA_SDHCI1_CMDQ_BASE) };
    writeln!(
        console,
        "SDHCI @ {:#x}: ver={:#06x} cap0={:#010x}",
        NOKIA_SDHCI1_BASE, raw_snap.host_version, raw_snap.capabilities_0
    )
    .ok();
    writeln!(
        console,
        " pre: pstate={:#010x} hostctl={:#04x} pwr={:#04x} clk={:#06x}",
        raw_snap.present_state,
        raw_snap.host_ctrl1(),
        raw_snap.power_ctrl(),
        raw_snap.clock_ctrl()
    )
    .ok();
    writeln!(
        console,
        " pre: ist_en={:#06x} est_en={:#06x} sig_en={:#010x} hctl2={:#06x}",
        raw_snap.int_stat_en, raw_snap.err_stat_en, raw_snap.sig_en, raw_snap.hostctl2
    )
    .ok();
    writeln!(
        console,
        " pre: xfer={:#06x} blksz={:#06x} blkcnt={:#06x} adma={:#x}:{:#010x} aerr={:#x}",
        raw_snap.transfer_mode,
        raw_snap.block_size,
        raw_snap.block_count,
        raw_snap.adma_addr_hi,
        raw_snap.adma_addr_lo,
        raw_snap.adma_err
    )
    .ok();
    writeln!(
        console,
        "CQE @ {:#x}: ver={:#x} cfg={:#x}(en={}) ctl={:#x} is={:#x}",
        NOKIA_SDHCI1_CMDQ_BASE,
        cqe_snap.ver,
        cqe_snap.cfg,
        u8::from(cqe_snap.enabled()),
        cqe_snap.ctl,
        cqe_snap.is
    )
    .ok();
    flush_fb_barrier();

    // SAFETY: Verified 4 KiB Device-nGnRnE mapping at `0x0c0c_4000`.
    let sdhci = match unsafe { ReadOnlySdhci::attach(NOKIA_SDHCI1_BASE, cntfrq_hz) } {
        Ok(s) => s,
        Err(e) => {
            writeln!(console, "SDHCI attach err: {e:x?}").ok();
            fail(console, "SDHCI not powered/clocked by ABL");
        }
    };
    let post = sdhci.initial_snapshot();
    writeln!(
        console,
        " post: hostctl={:#04x} ist_en={:#06x} est_en={:#06x} sig_en={:#x} ist={:#x}",
        post.host_ctrl1(),
        post.int_stat_en,
        post.err_stat_en,
        post.sig_en,
        post.int_status
    )
    .ok();
    flush_fb_barrier();

    let mut lba0 = [0u8; SECTOR_BYTES];
    if let Err(e) = sdhci.read_sector(0, &mut lba0) {
        writeln!(console, "CMD17 LBA 0 err: {e:x?}").ok();
        fail(console, "failed reading protective MBR (LBA 0)");
    }
    let mbr_sig = u16::from_le_bytes([lba0[510], lba0[511]]);
    writeln!(
        console,
        "LBA 0 (MBR): sig={:#06x} b0..8={:02x?}",
        mbr_sig,
        &lba0[0..8]
    )
    .ok();
    writeln!(console, " b440..448={:02x?}", &lba0[440..448]).ok();
    flush_fb_barrier();

    let mut lba1 = [0u8; SECTOR_BYTES];
    if let Err(e) = sdhci.read_sector(1, &mut lba1) {
        writeln!(console, "CMD17 LBA 1 err: {e:x?}").ok();
        fail(console, "failed reading GPT header (LBA 1)");
    }
    let hdr = match parse_gpt_header(&lba1) {
        Ok(h) => h,
        Err(e) => {
            writeln!(console, "GPT hdr err: {e:?} sig={:02x?}", &lba1[0..8]).ok();
            fail(console, "GPT header validation failed");
        }
    };
    writeln!(
        console,
        "GPT: EFI PART rev={:#x} entries={} entry_lba={} crc=OK",
        hdr.revision, hdr.num_partition_entries, hdr.partition_entry_lba
    )
    .ok();
    writeln!(
        console,
        " usable_lba={}..{} (backup={})",
        hdr.first_usable_lba, hdr.last_usable_lba, hdr.backup_lba
    )
    .ok();
    flush_fb_barrier();

    let total_entry_bytes =
        (hdr.num_partition_entries as usize) * (hdr.size_of_partition_entry as usize);
    let entry_sectors = total_entry_bytes.div_ceil(SECTOR_BYTES);
    let mut entries_buf = [0u8; 32 * SECTOR_BYTES];
    if entry_sectors > 32 {
        fail(console, "GPT entry array exceeds 32 sectors");
    }
    for s in 0..entry_sectors {
        let mut sec = [0u8; SECTOR_BYTES];
        if let Err(e) = sdhci.read_sector(hdr.partition_entry_lba + (s as u64), &mut sec) {
            writeln!(console, "CMD17 GPT entry sector {s} err: {e:?}").ok();
            fail(console, "failed reading GPT partition entries");
        }
        entries_buf[s * SECTOR_BYTES..(s + 1) * SECTOR_BYTES].copy_from_slice(&sec);
    }

    let sys_a = match find_partition_by_name(&hdr, &entries_buf, "system_a") {
        Ok(p) => p,
        Err(e) => {
            writeln!(console, "system_a lookup err: {e:?}").ok();
            fail(console, "system_a partition not found in GPT");
        }
    };
    writeln!(
        console,
        "system_a: idx={} lba={}..{} ({} MiB)",
        sys_a.index,
        sys_a.first_lba,
        sys_a.last_lba,
        sys_a.size_bytes() / (1024 * 1024)
    )
    .ok();

    if let Ok(boot_b) = find_partition_by_name(&hdr, &entries_buf, "boot_b") {
        writeln!(
            console,
            "boot_b  : idx={} lba={}..{} ({} MiB)",
            boot_b.index,
            boot_b.first_lba,
            boot_b.last_lba,
            boot_b.size_bytes() / (1024 * 1024)
        )
        .ok();
    }

    // Read-only peek at LBA `system_a.first_lba` to report whether BMLLMGGF is present.
    let mut first_sec = [0u8; SECTOR_BYTES];
    if let Err(e) = sdhci.read_sector(sys_a.first_lba, &mut first_sec) {
        writeln!(console, "CMD17 system_a[0] err: {e:?}").ok();
        fail(console, "failed reading first sector of system_a");
    }
    match parse_model_store_header(&first_sec, sys_a.sector_count()) {
        Ok(mh) => {
            writeln!(
                console,
                "system_a[0]: BMLLMGGF v{} {:?} ({} B)",
                mh.version,
                mh.name_str(),
                mh.payload_bytes
            )
            .ok();
        }
        Err(_) => {
            writeln!(
                console,
                "system_a[0]: no BMLLMGGF yet (magic={:02x?})",
                &first_sec[0..8]
            )
            .ok();
        }
    }

    console.set_colors(Color::GREEN, Color::BLACK);
    writeln!(console, "\nEMMC GPT PROBE PASS (READ-ONLY)").ok();
    console.set_colors(Color::WHITE, Color::BLACK);
    writeln!(console, "PARKED IN WFE - HOLD POWER TO REBOOT").ok();
    flush_fb_barrier();
    park()
}

#[cfg(feature = "emmc-model-loader")]
fn load_model_from_emmc_bank1<'a>(
    console: &mut FbConsole<'_>,
    cntfrq_hz: u64,
    free_regions: &[PhysicalRange],
    bank1_reserved_end: u64,
) -> &'a [u8] {
    writeln!(console, "\n--- EMMC READ-ONLY MODEL LOADER (system_a) ---").ok();
    // SAFETY: `NOKIA_SDHCI1_BASE` (`0x0c0c_4000`) was mapped as 4 KiB Device-nGnRnE.
    let sdhci = match unsafe { ReadOnlySdhci::attach(NOKIA_SDHCI1_BASE, cntfrq_hz) } {
        Ok(s) => s,
        Err(e) => {
            writeln!(console, "SDHCI attach err: {e:?}").ok();
            fail(console, "SDHCI not ready from ABL");
        }
    };
    let snap = sdhci.initial_snapshot();
    writeln!(
        console,
        "SDHCI @ {:#x}: ver={:#06x} pwr={:#04x} clk={:#06x}",
        NOKIA_SDHCI1_BASE,
        snap.host_version,
        snap.power_ctrl(),
        snap.clock_ctrl()
    )
    .ok();

    let mut lba1 = [0u8; SECTOR_BYTES];
    if let Err(e) = sdhci.read_sector(1, &mut lba1) {
        writeln!(console, "CMD17 LBA 1 err: {e:?}").ok();
        fail(console, "failed reading GPT header");
    }
    let hdr = match parse_gpt_header(&lba1) {
        Ok(h) => h,
        Err(e) => {
            writeln!(console, "GPT hdr err: {e:?}").ok();
            fail(console, "invalid GPT header");
        }
    };
    let entry_sectors = ((hdr.num_partition_entries as usize)
        * (hdr.size_of_partition_entry as usize))
        .div_ceil(SECTOR_BYTES);
    if entry_sectors > 32 {
        fail(console, "GPT entry array exceeds 32 sectors");
    }
    let mut entries_buf = [0u8; 32 * SECTOR_BYTES];
    for s in 0..entry_sectors {
        let mut sec = [0u8; SECTOR_BYTES];
        if let Err(e) = sdhci.read_sector(hdr.partition_entry_lba + (s as u64), &mut sec) {
            writeln!(console, "CMD17 GPT entry {s} err: {e:?}").ok();
            fail(console, "failed reading GPT entries");
        }
        entries_buf[s * SECTOR_BYTES..(s + 1) * SECTOR_BYTES].copy_from_slice(&sec);
    }
    let sys_a = match find_partition_by_name(&hdr, &entries_buf, "system_a") {
        Ok(p) => p,
        Err(e) => {
            writeln!(console, "system_a err: {e:?}").ok();
            fail(console, "system_a not found in GPT");
        }
    };

    let mut mh_sec = [0u8; SECTOR_BYTES];
    if let Err(e) = sdhci.read_sector(sys_a.first_lba, &mut mh_sec) {
        writeln!(console, "CMD17 system_a[0] err: {e:?}").ok();
        fail(console, "failed reading BMLLMGGF header");
    }
    let mh = match parse_model_store_header(&mh_sec, sys_a.sector_count()) {
        Ok(m) => m,
        Err(e) => {
            writeln!(console, "BMLLMGGF err: {e:?}").ok();
            fail(console, "system_a lacks valid BMLLMGGF header");
        }
    };
    writeln!(
        console,
        "STORE: {:?} ({} B, crc32={:#010x})",
        mh.name_str(),
        mh.payload_bytes,
        mh.payload_crc32
    )
    .ok();

    let total_sectors = mh.payload_sectors();
    let padded_bytes = total_sectors * (SECTOR_BYTES as u64);
    let model_base = EMMC_MODEL_BANK1_BASE.max((bank1_reserved_end + TWO_MIB - 1) & !(TWO_MIB - 1));
    let model_end = model_base.saturating_add(padded_bytes);
    let fits_bank1 = free_regions.iter().any(|r| {
        r.end().is_ok_and(|re| {
            let mapped_end = re & !(TWO_MIB - 1);
            model_base >= r.base && model_end <= mapped_end
        })
    });
    if !fits_bank1 {
        fail(console, "eMMC model exceeds mapped upper Bank 1 RAM");
    }
    let Ok(padded_len) = usize::try_from(padded_bytes) else {
        fail(console, "eMMC model padded size overflows usize");
    };
    let Ok(payload_len) = usize::try_from(mh.payload_bytes) else {
        fail(console, "eMMC model payload size overflows usize");
    };
    writeln!(
        console,
        "READ -> Bank 1 {:#x} ({} sectors)...",
        model_base, total_sectors
    )
    .ok();
    flush_fb_barrier();

    // SAFETY: `[model_base, model_base + padded_len)` lies strictly inside
    // mapped Normal WB-WA upper Bank 1, disjoint from heap and stacks.
    let dst = unsafe { core::slice::from_raw_parts_mut(model_base as *mut u8, padded_len) };
    let t0 = read_cntvct_el0();
    // Stream via 64-bit ADMA2 CMD18+CMD12; use 32 MiB progress steps for >128 MiB models
    // so the entire boot header, eMMC load, 4-way benchmark, and generated text fit on one screen.
    let total_sec_usize = total_sectors as usize;
    let step_sectors = if total_sec_usize > 262_144 {
        65_536usize
    } else {
        32_768usize
    };
    let mut done_sec = 0usize;
    while done_sec < total_sec_usize {
        let chunk_sec = (total_sec_usize - done_sec).min(step_sectors);
        let lba = sys_a.first_lba + 1 + (done_sec as u64);
        let slice = &mut dst[done_sec * SECTOR_BYTES..(done_sec + chunk_sec) * SECTOR_BYTES];
        if let Err(e) = sdhci.read_sectors(lba, slice) {
            writeln!(console, "CMD18 err at lba={lba}: {e:x?}").ok();
            fail(console, "ADMA2 eMMC read failed");
        }
        done_sec += chunk_sec;
        writeln!(
            console,
            "  loaded {} / {} MiB",
            (done_sec * SECTOR_BYTES) / (1024 * 1024),
            (total_sec_usize * SECTOR_BYTES) / (1024 * 1024)
        )
        .ok();
        flush_fb_barrier();
    }
    let read_us = ticks_to_us(read_cntvct_el0().saturating_sub(t0), cntfrq_hz).unwrap_or(1);
    let mib_s_x10 = ((u128::from(mh.payload_bytes) * 10_000_000u128)
        / (1024u128 * 1024u128 * u128::from(read_us.max(1)))) as u64;

    let payload = &dst[..payload_len];
    if let Err(e) = verify_model_payload(&mh, payload) {
        writeln!(console, "CRC32 verify err: {e:?}").ok();
        fail(console, "eMMC payload CRC32/GGUF verification failed");
    }
    writeln!(
        console,
        "EMMC LOAD PASS: {}.{} MiB/s ({} ms), CRC32=OK",
        mib_s_x10 / 10,
        mib_s_x10 % 10,
        read_us / 1000
    )
    .ok();
    flush_fb_barrier();
    payload
}

#[cfg(feature = "touch-probe")]
fn fill_rect(fb: &mut [u8], x0: usize, y0: usize, w: usize, h: usize, rgb: [u8; 4]) {
    let x1 = (x0 + w).min(FB_WIDTH);
    let y1 = (y0 + h).min(FB_HEIGHT);
    for y in y0..y1 {
        let row = y * FB_STRIDE;
        for x in x0..x1 {
            let off = row + x * 4;
            fb[off..off + 4].copy_from_slice(&rgb);
        }
    }
}

#[cfg(feature = "touch-probe")]
#[allow(clippy::too_many_arguments)]
fn draw_label_centered(
    fb: &mut [u8],
    rx: usize,
    ry: usize,
    rw: usize,
    rh: usize,
    label: &str,
    scale: usize,
    fg: [u8; 4],
) {
    use fb_console::font8x16::{glyph_rows, GLYPH_HEIGHT, GLYPH_WIDTH};
    let gw = GLYPH_WIDTH * scale;
    let gh = GLYPH_HEIGHT * scale;
    let text_w = label.len() * gw;
    let start_x = rx + rw.saturating_sub(text_w) / 2;
    let start_y = ry + rh.saturating_sub(gh) / 2;
    for (ci, ch) in label.bytes().enumerate() {
        let rows = glyph_rows(ch);
        let gx = start_x + ci * gw;
        for (ry_i, &bits) in rows.iter().enumerate() {
            for bit in 0..GLYPH_WIDTH {
                if (bits & (0x80 >> bit)) != 0 {
                    fill_rect(
                        fb,
                        gx + bit * scale,
                        start_y + ry_i * scale,
                        scale,
                        scale,
                        fg,
                    );
                }
            }
        }
    }
}

#[cfg(feature = "touch-probe")]
const KB_BG: [u8; 4] = [0x18, 0x16, 0x14, 0xFF];
#[cfg(feature = "touch-probe")]
const KB_KEY_FILL: [u8; 4] = [0x38, 0x32, 0x2c, 0xFF];
#[cfg(feature = "touch-probe")]
const KB_KEY_ACTIVE: [u8; 4] = [0xC8, 0x88, 0x20, 0xFF]; // bright cyan-amber press highlight
#[cfg(feature = "touch-probe")]
const KB_KEY_BORDER: [u8; 4] = [0x88, 0x70, 0x50, 0xFF];
#[cfg(feature = "touch-probe")]
const KB_SEND_FILL: [u8; 4] = [0x40, 0x90, 0x20, 0xFF];
#[cfg(feature = "touch-probe")]
const KB_BAR_FILL: [u8; 4] = [0x24, 0x22, 0x20, 0xFF];
#[cfg(feature = "touch-probe")]
const KB_TEXT_FG: [u8; 4] = [0xF5, 0xF5, 0xF5, 0xFF];
#[cfg(feature = "touch-probe")]
const KB_HINT_FG: [u8; 4] = [0xA0, 0xA0, 0xA0, 0xFF];
#[cfg(feature = "touch-probe")]
const KB_DOT_COLOR: [u8; 4] = [0xFF, 0xE0, 0x30, 0xFF];

#[cfg(feature = "touch-probe")]
fn draw_key_button(fb: &mut [u8], rect: KeyRect, pressed: bool) {
    let fill = if pressed {
        KB_KEY_ACTIVE
    } else if rect.is_accent {
        KB_SEND_FILL
    } else {
        KB_KEY_FILL
    };
    fill_rect(fb, rect.x, rect.y, rect.w, rect.h, KB_KEY_BORDER);
    fill_rect(
        fb,
        rect.x + 3,
        rect.y + 3,
        rect.w.saturating_sub(6),
        rect.h.saturating_sub(6),
        fill,
    );
    let scale = if rect.label.len() > 3 { 2 } else { 3 };
    draw_label_centered(
        fb,
        rect.x + 3,
        rect.y + 3,
        rect.w.saturating_sub(6),
        rect.h.saturating_sub(6),
        rect.label,
        scale,
        KB_TEXT_FG,
    );
}

#[cfg(feature = "touch-probe")]
fn draw_input_bar(fb: &mut [u8], prompt: &PromptBuffer, send_pressed: bool) {
    fill_rect(
        fb,
        INPUT_BOX_X,
        INPUT_BAR_Y,
        INPUT_BOX_W,
        INPUT_BAR_H,
        KB_KEY_BORDER,
    );
    fill_rect(
        fb,
        INPUT_BOX_X + 2,
        INPUT_BAR_Y + 2,
        INPUT_BOX_W - 4,
        INPUT_BAR_H - 4,
        KB_BAR_FILL,
    );
    if prompt.is_empty() {
        draw_label_centered(
            fb,
            INPUT_BOX_X + 12,
            INPUT_BAR_Y + 2,
            INPUT_BOX_W - 24,
            INPUT_BAR_H - 4,
            "Tap keys below to type...",
            2,
            KB_HINT_FG,
        );
    } else {
        // Show trailing 46 chars (at 2x scale = 16 px/char -> 736 px fits cleanly in 816 px).
        let text = prompt.as_str();
        let vis = if text.len() > 46 {
            &text[text.len() - 46..]
        } else {
            text
        };
        draw_label_centered(
            fb,
            INPUT_BOX_X + 12,
            INPUT_BAR_Y + 2,
            INPUT_BOX_W - 24,
            INPUT_BAR_H - 4,
            vis,
            2,
            KB_TEXT_FG,
        );
    }
    draw_key_button(fb, top_send_rect(), send_pressed);
}

#[cfg(feature = "touch-probe")]
fn draw_keyboard_full(prompt: &PromptBuffer, sym_mode: bool, active_key: Option<KeyId>) {
    // SAFETY: Verified Nokia 7.2 continuous-splash Normal-NC framebuffer (`0x9d40_0000`).
    let fb = unsafe { core::slice::from_raw_parts_mut(NOKIA_FB_BASE as *mut u8, FB_BYTES) };
    fill_rect(
        fb,
        0,
        KB_TOP_Y - 110,
        FB_WIDTH,
        FB_HEIGHT - (KB_TOP_Y - 110),
        KB_BG,
    );
    draw_input_bar(fb, prompt, active_key == Some(KeyId::TopSend));

    for row in 0..4 {
        let cols = row_len(row, sym_mode);
        for col in 0..cols {
            if let Some(rect) = key_rect(row, col, sym_mode) {
                let is_pressed = active_key == Some(KeyId::Grid { row, col });
                draw_key_button(fb, rect, is_pressed);
            }
        }
    }
    flush_fb_barrier();
}

#[cfg(feature = "touch-probe")]
fn draw_keyboard_preview() {
    let prompt = PromptBuffer::new();
    draw_keyboard_full(&prompt, false, None);
}

#[cfg(feature = "touch-probe")]
fn draw_touch_dot(x: u16, y: u16) {
    let px = usize::from(x);
    let py = usize::from(y);
    if py < FB_TOP_MARGIN_PX + 10 || py + 10 >= INPUT_BAR_Y {
        return;
    }
    // SAFETY: Verified Nokia 7.2 continuous-splash Normal-NC framebuffer (`0x9d40_0000`).
    let fb = unsafe { core::slice::from_raw_parts_mut(NOKIA_FB_BASE as *mut u8, FB_BYTES) };
    fill_rect(
        fb,
        px.saturating_sub(6),
        py.saturating_sub(6),
        12,
        12,
        KB_DOT_COLOR,
    );
    flush_fb_barrier();
}

#[cfg(feature = "touch-probe")]
fn run_touch_probe(console: &mut FbConsole<'_>, cntfrq_hz: u64, fw_initrd: Option<&[u8]>) -> ! {
    writeln!(console, "\n--- TOUCH STAGE B: FT8719 PRAM + KEYBOARD ---").ok();
    // SAFETY: Verified GCC + TLMM NORTH + QUP4 4 KiB pages are mapped Device-nGnRnE.
    let gcc_pre = unsafe { QupSpi4Touch::peek_gcc() };
    let tlmm_pre = unsafe { QupSpi4Touch::peek_tlmm() };
    writeln!(
        console,
        "GCC pre : vote={:#010x} ahb={:#010x} spi={:#010x}",
        gcc_pre.blsp1_ahb_vote, gcc_pre.blsp1_ahb_cbcr, gcc_pre.qup4_spi_cbcr
    )
    .ok();
    writeln!(
        console,
        "TLMM ts : rst66={:#x}(io={:#x}) irq67={:#x}(io={:#x})",
        tlmm_pre.gpio66_cfg, tlmm_pre.gpio66_io, tlmm_pre.gpio67_cfg, tlmm_pre.gpio67_io
    )
    .ok();
    flush_fb_barrier();

    // SAFETY: All 10 verified GCC/TLMM/QUP4 4 KiB pages are mapped Device-nGnRnE.
    let (spi, qdiag) = match unsafe { QupSpi4Touch::init(cntfrq_hz) } {
        Ok(v) => v,
        Err(e) => {
            writeln!(console, "QUP4 init err: {e:x?}").ok();
            draw_keyboard_preview();
            fail(console, "QUP4 SPI4 init failed");
        }
    };
    writeln!(
        console,
        "QUP4 @ 0xc178000: ver={:#010x} st={:#x} qe={:#x} se={:#x}",
        qdiag.hw_ver, qdiag.state, qdiag.qup_err, qdiag.spi_err
    )
    .ok();
    flush_fb_barrier();

    // If ABL provided the FT8719 PRAM firmware via `/chosen/linux,initrd`, upload
    // it to PRAM, verify hardware ECC, start FW, and enter the live keyboard loop.
    if let Some(fw_bytes) = fw_initrd {
        writeln!(
            console,
            "INITRD FW: {} B -> uploading FT8719 PRAM...",
            fw_bytes.len()
        )
        .ok();
        flush_fb_barrier();
        match spi.fts_upload_and_start_pram(fw_bytes) {
            Ok(rep) => {
                console.set_colors(Color::GREEN, Color::BLACK);
                writeln!(
                    console,
                    "FT8719 PRAM BOOT PASS: id={:#04x}{:02x} fw={:#04x} len={} ecc={:#06x}",
                    rep.chip_id.0, rep.chip_id.1, rep.fw_ver, rep.code_len, rep.tp_ecc
                )
                .ok();
                console.set_colors(Color::WHITE, Color::BLACK);
                writeln!(
                    console,
                    "LIVE TOUCH KEYBOARD READY (tap keys, SEND logs prompt):"
                )
                .ok();
                flush_fb_barrier();

                let mut prompt = PromptBuffer::new();
                let mut sym_mode = false;
                let mut active_key: Option<KeyId> = None;
                let mut finger_was_down = false;
                let mut sent_count = 0u32;
                let mut poll_ticks = 0u32;
                draw_keyboard_full(&prompt, sym_mode, None);

                let mut pts = [TouchPoint {
                    id: 0,
                    event: 0,
                    x: 0,
                    y: 0,
                }; 10];

                loop {
                    let irq_low = !spi.irq_pin_high();
                    poll_ticks = poll_ticks.wrapping_add(1);
                    if irq_low || (finger_was_down && poll_ticks.is_multiple_of(8)) {
                        if let Ok(n) = spi.fts_read_touch_packet(&mut pts) {
                            let down_pt = pts[..n].iter().copied().find(|p| p.is_down_or_contact());
                            if let Some(pt) = down_pt {
                                if !finger_was_down {
                                    finger_was_down = true;
                                    if let Some(hit) = hit_test(pt.x, pt.y, sym_mode) {
                                        active_key = Some(hit.id);
                                        match hit.rect.action {
                                            KeyAction::Char(ch) => {
                                                prompt.push_ascii(ch);
                                            }
                                            KeyAction::Backspace => {
                                                prompt.pop();
                                            }
                                            KeyAction::ToggleSym => {
                                                sym_mode = !sym_mode;
                                                active_key = None;
                                            }
                                            KeyAction::Send => {
                                                if !prompt.is_empty() {
                                                    sent_count += 1;
                                                    console.set_colors(Color::GREEN, Color::BLACK);
                                                    writeln!(
                                                        console,
                                                        "USER[{sent_count}]: {}",
                                                        prompt.as_str()
                                                    )
                                                    .ok();
                                                    console.set_colors(Color::WHITE, Color::BLACK);
                                                    prompt.clear();
                                                }
                                            }
                                        }
                                        draw_keyboard_full(&prompt, sym_mode, active_key);
                                    } else {
                                        draw_touch_dot(pt.x, pt.y);
                                    }
                                } else if hit_test(pt.x, pt.y, sym_mode).is_none() {
                                    draw_touch_dot(pt.x, pt.y);
                                }
                            } else if finger_was_down {
                                finger_was_down = false;
                                if active_key.is_some() {
                                    active_key = None;
                                    draw_keyboard_full(&prompt, sym_mode, None);
                                }
                            }
                        }
                    }
                    spi.sleep_us(2_000);
                }
            }
            Err(e) => {
                console.set_colors(Color::AMBER, Color::BLACK);
                let qafter = spi.diag();
                writeln!(
                    console,
                    "FT8719 PRAM err: {e:x?} (op={:#x} qe={:#x} se={:#x})",
                    qafter.operational, qafter.qup_err, qafter.spi_err
                )
                .ok();
                console.set_colors(Color::WHITE, Color::BLACK);
                draw_keyboard_preview();
                park()
            }
        }
    }

    // Fallback Stage A mode when no PRAM firmware initrd is attached.
    if let Ok(st) = spi.fts_read_status() {
        writeln!(
            console,
            "PRE-RESET STATUS: {:#04x} (fw_idle={} rom_idle={} irq67={})",
            st,
            u8::from(status_is_idle(st, true)),
            u8::from(status_is_idle(st, false)),
            u8::from(spi.irq_pin_high())
        )
        .ok();
        if status_is_idle(st, true) {
            let id1 = spi.fts_read_reg_fw(FTS_REG_CHIP_ID);
            let id2 = spi.fts_read_reg_fw(FTS_REG_CHIP_ID2);
            let ver = spi.fts_read_reg_fw(FTS_REG_FW_VER);
            writeln!(
                console,
                "FW ALREADY UP: id={id1:x?} id2={id2:x?} fw_ver={ver:x?}"
            )
            .ok();
        }
    }
    spi.reset_ft8719(8);
    match spi.fts_read_boot_id() {
        Ok((idh, idl)) => {
            let known = is_known_ft8719_id(idh, idl);
            writeln!(
                console,
                "FT8719 BOOT ID: {:#04x} {:#04x} (known_ft8719={})",
                idh, idl, known
            )
            .ok();
            if known {
                console.set_colors(Color::GREEN, Color::BLACK);
                writeln!(console, "\nFT8719 SPI TOUCH PROBE PASS").ok();
            }
        }
        Err(e) => {
            console.set_colors(Color::AMBER, Color::BLACK);
            writeln!(console, "FT8719 boot_id err: {e:x?}").ok();
        }
    }
    console.set_colors(Color::WHITE, Color::BLACK);
    writeln!(console, "NO INITRD FW -> KEYBOARD PREVIEW ONLY (WFE)").ok();
    draw_keyboard_preview();
    park()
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
    for px in fb_slice[..FB_TOP_MARGIN_BYTES].chunks_exact_mut(4) {
        px.copy_from_slice(&[0, 0, 0, 0xFF]);
    }
    #[cfg(feature = "touch-probe")]
    let console_height = (KB_TOP_Y - 110) - FB_TOP_MARGIN_PX;
    #[cfg(not(feature = "touch-probe"))]
    let console_height = FB_HEIGHT - FB_TOP_MARGIN_PX;
    let spec = FramebufferSpec {
        width: FB_WIDTH,
        height: console_height,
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
        "NOKIA 7.2 BARE-METAL SMP LLM (SDM660 / PSCI 1.0)"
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
    if el != 1 || (sctlr_entry & SCTLR_MCI_MASK) != 0 {
        fail(&mut console, "expected EL1 with M=0 C=0 I=0");
    }

    // 2. Validate x0..x3 handoff and parse live FDT memory + SMP topology.
    let fdt_ptr = match validate_primary_entry(PrimaryEntryRegisters { x0, x1, x2, x3 }) {
        Ok(ptr) => ptr.address() as usize,
        Err(_) => fail(&mut console, "arm64-boot-contract rejected x0..x3"),
    };
    // SAFETY: Validated non-null 8-byte-aligned ABL FDT pointer.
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
    #[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
    let smp_topo = match parse_smp_topology(fdt) {
        Ok(t) => t,
        Err(_) => fail(&mut console, "fdt_smp rejected live FDT"),
    };

    // 3. Enable XPU-safe EL1 identity MMU + I/D-cache (+ verified MMIO pages if enabled).
    let fb_map_range = PhysicalRange::new(NOKIA_FB_BASE, NOKIA_FB_MAP_SIZE);
    #[cfg(any(feature = "emmc-gpt-probe", feature = "emmc-model-loader"))]
    // SAFETY: Single-core EL1 bring-up; `hc_mem` (`0x0c0c_4000`) and `cmdq_mem`
    // (`0x0c0c_5000`) are verified from SDM660 DTB `/soc/sdhci@c0c4000`.
    let mmu = match unsafe {
        enable_el1_mmu_and_caches_with_mmio_pages(
            desc.ram(),
            desc.reservations(),
            fb_map_range,
            &[NOKIA_SDHCI1_BASE, NOKIA_SDHCI1_CMDQ_BASE],
        )
    } {
        Ok(report) => report,
        Err(_) => fail(&mut console, "EL1 MMU + SDHCI pages enable failed"),
    };
    #[cfg(feature = "touch-probe")]
    // SAFETY: Single-core EL1 bring-up; all 10 4 KiB pages are verified from
    // SDM660 DTB (`/soc/clock-controller@100000`, `/soc/pinctrl@03000000`, `/soc/spi@c178000`).
    let mmu = match unsafe {
        enable_el1_mmu_and_caches_with_mmio_pages(
            desc.ram(),
            desc.reservations(),
            fb_map_range,
            &[
                NOKIA_GCC_BLSP1_AHB_HALT_PAGE,
                NOKIA_GCC_QUP4_SPI_PAGE,
                NOKIA_GCC_APCS_VOTE_PAGE,
                NOKIA_TLMM_GPIO12_PAGE,
                NOKIA_TLMM_GPIO13_PAGE,
                NOKIA_TLMM_GPIO14_PAGE,
                NOKIA_TLMM_GPIO15_PAGE,
                NOKIA_TLMM_GPIO66_PAGE,
                NOKIA_TLMM_GPIO67_PAGE,
                NOKIA_SPI4_QUP_BASE,
            ],
        )
    } {
        Ok(report) => report,
        Err(_) => fail(&mut console, "EL1 MMU + SPI4 touch pages enable failed"),
    };
    #[cfg(not(any(
        feature = "emmc-gpt-probe",
        feature = "emmc-model-loader",
        feature = "touch-probe"
    )))]
    // SAFETY: Single-core EL1 bring-up with M=0 C=0 I=0 verified above.
    let mmu =
        match unsafe { enable_el1_mmu_and_caches(desc.ram(), desc.reservations(), fb_map_range) } {
            Ok(report) => report,
            Err(_) => fail(&mut console, "EL1 MMU + cache enable failed"),
        };

    let cntfrq_hz = read_cntfrq_el0();
    if cntfrq_hz == 0 {
        fail(&mut console, "CNTFRQ_EL0 reported 0 Hz");
    }
    writeln!(
        &mut console,
        "MMU+CACHE: sctlr={:#x} wb_2m={} fb_nc={} skip={} dev4k={}",
        mmu.sctlr_el1,
        mmu.stats.ram_wb_2m_blocks,
        mmu.stats.fb_nc_2m_blocks,
        mmu.stats.skipped_reserved_2m_blocks,
        mmu.stats.device_4k_pages
    )
    .ok();
    flush_fb_barrier();

    #[cfg(feature = "emmc-gpt-probe")]
    run_emmc_gpt_probe(&mut console, cntfrq_hz);

    #[cfg(feature = "touch-probe")]
    {
        let fw_slice: Option<&[u8]> = desc.initrd().and_then(|ir| {
            let ir_end = ir.end().ok()?;
            let inside_ram = desc
                .ram()
                .iter()
                .any(|b| b.end().is_ok_and(|be| ir.base >= b.base && ir_end <= be));
            let overlaps_res = desc.reservations().iter().any(|r| {
                r.range
                    .is_some_and(|rr| rr.end().is_ok_and(|re| ir.base < re && rr.base < ir_end))
            });
            if !inside_ram || overlaps_res || ir.size == 0 || ir.size > 512 * 1024 {
                return None;
            }
            let len = usize::try_from(ir.size).ok()?;
            // SAFETY: Validated non-reserved mapped RAM range provided by ABL initrd.
            Some(unsafe { core::slice::from_raw_parts(ir.base as *const u8, len) })
        });
        run_touch_probe(&mut console, cntfrq_hz, fw_slice);
    }

    #[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
    {
        // 4. Plan free RAM in upper Bank 1: `heap_bytes` for BoundedHeap + 2 MiB for secondary stacks.
        let objects = BootObjects {
            kernel_image: PhysicalRange::new(image_base, image_size),
            fdt_blob: PhysicalRange::new(fdt_ptr as u64, fdt_size as u64),
        };
        let initrd_opt = desc.initrd();
        #[cfg(feature = "emmc-model-loader")]
        let heap_bytes = LARGE_MODEL_HEAP_BYTES;
        #[cfg(not(feature = "emmc-model-loader"))]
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
        let total_bank1_bytes = heap_bytes + TWO_MIB;
        let Some(bank1_arena) = select_upper_bank_heap(plan.regions(), total_bank1_bytes) else {
            fail(&mut console, "no Bank 1 arena available for heap + stacks");
        };
        let heap_range = PhysicalRange::new(bank1_arena.base, heap_bytes);
        let secondary_stacks_base = bank1_arena.base + heap_bytes;
        let bank1_reserved_end = bank1_arena.base + total_bank1_bytes;
        // SAFETY: `heap_range` is 2 MiB-aligned inside upper Bank 1, mapped Normal WB-WA.
        if !unsafe { HEAP.initialize(heap_range.base, heap_range.size) } {
            fail(&mut console, "BoundedHeap initialization failed");
        }
        let oversize = Layout::from_size_align((heap_range.size as usize) + 64, 16).unwrap();
        // SAFETY: Exhaustion check expects null.
        if !unsafe { HEAP.alloc(oversize) }.is_null() {
            fail(&mut console, "BoundedHeap failed exhaustion check");
        }
        writeln!(
            &mut console,
            "HEAP: base={:#x} size={} MiB stacks={:#x} (Bank 1)",
            heap_range.base,
            heap_range.size / (1024 * 1024),
            secondary_stacks_base
        )
        .ok();
        flush_fb_barrier();

        // 5. PSCI 1.0 SMC secondary bring-up using dynamic FDT MPIDRs & Bank 1 stacks.
        // SAFETY: MMU is active on primary; `secondary_stacks_base` owns 2 MiB of
        // mapped Normal WB-WA Bank 1 RAM; `bring_up_secondaries` cleans boot args
        // and page tables to PoC before issuing verified `smc #0` `CPU_ON_64`.
        let smp_rep =
            unsafe { bring_up_secondaries(&smp_topo, &mmu, cntfrq_hz, secondary_stacks_base) };
        let psci_maj = (smp_rep.psci_version_raw >> 16) & 0xffff;
        let psci_min = smp_rep.psci_version_raw & 0xffff;
        writeln!(
            &mut console,
            "PSCI v{psci_maj}.{psci_min} ({:#x}): online={}/{} ({}G+{}S) fail={} to={}",
            smp_rep.psci_version_raw,
            smp_rep.online_count,
            smp_rep.dt_cpus_found,
            smp_rep.gold_online_count,
            smp_rep.silver_online_count,
            smp_rep.failed_on_calls,
            smp_rep.timed_out_cores
        )
        .ok();

        // 6. Fail-closed CPU feature intersection across EVERY online core.
        let mut online_features = [CpuFeatures::default(); MAX_WORKERS];
        let feat_count = SMP_POOL.collect_online_features(&mut online_features);
        let gate = FeatureGate::from_per_core(&online_features[..feat_count]);
        let selected_backend = gate.select_backend();
        writeln!(
            &mut console,
            "POLICY ({feat_count} cores): neon={} dotprod={} backend={}",
            u8::from(gate.common_features().neon),
            u8::from(gate.common_features().dotprod),
            selected_backend.name()
        )
        .ok();
        flush_fb_barrier();

        // 7. Acquire zero-copy GGUF bytes (either from eMMC `system_a` or ABL initrd).
        #[cfg(feature = "emmc-model-loader")]
        let (model_bytes, is_real_model): (&[u8], bool) = (
            load_model_from_emmc_bank1(&mut console, cntfrq_hz, plan.regions(), bank1_reserved_end),
            true,
        );

        #[cfg(not(feature = "emmc-model-loader"))]
        let _ = bank1_reserved_end;

        #[cfg(not(feature = "emmc-model-loader"))]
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
                    "INITRD: none -> synthetic_qwen35.gguf ({} B)",
                    SYNTHETIC_GGUF.len()
                )
                .ok();
                (SYNTHETIC_GGUF, false)
            }
        };
        flush_fb_barrier();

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
        let load_us =
            ticks_to_us(read_cntvct_el0().saturating_sub(load_t0), cntfrq_hz).unwrap_or(0);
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

        let session_opts = SessionOptions {
            context_len: 128,
            max_bytes: heap_bytes / 2,
            kv_type: KvType::F32,
        };
        let gen_count = if is_real_model {
            GENERATE_TOKENS_ACTIVE
        } else {
            8
        };
        let prompt_len = prompt_tokens.len() as u64;
        let decode_steps = (gen_count - 1) as u64;

        let baseline = HEAP.telemetry();
        if !baseline.conserved() {
            fail(&mut console, "baseline heap conservation failed");
        }

        // 8. 4-way SMP benchmark: 1x Silver, 1x Gold, 4x Gold L2, ALL 8 cores.
        writeln!(
            &mut console,
            "\n--- SMP BENCH ({gen_count} TOK, HYBRID SPIN+CHUNKED) ---"
        )
        .ok();
        flush_fb_barrier();

        let run_1s = match run_timed_generation(
            &model,
            session_opts,
            &prompt_tokens,
            gen_count,
            &selected_backend,
            &InlinePool,
            cntfrq_hz,
        ) {
            Ok(r) => r,
            Err(msg) => fail(&mut console, msg),
        };
        let base_dec_x100 = tok_per_sec_x100(decode_steps, run_1s.decode_us);
        print_bench_line(
            &mut console,
            "1x Silver ",
            1,
            prompt_len,
            decode_steps,
            &run_1s,
            base_dec_x100,
            true,
        );

        let mut all_parity_ok = true;
        let gold_driver = SMP_POOL.first_gold_secondary();
        let gold_mask = SMP_POOL.gold_only_mask();
        let all_mask = SMP_POOL.online_mask();

        let run_1g = if let Some(g0) = gold_driver {
            let slot = SyncResultSlot::empty();
            SMP_POOL.exec_on_slot(g0, &|| {
                slot.store(run_timed_generation(
                    &model,
                    session_opts,
                    &prompt_tokens,
                    gen_count,
                    &selected_backend,
                    &InlinePool,
                    cntfrq_hz,
                ));
            });
            let r = match slot.take() {
                Some(Ok(r)) => r,
                Some(Err(msg)) => fail(&mut console, msg),
                None => fail(&mut console, "1x Gold driver returned no result"),
            };
            let ok = r.tokens[..r.token_count] == run_1s.tokens[..run_1s.token_count];
            all_parity_ok &= ok;
            print_bench_line(
                &mut console,
                "1x Gold   ",
                1,
                prompt_len,
                decode_steps,
                &r,
                base_dec_x100,
                ok,
            );
            Some(r)
        } else {
            None
        };

        let run_4g = if let Some(g0) = gold_driver {
            if gold_mask.count_ones() > 1 {
                let slot = SyncResultSlot::empty();
                let gold_workers = gold_mask.count_ones() as usize;
                SMP_POOL.exec_on_slot(g0, &|| {
                    let gold_view = SMP_POOL.view_from_driver(g0, gold_mask);
                    slot.store(run_timed_generation(
                        &model,
                        session_opts,
                        &prompt_tokens,
                        gen_count,
                        &selected_backend,
                        &gold_view,
                        cntfrq_hz,
                    ));
                });
                let r = match slot.take() {
                    Some(Ok(r)) => r,
                    Some(Err(msg)) => fail(&mut console, msg),
                    None => fail(&mut console, "4x Gold driver returned no result"),
                };
                let ok = r.tokens[..r.token_count] == run_1s.tokens[..run_1s.token_count];
                all_parity_ok &= ok;
                print_bench_line(
                    &mut console,
                    "4x Gold L2",
                    gold_workers,
                    prompt_len,
                    decode_steps,
                    &r,
                    base_dec_x100,
                    ok,
                );
                Some(r)
            } else {
                None
            }
        } else {
            None
        };

        let run_all = if all_mask.count_ones() > 1 {
            let view = SMP_POOL.view(all_mask);
            let r = match run_timed_generation(
                &model,
                session_opts,
                &prompt_tokens,
                gen_count,
                &selected_backend,
                &view,
                cntfrq_hz,
            ) {
                Ok(r) => r,
                Err(msg) => fail(&mut console, msg),
            };
            let ok = r.tokens[..r.token_count] == run_1s.tokens[..run_1s.token_count];
            all_parity_ok &= ok;
            print_bench_line(
                &mut console,
                "ALL cores ",
                view.workers(),
                prompt_len,
                decode_steps,
                &r,
                base_dec_x100,
                ok,
            );
            Some(r)
        } else {
            None
        };

        // Strict zero-leak reclamation verification across consecutive identical sessions.
        let (after_prev, s1, s2) = match (&run_1g, &run_4g, &run_all) {
            (Some(a), Some(b), Some(c)) => (a.after, b, c),
            (Some(a), None, Some(c)) => (run_1s.after, a, c),
            (Some(a), Some(b), None) => (run_1s.after, a, b),
            (None, Some(b), Some(c)) => (run_1s.after, b, c),
            (None, None, Some(c)) => (baseline, &run_1s, c),
            (None, Some(b), None) => (baseline, &run_1s, b),
            (Some(a), None, None) => (baseline, &run_1s, a),
            (None, None, None) => {
                let r2 = match run_timed_generation(
                    &model,
                    session_opts,
                    &prompt_tokens,
                    gen_count,
                    &selected_backend,
                    &InlinePool,
                    cntfrq_hz,
                ) {
                    Ok(r) => r,
                    Err(msg) => fail(&mut console, msg),
                };
                all_parity_ok &= r2.tokens[..r2.token_count] == run_1s.tokens[..run_1s.token_count];
                let reclaim_res = verify_reclamation_cycle(
                    baseline,
                    baseline,
                    run_1s.after,
                    run_1s.peak_live,
                    run_1s.peak_block,
                    r2.after,
                    r2.peak_live,
                    r2.peak_block,
                );
                print_story_and_footer(
                    &mut console,
                    &tokenizer,
                    is_real_model,
                    &run_1s.tokens[..run_1s.token_count],
                    baseline,
                    run_1s.after,
                    r2.after,
                    run_1s.peak_live,
                    run_1s.peak_block,
                    all_parity_ok,
                    reclaim_res.is_ok(),
                );
                park()
            }
        };
        let reclaim_res = verify_reclamation_cycle(
            baseline,
            after_prev,
            s1.after,
            s1.peak_live,
            s1.peak_block,
            s2.after,
            s2.peak_live,
            s2.peak_block,
        );

        print_story_and_footer(
            &mut console,
            &tokenizer,
            is_real_model,
            &run_1s.tokens[..run_1s.token_count],
            baseline,
            s1.after,
            s2.after,
            s2.peak_live,
            s2.peak_block,
            all_parity_ok,
            reclaim_res.is_ok(),
        );
        park()
    }
}

#[cfg(not(any(feature = "emmc-gpt-probe", feature = "touch-probe")))]
#[allow(clippy::too_many_arguments)]
fn print_story_and_footer(
    console: &mut FbConsole<'_>,
    tokenizer: &Tokenizer,
    is_real_model: bool,
    tokens: &[u32],
    baseline: HeapTelemetry,
    after1: HeapTelemetry,
    after2: HeapTelemetry,
    peak_live: usize,
    peak_block: usize,
    parity_ok: bool,
    reclaim_ok: bool,
) {
    let mut decoded = Vec::new();
    tokenizer.decode(tokens, &mut decoded);
    writeln!(
        console,
        "\n--- GENERATED TEXT ({} TOKENS) ---",
        tokens.len()
    )
    .ok();
    console.set_colors(Color::GREEN, Color::BLACK);
    if is_real_model {
        write!(console, "{PROMPT_TEXT}").ok();
    }
    if let Ok(text) = core::str::from_utf8(&decoded) {
        writeln!(console, "{text}").ok();
    }

    console.set_colors(Color::WHITE, Color::BLACK);
    writeln!(console, "\n--- HEAP & PARITY ---").ok();
    writeln!(
        console,
        "HEAP   : peak_live={peak_live} B peak_blk={peak_block} B"
    )
    .ok();
    writeln!(
        console,
        "RECLAIM: base={} after1={} after2={} free_blks={} ok={reclaim_ok}",
        baseline.live_bytes, after1.live_bytes, after2.live_bytes, after2.free_blocks
    )
    .ok();
    writeln!(
        console,
        "SMP TOKEN PARITY ({}/{}): {}",
        tokens.len(),
        tokens.len(),
        if parity_ok { "PASS" } else { "FAIL" }
    )
    .ok();

    if parity_ok && reclaim_ok {
        console.set_colors(Color::GREEN, Color::BLACK);
        writeln!(console, "\nNOKIA 7.2 BARE-METAL SMP LLM PASS").ok();
    } else {
        console.set_colors(Color::AMBER, Color::BLACK);
        writeln!(console, "\nNOKIA 7.2 BARE-METAL SMP LLM WARN").ok();
    }
    console.set_colors(Color::WHITE, Color::BLACK);
    writeln!(console, "PARKED IN WFE - HOLD POWER TO REBOOT").ok();
    flush_fb_barrier();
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
