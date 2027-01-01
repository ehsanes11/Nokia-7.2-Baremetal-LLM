//! Pure `#![no_std]`, `#![forbid(unsafe_code)]` verified eMMC model-container
//! header (`BMLLMGGF` v1) stored at LBA `system_a.first_lba` followed by the
//! raw GGUF payload at `system_a.first_lba + 1`.

#![forbid(unsafe_code)]

use crate::gpt::{crc32, crc32_update, SECTOR_BYTES};

pub const MODEL_STORE_MAGIC: [u8; 8] = *b"BMLLMGGF";
pub const MODEL_STORE_VERSION: u32 = 1;
/// Hard safety cap on eMMC model payload size (2,560 MiB; fits inside verified
/// 3,072 MiB `system_a` and upper Bank 1 above `0x1_1800_0000`).
pub const MAX_MODEL_PAYLOAD_BYTES: u64 = 2560 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ModelStoreHeader {
    pub version: u32,
    pub flags: u32,
    pub payload_bytes: u64,
    pub payload_crc32: u32,
    pub header_crc32: u32,
    pub payload_sha256: [u8; 32],
    pub name: [u8; 64],
}

impl ModelStoreHeader {
    pub fn name_str(&self) -> &str {
        let len = self
            .name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.name.len());
        core::str::from_utf8(&self.name[..len]).unwrap_or("<non-utf8>")
    }

    pub const fn payload_sectors(&self) -> u64 {
        self.payload_bytes.div_ceil(SECTOR_BYTES as u64)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModelStoreError {
    BadMagic,
    UnsupportedVersion(u32),
    BadHeaderCrc {
        expected: u32,
        actual: u32,
    },
    InvalidPayloadLength(u64),
    ExceedsPartition {
        needed_sectors: u64,
        avail_sectors: u64,
    },
    BadPayloadCrc {
        expected: u32,
        actual: u32,
    },
    BadGgufMagic,
}

/// Parse and CRC32-validate a 512-byte `BMLLMGGF` header sector against the
/// target partition's total sector capacity.
pub fn parse_model_store_header(
    sector: &[u8; SECTOR_BYTES],
    partition_sectors: u64,
) -> Result<ModelStoreHeader, ModelStoreError> {
    if sector[0..8] != MODEL_STORE_MAGIC {
        return Err(ModelStoreError::BadMagic);
    }
    let version = u32::from_le_bytes([sector[8], sector[9], sector[10], sector[11]]);
    if version != MODEL_STORE_VERSION {
        return Err(ModelStoreError::UnsupportedVersion(version));
    }
    let flags = u32::from_le_bytes([sector[12], sector[13], sector[14], sector[15]]);
    let payload_bytes = u64::from_le_bytes([
        sector[16], sector[17], sector[18], sector[19], sector[20], sector[21], sector[22],
        sector[23],
    ]);
    let payload_crc32 = u32::from_le_bytes([sector[24], sector[25], sector[26], sector[27]]);
    let header_crc32 = u32::from_le_bytes([sector[28], sector[29], sector[30], sector[31]]);

    let mut calc = crc32_update(0, &sector[0..28]);
    calc = crc32_update(calc, &[0u8; 4]);
    calc = crc32_update(calc, &sector[32..SECTOR_BYTES]);
    if calc != header_crc32 {
        return Err(ModelStoreError::BadHeaderCrc {
            expected: header_crc32,
            actual: calc,
        });
    }

    if !(4..=MAX_MODEL_PAYLOAD_BYTES).contains(&payload_bytes) {
        return Err(ModelStoreError::InvalidPayloadLength(payload_bytes));
    }
    let needed_sectors = 1u64.saturating_add(payload_bytes.div_ceil(SECTOR_BYTES as u64));
    if needed_sectors > partition_sectors {
        return Err(ModelStoreError::ExceedsPartition {
            needed_sectors,
            avail_sectors: partition_sectors,
        });
    }

    let mut payload_sha256 = [0u8; 32];
    payload_sha256.copy_from_slice(&sector[32..64]);
    let mut name = [0u8; 64];
    name.copy_from_slice(&sector[64..128]);

    Ok(ModelStoreHeader {
        version,
        flags,
        payload_bytes,
        payload_crc32,
        header_crc32,
        payload_sha256,
        name,
    })
}

/// Verify the loaded GGUF payload's `"GGUF"` magic and full IEEE CRC32.
pub fn verify_model_payload(
    header: &ModelStoreHeader,
    payload: &[u8],
) -> Result<(), ModelStoreError> {
    if payload.len() as u64 != header.payload_bytes {
        return Err(ModelStoreError::InvalidPayloadLength(payload.len() as u64));
    }
    if &payload[0..4] != b"GGUF" {
        return Err(ModelStoreError::BadGgufMagic);
    }
    let actual = crc32(payload);
    if actual != header.payload_crc32 {
        return Err(ModelStoreError::BadPayloadCrc {
            expected: header.payload_crc32,
            actual,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_header(payload: &[u8], name: &str) -> [u8; 512] {
        let mut s = [0u8; 512];
        s[0..8].copy_from_slice(&MODEL_STORE_MAGIC);
        s[8..12].copy_from_slice(&MODEL_STORE_VERSION.to_le_bytes());
        s[16..24].copy_from_slice(&(payload.len() as u64).to_le_bytes());
        s[24..28].copy_from_slice(&crc32(payload).to_le_bytes());
        let nb = name.as_bytes();
        let n = nb.len().min(63);
        s[64..64 + n].copy_from_slice(&nb[..n]);
        let hcrc = crc32(&s);
        s[28..32].copy_from_slice(&hcrc.to_le_bytes());
        s
    }

    #[test]
    fn validates_model_store_header_and_payload_crc() {
        let payload = b"GGUF\x03\x00\x00\x00synthetic-payload-bytes";
        let sec = build_header(payload, "SmolLM2-135M-Instruct-Q4_0.gguf");
        let hdr = parse_model_store_header(&sec, 1000).unwrap();
        assert_eq!(hdr.name_str(), "SmolLM2-135M-Instruct-Q4_0.gguf");
        assert_eq!(hdr.payload_bytes, payload.len() as u64);
        assert_eq!(hdr.payload_sectors(), 1);
        verify_model_payload(&hdr, payload).unwrap();

        let mut bad_payload = *payload;
        bad_payload[10] ^= 1;
        assert!(matches!(
            verify_model_payload(&hdr, &bad_payload),
            Err(ModelStoreError::BadPayloadCrc { .. })
        ));
        assert!(matches!(
            parse_model_store_header(&sec, 1),
            Err(ModelStoreError::ExceedsPartition { .. })
        ));
    }
}
