#![no_std]
#![forbid(unsafe_code)]

//! Portable memory planning, bounded physical-region allocation, and
//! hardware-independent inference orchestration.
//!
//! `MemoryPlan` and `PhysicalRegionAllocator` track physical address intervals
//! only and do not map or dereference them. A platform may expose returned
//! extents as allocatable memory only after proving the corresponding virtual
//! mapping and ownership.

extern crate alloc;

#[cfg(test)]
extern crate std;

pub mod orchestration;

pub use orchestration::{
    greedy_token, max_abs_diff, run_bounded_session, run_bounded_session_selected, ticks_to_ns,
    ticks_to_us, verify_multistep_parity, verify_reclamation_cycle, FeatureGate, HeapTelemetry,
    MultiStepRun, ParityError, ParityReport, ReclamationError, ReclamationReport, RunError,
    RunTelemetry, SelectedBackend, TimingTelemetry,
};

use arm64_boot_contract::{
    derive_free_regions, BootObjects, PhysicalRange, Reservation, ValidationError,
};
use fdt_memory_map::{
    parse_memory_description_with_policy, DynamicReservationPolicy, FdtMemoryError,
    MAX_RESERVATIONS,
};

pub const MAX_PLATFORM_RESERVATIONS: usize = 32;
pub const MAX_TOTAL_RESERVATIONS: usize = MAX_RESERVATIONS + MAX_PLATFORM_RESERVATIONS;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanError {
    Fdt(FdtMemoryError),
    Validation(ValidationError),
    TooManyPlatformReservations,
}

impl From<FdtMemoryError> for PlanError {
    fn from(value: FdtMemoryError) -> Self {
        Self::Fdt(value)
    }
}

impl From<ValidationError> for PlanError {
    fn from(value: ValidationError) -> Self {
        Self::Validation(value)
    }
}

/// Validated free physical extents derived from one FDT plus platform-owned
/// reservations. The FDT blob and kernel image are always excluded.
#[derive(Clone, Copy, Debug)]
pub struct MemoryPlan<const N: usize> {
    regions: [PhysicalRange; N],
    count: usize,
}

impl<const N: usize> MemoryPlan<N> {
    pub fn from_fdt(
        fdt: &[u8],
        objects: BootObjects,
        platform_reservations: &[Reservation],
    ) -> Result<Self, PlanError> {
        Self::from_fdt_with_policy(
            fdt,
            objects,
            platform_reservations,
            DynamicReservationPolicy::FailClosed,
        )
    }

    pub fn from_fdt_with_policy(
        fdt: &[u8],
        objects: BootObjects,
        platform_reservations: &[Reservation],
        policy: DynamicReservationPolicy,
    ) -> Result<Self, PlanError> {
        if platform_reservations.len() > MAX_PLATFORM_RESERVATIONS {
            return Err(PlanError::TooManyPlatformReservations);
        }
        let description = parse_memory_description_with_policy(fdt, policy)?;
        let fdt_reservations = description.reservations();
        let total = fdt_reservations
            .len()
            .checked_add(platform_reservations.len())
            .ok_or(PlanError::TooManyPlatformReservations)?;
        if total > MAX_TOTAL_RESERVATIONS {
            return Err(PlanError::TooManyPlatformReservations);
        }

        let mut reservations =
            [Reservation::unresolved(arm64_boot_contract::ReservationKind::UnidentifiedOwner);
                MAX_TOTAL_RESERVATIONS];
        reservations[..fdt_reservations.len()].copy_from_slice(fdt_reservations);
        reservations[fdt_reservations.len()..total].copy_from_slice(platform_reservations);

        let mut regions = [PhysicalRange::default(); N];
        let count = derive_free_regions(
            description.ram(),
            &reservations[..total],
            objects,
            &mut regions,
        )?;
        Ok(Self { regions, count })
    }

    pub fn regions(&self) -> &[PhysicalRange] {
        &self.regions[..self.count]
    }

