//! Minimal, interrupt-free PSCI 1.0 SMP bring-up and hybrid spin-before-`wfe`
//! atomic fork-join [`WorkerPool`] for physical Nokia 7.2 (SDM660).
//!
//! Touches ZERO GIC, IRQ, clock, or PMIC MMIO registers:
//! - Secondary cores are brought online via ARM PSCI 1.0 `SMC` (`CPU_ON_64`)
//!   using MPIDRs parsed dynamically from the live FDT `/cpus` node.
//! - Each secondary enables the exact same XPU-safe EL1 identity MMU/caches,
//!   records its own `MIDR_EL1` and ID feature registers for fail-closed
//!   `FeatureGate::from_per_core` validation, and waits in a hybrid spin-then-`wfe`
//!   work-stealing loop.
//! - Supports both primary-driven (`slot 0`) and same-cluster Gold-driven
//!   (`exec_on_slot` + `view_from_driver`) execution, plus parallel `run_chunked`
//!   and `run_chunked_bytes` overrides used by `inference-core` decode matvecs.

use arm64_feature_policy::{decode_features, CpuFeatures};
use core::mem::offset_of;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use platform_api::WorkerPool;

/// Maximum worker slots (slot 0 = primary boot core, slots 1..8 = secondaries).
pub const MAX_WORKERS: usize = 8;
/// Dedicated stack size per secondary core (64 KiB).
pub const SECONDARY_STACK_BYTES: usize = 64 * 1024;
/// Bounded hot-spin iterations before falling back to `wfe` (eliminates
/// sleep/wake latency across tight autoregressive decode barriers).
const HYBRID_SPIN_ITERS: usize = 2048;

/// ARM PSCI 1.0 SMC function IDs (DEN0022D).
pub const PSCI_VERSION: u64 = 0x8400_0000;
pub const PSCI_CPU_ON_64: u64 = 0xC400_0003;

/// Affinity mask for AArch64 `MPIDR_EL1` (`Aff3 | Aff2 | Aff1 | Aff0`).
pub const MPIDR_AFFINITY_MASK: u64 = 0x0000_00FF_00FF_FFFF;

/// PoC-cleaned handoff struct read by secondary cores before enabling MMU/caches.
#[repr(C, align(64))]
pub struct SecondaryBootArgs {
    pub mair_el1: u64,
    pub tcr_el1: u64,
    pub ttbr0_el1: u64,
    pub sctlr_el1: u64,
    pub stacks_top: [u64; MAX_WORKERS],
}

const _: () = {
    assert!(offset_of!(SecondaryBootArgs, mair_el1) == 0);
    assert!(offset_of!(SecondaryBootArgs, tcr_el1) == 8);
    assert!(offset_of!(SecondaryBootArgs, ttbr0_el1) == 16);
    assert!(offset_of!(SecondaryBootArgs, sctlr_el1) == 24);
    assert!(offset_of!(SecondaryBootArgs, stacks_top) == 32);
};

impl SecondaryBootArgs {
    pub const fn zeroed() -> Self {
        Self {
            mair_el1: 0,
            tcr_el1: 0,
            ttbr0_el1: 0,
            sctlr_el1: 0,
            stacks_top: [0; MAX_WORKERS],
        }
    }
}

/// Per-CPU hardware telemetry and private wakeup epochs for each online core.
#[repr(align(64))]
pub struct CpuSlot {
    pub online: AtomicBool,
    pub mpidr: AtomicU64,
    pub midr: AtomicU64,
    pub pfr0: AtomicU64,
    pub isar0: AtomicU64,
    pub isar1: AtomicU64,
    target_epoch: AtomicUsize,
    driver_epoch: AtomicUsize,
}

impl CpuSlot {
    pub const fn empty() -> Self {
        Self {
            online: AtomicBool::new(false),
            mpidr: AtomicU64::new(0),
            midr: AtomicU64::new(0),
            pfr0: AtomicU64::new(0),
            isar0: AtomicU64::new(0),
            isar1: AtomicU64::new(0),
            target_epoch: AtomicUsize::new(0),
            driver_epoch: AtomicUsize::new(0),
        }
    }

    pub fn record(&self, mpidr: u64, midr: u64, pfr0: u64, isar0: u64, isar1: u64) {
        self.mpidr.store(mpidr, Ordering::Relaxed);
        self.midr.store(midr, Ordering::Relaxed);
        self.pfr0.store(pfr0, Ordering::Relaxed);
        self.isar0.store(isar0, Ordering::Relaxed);
        self.isar1.store(isar1, Ordering::Relaxed);
        self.online.store(true, Ordering::Release);
    }

