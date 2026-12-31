#![no_std]
#![forbid(unsafe_code)]

//! Pure validation helpers for an AArch64 Image-style FDT handoff.
//!
//! This crate does not parse an FDT, access physical memory, or describe a
//! Nokia board. A platform parser must first validate the FDT header and
//! decode its memory and reservation properties, then pass those ranges here.
//! The resulting free ranges are only safe relative to the supplied complete
//! reservation set; callers must fail closed if firmware-owned or dynamic
//! reservations could not be resolved.

/// Physical half-open range represented as `(base, base + size)`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PhysicalRange {
    pub base: u64,
    pub size: u64,
}

impl PhysicalRange {
    pub const fn new(base: u64, size: u64) -> Self {
        Self { base, size }
    }

    pub fn end(self) -> Result<u64, ValidationError> {
        if self.size == 0 {
            return Err(ValidationError::ZeroLengthRange);
        }
        self.base
            .checked_add(self.size)
            .ok_or(ValidationError::AddressOverflow)
    }

    pub fn contains(self, other: Self) -> Result<bool, ValidationError> {
        let end = self.end()?;
        let other_end = other.end()?;
        Ok(other.base >= self.base && other_end <= end)
    }
}

/// Values required by the generic AArch64 Linux Image entry convention.
///
/// Applying this convention to a custom kernel is a bootloader contract that
/// must be verified for the target; this type does not assert Nokia support.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PrimaryEntryRegisters {
    pub x0: u64,
    pub x1: u64,
    pub x2: u64,
    pub x3: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FdtPointer(u64);

impl FdtPointer {
    pub const fn address(self) -> u64 {
        self.0
    }
}

/// Check the generic AArch64 Image register handoff: aligned DTB in x0 and
/// zero in x1-x3. This does not validate that the pointer is mapped/readable.
pub fn validate_primary_entry(
    registers: PrimaryEntryRegisters,
) -> Result<FdtPointer, ValidationError> {
    if registers.x0 == 0 || registers.x0 & 7 != 0 {
        return Err(ValidationError::InvalidFdtPointer);
    }
    if registers.x1 != 0 || registers.x2 != 0 || registers.x3 != 0 {
        return Err(ValidationError::ReservedRegisterNonZero);
    }
    Ok(FdtPointer(registers.x0))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValidationError {
    InvalidFdtPointer,
    ReservedRegisterNonZero,
    ZeroLengthRange,
    AddressOverflow,
    UnresolvedReservation,
    NoRamRegions,
    RamNotSortedOrOverlapping,
    BootObjectOutsideRam,
    NoFreeRam,
    OutputTooSmall { needed: usize, available: usize },
}

/// Validated extents occupied by the loaded image and parsed FDT blob.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BootObjects {
    pub kernel_image: PhysicalRange,
    pub fdt_blob: PhysicalRange,
}

/// Why an additional interval must remain unavailable to the allocator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReservationKind {
    FdtMemReserve,
    FdtReservedMemory,
    Framebuffer,
    Firmware,
    BootStack,
    DmaPool,
    UnidentifiedOwner,
}

/// A reservation retains its provenance alongside its physical extent.
/// `range: None` represents an unresolved dynamic or firmware reservation and
/// is rejected instead of being silently ignored.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reservation {
    pub kind: ReservationKind,
    pub range: Option<PhysicalRange>,
}

impl Reservation {
    pub const fn resolved(kind: ReservationKind, range: PhysicalRange) -> Self {
        Self {
            kind,
            range: Some(range),
        }
    }

    pub const fn unresolved(kind: ReservationKind) -> Self {
        Self { kind, range: None }
    }
}

/// Derive free physical RAM from sorted, non-overlapping RAM banks after
/// excluding the image, FDT blob, and all supplied FDT/platform reservations.
///
/// The input RAM banks must be sorted by base. Reservations may be unsorted,
/// overlapping, or outside RAM. The function merges their intersections and
/// writes only after validating all inputs and checking output capacity.
/// It allocates nothing and returns `NoFreeRam` if all reported RAM is owned.
pub fn derive_free_regions(
    ram: &[PhysicalRange],
    fdt_and_platform_reservations: &[Reservation],
    objects: BootObjects,
    output: &mut [PhysicalRange],
) -> Result<usize, ValidationError> {
    validate_inputs(ram, fdt_and_platform_reservations, objects)?;

    let needed = walk_free_regions(ram, fdt_and_platform_reservations, objects, None)?;
    if needed == 0 {
        return Err(ValidationError::NoFreeRam);
    }
    if output.len() < needed {
        return Err(ValidationError::OutputTooSmall {
            needed,
            available: output.len(),
        });
    }

    let written = walk_free_regions(ram, fdt_and_platform_reservations, objects, Some(output))?;
    debug_assert_eq!(written, needed);
    Ok(written)
}

