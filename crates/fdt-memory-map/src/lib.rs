#![no_std]
#![forbid(unsafe_code)]

//! Bounded parser for the FDT portions needed to plan physical RAM safely.
//!
//! The parser accepts an already accessible byte slice; it never dereferences
//! a physical address. It handles a version-17 FDT header, the memory
//! reservation block, `/memory` `reg` tuples, and static/dynamic children of
//! `/reserved-memory`. A dynamic reservation is returned unresolved so the
//! allocator planner can fail closed until a platform policy resolves it.

#[cfg(test)]
extern crate std;

use arm64_boot_contract::{PhysicalRange, Reservation, ReservationKind};

const FDT_MAGIC: u32 = 0xd00d_feed;
const FDT_HEADER_SIZE: usize = 40;
const FDT_BEGIN_NODE: u32 = 1;
const FDT_END_NODE: u32 = 2;
const FDT_PROP: u32 = 3;
const FDT_NOP: u32 = 4;
const FDT_END: u32 = 9;
const MAX_DEPTH: usize = 24;
pub const MAX_RAM_REGIONS: usize = 16;
pub const MAX_RESERVATIONS: usize = 64;
pub const MAX_DYNAMIC_POOLS: usize = 32;

/// Controls how dynamic `/reserved-memory` children (nodes with `size` and no
/// static `reg`) are handled during parsing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DynamicReservationPolicy {
    /// Default fail-closed mode: every dynamic `/reserved-memory` child emits
    /// `Reservation::unresolved`, causing `derive_free_regions` to reject the
    /// FDT until resolved.
    #[default]
    FailClosed,
    /// Record Linux `shared-dma-pool` + `reusable` (non-`no-map`) dynamic pools
    /// in [`MemoryDescription::reusable_dynamic_pools`] without emitting an
    /// unresolved reservation. Any dynamic child lacking `shared-dma-pool`,
    /// lacking `reusable`, or marked `no-map` still fails closed.
    IgnoreReusableSharedDmaPool,
}

/// Inspectable metadata for a skipped Linux `shared-dma-pool` + `reusable`
/// dynamic `/reserved-memory` node.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DynamicPoolInfo {
    pub size: u64,
    pub alignment: Option<u64>,
    pub alloc_range: Option<PhysicalRange>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FdtMemoryError {
    Truncated,
    BadMagic,
    UnsupportedVersion,
    BadBlockBounds,
    MalformedStructure,
    MissingRoot,
    TrailingStructureData,
    MissingReservedRanges,
    UnsupportedCellWidth,
    BadCellTuple,
    InvalidRange,
    TooDeep,
    TooManyRamRegions,
    TooManyReservations,
    TooManyDynamicPools,
    NoRamRegions,
    RamNotSortedOrOverlapping,
}

#[derive(Clone, Copy, Debug)]
pub struct MemoryDescription {
    ram: [PhysicalRange; MAX_RAM_REGIONS],
    ram_count: usize,
    reservations: [Reservation; MAX_RESERVATIONS],
    reservation_count: usize,
    reusable_dynamic_pools: [DynamicPoolInfo; MAX_DYNAMIC_POOLS],
    reusable_dynamic_pool_count: usize,
    initrd: Option<PhysicalRange>,
}

impl MemoryDescription {
    const fn empty() -> Self {
        Self {
            ram: [PhysicalRange::new(0, 0); MAX_RAM_REGIONS],
            ram_count: 0,
            reservations: [Reservation::unresolved(ReservationKind::UnidentifiedOwner);
                MAX_RESERVATIONS],
            reservation_count: 0,
            reusable_dynamic_pools: [DynamicPoolInfo {
                size: 0,
                alignment: None,
                alloc_range: None,
            }; MAX_DYNAMIC_POOLS],
            reusable_dynamic_pool_count: 0,
            initrd: None,
        }
    }

    pub fn ram(&self) -> &[PhysicalRange] {
        &self.ram[..self.ram_count]
    }

    pub fn reservations(&self) -> &[Reservation] {
        &self.reservations[..self.reservation_count]
    }

    pub fn reusable_dynamic_pools(&self) -> &[DynamicPoolInfo] {
        &self.reusable_dynamic_pools[..self.reusable_dynamic_pool_count]
    }

    pub fn initrd(&self) -> Option<PhysicalRange> {
        self.initrd
    }

    fn push_ram(&mut self, range: PhysicalRange) -> Result<(), FdtMemoryError> {
        range.end().map_err(|_| FdtMemoryError::InvalidRange)?;
        if self.ram_count == self.ram.len() {
            return Err(FdtMemoryError::TooManyRamRegions);
        }
        self.ram[self.ram_count] = range;
        self.ram_count += 1;
        Ok(())
    }

    fn push_reservation(&mut self, reservation: Reservation) -> Result<(), FdtMemoryError> {
        if let Some(range) = reservation.range {
            range.end().map_err(|_| FdtMemoryError::InvalidRange)?;
        }
        if self.reservation_count == self.reservations.len() {
            return Err(FdtMemoryError::TooManyReservations);
        }
        self.reservations[self.reservation_count] = reservation;
        self.reservation_count += 1;
        Ok(())
    }

    fn push_reusable_dynamic_pool(&mut self, pool: DynamicPoolInfo) -> Result<(), FdtMemoryError> {
        if self.reusable_dynamic_pool_count == self.reusable_dynamic_pools.len() {
            return Err(FdtMemoryError::TooManyDynamicPools);
        }
        self.reusable_dynamic_pools[self.reusable_dynamic_pool_count] = pool;
        self.reusable_dynamic_pool_count += 1;
        Ok(())
    }