    pub fn is_online(&self) -> bool {
        self.online.load(Ordering::Acquire)
    }

    pub fn features(&self) -> CpuFeatures {
        decode_features(
            self.pfr0.load(Ordering::Relaxed),
            self.isar0.load(Ordering::Relaxed),
            self.isar1.load(Ordering::Relaxed),
        )
    }

    pub fn partnum(&self) -> u16 {
        ((self.midr.load(Ordering::Relaxed) >> 4) & 0xfff) as u16
    }

    pub fn cluster_id(&self) -> u8 {
        ((self.mpidr.load(Ordering::Relaxed) >> 8) & 0xff) as u8
    }

    pub fn is_gold(&self) -> bool {
        self.is_online() && (self.partnum() == 0x800 || self.cluster_id() == 1)
    }
}

/// Lock-free hybrid spin-then-`wfe` fork-join worker pool supporting both
/// primary-driven and Gold-cluster-driven execution.
#[repr(align(64))]
pub struct SmpPool {
    pub slots: [CpuSlot; MAX_WORKERS],
    // Fork-join work-stealing channel (owned exclusively by whichever single
    // driver core is currently invoking `run_from_driver`).
    n_tasks: AtomicUsize,
    fn_data: AtomicUsize,
    fn_vtable: AtomicUsize,
    next_task: AtomicUsize,
    done_workers: AtomicUsize,
    // Separate primary -> secondary-driver delegation channel (`exec_on_slot`),
    // completely disjoint from the fork-join channel so a Gold driver core can
    // safely invoke `view_from_driver` on its fellow Gold cores.
    driver_fn_data: AtomicUsize,
    driver_fn_vtable: AtomicUsize,
    driver_done: AtomicBool,
    shutdown: AtomicBool,
}

impl Default for SmpPool {
    fn default() -> Self {
        Self::new()
    }
}

impl SmpPool {
    pub const fn new() -> Self {
        Self {
            slots: [
                CpuSlot::empty(),
                CpuSlot::empty(),
                CpuSlot::empty(),
                CpuSlot::empty(),
                CpuSlot::empty(),
                CpuSlot::empty(),
                CpuSlot::empty(),
                CpuSlot::empty(),
            ],
            n_tasks: AtomicUsize::new(0),
            fn_data: AtomicUsize::new(0),
            fn_vtable: AtomicUsize::new(0),
            next_task: AtomicUsize::new(0),
            done_workers: AtomicUsize::new(0),
            driver_fn_data: AtomicUsize::new(0),
            driver_fn_vtable: AtomicUsize::new(0),
            driver_done: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
        }
    }

    /// Bitmask of all online worker slots (bit 0 = primary).
    pub fn online_mask(&self) -> u32 {
        let mut mask = 0u32;
        for (i, slot) in self.slots.iter().enumerate() {
            if slot.is_online() {
                mask |= 1u32 << i;
            }
        }
        mask
    }

    /// Bitmask of all online Gold cores (`partnum == 0x800` or `cluster_id == 1`),
    /// excluding Silver cores for same-cluster L2-coherent execution.
    pub fn gold_only_mask(&self) -> u32 {
        let mut mask = 0u32;
        for (i, slot) in self.slots.iter().enumerate() {
            if slot.is_gold() {
                mask |= 1u32 << i;
            }
        }
        mask
    }

    /// First online Gold secondary slot (`1..MAX_WORKERS`), if any.
    pub fn first_gold_secondary(&self) -> Option<usize> {
        (1..MAX_WORKERS).find(|&i| self.slots[i].is_gold())
    }

    /// Collect decoded [`CpuFeatures`] for every online slot into `out`,
    /// returning the number of online cores written.
    pub fn collect_online_features(&self, out: &mut [CpuFeatures; MAX_WORKERS]) -> usize {
        let mut n = 0usize;
        for slot in &self.slots {
            if slot.is_online() {
                out[n] = slot.features();
                n += 1;
            }
        }
        n
    }