    pub fn into_allocator<const ALLOCS: usize>(
        self,
    ) -> Result<PhysicalRegionAllocator<N, ALLOCS>, AllocatorError> {
        PhysicalRegionAllocator::new(self.regions())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AllocatorError {
    NoRegions,
    InvalidRegion,
    RegionsUnsortedOrOverlapping,
    ZeroSize,
    InvalidAlignment,
    AddressOverflow,
    Exhausted,
    AllocationTableFull,
    FreeRegionTableFull,
    InvalidOrAlreadyReleased,
}

/// Opaque allocation handle. It authorizes exactly one later release.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Allocation {
    slot: usize,
    range: PhysicalRange,
}

impl Allocation {
    pub const fn range(self) -> PhysicalRange {
        self.range
    }
}

/// Fixed-capacity first-fit allocator for physical address extents.
///
/// It validates and tracks interval ownership, alignment, splitting, and
/// release. It does not return a Rust pointer and is not a `GlobalAlloc`
/// implementation; a platform must separately establish a safe mapping.
#[derive(Clone, Debug)]
pub struct PhysicalRegionAllocator<const FREE: usize, const ALLOCS: usize> {
    free: [PhysicalRange; FREE],
    free_count: usize,
    allocations: [Option<PhysicalRange>; ALLOCS],
}

impl<const FREE: usize, const ALLOCS: usize> PhysicalRegionAllocator<FREE, ALLOCS> {
    pub fn new(regions: &[PhysicalRange]) -> Result<Self, AllocatorError> {
        if regions.is_empty() {
            return Err(AllocatorError::NoRegions);
        }
        if regions.len() > FREE {
            return Err(AllocatorError::FreeRegionTableFull);
        }
        let mut previous_end = None;
        for region in regions {
            let end = region.end().map_err(|_| AllocatorError::InvalidRegion)?;
            if previous_end.is_some_and(|value| region.base < value) {
                return Err(AllocatorError::RegionsUnsortedOrOverlapping);
            }
            previous_end = Some(end);
        }
        let mut free = [PhysicalRange::default(); FREE];
        free[..regions.len()].copy_from_slice(regions);
        Ok(Self {
            free,
            free_count: regions.len(),
            allocations: [None; ALLOCS],
        })
    }

    pub fn allocate(&mut self, size: u64, alignment: u64) -> Result<Allocation, AllocatorError> {
        if size == 0 {
            return Err(AllocatorError::ZeroSize);
        }
        if alignment == 0 || !alignment.is_power_of_two() {
            return Err(AllocatorError::InvalidAlignment);
        }
        let slot = self
            .allocations
            .iter()
            .position(Option::is_none)
            .ok_or(AllocatorError::AllocationTableFull)?;

        for index in 0..self.free_count {
            let region = self.free[index];
            let aligned = region
                .base
                .checked_add(alignment - 1)
                .map(|value| value & !(alignment - 1))
                .ok_or(AllocatorError::AddressOverflow)?;
            let end = aligned
                .checked_add(size)
                .ok_or(AllocatorError::AddressOverflow)?;
            let region_end = region.end().map_err(|_| AllocatorError::InvalidRegion)?;
            if end > region_end {
                continue;
            }
            let has_prefix = aligned > region.base;
            let has_suffix = end < region_end;
            let new_count = self.free_count - 1 + usize::from(has_prefix) + usize::from(has_suffix);
            if new_count > FREE {
                return Err(AllocatorError::FreeRegionTableFull);
            }

            for move_index in (index + 1..self.free_count).rev() {
                let destination =
                    move_index + usize::from(has_prefix) + usize::from(has_suffix) - 1;
                self.free[destination] = self.free[move_index];
            }
            let mut insert = index;
            if has_prefix {
                self.free[insert] = PhysicalRange::new(region.base, aligned - region.base);
                insert += 1;
            }
            if has_suffix {
                self.free[insert] = PhysicalRange::new(end, region_end - end);
            }
            self.free_count = new_count;
            let range = PhysicalRange::new(aligned, size);
            self.allocations[slot] = Some(range);
            return Ok(Allocation { slot, range });
        }
        Err(AllocatorError::Exhausted)
    }

