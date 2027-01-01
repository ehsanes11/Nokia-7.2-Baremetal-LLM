#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

input_gguf="${1:-models/SmolLM2-135M-Instruct-Q4_0.gguf}"
output_bin="${2:-tmp/smollm2-135m-emmc.bin}"

if [[ ! -f "$input_gguf" ]]; then
    echo "pack-emmc-model: input GGUF not found: $input_gguf" >&2
    exit 1
fi

mkdir -p "$(dirname -- "$output_bin")"

python3 - "$input_gguf" "$output_bin" <<'PY'
import hashlib, os, struct, sys, zlib

CHUNK = 8 * 1024 * 1024
MAX_PAYLOAD = 2560 * 1024 * 1024
in_path, out_path = sys.argv[1], sys.argv[2]

payload_len = os.path.getsize(in_path)
assert payload_len >= 4, f"{in_path} is too small"
assert payload_len <= MAX_PAYLOAD, f"{in_path} exceeds 2560 MiB cap"

# Pass 1: verify GGUF magic and compute streaming CRC32 + SHA-256
crc = 0
h_in = hashlib.sha256()
with open(in_path, "rb") as f:
    first = f.read(CHUNK)
    assert first[:4] == b"GGUF", f"{in_path} does not start with GGUF magic"
    crc = zlib.crc32(first, crc)
    h_in.update(first)
    while True:
        buf = f.read(CHUNK)
        if not buf:
            break
        crc = zlib.crc32(buf, crc)
        h_in.update(buf)

payload_crc32 = crc & 0xffffffff
payload_sha256 = h_in.digest()
model_name = os.path.basename(in_path).encode("utf-8")[:63]

header = bytearray(512)
header[0:8] = b"BMLLMGGF"
struct.pack_into("<IIQI", header, 8, 1, 0, payload_len, payload_crc32)
header[32:64] = payload_sha256
header[64:64 + len(model_name)] = model_name
header_crc32 = zlib.crc32(header) & 0xffffffff
struct.pack_into("<I", header, 28, header_crc32)

# Pad total file size (512-byte header + payload) to a 4096-byte multiple so
# fastboot sparse flashing works cleanly for >512 MiB models while remaining
# 512-byte sector-aligned for the bare-metal SDHCI loader.
pad_len = (4096 - ((512 + payload_len) % 4096)) % 4096
with open(in_path, "rb") as fin, open(out_path, "wb") as fout:
    fout.write(header)
    while True:
        buf = fin.read(CHUNK)
        if not buf:
            break
        fout.write(buf)
    if pad_len:
        fout.write(b"\x00" * pad_len)

# Streaming read-back verification
out_size = os.path.getsize(out_path)
assert out_size == 512 + payload_len + pad_len and out_size % 4096 == 0
h_out = hashlib.sha256()
crc_rb = 0
with open(out_path, "rb") as f:
    h2 = bytearray(f.read(512))
    h_out.update(h2)
    assert h2[0:8] == b"BMLLMGGF"
    ver, flags, pbytes, pcrc, hcrc = struct.unpack_from("<IIQII", h2, 8)
    assert ver == 1 and flags == 0 and pbytes == payload_len and pcrc == payload_crc32
    h_check = bytearray(h2)
    h_check[28:32] = b"\x00\x00\x00\x00"
    assert (zlib.crc32(h_check) & 0xffffffff) == hcrc

    rem = payload_len
    while rem > 0:
        buf = f.read(min(CHUNK, rem))
        assert buf, "unexpected EOF"
        crc_rb = zlib.crc32(buf, crc_rb)
        h_out.update(buf)
        rem -= len(buf)
    tail = f.read()
    h_out.update(tail)
    assert tail == b"\x00" * pad_len
    assert (crc_rb & 0xffffffff) == payload_crc32

print("pack-emmc-model: OK")
print(f"  input_gguf     : {in_path} ({payload_len} bytes)")
print(f"  output_bin     : {out_path} ({out_size} bytes, {out_size // 512} sectors, pad={pad_len} B)")
print(f"  payload_crc32  : 0x{payload_crc32:08x}")
print(f"  header_crc32   : 0x{header_crc32:08x}")
print(f"  payload_sha256 : {payload_sha256.hex()}")
print(f"  output_sha256  : {h_out.hexdigest()}")
PY