    /// Create a [`WorkerPool`] view driven by the primary core (slot 0).
    pub fn view(&self, active_mask: u32) -> SmpPoolView<'_> {
        self.view_from_driver(0, active_mask)
    }

    /// Create a [`WorkerPool`] view driven by `driver_slot` (e.g., Gold core 0
    /// inside `exec_on_slot`) and targeting `active_mask` (must include `driver_slot`).
    pub fn view_from_driver(&self, driver_slot: usize, active_mask: u32) -> SmpPoolView<'_> {
        let driver_bit = 1u32 << driver_slot;
        let valid_mask = (active_mask & self.online_mask()) | driver_bit;
        SmpPoolView {
            pool: self,
            driver_slot,
            active_mask: valid_mask,
        }
    }

    /// Synchronously execute `f()` on a specific online secondary core `slot`
    /// (e.g., a 2.208 GHz Gold core). While `f()` executes on `slot`, `slot`
    /// owns the fork-join channel exclusively and may invoke
    /// `self.view_from_driver(slot, gold_mask)` on its sibling Gold cores.
    pub fn exec_on_slot(&self, slot: usize, f: &(dyn Fn() + Sync)) -> bool {
        if slot == 0 || slot >= MAX_WORKERS || !self.slots[slot].is_online() {
            return false;
        }
        // SAFETY: `&dyn Fn() + Sync` is a 2-word fat pointer valid until
        // `driver_done` becomes `true` with Acquire synchronization.
        let [data, vtable]: [usize; 2] = unsafe { core::mem::transmute(f) };
        self.driver_fn_data.store(data, Ordering::Relaxed);
        self.driver_fn_vtable.store(vtable, Ordering::Relaxed);
        self.driver_done.store(false, Ordering::Relaxed);

        self.slots[slot]
            .driver_epoch
            .fetch_add(1, Ordering::Release);
        cpu_send_event();

        wait_until(|| self.driver_done.load(Ordering::Acquire));
        true
    }

    /// Execute `f(0..n_tasks)` driven by `driver_slot` across all online cores
    /// whose bit is set in `active_mask`.
    pub fn run_from_driver(
        &self,
        driver_slot: usize,
        active_mask: u32,
        n_tasks: usize,
        f: &(dyn Fn(usize) + Sync),
    ) {
        if n_tasks == 0 {
            return;
        }
        let driver_bit = 1u32 << driver_slot;
        let mask = (active_mask & self.online_mask()) | driver_bit;
        let peer_mask = mask & !driver_bit;
        if n_tasks == 1 || peer_mask == 0 {
            for i in 0..n_tasks {
                f(i);
            }
            return;
        }

        let expected_workers = peer_mask.count_ones() as usize;

        // SAFETY: `&dyn Fn(usize) + Sync` is a 2-word fat pointer valid until
        // every woken peer increments `done_workers` with Release synchronization.
        let [data, vtable]: [usize; 2] = unsafe { core::mem::transmute(f) };
        self.fn_data.store(data, Ordering::Relaxed);
        self.fn_vtable.store(vtable, Ordering::Relaxed);
        self.n_tasks.store(n_tasks, Ordering::Relaxed);
        self.next_task.store(0, Ordering::Relaxed);
        self.done_workers.store(0, Ordering::Relaxed);

        for slot in 1..MAX_WORKERS {
            if (peer_mask & (1u32 << slot)) != 0 {
                self.slots[slot]
                    .target_epoch
                    .fetch_add(1, Ordering::Release);
            }
        }
        cpu_send_event();

        // Driver core participates in dynamic work-stealing alongside peers.
        loop {
            let idx = self.next_task.fetch_add(1, Ordering::Relaxed);
            if idx >= n_tasks {
                break;
            }
            f(idx);
        }

        // Hybrid spin-then-wfe join barrier.
        wait_until(|| self.done_workers.load(Ordering::Acquire) >= expected_workers);
    }

    /// Worker loop executed by secondary cores (slots `1..MAX_WORKERS`).
    pub fn worker_loop(&self, slot: usize) {
        let mut seen_target = 0usize;
        let mut seen_driver = 0usize;
        loop {
            let mut spins = 0usize;
            loop {
                let cur_target = self.slots[slot].target_epoch.load(Ordering::Acquire);
                if cur_target != seen_target {
                    seen_target = cur_target;
                    let n_tasks = self.n_tasks.load(Ordering::Relaxed);
                    let data = self.fn_data.load(Ordering::Relaxed);
                    let vtable = self.fn_vtable.load(Ordering::Relaxed);
                    // SAFETY: Synchronized via private `target_epoch` Release/Acquire.
                    let f: &(dyn Fn(usize) + Sync) =
                        unsafe { core::mem::transmute([data, vtable]) };
                    loop {
                        let idx = self.next_task.fetch_add(1, Ordering::Relaxed);
                        if idx >= n_tasks {
                            break;
                        }
                        f(idx);
                    }
                    self.done_workers.fetch_add(1, Ordering::Release);
                    cpu_send_event();
                    break;
                }

                let cur_driver = self.slots[slot].driver_epoch.load(Ordering::Acquire);
                if cur_driver != seen_driver {
                    seen_driver = cur_driver;
                    let data = self.driver_fn_data.load(Ordering::Relaxed);
                    let vtable = self.driver_fn_vtable.load(Ordering::Relaxed);
                    // SAFETY: Synchronized via private `driver_epoch` Release/Acquire.
                    let f: &(dyn Fn() + Sync) = unsafe { core::mem::transmute([data, vtable]) };
                    f();
                    self.driver_done.store(true, Ordering::Release);
                    cpu_send_event();
                    break;
                }

                if self.shutdown.load(Ordering::Acquire) {
                    return;
                }

                if spins < HYBRID_SPIN_ITERS {
                    spins += 1;
                    core::hint::spin_loop();
                } else {
                    cpu_wait_event();
                    spins = 0;
                }
            }
        }
    }

    #[cfg(test)]
    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::Release);
        cpu_send_event();
    }
}