fn validate_inputs(
    ram: &[PhysicalRange],
    reservations: &[Reservation],
    objects: BootObjects,
) -> Result<(), ValidationError> {
    if ram.is_empty() {
        return Err(ValidationError::NoRamRegions);
    }
    let mut previous_end = None;
    for bank in ram {
        let end = bank.end()?;
        if previous_end.is_some_and(|prev| bank.base < prev) {
            return Err(ValidationError::RamNotSortedOrOverlapping);
        }
        previous_end = Some(end);
    }
    for reservation in reservations {
        reservation
            .range
            .ok_or(ValidationError::UnresolvedReservation)?
            .end()?;
    }
    objects.kernel_image.end()?;
    objects.fdt_blob.end()?;
    if !contained_in_any_bank(ram, objects.kernel_image)?
        || !contained_in_any_bank(ram, objects.fdt_blob)?
    {
        return Err(ValidationError::BootObjectOutsideRam);
    }
    Ok(())
}

fn contained_in_any_bank(
    ram: &[PhysicalRange],
    object: PhysicalRange,
) -> Result<bool, ValidationError> {
    for bank in ram {
        if bank.contains(object)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn reservation_at(
    index: usize,
    reservations: &[Reservation],
    objects: BootObjects,
) -> Option<PhysicalRange> {
    match index {
        0 => Some(objects.kernel_image),
        1 => Some(objects.fdt_blob),
        _ => reservations[index - 2].range,
    }
}

fn walk_free_regions(
    ram: &[PhysicalRange],
    reservations: &[Reservation],
    objects: BootObjects,
    mut output: Option<&mut [PhysicalRange]>,
) -> Result<usize, ValidationError> {
    let reservation_count = reservations
        .len()
        .checked_add(2)
        .ok_or(ValidationError::AddressOverflow)?;
    let mut count = 0usize;

    for bank in ram {
        let bank_end = bank.end()?;
        let mut cursor = bank.base;
        while cursor < bank_end {
            // Coalesce every reservation covering the cursor, including
            // overlapping and adjacent intervals. Repeat until the coverage
            // endpoint stops growing.
            let mut covered_end = cursor;
            loop {
                let before = covered_end;
                for index in 0..reservation_count {
                    let range = reservation_at(index, reservations, objects)
                        .ok_or(ValidationError::UnresolvedReservation)?;
                    let end = range.end()?;
                    if range.base <= covered_end && end > covered_end {
                        covered_end = end.min(bank_end);
                    }
                }
                if covered_end == before {
                    break;
                }
            }
            if covered_end > cursor {
                cursor = covered_end;
                continue;
            }

            let mut next_reserved = bank_end;
            for index in 0..reservation_count {
                let range = reservation_at(index, reservations, objects)
                    .ok_or(ValidationError::UnresolvedReservation)?;
                if range.base > cursor && range.base < next_reserved {
                    next_reserved = range.base;
                }
            }

            if next_reserved > cursor {
                if let Some(out) = output.as_deref_mut() {
                    out[count] = PhysicalRange::new(cursor, next_reserved - cursor);
                }
                count = count
                    .checked_add(1)
                    .ok_or(ValidationError::AddressOverflow)?;
            }
            cursor = next_reserved;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAM: [PhysicalRange; 1] = [PhysicalRange::new(0x1000, 0x9000)];
    const OBJECTS: BootObjects = BootObjects {
        kernel_image: PhysicalRange::new(0x2000, 0x2000),
        fdt_blob: PhysicalRange::new(0x4000, 0x1000),
    };

    #[test]
    fn accepts_generic_aarch64_fdt_register_handoff() {
        let pointer = validate_primary_entry(PrimaryEntryRegisters {
            x0: 0x8000,
            x1: 0,
            x2: 0,
            x3: 0,
        })
        .unwrap();
        assert_eq!(pointer.address(), 0x8000);
    }

    #[test]
    fn rejects_null_or_unaligned_dtb_pointer() {
        for x0 in [0, 0x8001] {
            assert_eq!(
                validate_primary_entry(PrimaryEntryRegisters {
                    x0,
                    x1: 0,
                    x2: 0,
                    x3: 0,
                }),
                Err(ValidationError::InvalidFdtPointer)
            );
        }
    }

    #[test]
    fn rejects_nonzero_reserved_argument_registers() {
        for (x1, x2, x3) in [(1, 0, 0), (0, 1, 0), (0, 0, 1)] {
            assert_eq!(
                validate_primary_entry(PrimaryEntryRegisters {
                    x0: 0x8000,
                    x1,
                    x2,
                    x3,
                }),
                Err(ValidationError::ReservedRegisterNonZero)
            );
        }
    }

    #[test]
    fn excludes_image_fdt_and_merged_reservations() {
        let reservations = [
            Reservation::resolved(
                ReservationKind::FdtReservedMemory,
                PhysicalRange::new(0x8000, 0x1000),
            ),
            Reservation::resolved(
                ReservationKind::Firmware,
                PhysicalRange::new(0x3000, 0x3000),
            ),
        ];
        let mut output = [PhysicalRange::default(); 4];
        let count = derive_free_regions(&RAM, &reservations, OBJECTS, &mut output).unwrap();
        assert_eq!(count, 3);
        assert_eq!(
            &output[..count],
            &[
                PhysicalRange::new(0x1000, 0x1000),
                PhysicalRange::new(0x6000, 0x2000),
                PhysicalRange::new(0x9000, 0x1000),
            ]
        );
    }

    #[test]
    fn ignores_reservations_outside_ram_but_validates_their_ranges() {
        let reservations = [Reservation::resolved(
            ReservationKind::UnidentifiedOwner,
            PhysicalRange::new(0x20_000, 0x1000),
        )];
        let mut output = [PhysicalRange::default(); 2];
        let count = derive_free_regions(&RAM, &reservations, OBJECTS, &mut output).unwrap();
        assert_eq!(count, 2);
        assert_eq!(output[0], PhysicalRange::new(0x1000, 0x1000));
        assert_eq!(output[1], PhysicalRange::new(0x5000, 0x5000));
    }

    #[test]
    fn rejects_unsorted_or_overlapping_ram_banks() {
        let unsorted = [
            PhysicalRange::new(0x5000, 0x5000),
            PhysicalRange::new(0x1000, 0x3000),
        ];
        let mut output = [PhysicalRange::default(); 4];
        assert_eq!(
            derive_free_regions(&unsorted, &[], OBJECTS, &mut output),
            Err(ValidationError::RamNotSortedOrOverlapping)
        );

        let overlapping = [
            PhysicalRange::new(0x1000, 0x5000),
            PhysicalRange::new(0x5000, 0x5000),
        ];
        assert_eq!(
            derive_free_regions(&overlapping, &[], OBJECTS, &mut output),
            Err(ValidationError::RamNotSortedOrOverlapping)
        );
    }

    #[test]
    fn rejects_empty_overflowing_or_out_of_ram_ranges() {
        let mut output = [PhysicalRange::default(); 4];
        assert_eq!(
            derive_free_regions(&[], &[], OBJECTS, &mut output),
            Err(ValidationError::NoRamRegions)
        );
        assert_eq!(
            derive_free_regions(
                &[PhysicalRange::new(u64::MAX - 3, 8)],
                &[],
                OBJECTS,
                &mut output,
            ),
            Err(ValidationError::AddressOverflow)
        );
        let outside = BootObjects {
            kernel_image: PhysicalRange::new(0x20_000, 0x1000),
            ..OBJECTS
        };
        assert_eq!(
            derive_free_regions(&RAM, &[], outside, &mut output),
            Err(ValidationError::BootObjectOutsideRam)
        );
    }

    #[test]
    fn output_capacity_failure_does_not_write_partial_results() {
        let mut output = [PhysicalRange::new(0xaaaa, 0xbbbb); 1];
        assert_eq!(
            derive_free_regions(&RAM, &[], OBJECTS, &mut output),
            Err(ValidationError::OutputTooSmall {
                needed: 2,
                available: 1,
            })
        );
        assert_eq!(output[0], PhysicalRange::new(0xaaaa, 0xbbbb));
    }

    #[test]
    fn detects_when_reservations_cover_all_ram() {
        let objects = BootObjects {
            kernel_image: PhysicalRange::new(0x1000, 0x1000),
            fdt_blob: PhysicalRange::new(0x2000, 0x1000),
        };
        let reservations = [Reservation::resolved(
            ReservationKind::Firmware,
            PhysicalRange::new(0x3000, 0x7000),
        )];
        let mut output = [PhysicalRange::default(); 2];
        assert_eq!(
            derive_free_regions(&RAM, &reservations, objects, &mut output),
            Err(ValidationError::NoFreeRam)
        );
    }

    #[test]
    fn fails_closed_on_unresolved_reservation() {
        let reservations = [Reservation::unresolved(ReservationKind::FdtReservedMemory)];
        let mut output = [PhysicalRange::default(); 4];
        assert_eq!(
            derive_free_regions(&RAM, &reservations, OBJECTS, &mut output),
            Err(ValidationError::UnresolvedReservation)
        );
    }

    #[test]
    fn handles_discontiguous_ram_banks_without_cross_bank_free_ranges() {
        let ram = [
            PhysicalRange::new(0x1000, 0x3000),
            PhysicalRange::new(0x8000, 0x4000),
        ];
        let objects = BootObjects {
            kernel_image: PhysicalRange::new(0x1000, 0x1000),
            fdt_blob: PhysicalRange::new(0x8000, 0x1000),
        };
        let reservations = [Reservation::resolved(
            ReservationKind::Firmware,
            PhysicalRange::new(0x3000, 0x6000),
        )];
        let mut output = [PhysicalRange::default(); 4];
        let count = derive_free_regions(&ram, &reservations, objects, &mut output).unwrap();
        assert_eq!(count, 2);
        assert_eq!(output[0], PhysicalRange::new(0x2000, 0x1000));
        assert_eq!(output[1], PhysicalRange::new(0x9000, 0x3000));
    }
}