    pub fn release(&mut self, allocation: Allocation) -> Result<(), AllocatorError> {
        let Some(active) = self.allocations.get(allocation.slot).copied().flatten() else {
            return Err(AllocatorError::InvalidOrAlreadyReleased);
        };
        if active != allocation.range {
            return Err(AllocatorError::InvalidOrAlreadyReleased);
        }
        let released_end = active.end().map_err(|_| AllocatorError::InvalidRegion)?;
        let insertion =
            self.free[..self.free_count].partition_point(|region| region.base < active.base);
        if insertion > 0 {
            let left_end = self.free[insertion - 1]
                .end()
                .map_err(|_| AllocatorError::InvalidRegion)?;
            if left_end > active.base {
                return Err(AllocatorError::InvalidOrAlreadyReleased);
            }
        }
        if insertion < self.free_count && released_end > self.free[insertion].base {
            return Err(AllocatorError::InvalidOrAlreadyReleased);
        }

        let joins_left = insertion > 0
            && self.free[insertion - 1]
                .end()
                .map_err(|_| AllocatorError::InvalidRegion)?
                == active.base;
        let joins_right = insertion < self.free_count && released_end == self.free[insertion].base;
        match (joins_left, joins_right) {
            (true, true) => {
                let right_end = self.free[insertion]
                    .end()
                    .map_err(|_| AllocatorError::InvalidRegion)?;
                self.free[insertion - 1].size = right_end - self.free[insertion - 1].base;
                self.remove_free(insertion);
            }
            (true, false) => self.free[insertion - 1].size += active.size,
            (false, true) => {
                self.free[insertion].base = active.base;
                self.free[insertion].size += active.size;
            }
            (false, false) => {
                if self.free_count == FREE {
                    return Err(AllocatorError::FreeRegionTableFull);
                }
                for move_index in (insertion..self.free_count).rev() {
                    self.free[move_index + 1] = self.free[move_index];
                }
                self.free[insertion] = active;
                self.free_count += 1;
            }
        }
        self.allocations[allocation.slot] = None;
        Ok(())
    }

    pub fn free_regions(&self) -> &[PhysicalRange] {
        &self.free[..self.free_count]
    }