/// Borrowed [`WorkerPool`] view driven by `driver_slot` targeting `active_mask`.
#[derive(Clone, Copy)]
pub struct SmpPoolView<'a> {
    pool: &'a SmpPool,
    driver_slot: usize,
    active_mask: u32,
}

impl WorkerPool for SmpPoolView<'_> {
    fn workers(&self) -> usize {
        self.active_mask.count_ones() as usize
    }

    fn run(&self, n_tasks: usize, f: &(dyn Fn(usize) + Sync)) {
        self.pool
            .run_from_driver(self.driver_slot, self.active_mask, n_tasks, f);
    }

    fn run_chunked(
        &self,
        data: &mut [f32],
        chunk_len: usize,
        f: &(dyn Fn(usize, &mut [f32]) + Sync),
    ) {
        assert!(chunk_len > 0, "run_chunked: chunk_len must be > 0");
        let n = data.len() / chunk_len;
        if n <= 1 || self.workers() <= 1 {
            for (i, chunk) in data.chunks_exact_mut(chunk_len).enumerate() {
                f(i, chunk);
            }
            return;
        }
        let base = data.as_mut_ptr() as usize;
        self.run(n, &|i| {
            // SAFETY: Each task `i in 0..n` owns the exclusive disjoint slice
            // `[i * chunk_len, (i + 1) * chunk_len)` within `data`, and
            // `self.run` guarantees Release/Acquire completion before returning.
            let slice = unsafe {
                core::slice::from_raw_parts_mut((base as *mut f32).add(i * chunk_len), chunk_len)
            };
            f(i, slice);
        });
    }

    fn run_chunked_bytes(
        &self,
        data: &mut [u8],
        chunk_len: usize,
        f: &(dyn Fn(usize, &mut [u8]) + Sync),
    ) {
        assert!(chunk_len > 0, "run_chunked_bytes: chunk_len must be > 0");
        let n = data.len() / chunk_len;
        if n <= 1 || self.workers() <= 1 {
            for (i, chunk) in data.chunks_exact_mut(chunk_len).enumerate() {
                f(i, chunk);
            }
            return;
        }
        let base = data.as_mut_ptr() as usize;
        self.run(n, &|i| {
            // SAFETY: Each task `i in 0..n` owns the exclusive disjoint byte
            // slice `[i * chunk_len, (i + 1) * chunk_len)` within `data`.
            let slice = unsafe {
                core::slice::from_raw_parts_mut((base as *mut u8).add(i * chunk_len), chunk_len)
            };
            f(i, slice);
        });
    }
}

#[inline]
fn wait_until(mut ready: impl FnMut() -> bool) {
    let mut spins = 0usize;
    while !ready() {
        if spins < HYBRID_SPIN_ITERS {
            spins += 1;
            core::hint::spin_loop();
        } else {
            cpu_wait_event();
            spins = 0;
        }
    }
}

