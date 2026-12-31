//! Bounded, `#![no_std]`, `#![forbid(unsafe_code)]` FDT parser for `/psci` and
//! `/cpus/cpu@*` SMP topology discovery from the live bootloader DTB.

#![forbid(unsafe_code)]

const FDT_MAGIC: u32 = 0xd00d_feed;
const FDT_HEADER_SIZE: usize = 40;
const FDT_BEGIN_NODE: u32 = 1;
const FDT_END_NODE: u32 = 2;
const FDT_PROP: u32 = 3;
const FDT_NOP: u32 = 4;
const FDT_END: u32 = 9;
const MAX_DEPTH: usize = 16;

/// Maximum logical CPUs discovered from `/cpus`.
pub const MAX_CPUS: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PsciMethod {
    None,
    Smc,
    Hvc,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SmpTopology {
    pub psci_present: bool,
    pub psci_v1_or_02: bool,
    pub psci_method: PsciMethod,
    pub cpu_mpidrs: [u64; MAX_CPUS],
    pub cpu_count: usize,
}

impl SmpTopology {
    pub const fn empty() -> Self {
        Self {
            psci_present: false,
            psci_v1_or_02: false,
            psci_method: PsciMethod::None,
            cpu_mpidrs: [0; MAX_CPUS],
            cpu_count: 0,
        }
    }

    pub fn mpidrs(&self) -> &[u64] {
        &self.cpu_mpidrs[..self.cpu_count]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FdtSmpError {
    MalformedHeader,
    MalformedStructure,
    TooDeep,
}

#[derive(Clone, Copy)]
struct NodeState {
    is_psci: bool,
    is_cpus: bool,
    is_cpu_child: bool,
    address_cells: u32,
    reg_address_cells: u32,
    reg_mpidr: Option<u64>,
    enable_psci: bool,
    device_type_cpu: bool,
}

impl NodeState {
    const fn empty() -> Self {
        Self {
            is_psci: false,
            is_cpus: false,
            is_cpu_child: false,
            address_cells: 2,
            reg_address_cells: 2,
            reg_mpidr: None,
            enable_psci: false,
            device_type_cpu: false,
        }
    }
}

/// Parse `/psci` and depth-2 `/cpus/cpu@*` nodes from a validated FDT byte slice.
pub fn parse_smp_topology(bytes: &[u8]) -> Result<SmpTopology, FdtSmpError> {
    if bytes.len() < FDT_HEADER_SIZE {
        return Err(FdtSmpError::MalformedHeader);
    }
    let magic = read_be32(bytes, 0)?;
    let total_size = read_be32(bytes, 4)? as usize;
    let off_struct = read_be32(bytes, 8)? as usize;
    let off_strings = read_be32(bytes, 12)? as usize;
    let size_strings = read_be32(bytes, 32)? as usize;
    let size_struct = read_be32(bytes, 36)? as usize;

    if magic != FDT_MAGIC
        || total_size > bytes.len()
        || off_struct
            .checked_add(size_struct)
            .is_none_or(|e| e > total_size)
        || off_strings
            .checked_add(size_strings)
            .is_none_or(|e| e > total_size)
    {
        return Err(FdtSmpError::MalformedHeader);
    }

    let structure = &bytes[off_struct..off_struct + size_struct];
    let strings = &bytes[off_strings..off_strings + size_strings];

    let mut out = SmpTopology::empty();
    let mut stack = [NodeState::empty(); MAX_DEPTH];
    let mut depth = 0usize;
    let mut cursor = 0usize;

    while cursor < structure.len() {
        let token = read_be32(structure, cursor)?;
        cursor += 4;
        match token {
            FDT_BEGIN_NODE => {
                if depth >= MAX_DEPTH {
                    return Err(FdtSmpError::TooDeep);
                }
                let name = read_cstr_aligned(structure, &mut cursor)?;
                let parent = if depth == 0 {
                    NodeState::empty()
                } else {
                    stack[depth - 1]
                };
                let mut node = NodeState::empty();
                node.address_cells = parent.address_cells;
                node.reg_address_cells = parent.address_cells;
                node.is_psci = depth == 1 && name == b"psci";
                node.is_cpus = depth == 1 && name == b"cpus";
                node.is_cpu_child =
                    depth == 2 && parent.is_cpus && (name == b"cpu" || name.starts_with(b"cpu@"));
                if node.is_psci {
                    out.psci_present = true;
                }
                stack[depth] = node;
                depth += 1;
            }
            FDT_END_NODE => {
                if depth == 0 {
                    return Err(FdtSmpError::MalformedStructure);
                }
                let node = stack[depth - 1];
                if node.is_cpu_child && (node.enable_psci || node.device_type_cpu) {
                    if let Some(mpidr) = node.reg_mpidr {
                        if node.enable_psci
                            && out.cpu_count < MAX_CPUS
                            && !out.cpu_mpidrs[..out.cpu_count].contains(&mpidr)
                        {
                            out.cpu_mpidrs[out.cpu_count] = mpidr;
                            out.cpu_count += 1;
                        }
                    }
                }
                depth -= 1;
            }
            FDT_PROP => {
                if depth == 0 || cursor + 8 > structure.len() {
                    return Err(FdtSmpError::MalformedStructure);
                }
                let len = read_be32(structure, cursor)? as usize;
                let nameoff = read_be32(structure, cursor + 4)? as usize;
                cursor += 8;
                let aligned_len = (len + 3) & !3;
                if cursor + aligned_len > structure.len() {
                    return Err(FdtSmpError::MalformedStructure);
                }
                let data = &structure[cursor..cursor + len];
                cursor += aligned_len;
                let prop_name = read_string_at(strings, nameoff)?;
                let node = &mut stack[depth - 1];

                if prop_name == b"#address-cells" && data.len() == 4 {
                    node.address_cells = read_be32(data, 0)?;
                } else if node.is_psci {
                    if prop_name == b"compatible" {
                        if string_list_contains(data, b"arm,psci-1.0")
                            || string_list_contains(data, b"arm,psci-0.2")
                        {
                            out.psci_v1_or_02 = true;
                        }
                    } else if prop_name == b"method" {
                        out.psci_method = if nul_string_is(data, b"smc") {
                            PsciMethod::Smc
                        } else if nul_string_is(data, b"hvc") {
                            PsciMethod::Hvc
                        } else {
                            PsciMethod::Other
                        };
                    }
                } else if node.is_cpu_child {
                    if prop_name == b"reg" {
                        let cells = node.reg_address_cells;
                        if cells == 1 && data.len() >= 4 {
                            node.reg_mpidr = Some(u64::from(read_be32(data, 0)?));
                        } else if cells == 2 && data.len() >= 8 {
                            let hi = u64::from(read_be32(data, 0)?);
                            let lo = u64::from(read_be32(data, 4)?);
                            node.reg_mpidr = Some((hi << 32) | lo);
                        }
                    } else if prop_name == b"enable-method" {
                        node.enable_psci = string_list_contains(data, b"psci");
                    } else if prop_name == b"device_type" {
                        node.device_type_cpu = nul_string_is(data, b"cpu");
                    }
                }
            }
            FDT_NOP => {}
            FDT_END => break,
            _ => return Err(FdtSmpError::MalformedStructure),
        }
    }

    // Sort MPIDRs ascending for deterministic slot assignment across boots.
    for i in 1..out.cpu_count {
        let mut j = i;
        while j > 0 && out.cpu_mpidrs[j] < out.cpu_mpidrs[j - 1] {
            out.cpu_mpidrs.swap(j, j - 1);
            j -= 1;
        }
    }

    Ok(out)
}

fn read_be32(bytes: &[u8], offset: usize) -> Result<u32, FdtSmpError> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or(FdtSmpError::MalformedStructure)?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_cstr_aligned<'a>(bytes: &'a [u8], cursor: &mut usize) -> Result<&'a [u8], FdtSmpError> {
    let start = *cursor;
    let rel_end = bytes
        .get(start..)
        .and_then(|rest| rest.iter().position(|&b| b == 0))
        .ok_or(FdtSmpError::MalformedStructure)?;
    let end = start + rel_end;
    *cursor = (end + 4) & !3;
    if *cursor > bytes.len() {
        return Err(FdtSmpError::MalformedStructure);
    }
    Ok(&bytes[start..end])
}

fn read_string_at(strings: &[u8], offset: usize) -> Result<&[u8], FdtSmpError> {
    let rest = strings
        .get(offset..)
        .ok_or(FdtSmpError::MalformedStructure)?;
    let len = rest
        .iter()
        .position(|&b| b == 0)
        .ok_or(FdtSmpError::MalformedStructure)?;
    Ok(&rest[..len])
}

fn nul_string_is(data: &[u8], expected: &[u8]) -> bool {
    data.len() == expected.len() + 1
        && data[..expected.len()] == *expected
        && data[expected.len()] == 0
}

fn string_list_contains(data: &[u8], needle: &[u8]) -> bool {
    if data.is_empty() || *data.last().unwrap_or(&1) != 0 {
        return false;
    }
    data.split(|&b| b == 0).any(|entry| entry == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    fn push_be32(out: &mut Vec<u8>, v: u32) {
        out.extend_from_slice(&v.to_be_bytes());
    }

    fn align4(out: &mut Vec<u8>) {
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }

    fn add_str(strings: &mut Vec<u8>, s: &str) -> u32 {
        let off = strings.len() as u32;
        strings.extend_from_slice(s.as_bytes());
        strings.push(0);
        off
    }

    fn prop(s: &mut Vec<u8>, strings: &mut Vec<u8>, name: &str, val: &[u8]) {
        let off = add_str(strings, name);
        push_be32(s, FDT_PROP);
        push_be32(s, val.len() as u32);
        push_be32(s, off);
        s.extend_from_slice(val);
        align4(s);
    }

    fn begin(s: &mut Vec<u8>, name: &str) {
        push_be32(s, FDT_BEGIN_NODE);
        s.extend_from_slice(name.as_bytes());
        s.push(0);
        align4(s);
    }

    fn end(s: &mut Vec<u8>) {
        push_be32(s, FDT_END_NODE);
    }

    #[test]
    fn parses_sdm660_psci_smc_and_8_cpu_mpidrs_ignoring_cache_grandchildren() {
        let mut s = Vec::new();
        let mut strings = Vec::new();

        begin(&mut s, "");
        begin(&mut s, "psci");
        prop(&mut s, &mut strings, "compatible", b"arm,psci-1.0\0");
        prop(&mut s, &mut strings, "method", b"smc\0");
        end(&mut s);

        begin(&mut s, "cpus");
        prop(&mut s, &mut strings, "#address-cells", &1u32.to_be_bytes());
        for (name, mpidr) in [
            ("cpu@0", 0x0u32),
            ("cpu@1", 0x1),
            ("cpu@100", 0x100),
            ("cpu@101", 0x101),
            ("cpu@102", 0x102),
            ("cpu@103", 0x103),
            ("cpu@2", 0x2),
            ("cpu@3", 0x3),
        ] {
            begin(&mut s, name);
            prop(&mut s, &mut strings, "device_type", b"cpu\0");
            prop(&mut s, &mut strings, "enable-method", b"psci\0");
            prop(&mut s, &mut strings, "reg", &mpidr.to_be_bytes());
            // Grandchild cache node must not be misread as a CPU.
            begin(&mut s, "l1-dcache");
            prop(&mut s, &mut strings, "compatible", b"arm,arch-cache\0");
            end(&mut s);
            end(&mut s);
        }
        end(&mut s);
        end(&mut s);
        push_be32(&mut s, FDT_END);

        let off_rsv = 40u32;
        let off_struct = 40u32 + 16u32;
        let off_strings = off_struct + s.len() as u32;
        let total = off_strings + strings.len() as u32;
        let mut blob = Vec::with_capacity(total as usize);
        for v in [
            FDT_MAGIC,
            total,
            off_struct,
            off_strings,
            off_rsv,
            17,
            16,
            0,
            strings.len() as u32,
            s.len() as u32,
        ] {
            push_be32(&mut blob, v);
        }
        blob.extend_from_slice(&[0u8; 16]);
        blob.extend_from_slice(&s);
        blob.extend_from_slice(&strings);

        let topo = parse_smp_topology(&blob).unwrap();
        assert!(topo.psci_present);
        assert!(topo.psci_v1_or_02);
        assert_eq!(topo.psci_method, PsciMethod::Smc);
        assert_eq!(
            topo.mpidrs(),
            &[0x0, 0x1, 0x2, 0x3, 0x100, 0x101, 0x102, 0x103]
        );
    }
}