    fn sort_and_validate_ram(&mut self) -> Result<(), FdtMemoryError> {
        if self.ram_count == 0 {
            return Err(FdtMemoryError::NoRamRegions);
        }
        for i in 1..self.ram_count {
            let mut j = i;
            while j > 0 && self.ram[j].base < self.ram[j - 1].base {
                self.ram.swap(j, j - 1);
                j -= 1;
            }
        }
        for pair in self.ram[..self.ram_count].windows(2) {
            let previous_end = pair[0].end().map_err(|_| FdtMemoryError::InvalidRange)?;
            if pair[1].base < previous_end {
                return Err(FdtMemoryError::RamNotSortedOrOverlapping);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Node<'a> {
    address_cells: u32,
    size_cells: u32,
    reg_address_cells: u32,
    reg_size_cells: u32,
    is_memory: bool,
    is_root_child: bool,
    is_root: bool,
    is_chosen: bool,
    is_reserved_parent: bool,
    is_reserved_child: bool,
    device_type_memory: bool,
    reg: Option<&'a [u8]>,
    dynamic_size: Option<&'a [u8]>,
    dynamic_alignment: Option<&'a [u8]>,
    dynamic_alloc_ranges: Option<&'a [u8]>,
    compatible_shared_dma_pool: bool,
    is_reusable: bool,
    is_no_map: bool,
    initrd_start: Option<&'a [u8]>,
    initrd_end: Option<&'a [u8]>,
    has_ranges: bool,
    ranges_empty: bool,
    saw_child: bool,
}

impl Node<'_> {
    const fn empty() -> Self {
        Self {
            address_cells: 2,
            size_cells: 1,
            reg_address_cells: 2,
            reg_size_cells: 1,
            is_memory: false,
            is_root_child: false,
            is_root: false,
            is_chosen: false,
            is_reserved_parent: false,
            is_reserved_child: false,
            device_type_memory: false,
            reg: None,
            dynamic_size: None,
            dynamic_alignment: None,
            dynamic_alloc_ranges: None,
            compatible_shared_dma_pool: false,
            is_reusable: false,
            is_no_map: false,
            initrd_start: None,
            initrd_end: None,
            has_ranges: false,
            ranges_empty: false,
            saw_child: false,
        }
    }
}

/// Parse and validate RAM and reservation metadata from one FDT blob using the
/// default fail-closed dynamic-reservation policy.
pub fn parse_memory_description(bytes: &[u8]) -> Result<MemoryDescription, FdtMemoryError> {
    parse_memory_description_with_policy(bytes, DynamicReservationPolicy::FailClosed)
}

/// Parse and validate RAM and reservation metadata from one FDT blob with an
/// explicit policy for Linux `shared-dma-pool` + `reusable` dynamic children.
pub fn parse_memory_description_with_policy(
    bytes: &[u8],
    policy: DynamicReservationPolicy,
) -> Result<MemoryDescription, FdtMemoryError> {
    let header = Header::parse(bytes)?;
    let mut description = MemoryDescription::empty();
    let memreserve_end = parse_memreserve(bytes, header, &mut description)?;
    let strings_end = header
        .strings
        .checked_add(header.strings_size)
        .ok_or(FdtMemoryError::BadBlockBounds)?;
    if header.memreserve < strings_end && header.strings < memreserve_end {
        return Err(FdtMemoryError::BadBlockBounds);
    }
    parse_structure(bytes, header, policy, &mut description)?;
    description.sort_and_validate_ram()?;
    Ok(description)
}

#[derive(Clone, Copy)]
struct Header {
    total_size: usize,
    structure: usize,
    structure_size: usize,
    strings: usize,
    strings_size: usize,
    memreserve: usize,
}

impl Header {
    fn parse(bytes: &[u8]) -> Result<Self, FdtMemoryError> {
        if bytes.len() < FDT_HEADER_SIZE {
            return Err(FdtMemoryError::Truncated);
        }
        if read_be32(bytes, 0)? != FDT_MAGIC {
            return Err(FdtMemoryError::BadMagic);
        }
        let total_size = read_be32(bytes, 4)? as usize;
        let structure = read_be32(bytes, 8)? as usize;
        let strings = read_be32(bytes, 12)? as usize;
        let memreserve = read_be32(bytes, 16)? as usize;
        let version = read_be32(bytes, 20)?;
        let last_compatible = read_be32(bytes, 24)?;
        let strings_size = read_be32(bytes, 32)? as usize;
        let structure_size = read_be32(bytes, 36)? as usize;
        if version < 17 || last_compatible > 17 {
            return Err(FdtMemoryError::UnsupportedVersion);
        }
        if total_size < FDT_HEADER_SIZE || total_size > bytes.len() {
            return Err(FdtMemoryError::Truncated);
        }
        if structure & 3 != 0 || memreserve & 7 != 0 {
            return Err(FdtMemoryError::BadBlockBounds);
        }
        checked_block(structure, structure_size, total_size)?;
        checked_block(strings, strings_size, total_size)?;
        let structure_end = structure
            .checked_add(structure_size)
            .ok_or(FdtMemoryError::BadBlockBounds)?;
        let strings_end = strings
            .checked_add(strings_size)
            .ok_or(FdtMemoryError::BadBlockBounds)?;
        if structure < strings_end && strings < structure_end {
            return Err(FdtMemoryError::BadBlockBounds);
        }
        if memreserve < FDT_HEADER_SIZE || memreserve >= total_size {
            return Err(FdtMemoryError::BadBlockBounds);
        }
        Ok(Self {
            total_size,
            structure,
            structure_size,
            strings,
            strings_size,
            memreserve,
        })
    }
}

fn checked_block(offset: usize, size: usize, total: usize) -> Result<(), FdtMemoryError> {
    let end = offset
        .checked_add(size)
        .ok_or(FdtMemoryError::BadBlockBounds)?;
    if offset < FDT_HEADER_SIZE || end > total {
        return Err(FdtMemoryError::BadBlockBounds);
    }
    Ok(())
}

fn parse_memreserve(
    bytes: &[u8],
    header: Header,
    output: &mut MemoryDescription,
) -> Result<usize, FdtMemoryError> {
    let mut cursor = header.memreserve;
    loop {
        let end = cursor
            .checked_add(16)
            .ok_or(FdtMemoryError::BadBlockBounds)?;
        if end > header.total_size || end > header.structure {
            return Err(FdtMemoryError::Truncated);
        }
        let base = read_be64(bytes, cursor)?;
        let size = read_be64(bytes, cursor + 8)?;
        cursor = end;
        if base == 0 && size == 0 {
            return Ok(cursor);
        }
        output.push_reservation(Reservation::resolved(
            ReservationKind::FdtMemReserve,
            PhysicalRange::new(base, size),
        ))?;
    }
}

fn parse_structure(
    bytes: &[u8],
    header: Header,
    policy: DynamicReservationPolicy,
    output: &mut MemoryDescription,
) -> Result<(), FdtMemoryError> {
    let struct_end = header.structure + header.structure_size;
    let structure = &bytes[header.structure..struct_end];
    let strings = &bytes[header.strings..header.strings + header.strings_size];
    let mut nodes = [Node::empty(); MAX_DEPTH];
    let mut depth = 0usize;
    let mut cursor = 0usize;
    let mut saw_root = false;
    let mut saw_end = false;

    while cursor < structure.len() {
        let token = read_be32(structure, cursor)?;
        cursor += 4;
        match token {
            FDT_BEGIN_NODE => {
                if depth == MAX_DEPTH {
                    return Err(FdtMemoryError::TooDeep);
                }
                if depth == 0 {
                    if saw_root {
                        return Err(FdtMemoryError::MalformedStructure);
                    }
                    saw_root = true;
                }
                let name = read_cstr_aligned(structure, &mut cursor)?;
                let parent = if depth == 0 {
                    Node::empty()
                } else {
                    nodes[depth - 1].saw_child = true;
                    nodes[depth - 1]
                };
                let node = Node {
                    address_cells: parent.address_cells,
                    size_cells: parent.size_cells,
                    reg_address_cells: parent.address_cells,
                    reg_size_cells: parent.size_cells,
                    is_memory: depth == 1 && (name == b"memory" || name.starts_with(b"memory@")),
                    is_root_child: depth == 1,
                    is_root: depth == 0,
                    is_chosen: depth == 1 && name == b"chosen",
                    is_reserved_parent: depth == 1 && name == b"reserved-memory",
                    is_reserved_child: parent.is_reserved_parent,
                    ..Node::empty()
                };
                nodes[depth] = node;
                depth += 1;
            }
            FDT_END_NODE => {
                if depth == 0 {
                    return Err(FdtMemoryError::MalformedStructure);
                }
                let node = nodes[depth - 1];
                finish_node(node, policy, output)?;
                depth -= 1;
            }
            FDT_PROP => {
                if depth == 0 {
                    return Err(FdtMemoryError::MalformedStructure);
                }
                if nodes[depth - 1].saw_child {
                    return Err(FdtMemoryError::MalformedStructure);
                }
                let length = read_be32(structure, cursor)? as usize;
                let name_offset = read_be32(structure, cursor + 4)? as usize;
                cursor = cursor.checked_add(8).ok_or(FdtMemoryError::Truncated)?;
                let data_end = cursor
                    .checked_add(length)
                    .ok_or(FdtMemoryError::Truncated)?;
                let data = structure
                    .get(cursor..data_end)
                    .ok_or(FdtMemoryError::Truncated)?;
                cursor = align4(data_end)?;
                if cursor > structure.len() {
                    return Err(FdtMemoryError::Truncated);
                }
                let name = string_at(strings, name_offset)?;
                apply_property(&mut nodes[depth - 1], name, data)?;
            }
            FDT_NOP => {}
            FDT_END => {
                if depth != 0 || !saw_root {
                    return Err(FdtMemoryError::MalformedStructure);
                }
                saw_end = true;
                if cursor != structure.len() {
                    return Err(FdtMemoryError::TrailingStructureData);
                }
                break;
            }
            _ => return Err(FdtMemoryError::MalformedStructure),
        }
    }
    if !saw_end || depth != 0 {
        return Err(FdtMemoryError::MalformedStructure);
    }
    if !saw_root {
        return Err(FdtMemoryError::MissingRoot);
    }
    Ok(())
}

fn apply_property<'a>(
    node: &mut Node<'a>,
    name: &[u8],
    data: &'a [u8],
) -> Result<(), FdtMemoryError> {
    match name {
        b"#address-cells" if node.is_root || node.is_reserved_parent => {
            node.address_cells = one_cell(data)?
        }
        b"#size-cells" if node.is_root || node.is_reserved_parent => {
            node.size_cells = one_cell(data)?
        }
        b"reg" => node.reg = Some(data),
        b"size" => node.dynamic_size = Some(data),
        b"alignment" if node.is_reserved_child => node.dynamic_alignment = Some(data),
        b"alloc-ranges" if node.is_reserved_child => node.dynamic_alloc_ranges = Some(data),
        b"compatible" if node.is_reserved_child => {
            node.compatible_shared_dma_pool = string_list_contains(data, b"shared-dma-pool");
        }
        b"reusable" if node.is_reserved_child => node.is_reusable = data.is_empty(),
        b"no-map" if node.is_reserved_child => node.is_no_map = data.is_empty(),
        b"linux,initrd-start" if node.is_chosen => node.initrd_start = Some(data),
        b"linux,initrd-end" if node.is_chosen => node.initrd_end = Some(data),
        b"ranges" => {
            node.has_ranges = true;
            node.ranges_empty = data.is_empty();
        }
        b"device_type" => node.device_type_memory = nul_string_is(data, b"memory"),
        _ => {}
    }
    Ok(())
}

fn finish_node(
    node: Node<'_>,
    policy: DynamicReservationPolicy,
    output: &mut MemoryDescription,
) -> Result<(), FdtMemoryError> {
    if node.is_reserved_parent && (!node.has_ranges || !node.ranges_empty) {
        return Err(FdtMemoryError::MissingReservedRanges);
    }
    if node.is_memory || (node.is_root_child && node.device_type_memory) {
        let reg = node.reg.ok_or(FdtMemoryError::BadCellTuple)?;
        for range in decode_reg(reg, node.reg_address_cells, node.reg_size_cells)? {
            output.push_ram(range)?;
        }
    }
    if node.is_chosen {
        match (node.initrd_start, node.initrd_end) {
            (Some(start_bytes), Some(end_bytes)) => {
                let start = decode_cells(start_bytes)?;
                let end = decode_cells(end_bytes)?;
                if end <= start {
                    return Err(FdtMemoryError::InvalidRange);
                }
                let range = PhysicalRange::new(start, end - start);
                range.end().map_err(|_| FdtMemoryError::InvalidRange)?;
                output.initrd = Some(range);
            }
            (None, None) => {}
            _ => return Err(FdtMemoryError::BadCellTuple),
        }
    }
    if node.is_reserved_child {
        if let Some(reg) = node.reg {
            for range in decode_reg(reg, node.reg_address_cells, node.reg_size_cells)? {
                output.push_reservation(Reservation::resolved(
                    ReservationKind::FdtReservedMemory,
                    range,
                ))?;
            }
        } else if let Some(size) = node.dynamic_size {
            let size_cells = usize::try_from(node.reg_size_cells)
                .map_err(|_| FdtMemoryError::UnsupportedCellWidth)?;
            if !matches!(size_cells, 1 | 2) || size.len() != size_cells * 4 {
                return Err(FdtMemoryError::BadCellTuple);
            }
            let size_val = decode_cells(size)?;
            if size_val == 0 {
                return Err(FdtMemoryError::InvalidRange);
            }
            let reusable_cma =
                node.compatible_shared_dma_pool && node.is_reusable && !node.is_no_map;
            if policy == DynamicReservationPolicy::IgnoreReusableSharedDmaPool && reusable_cma {
                let alignment = match node.dynamic_alignment {
                    Some(align_bytes) => {
                        if align_bytes.len() != size_cells * 4 {
                            return Err(FdtMemoryError::BadCellTuple);
                        }
                        Some(decode_cells(align_bytes)?)
                    }
                    None => None,
                };
                let alloc_range = match node.dynamic_alloc_ranges {
                    Some(range_bytes) => {
                        let mut iter =
                            decode_reg(range_bytes, node.reg_address_cells, node.reg_size_cells)?;
                        let first = iter.next();
                        if let Some(r) = first {
                            r.end().map_err(|_| FdtMemoryError::InvalidRange)?;
                        }
                        first
                    }
                    None => None,
                };
                output.push_reusable_dynamic_pool(DynamicPoolInfo {
                    size: size_val,
                    alignment,
                    alloc_range,
                })?;
            } else {
                output.push_reservation(Reservation::unresolved(
                    ReservationKind::FdtReservedMemory,
                ))?;
            }
        } else {
            return Err(FdtMemoryError::BadCellTuple);
        }
    }
    Ok(())
}

fn string_list_contains(data: &[u8], needle: &[u8]) -> bool {
    if data.is_empty() || *data.last().unwrap_or(&1) != 0 {
        return false;
    }
    data.split(|&b| b == 0).any(|entry| entry == needle)
}

fn decode_reg(
    data: &[u8],
    address_cells: u32,
    size_cells: u32,
) -> Result<impl Iterator<Item = PhysicalRange> + '_, FdtMemoryError> {
    let address_cells =
        usize::try_from(address_cells).map_err(|_| FdtMemoryError::UnsupportedCellWidth)?;
    let size_cells =
        usize::try_from(size_cells).map_err(|_| FdtMemoryError::UnsupportedCellWidth)?;
    if !matches!(address_cells, 1 | 2) || !matches!(size_cells, 1 | 2) {
        return Err(FdtMemoryError::UnsupportedCellWidth);
    }
    let tuple_cells = address_cells + size_cells;
    let tuple_bytes = tuple_cells * 4;
    if data.is_empty() || !data.len().is_multiple_of(tuple_bytes) {
        return Err(FdtMemoryError::BadCellTuple);
    }
    Ok(data.chunks_exact(tuple_bytes).map(move |tuple| {
        // Tuple widths and tuple length were checked before constructing this
        // iterator, so both slices are exactly 4 or 8 bytes.
        let base = decode_cells_validated(&tuple[..address_cells * 4]);
        let size = decode_cells_validated(&tuple[address_cells * 4..]);
        PhysicalRange::new(base, size)
    }))
}