#[inline]
fn cpu_wait_event() {
    #[cfg(target_arch = "aarch64")]
    // SAFETY: Architected low-power wait-for-event hint; woken by `sev`.
    unsafe {
        core::arch::asm!("wfe", options(nomem, nostack, preserves_flags));
    }
    #[cfg(not(target_arch = "aarch64"))]
    core::hint::spin_loop();
}

#[inline]
fn cpu_send_event() {
    #[cfg(target_arch = "aarch64")]
    // SAFETY: Data barrier + broadcast event to all PEs in Inner-Shareable domain.
    unsafe {
        core::arch::asm!("dsb ish\nsev", options(nostack, preserves_flags));
    }
}

/// Summary returned by bare-metal PSCI 1.0 SMP bring-up.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SmpBringupReport {
    pub psci_version_raw: i64,
    pub dt_cpus_found: usize,
    pub online_count: usize,
    pub gold_online_count: usize,
    pub silver_online_count: usize,
    pub failed_on_calls: usize,
    pub timed_out_cores: usize,
}

#[cfg(target_arch = "aarch64")]
pub mod baremetal {
    use super::*;
    use crate::fdt_smp::{PsciMethod, SmpTopology};
    use crate::mmu::{clean_dcache_to_poc, clean_page_tables_to_poc, MmuReport};
    use crate::timer::read_cntvct_el0;
    use core::arch::{asm, global_asm};
    use core::mem::size_of;
    use core::ptr::{addr_of, addr_of_mut};

    #[unsafe(no_mangle)]
    pub static mut SECONDARY_BOOT_ARGS: SecondaryBootArgs = SecondaryBootArgs::zeroed();

    pub static SMP_POOL: SmpPool = SmpPool::new();

    unsafe extern "C" {
        fn nokia_secondary_entry();
    }

