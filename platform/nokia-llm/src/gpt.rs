//! Pure `#![no_std]`, `#![forbid(unsafe_code)]` GUID Partition Table (GPT)
//! header & entry parser with IEEE CRC32 verification and UTF-16LE name lookup.

#![forbid(unsafe_code)]

pub const SECTOR_BYTES: usize = 512;
pub const GPT_SIGNATURE: [u8; 8] = *b"EFI PART";
pub const GPT_MIN_HEADER_SIZE: usize = 92;
pub const GPT_MAX_ENTRIES: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GptHeader {
    pub revision: u32,
    pub header_size: u32,
    pub current_lba: u64,
    pub backup_lba: u64,
    pub first_usable_lba: u64,
    pub last_usable_lba: u64,
    pub partition_entry_lba: u64,
    pub num_partition_entries: u32,
    pub size_of_partition_entry: u32,
    pub partition_entry_array_crc32: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GptPartition {
    pub index: usize,
    pub first_lba: u64,
    pub last_lba: u64,
}

impl GptPartition {
    pub const fn sector_count(&self) -> u64 {
        self.last_lba
            .saturating_sub(self.first_lba)
            .saturating_add(1)
    }

    pub const fn size_bytes(&self) -> u64 {
        self.sector_count().saturating_mul(SECTOR_BYTES as u64)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GptError {
    BadSignature,
    BadHeaderSize,
    BadHeaderCrc { expected: u32, actual: u32 },
    UnsupportedEntryLayout,
    BadPartitionArrayCrc { expected: u32, actual: u32 },
    PartitionNotFound,
    InvalidPartitionBounds,
}

/// Standard IEEE 802.3 CRC32 (bit-reversed polynomial `0xEDB8_8320`).
pub fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    crc = !crc;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub fn crc32(data: &[u8]) -> u32 {
    crc32_update(0, data)
}

/// Parse and CRC32-validate a 512-byte GPT primary header sector (LBA 1).
pub fn parse_gpt_header(sector: &[u8; SECTOR_BYTES]) -> Result<GptHeader, GptError> {
    if sector[0..8] != GPT_SIGNATURE {
        return Err(GptError::BadSignature);
    }
    let revision = u32::from_le_bytes([sector[8], sector[9], sector[10], sector[11]]);
    let header_size = u32::from_le_bytes([sector[12], sector[13], sector[14], sector[15]]);
    let hs = header_size as usize;
    if !(GPT_MIN_HEADER_SIZE..=SECTOR_BYTES).contains(&hs) {
        return Err(GptError::BadHeaderSize);
    }
    let expected_crc = u32::from_le_bytes([sector[16], sector[17], sector[18], sector[19]]);

    // Compute CRC32 over `[0..hs]` with header CRC32 field `[16..20]` zeroed.
    let mut c = crc32_update(0, &sector[0..16]);
    c = crc32_update(c, &[0u8; 4]);
    c = crc32_update(c, &sector[20..hs]);
    if c != expected_crc {
        return Err(GptError::BadHeaderCrc {
            expected: expected_crc,
            actual: c,
        });
    }

    let current_lba = read_le64(sector, 24);
    let backup_lba = read_le64(sector, 32);
    let first_usable_lba = read_le64(sector, 40);
    let last_usable_lba = read_le64(sector, 48);
    let partition_entry_lba = read_le64(sector, 72);
    let num_partition_entries = read_le32(sector, 80);
    let size_of_partition_entry = read_le32(sector, 84);
    let partition_entry_array_crc32 = read_le32(sector, 88);

    if size_of_partition_entry < 128
        || !(size_of_partition_entry as usize).is_multiple_of(8)
        || num_partition_entries == 0
        || (num_partition_entries as usize) > GPT_MAX_ENTRIES
        || last_usable_lba < first_usable_lba
    {
        return Err(GptError::UnsupportedEntryLayout);
    }

    Ok(GptHeader {
        revision,
        header_size,
        current_lba,
        backup_lba,
        first_usable_lba,
        last_usable_lba,
        partition_entry_lba,
        num_partition_entries,
        size_of_partition_entry,
        partition_entry_array_crc32,
    })
}

/// Find a GPT partition by exact ASCII name (matched against the entry's
/// 36-code-unit UTF-16LE name field) and validate the partition-array CRC32 and
/// usable-LBA bounds.
pub fn find_partition_by_name(
    header: &GptHeader,
    entry_array_bytes: &[u8],
    target_ascii_name: &str,
) -> Result<GptPartition, GptError> {
    let entry_size = header.size_of_partition_entry as usize;
    let count = header.num_partition_entries as usize;
    let total_bytes = entry_size
        .checked_mul(count)
        .ok_or(GptError::UnsupportedEntryLayout)?;
    if entry_array_bytes.len() < total_bytes {
        return Err(GptError::UnsupportedEntryLayout);
    }
    let array = &entry_array_bytes[..total_bytes];
    let actual_crc = crc32(array);
    if actual_crc != header.partition_entry_array_crc32 {
        return Err(GptError::BadPartitionArrayCrc {
            expected: header.partition_entry_array_crc32,
            actual: actual_crc,
        });
    }

    for idx in 0..count {
        let entry = &array[idx * entry_size..(idx + 1) * entry_size];
        // Unused GPT entry has all-zero PartitionTypeGUID (`[0..16]`).
        if entry[0..16].iter().all(|&b| b == 0) {
            continue;
        }
        let name_utf16 = &entry[56..128];
        if utf16le_matches_ascii(name_utf16, target_ascii_name) {
            let first_lba = read_le64(entry, 32);
            let last_lba = read_le64(entry, 40);
            if first_lba < header.first_usable_lba
                || last_lba > header.last_usable_lba
                || last_lba < first_lba
            {
                return Err(GptError::InvalidPartitionBounds);
            }
            return Ok(GptPartition {
                index: idx,
                first_lba,
                last_lba,
            });
        }
    }

    Err(GptError::PartitionNotFound)
}

fn utf16le_matches_ascii(utf16_bytes: &[u8], ascii: &str) -> bool {
    let want = ascii.as_bytes();
    let units = utf16_bytes.len() / 2;
    if want.len() > units {
        return false;
    }
    for (i, &w) in want.iter().enumerate() {
        let code = u16::from_le_bytes([utf16_bytes[i * 2], utf16_bytes[i * 2 + 1]]);
        if code != u16::from(w) {
            return false;
        }
    }
    if want.len() < units {
        let term =
            u16::from_le_bytes([utf16_bytes[want.len() * 2], utf16_bytes[want.len() * 2 + 1]]);
        if term != 0 {
            return false;
        }
    }
    true
}

fn read_le32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn read_le64(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    fn make_entry(name: &str, first_lba: u64, last_lba: u64) -> [u8; 128] {
        let mut e = [0u8; 128];
        e[0] = 0xAF; // non-zero Linux filesystem GUID marker
        e[32..40].copy_from_slice(&first_lba.to_le_bytes());
        e[40..48].copy_from_slice(&last_lba.to_le_bytes());
        for (i, b) in name.bytes().enumerate() {
            e[56 + i * 2] = b;
            e[56 + i * 2 + 1] = 0;
        }
        e
    }

    fn build_gpt(entries: &[[u8; 128]]) -> ([u8; 512], Vec<u8>) {
        let mut array = vec![0u8; 128 * 128];
        for (i, e) in entries.iter().enumerate() {
            array[i * 128..(i + 1) * 128].copy_from_slice(e);
        }
        let array_crc = crc32(&array);
        let mut hdr = [0u8; 512];
        hdr[0..8].copy_from_slice(&GPT_SIGNATURE);
        hdr[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
        hdr[12..16].copy_from_slice(&92u32.to_le_bytes());
        hdr[24..32].copy_from_slice(&1u64.to_le_bytes()); // current_lba
        hdr[32..40].copy_from_slice(&10_000_000u64.to_le_bytes()); // backup_lba
        hdr[40..48].copy_from_slice(&34u64.to_le_bytes()); // first_usable_lba
        hdr[48..56].copy_from_slice(&9_999_966u64.to_le_bytes()); // last_usable_lba
        hdr[72..80].copy_from_slice(&2u64.to_le_bytes()); // partition_entry_lba
        hdr[80..84].copy_from_slice(&128u32.to_le_bytes());
        hdr[84..88].copy_from_slice(&128u32.to_le_bytes());
        hdr[88..92].copy_from_slice(&array_crc.to_le_bytes());
        let hcrc = crc32(&hdr[0..92]);
        hdr[16..20].copy_from_slice(&hcrc.to_le_bytes());
        (hdr, array)
    }

    #[test]
    fn parses_valid_gpt_and_finds_system_a() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let (hdr_bytes, array) = build_gpt(&[
            make_entry("boot_a", 1000, 132071),
            make_entry("boot_b", 132072, 263143),
            make_entry("system_a", 500_000, 6_791_455),
            make_entry("system_b", 6_791_456, 9_500_000),
        ]);
        let hdr = parse_gpt_header(&hdr_bytes).unwrap();
        assert_eq!(hdr.num_partition_entries, 128);
        assert_eq!(hdr.partition_entry_lba, 2);

        let sys_a = find_partition_by_name(&hdr, &array, "system_a").unwrap();
        assert_eq!(sys_a.index, 2);
        assert_eq!(sys_a.first_lba, 500_000);
        assert_eq!(sys_a.last_lba, 6_791_455);
        assert_eq!(sys_a.sector_count(), 6_291_456);
        assert_eq!(sys_a.size_bytes(), 3 * 1024 * 1024 * 1024);

        assert_eq!(
            find_partition_by_name(&hdr, &array, "system_c"),
            Err(GptError::PartitionNotFound)
        );
    }

    #[test]
    fn rejects_corrupt_signature_crc_and_out_of_bounds_entries() {
        let (mut hdr_bytes, mut array) = build_gpt(&[make_entry("system_a", 500_000, 600_000)]);
        hdr_bytes[0] = b'X';
        assert_eq!(parse_gpt_header(&hdr_bytes), Err(GptError::BadSignature));

        let (mut hdr_bytes, _) = build_gpt(&[make_entry("system_a", 500_000, 600_000)]);
        hdr_bytes[24] ^= 1;
        assert!(matches!(
            parse_gpt_header(&hdr_bytes),
            Err(GptError::BadHeaderCrc { .. })
        ));

        let (hdr_bytes, _) = build_gpt(&[make_entry("system_a", 500_000, 600_000)]);
        let hdr = parse_gpt_header(&hdr_bytes).unwrap();
        array[10] ^= 0xff;
        assert!(matches!(
            find_partition_by_name(&hdr, &array, "system_a"),
            Err(GptError::BadPartitionArrayCrc { .. })
        ));

        let (hdr_oob, array_oob) = build_gpt(&[make_entry("system_a", 10, 600_000)]);
        let hdr2 = parse_gpt_header(&hdr_oob).unwrap();
        assert_eq!(
            find_partition_by_name(&hdr2, &array_oob, "system_a"),
            Err(GptError::InvalidPartitionBounds)
        );
    }
}