fn decode_cells_validated(data: &[u8]) -> u64 {
    match data.len() {
        4 => u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as u64,
        8 => u64::from_be_bytes([
            data[0], data[1], data[2], data[3], data[4], data[5], data[6], data[7],
        ]),
        _ => unreachable!("validated FDT cell tuple width"),
    }
}

fn one_cell(data: &[u8]) -> Result<u32, FdtMemoryError> {
    if data.len() != 4 {
        return Err(FdtMemoryError::BadCellTuple);
    }
    let value = read_be32(data, 0)?;
    if !matches!(value, 1 | 2) {
        return Err(FdtMemoryError::UnsupportedCellWidth);
    }
    Ok(value)
}

fn decode_cells(data: &[u8]) -> Result<u64, FdtMemoryError> {
    match data.len() {
        4 => Ok(read_be32(data, 0)? as u64),
        8 => Ok(read_be64(data, 0)?),
        _ => Err(FdtMemoryError::BadCellTuple),
    }
}

fn string_at(strings: &[u8], offset: usize) -> Result<&[u8], FdtMemoryError> {
    let remaining = strings
        .get(offset..)
        .ok_or(FdtMemoryError::BadBlockBounds)?;
    let length = remaining
        .iter()
        .position(|byte| *byte == 0)
        .ok_or(FdtMemoryError::BadBlockBounds)?;
    Ok(&remaining[..length])
}