    fn remove_free(&mut self, index: usize) {
        for move_index in index + 1..self.free_count {
            self.free[move_index - 1] = self.free[move_index];
        }
        self.free_count -= 1;
        self.free[self.free_count] = PhysicalRange::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arm64_boot_contract::ReservationKind;
    use std::vec;
    use std::vec::Vec;

    fn push_u32(bytes: &mut Vec<u8>, value: u32) {
        bytes.extend_from_slice(&value.to_be_bytes());
    }

    fn pad4(bytes: &mut Vec<u8>) {
        while bytes.len() & 3 != 0 {
            bytes.push(0);
        }
    }

    fn begin_node(bytes: &mut Vec<u8>, name: &str) {
        push_u32(bytes, 1);
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
        pad4(bytes);
    }

    fn property(bytes: &mut Vec<u8>, name_offset: u32, data: &[u8]) {
        push_u32(bytes, 3);
        push_u32(bytes, data.len() as u32);
        push_u32(bytes, name_offset);
        bytes.extend_from_slice(data);
        pad4(bytes);
    }

    fn test_fdt() -> Vec<u8> {
        let mut structure = Vec::new();
        begin_node(&mut structure, "");
        property(&mut structure, 0, &2u32.to_be_bytes());
        property(&mut structure, 15, &2u32.to_be_bytes());
        begin_node(&mut structure, "memory@10000000");
        let mut reg = Vec::new();
        for value in [0, 0x1000_0000, 0, 0x0100_0000] {
            push_u32(&mut reg, value);
        }
        property(&mut structure, 27, &reg);
        push_u32(&mut structure, 2);
        push_u32(&mut structure, 2);
        push_u32(&mut structure, 9);

        let strings = b"#address-cells\0#size-cells\0reg\0";
        let reserve_offset = 40usize;
        let structure_offset = reserve_offset + 16;
        let strings_offset = structure_offset + structure.len();
        let total = strings_offset + strings.len();
        let mut fdt = vec![0; 40];
        fdt.extend_from_slice(&[0; 16]);
        fdt.extend_from_slice(&structure);
        fdt.extend_from_slice(strings);
        let header: [u32; 10] = [
            0xd00d_feed,
            total as u32,
            structure_offset as u32,
            strings_offset as u32,
            reserve_offset as u32,
            17,
            16,
            0,
            strings.len() as u32,
            structure.len() as u32,
        ];
        for (index, value) in header.into_iter().enumerate() {
            fdt[index * 4..index * 4 + 4].copy_from_slice(&value.to_be_bytes());
        }
        fdt
    }

    #[test]
    fn allocates_aligned_regions_splits_and_releases() {
        let mut allocator =
            PhysicalRegionAllocator::<4, 4>::new(&[PhysicalRange::new(0x1003, 0x2000)]).unwrap();
        let allocation = allocator.allocate(0x100, 0x100).unwrap();
        assert_eq!(allocation.range(), PhysicalRange::new(0x1100, 0x100));
        assert_eq!(allocator.free_regions().len(), 2);
        allocator.release(allocation).unwrap();
        assert_eq!(
            allocator.free_regions(),
            &[PhysicalRange::new(0x1003, 0x2000)]
        );
        assert_eq!(
            allocator.release(allocation),
            Err(AllocatorError::InvalidOrAlreadyReleased)
        );
    }

    #[test]
    fn rejects_invalid_size_alignment_and_exhaustion() {
        let mut allocator =
            PhysicalRegionAllocator::<2, 1>::new(&[PhysicalRange::new(0x2000, 0x100)]).unwrap();
        assert_eq!(allocator.allocate(0, 1), Err(AllocatorError::ZeroSize));
        assert_eq!(
            allocator.allocate(1, 3),
            Err(AllocatorError::InvalidAlignment)
        );
        allocator.allocate(0x100, 1).unwrap();
        assert_eq!(
            allocator.allocate(1, 1),
            Err(AllocatorError::AllocationTableFull)
        );
    }

    #[test]
    fn rejects_overlapping_or_unsorted_input_regions() {
        assert_eq!(
            PhysicalRegionAllocator::<2, 1>::new(&[
                PhysicalRange::new(0x2000, 0x1000),
                PhysicalRange::new(0x2800, 0x1000),
            ])
            .unwrap_err(),
            AllocatorError::RegionsUnsortedOrOverlapping
        );
    }

    #[test]
    fn release_merges_both_neighbors_at_full_free_table_capacity() {
        let mut allocator =
            PhysicalRegionAllocator::<2, 2>::new(&[PhysicalRange::new(0x1003, 0xffd)]).unwrap();
        let middle = allocator.allocate(0x100, 0x100).unwrap();
        assert_eq!(
            allocator.free_regions(),
            &[
                PhysicalRange::new(0x1003, 0xfd),
                PhysicalRange::new(0x1200, 0xe00),
            ]
        );
        allocator.release(middle).unwrap();
        assert_eq!(
            allocator.free_regions(),
            &[PhysicalRange::new(0x1003, 0xffd)]
        );
    }

    #[test]
    fn runtime_builds_allocator_only_from_fdt_planned_regions() {
        let fdt = test_fdt();
        let objects = BootObjects {
            kernel_image: PhysicalRange::new(0x1001_0000, 0x1_0000),
            fdt_blob: PhysicalRange::new(0x1002_0000, fdt.len() as u64),
        };
        let platform_reservation = Reservation::resolved(
            ReservationKind::Firmware,
            PhysicalRange::new(0x1003_0000, 0x1_0000),
        );
        let plan = MemoryPlan::<8>::from_fdt(&fdt, objects, &[platform_reservation]).unwrap();
        assert_eq!(plan.regions().len(), 3);
        let mut allocator = plan.into_allocator::<4>().unwrap();
        let allocation = allocator.allocate(0x1000, 0x1000).unwrap();
        assert!(plan_or_not_available(
            allocation.range(),
            objects,
            platform_reservation
        ));
    }

    fn plan_or_not_available(
        allocation: PhysicalRange,
        objects: BootObjects,
        reservation: Reservation,
    ) -> bool {
        let allocation_end = allocation.base + allocation.size;
        let overlaps = |range: PhysicalRange| {
            allocation.base < range.base + range.size && range.base < allocation_end
        };
        !overlaps(objects.kernel_image)
            && !overlaps(objects.fdt_blob)
            && !overlaps(reservation.range.unwrap())
    }
}