    global_asm!(
        r#"
        .section .text.smp, "ax"
        .global nokia_secondary_entry
    nokia_secondary_entry:
        // x0 = worker slot index (1..MAX_WORKERS-1) passed via PSCI context_id
        mov x19, x0
        adrp x20, SECONDARY_BOOT_ARGS
        add x20, x20, :lo12:SECONDARY_BOOT_ARGS

        // Load dedicated 64 KiB stack top from stacks_top[slot] (offset 32 + slot*8)
        add x1, x20, #32
        ldr x2, [x1, x19, lsl #3]
        mov sp, x2

        // Enable FP/SIMD (CPACR_EL1.FPEN = 0b11)
        mrs x1, cpacr_el1
        orr x1, x1, #(3 << 20)
        msr cpacr_el1, x1
        isb

        // Install exact shared XPU-safe EL1 identity page tables & enable MMU/caches
        ldr x2, [x20, #0]       // mair_el1
        ldr x3, [x20, #8]       // tcr_el1
        ldr x4, [x20, #16]      // ttbr0_el1
        ldr x5, [x20, #24]      // sctlr_el1

        msr mair_el1, x2
        msr tcr_el1, x3
        msr ttbr0_el1, x4
        dsb ish
        isb
        tlbi vmalle1
        ic iallu
        dsb ish
        isb
        msr sctlr_el1, x5
        dsb ish
        isb

        mov x0, x19
        bl nokia_secondary_rust_main
    1:
        wfe
        b 1b
        "#
    );

    #[inline]
    pub fn read_mpidr_affinity() -> u64 {
        let mpidr: u64;
        // SAFETY: `MPIDR_EL1` is readable at EL1 with no side effects.
        unsafe {
            asm!("mrs {}, mpidr_el1", out(reg) mpidr, options(nomem, nostack, preserves_flags));
        }
        mpidr & MPIDR_AFFINITY_MASK
    }

    #[inline]
    pub fn read_core_id_regs() -> (u64, u64, u64, u64) {
        let midr: u64;
        let pfr0: u64;
        let isar0: u64;
        let isar1: u64;
        // SAFETY: Architected read-only EL1 CPU ID registers.
        unsafe {
            asm!("mrs {}, midr_el1", out(reg) midr, options(nomem, nostack, preserves_flags));
            asm!("mrs {}, id_aa64pfr0_el1", out(reg) pfr0, options(nomem, nostack, preserves_flags));
            asm!("mrs {}, id_aa64isar0_el1", out(reg) isar0, options(nomem, nostack, preserves_flags));
            asm!("mrs {}, id_aa64isar1_el1", out(reg) isar1, options(nomem, nostack, preserves_flags));
        }
        (midr, pfr0, isar0, isar1)
    }

    /// Issue a standard SMCCC / PSCI `smc #0` call.
    ///
    /// # Safety
    /// Caller must verify `/psci/method == "smc"` from live FDT before calling.
    pub unsafe fn psci_smc(func_id: u64, arg1: u64, arg2: u64, arg3: u64) -> i64 {
        let ret: i64;
        // SAFETY: Verified PSCI SMC conduit from live FDT.
        unsafe {
            asm!(
                "smc #0",
                inout("x0") func_id => ret,
                in("x1") arg1,
                in("x2") arg2,
                in("x3") arg3,
                clobber_abi("C"),
            );
        }
        ret
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn nokia_secondary_rust_main(slot: usize) -> ! {
        if slot == 0 || slot >= MAX_WORKERS {
            loop {
                cpu_wait_event();
            }
        }
        let mpidr = read_mpidr_affinity();
        let (midr, pfr0, isar0, isar1) = read_core_id_regs();
        SMP_POOL.slots[slot].record(mpidr, midr, pfr0, isar0, isar1);
        cpu_send_event();
        SMP_POOL.worker_loop(slot);
        loop {
            cpu_wait_event();
        }
    }

    /// Bring up secondary CPUs discovered in `topology` via PSCI 1.0 SMC,
    /// placing their dedicated 64 KiB stacks inside upper Bank 1 at
    /// `stacks_region_base` so `.bss` and `image_size` stay compact.
    ///
    /// # Safety
    /// Must be called once on the primary boot core (slot 0) after
    /// `enable_el1_mmu_and_caches`, with `[stacks_region_base,
    /// stacks_region_base + MAX_WORKERS * SECONDARY_STACK_BYTES)` mapped Normal
    /// WB-WA and exclusively owned for secondary stacks.
    pub unsafe fn bring_up_secondaries(
        topology: &SmpTopology,
        mmu: &MmuReport,
        cntfrq_hz: u64,
        stacks_region_base: u64,
    ) -> SmpBringupReport {
        let primary_mpidr = read_mpidr_affinity();
        let (midr, pfr0, isar0, isar1) = read_core_id_regs();
        SMP_POOL.slots[0].record(primary_mpidr, midr, pfr0, isar0, isar1);

        let mut report = SmpBringupReport {
            psci_version_raw: -1,
            dt_cpus_found: topology.cpu_count,
            online_count: 1,
            gold_online_count: usize::from(SMP_POOL.slots[0].is_gold()),
            silver_online_count: usize::from(!SMP_POOL.slots[0].is_gold()),
            failed_on_calls: 0,
            timed_out_cores: 0,
        };

        if !topology.psci_present
            || !topology.psci_v1_or_02
            || topology.psci_method != PsciMethod::Smc
            || topology.cpu_count <= 1
        {
            return report;
        }

        // SAFETY: Verified `/psci/method == "smc"` above.
        let version = unsafe { psci_smc(PSCI_VERSION, 0, 0, 0) };
        report.psci_version_raw = version;
        let major = (version >> 16) & 0xffff;
        if version < 0 || major < 1 {
            return report;
        }

        // SAFETY: Single-core setup; caller guarantees `stacks_region_base` is
        // mapped Normal WB-WA Bank 1 RAM exclusively owned for secondary stacks.
        unsafe {
            let args = &mut *addr_of_mut!(SECONDARY_BOOT_ARGS);
            args.mair_el1 = mmu.mair_el1;
            args.tcr_el1 = mmu.tcr_el1;
            args.ttbr0_el1 = mmu.ttbr0_el1;
            args.sctlr_el1 = mmu.sctlr_el1;
            for slot in 0..MAX_WORKERS {
                let top = stacks_region_base + ((slot + 1) as u64) * (SECONDARY_STACK_BYTES as u64);
                args.stacks_top[slot] = top & !0xf;
            }
            clean_dcache_to_poc(
                addr_of!(SECONDARY_BOOT_ARGS) as usize,
                size_of::<SecondaryBootArgs>(),
            );
            clean_page_tables_to_poc();
        }

        let entry_phys = (nokia_secondary_entry as *const () as usize) as u64;
        let timeout_ticks = (cntfrq_hz / 20).max(1);
        let mut next_slot = 1usize;

        for &target_mpidr in topology.mpidrs() {
            if target_mpidr == primary_mpidr {
                continue;
            }
            if next_slot >= MAX_WORKERS {
                break;
            }
            let slot = next_slot;
            next_slot += 1;

            // SAFETY: Validated PSCI 1.0 SMC, PoC-cleaned boot args & page tables.
            let rc = unsafe { psci_smc(PSCI_CPU_ON_64, target_mpidr, entry_phys, slot as u64) };
            if rc != 0 {
                report.failed_on_calls += 1;
                continue;
            }

            let start = read_cntvct_el0();
            while !SMP_POOL.slots[slot].is_online() {
                if read_cntvct_el0().saturating_sub(start) >= timeout_ticks {
                    break;
                }
                cpu_wait_event();
            }

            if SMP_POOL.slots[slot].is_online() {
                report.online_count += 1;
                if SMP_POOL.slots[slot].is_gold() {
                    report.gold_online_count += 1;
                } else {
                    report.silver_online_count += 1;
                }
            } else {
                report.timed_out_cores += 1;
            }
        }

        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::sync::Arc;
    use std::thread;
    use std::vec;
    use std::vec::Vec;

    #[test]
    fn fork_join_pool_and_gold_cluster_driver_run_every_task_exact_once() {
        let pool = Arc::new(SmpPool::new());
        // Simulate 2 Silver (slots 0, 1) + 4 Gold (slots 2..6).
        pool.slots[0].record(0x0, 0x51af_8014, 0x0100_2222, 0x1_1120, 0);
        pool.slots[1].record(0x1, 0x51af_8014, 0x0100_2222, 0x1_1120, 0);
        pool.slots[2].record(0x100, 0x51af_8004, 0x0100_2222, 0x1_1120, 0);
        pool.slots[3].record(0x101, 0x51af_8004, 0x0100_2222, 0x1_1120, 0);
        pool.slots[4].record(0x102, 0x51af_8004, 0x0100_2222, 0x1_1120, 0);
        pool.slots[5].record(0x103, 0x51af_8004, 0x0100_2222, 0x1_1120, 0);

        assert_eq!(pool.online_mask(), 0b11_1111);
        assert_eq!(pool.gold_only_mask(), 0b11_1100);
        assert_eq!(pool.first_gold_secondary(), Some(2));

        let mut threads = Vec::new();
        for slot in 1..6 {
            let p = Arc::clone(&pool);
            threads.push(thread::spawn(move || p.worker_loop(slot)));
        }

        // 1. Primary-driven stress across 1-core and all-6-core + parallel run_chunked.
        for round in 0..300usize {
            let mask = if round % 2 == 0 {
                0b00_0001
            } else {
                pool.online_mask()
            };
            let view = pool.view(mask);
            let mut out = vec![0.0f32; 128];
            view.run_chunked(&mut out, 8, &|i, chunk| {
                for v in chunk.iter_mut() {
                    *v = (i + 1) as f32;
                }
            });
            for (i, chunk) in out.chunks_exact(8).enumerate() {
                assert!(chunk.iter().all(|&v| v == (i + 1) as f32));
            }
        }

        // 2. Gold-cluster-only execution (`exec_on_slot(2, ...)` driving Gold slots 2..6).
        let gold_driver = pool.first_gold_secondary().unwrap();
        let gold_mask = pool.gold_only_mask();
        let gold_ok = AtomicBool::new(false);
        assert!(pool.exec_on_slot(gold_driver, &|| {
            let gold_view = pool.view_from_driver(gold_driver, gold_mask);
            assert_eq!(gold_view.workers(), 4);
            for _ in 0..300 {
                let mut buf = vec![0u8; 256];
                gold_view.run_chunked_bytes(&mut buf, 16, &|i, chunk| {
                    chunk.fill((i as u8).wrapping_add(1));
                });
                for (i, chunk) in buf.chunks_exact(16).enumerate() {
                    assert!(chunk.iter().all(|&b| b == (i as u8).wrapping_add(1)));
                }
            }
            gold_ok.store(true, Ordering::Release);
        }));
        assert!(gold_ok.load(Ordering::Acquire));

        let mut feats = [CpuFeatures::default(); MAX_WORKERS];
        let count = pool.collect_online_features(&mut feats);
        assert_eq!(count, 6);
        assert!(feats[..count].iter().all(|f| f.neon && !f.dotprod));

        pool.shutdown();
        for t in threads {
            t.join().unwrap();
        }
    }
}