fn read_cstr_aligned<'a>(bytes: &'a [u8], cursor: &mut usize) -> Result<&'a [u8], FdtMemoryError> {
    let remaining = bytes.get(*cursor..).ok_or(FdtMemoryError::Truncated)?;
    let length = remaining
        .iter()
        .position(|byte| *byte == 0)
        .ok_or(FdtMemoryError::Truncated)?;
    let value = &remaining[..length];
    *cursor = align4(
        cursor
            .checked_add(length + 1)
            .ok_or(FdtMemoryError::Truncated)?,
    )?;
    if *cursor > bytes.len() {
        return Err(FdtMemoryError::Truncated);
    }
    Ok(value)
}

fn align4(value: usize) -> Result<usize, FdtMemoryError> {
    value
        .checked_add(3)
        .map(|aligned| aligned & !3)
        .ok_or(FdtMemoryError::Truncated)
}

fn nul_string_is(data: &[u8], value: &[u8]) -> bool {
    data.strip_suffix(&[0]) == Some(value)
}

fn read_be32(bytes: &[u8], offset: usize) -> Result<u32, FdtMemoryError> {
    let bytes = bytes
        .get(offset..offset.checked_add(4).ok_or(FdtMemoryError::Truncated)?)
        .ok_or(FdtMemoryError::Truncated)?;
    Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_be64(bytes: &[u8], offset: usize) -> Result<u64, FdtMemoryError> {
    let bytes = bytes
        .get(offset..offset.checked_add(8).ok_or(FdtMemoryError::Truncated)?)
        .ok_or(FdtMemoryError::Truncated)?;
    Ok(u64::from_be_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use arm64_boot_contract::{derive_free_regions, BootObjects};
    use std::vec;
    use std::vec::Vec;

    fn push_u32(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_be_bytes());
    }

    fn push_u64(out: &mut Vec<u8>, value: u64) {
        out.extend_from_slice(&value.to_be_bytes());
    }

    fn pad4(out: &mut Vec<u8>) {
        while out.len() & 3 != 0 {
            out.push(0);
        }
    }

    fn begin_node(structure: &mut Vec<u8>, name: &str) {
        push_u32(structure, FDT_BEGIN_NODE);
        structure.extend_from_slice(name.as_bytes());
        structure.push(0);
        pad4(structure);
    }

    fn end_node(structure: &mut Vec<u8>) {
        push_u32(structure, FDT_END_NODE);
    }

    fn property(structure: &mut Vec<u8>, name_offset: u32, data: &[u8]) {
        push_u32(structure, FDT_PROP);
        push_u32(structure, data.len() as u32);
        push_u32(structure, name_offset);
        structure.extend_from_slice(data);
        pad4(structure);
    }

    fn names() -> Vec<u8> {
        let mut strings = Vec::new();
        for value in [
            "#address-cells",
            "#size-cells",
            "ranges",
            "reg",
            "size",
            "linux,initrd-start",
            "linux,initrd-end",
            "compatible",
            "reusable",
            "no-map",
            "alignment",
            "alloc-ranges",
        ] {
            strings.extend_from_slice(value.as_bytes());
            strings.push(0);
        }
        strings
    }

    fn name_offset(name: &str) -> u32 {
        match name {
            "#address-cells" => 0,
            "#size-cells" => 15,
            "ranges" => 27,
            "reg" => 34,
            "size" => 38,
            "linux,initrd-start" => 43,
            "linux,initrd-end" => 62,
            "compatible" => 79,
            "reusable" => 90,
            "no-map" => 99,
            "alignment" => 106,
            "alloc-ranges" => 116,
            _ => panic!("unknown property name"),
        }
    }

    fn u32_data(value: u32) -> [u8; 4] {
        value.to_be_bytes()
    }

    fn build_fdt(structure: Vec<u8>, reserve: &[(u64, u64)]) -> Vec<u8> {
        let strings = names();
        let mut memreserve = Vec::new();
        for &(base, size) in reserve {
            push_u64(&mut memreserve, base);
            push_u64(&mut memreserve, size);
        }
        push_u64(&mut memreserve, 0);
        push_u64(&mut memreserve, 0);

        let memreserve_offset = FDT_HEADER_SIZE;
        let structure_offset = (memreserve_offset + memreserve.len() + 3) & !3;
        let strings_offset = structure_offset + structure.len();
        let total_size = strings_offset + strings.len();
        let mut fdt = vec![0; FDT_HEADER_SIZE];
        fdt.extend_from_slice(&memreserve);
        fdt.resize(structure_offset, 0);
        fdt.extend_from_slice(&structure);
        fdt.extend_from_slice(&strings);
        let fields: [u32; 10] = [
            FDT_MAGIC,
            total_size as u32,
            structure_offset as u32,
            strings_offset as u32,
            memreserve_offset as u32,
            17,
            16,
            0,
            strings.len() as u32,
            structure.len() as u32,
        ];
        for (index, field) in fields.into_iter().enumerate() {
            let start = index * 4;
            fdt[start..start + 4].copy_from_slice(&field.to_be_bytes());
        }
        fdt
    }

    fn valid_structure(dynamic_reserved: bool) -> Vec<u8> {
        let mut structure = Vec::new();
        begin_node(&mut structure, "");
        property(&mut structure, name_offset("#address-cells"), &u32_data(2));
        property(&mut structure, name_offset("#size-cells"), &u32_data(2));

        begin_node(&mut structure, "memory@10000000");
        let mut reg = Vec::new();
        for value in [0, 0x1000_0000, 0, 0x0200_0000] {
            push_u32(&mut reg, value);
        }
        property(&mut structure, name_offset("reg"), &reg);
        end_node(&mut structure);

        begin_node(&mut structure, "reserved-memory");
        property(&mut structure, name_offset("#address-cells"), &u32_data(2));
        property(&mut structure, name_offset("#size-cells"), &u32_data(2));
        property(&mut structure, name_offset("ranges"), &[]);
        begin_node(&mut structure, "firmware@10100000");
        if dynamic_reserved {
            let mut size = Vec::new();
            push_u32(&mut size, 0);
            push_u32(&mut size, 0x0010_0000);
            property(&mut structure, name_offset("size"), &size);
        } else {
            let mut reserved = Vec::new();
            for value in [0, 0x1010_0000, 0, 0x0010_0000] {
                push_u32(&mut reserved, value);
            }
            property(&mut structure, name_offset("reg"), &reserved);
        }
        end_node(&mut structure);
        end_node(&mut structure);
        end_node(&mut structure);
        push_u32(&mut structure, FDT_END);
        structure
    }

    #[test]
    fn parses_memory_static_reservations_and_memreserve() {
        let bytes = build_fdt(valid_structure(false), &[(0x1000_0000, 0x1000)]);
        let description = parse_memory_description(&bytes).unwrap();
        assert_eq!(
            description.ram(),
            &[PhysicalRange::new(0x1000_0000, 0x0200_0000)]
        );
        assert_eq!(description.reservations().len(), 2);
        assert_eq!(
            description.reservations()[0],
            Reservation::resolved(
                ReservationKind::FdtMemReserve,
                PhysicalRange::new(0x1000_0000, 0x1000)
            )
        );
        assert_eq!(
            description.reservations()[1],
            Reservation::resolved(
                ReservationKind::FdtReservedMemory,
                PhysicalRange::new(0x1010_0000, 0x0010_0000)
            )
        );
    }

    #[test]
    fn represents_dynamic_reserved_memory_as_unresolved() {
        let bytes = build_fdt(valid_structure(true), &[]);
        let description = parse_memory_description(&bytes).unwrap();
        assert_eq!(description.reservations().len(), 1);
        assert_eq!(
            description.reservations()[0],
            Reservation::unresolved(ReservationKind::FdtReservedMemory)
        );
        let objects = BootObjects {
            kernel_image: PhysicalRange::new(0x1002_0000, 0x20_000),
            fdt_blob: PhysicalRange::new(0x1001_0000, bytes.len() as u64),
        };
        let mut output = [PhysicalRange::default(); 8];
        assert_eq!(
            derive_free_regions(
                description.ram(),
                description.reservations(),
                objects,
                &mut output,
            ),
            Err(arm64_boot_contract::ValidationError::UnresolvedReservation)
        );
    }

    #[test]
    fn rejects_truncated_or_bad_magic_blobs() {
        assert_eq!(
            parse_memory_description(&[0; 20]).unwrap_err(),
            FdtMemoryError::Truncated
        );
        let mut bytes = build_fdt(valid_structure(false), &[]);
        bytes[0] = 0;
        assert_eq!(
            parse_memory_description(&bytes).unwrap_err(),
            FdtMemoryError::BadMagic
        );
    }

    #[test]
    fn rejects_overlapping_structure_and_string_blocks() {
        let mut bytes = build_fdt(valid_structure(false), &[]);
        let structure_offset = u32::from_be_bytes(bytes[8..12].try_into().unwrap());
        bytes[12..16].copy_from_slice(&structure_offset.to_be_bytes());
        assert_eq!(
            parse_memory_description(&bytes).unwrap_err(),
            FdtMemoryError::BadBlockBounds
        );
    }

    #[test]
    fn rejects_property_length_that_runs_past_structure_block() {
        let mut bytes = build_fdt(valid_structure(false), &[]);
        let structure_offset = u32::from_be_bytes(bytes[8..12].try_into().unwrap()) as usize;
        // Root BEGIN_NODE plus its empty padded name precede the first PROP.
        bytes[structure_offset + 12..structure_offset + 16]
            .copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(
            parse_memory_description(&bytes).unwrap_err(),
            FdtMemoryError::Truncated
        );
    }

    #[test]
    fn rejects_property_name_offset_outside_strings_block() {
        let mut bytes = build_fdt(valid_structure(false), &[]);
        let structure_offset = u32::from_be_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let strings_size = u32::from_be_bytes(bytes[32..36].try_into().unwrap());
        bytes[structure_offset + 16..structure_offset + 20]
            .copy_from_slice(&strings_size.to_be_bytes());
        assert_eq!(
            parse_memory_description(&bytes).unwrap_err(),
            FdtMemoryError::BadBlockBounds
        );
    }

    #[test]
    fn rejects_tokens_after_fdt_end() {
        let mut structure = valid_structure(false);
        structure.extend_from_slice(&FDT_NOP.to_be_bytes());
        let bytes = build_fdt(structure, &[]);
        assert_eq!(
            parse_memory_description(&bytes).unwrap_err(),
            FdtMemoryError::TrailingStructureData
        );
    }

    #[test]
    fn rejects_properties_after_child_nodes() {
        let mut structure = Vec::new();
        begin_node(&mut structure, "");
        begin_node(&mut structure, "memory@1000");
        let mut reg = Vec::new();
        for value in [0, 0x1000, 0x1000] {
            push_u32(&mut reg, value);
        }
        property(&mut structure, name_offset("reg"), &reg);
        end_node(&mut structure);
        property(&mut structure, name_offset("#address-cells"), &u32_data(2));
        end_node(&mut structure);
        push_u32(&mut structure, FDT_END);
        let bytes = build_fdt(structure, &[]);
        assert_eq!(
            parse_memory_description(&bytes).unwrap_err(),
            FdtMemoryError::MalformedStructure
        );
    }

    #[test]
    fn rejects_region_count_above_fixed_capacity() {
        let mut structure = Vec::new();
        begin_node(&mut structure, "");
        property(&mut structure, name_offset("#address-cells"), &u32_data(2));
        property(&mut structure, name_offset("#size-cells"), &u32_data(2));
        for index in 0..=MAX_RAM_REGIONS {
            begin_node(&mut structure, "memory");
            let mut reg = Vec::new();
            for value in [0, 0x1000 + index as u32 * 0x2000, 0, 0x1000] {
                push_u32(&mut reg, value);
            }
            property(&mut structure, name_offset("reg"), &reg);
            end_node(&mut structure);
        }
        end_node(&mut structure);
        push_u32(&mut structure, FDT_END);
        let bytes = build_fdt(structure, &[]);
        assert_eq!(
            parse_memory_description(&bytes).unwrap_err(),
            FdtMemoryError::TooManyRamRegions
        );
    }

    #[test]
    fn accepts_mixed_address_and_size_cell_widths() {
        let mut structure = Vec::new();
        begin_node(&mut structure, "");
        property(&mut structure, name_offset("#address-cells"), &u32_data(2));
        property(&mut structure, name_offset("#size-cells"), &u32_data(1));
        begin_node(&mut structure, "memory@100000000");
        let mut reg = Vec::new();
        push_u32(&mut reg, 1);
        push_u32(&mut reg, 0);
        push_u32(&mut reg, 0x2000);
        property(&mut structure, name_offset("reg"), &reg);
        end_node(&mut structure);
        end_node(&mut structure);
        push_u32(&mut structure, FDT_END);
        let bytes = build_fdt(structure, &[]);
        let description = parse_memory_description(&bytes).unwrap();
        assert_eq!(
            description.ram(),
            &[PhysicalRange::new(0x1_0000_0000, 0x2000)]
        );
    }

    #[test]
    fn ignores_cell_widths_on_unrelated_nodes() {
        let mut structure = valid_structure(false);
        let before_root_end = structure.len() - 8;
        structure.truncate(before_root_end);
        begin_node(&mut structure, "cpus");
        property(&mut structure, name_offset("#address-cells"), &u32_data(1));
        property(&mut structure, name_offset("#size-cells"), &u32_data(0));
        end_node(&mut structure);
        end_node(&mut structure);
        push_u32(&mut structure, FDT_END);
        let bytes = build_fdt(structure, &[]);
        let description = parse_memory_description(&bytes).unwrap();
        assert_eq!(description.ram().len(), 1);
    }

    #[test]
    fn rejects_unsupported_cell_widths() {
        let mut structure = Vec::new();
        begin_node(&mut structure, "");
        property(&mut structure, name_offset("#address-cells"), &u32_data(3));
        property(&mut structure, name_offset("#size-cells"), &u32_data(2));
        end_node(&mut structure);
        push_u32(&mut structure, FDT_END);
        let bytes = build_fdt(structure, &[]);
        assert_eq!(
            parse_memory_description(&bytes).unwrap_err(),
            FdtMemoryError::UnsupportedCellWidth
        );
    }

    #[test]
    fn rejects_overlapping_memory_banks() {
        let mut structure = Vec::new();
        begin_node(&mut structure, "");
        property(&mut structure, name_offset("#address-cells"), &u32_data(2));
        property(&mut structure, name_offset("#size-cells"), &u32_data(2));
        for (base, size) in [(0x1000, 0x3000), (0x3000, 0x2000)] {
            begin_node(&mut structure, "memory");
            let mut reg = Vec::new();
            push_u32(&mut reg, 0);
            push_u32(&mut reg, base);
            push_u32(&mut reg, 0);
            push_u32(&mut reg, size);
            property(&mut structure, name_offset("reg"), &reg);
            end_node(&mut structure);
        }
        end_node(&mut structure);
        push_u32(&mut structure, FDT_END);
        let bytes = build_fdt(structure, &[]);
        assert_eq!(
            parse_memory_description(&bytes).unwrap_err(),
            FdtMemoryError::RamNotSortedOrOverlapping
        );
    }

    #[test]
    fn parses_chosen_initrd_range_and_rejects_partial_or_inverted() {
        let mut structure = Vec::new();
        begin_node(&mut structure, "");
        property(&mut structure, name_offset("#address-cells"), &u32_data(2));
        property(&mut structure, name_offset("#size-cells"), &u32_data(2));

        begin_node(&mut structure, "memory@40000000");
        let mut reg = Vec::new();
        for value in [0, 0x4000_0000, 0, 0x1000_0000] {
            push_u32(&mut reg, value);
        }
        property(&mut structure, name_offset("reg"), &reg);
        end_node(&mut structure);

        begin_node(&mut structure, "chosen");
        property(
            &mut structure,
            name_offset("linux,initrd-start"),
            &0x4820_0000u64.to_be_bytes(),
        );
        property(
            &mut structure,
            name_offset("linux,initrd-end"),
            &0x4832_1660u64.to_be_bytes(),
        );
        end_node(&mut structure);
        end_node(&mut structure);
        push_u32(&mut structure, FDT_END);

        let bytes = build_fdt(structure, &[]);
        let description = parse_memory_description(&bytes).unwrap();
        assert_eq!(
            description.initrd(),
            Some(PhysicalRange::new(0x4820_0000, 0x0012_1660))
        );

        // Partial initrd (start without end) must fail closed.
        let mut partial = Vec::new();
        begin_node(&mut partial, "");
        property(&mut partial, name_offset("#address-cells"), &u32_data(2));
        property(&mut partial, name_offset("#size-cells"), &u32_data(2));
        begin_node(&mut partial, "memory@40000000");
        property(&mut partial, name_offset("reg"), &reg);
        end_node(&mut partial);
        begin_node(&mut partial, "chosen");
        property(
            &mut partial,
            name_offset("linux,initrd-start"),
            &0x4820_0000u64.to_be_bytes(),
        );
        end_node(&mut partial);
        end_node(&mut partial);
        push_u32(&mut partial, FDT_END);
        assert_eq!(
            parse_memory_description(&build_fdt(partial, &[])).unwrap_err(),
            FdtMemoryError::BadCellTuple
        );
    }

    #[test]
    fn reusable_shared_dma_pool_policy_inspects_cma_and_still_fails_closed_on_unknown() {
        let build_dynamic_fdt = |with_compatible: bool, with_reusable: bool, with_no_map: bool| {
            let mut structure = Vec::new();
            begin_node(&mut structure, "");
            property(&mut structure, name_offset("#address-cells"), &u32_data(2));
            property(&mut structure, name_offset("#size-cells"), &u32_data(2));

            begin_node(&mut structure, "memory@80000000");
            let mut reg = Vec::new();
            for value in [0, 0x8000_0000, 0, 0x8000_0000] {
                push_u32(&mut reg, value);
            }
            property(&mut structure, name_offset("reg"), &reg);
            end_node(&mut structure);

            begin_node(&mut structure, "reserved-memory");
            property(&mut structure, name_offset("#address-cells"), &u32_data(2));
            property(&mut structure, name_offset("#size-cells"), &u32_data(2));
            property(&mut structure, name_offset("ranges"), &[]);

            begin_node(&mut structure, "static@85600000");
            let mut sreg = Vec::new();
            for value in [0, 0x8560_0000, 0, 0x0010_0000] {
                push_u32(&mut sreg, value);
            }
            property(&mut structure, name_offset("reg"), &sreg);
            end_node(&mut structure);

            begin_node(&mut structure, "linux,cma");
            if with_compatible {
                property(
                    &mut structure,
                    name_offset("compatible"),
                    b"shared-dma-pool\0",
                );
            }
            let mut sz = Vec::new();
            push_u32(&mut sz, 0);
            push_u32(&mut sz, 0x02c0_0000);
            property(&mut structure, name_offset("size"), &sz);
            let mut align = Vec::new();
            push_u32(&mut align, 0);
            push_u32(&mut align, 0x0040_0000);
            property(&mut structure, name_offset("alignment"), &align);
            let mut ar = Vec::new();
            for value in [0, 0x8000_0000, 0, 0x2000_0000] {
                push_u32(&mut ar, value);
            }
            property(&mut structure, name_offset("alloc-ranges"), &ar);
            if with_reusable {
                property(&mut structure, name_offset("reusable"), &[]);
            }
            if with_no_map {
                property(&mut structure, name_offset("no-map"), &[]);
            }
            end_node(&mut structure);

            end_node(&mut structure);
            end_node(&mut structure);
            push_u32(&mut structure, FDT_END);
            build_fdt(structure, &[])
        };

        let cma_fdt = build_dynamic_fdt(true, true, false);
        let objects = BootObjects {
            kernel_image: PhysicalRange::new(0x8008_0000, 0x10_0000),
            fdt_blob: PhysicalRange::new(0x8200_0000, cma_fdt.len() as u64),
        };
        let mut out = [PhysicalRange::default(); 8];

        // Default FailClosed still rejects the dynamic CMA pool.
        let strict = parse_memory_description(&cma_fdt).unwrap();
        assert_eq!(strict.reusable_dynamic_pools().len(), 0);
        assert_eq!(
            derive_free_regions(strict.ram(), strict.reservations(), objects, &mut out),
            Err(arm64_boot_contract::ValidationError::UnresolvedReservation)
        );

        // Explicit IgnoreReusableSharedDmaPool records the pool and keeps static reservations.
        let relaxed = parse_memory_description_with_policy(
            &cma_fdt,
            DynamicReservationPolicy::IgnoreReusableSharedDmaPool,
        )
        .unwrap();
        assert_eq!(relaxed.reservations().len(), 1);
        assert_eq!(
            relaxed.reusable_dynamic_pools(),
            &[DynamicPoolInfo {
                size: 0x02c0_0000,
                alignment: Some(0x0040_0000),
                alloc_range: Some(PhysicalRange::new(0x8000_0000, 0x2000_0000)),
            }]
        );
        let free_count =
            derive_free_regions(relaxed.ram(), relaxed.reservations(), objects, &mut out).unwrap();
        assert!(free_count >= 3);

        // Missing `reusable`, missing `shared-dma-pool`, or carrying `no-map` MUST still fail closed.
        for bad_fdt in [
            build_dynamic_fdt(true, false, false),
            build_dynamic_fdt(false, true, false),
            build_dynamic_fdt(true, true, true),
        ] {
            let parsed = parse_memory_description_with_policy(
                &bad_fdt,
                DynamicReservationPolicy::IgnoreReusableSharedDmaPool,
            )
            .unwrap();
            assert!(parsed.reusable_dynamic_pools().is_empty());
            assert_eq!(
                derive_free_regions(parsed.ram(), parsed.reservations(), objects, &mut out),
                Err(arm64_boot_contract::ValidationError::UnresolvedReservation)
            );
        }
    }

    #[test]
    fn parsed_memory_and_reservations_feed_the_free_region_planner() {
        let bytes = build_fdt(valid_structure(false), &[(0x1000_0000, 0x1000)]);
        let description = parse_memory_description(&bytes).unwrap();
        let objects = BootObjects {
            kernel_image: PhysicalRange::new(0x1002_0000, 0x20_000),
            fdt_blob: PhysicalRange::new(0x1001_0000, bytes.len() as u64),
        };
        let mut output = [PhysicalRange::default(); 8];
        let count = derive_free_regions(
            description.ram(),
            description.reservations(),
            objects,
            &mut output,
        )
        .unwrap();

        assert_eq!(count, 4);
        assert_eq!(output[0], PhysicalRange::new(0x1000_1000, 0xf000));
        assert!(output[1].base >= objects.fdt_blob.base + objects.fdt_blob.size);
        assert!(output[1].base + output[1].size <= objects.kernel_image.base);
        assert!(output[2].base + output[2].size <= 0x1010_0000);
        assert_eq!(output[3], PhysicalRange::new(0x1020_0000, 0x01e0_0000));
    }
}
