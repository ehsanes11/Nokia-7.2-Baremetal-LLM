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

in_path, out_path = sys.argv[1], sys.argv[2]
payload = open(in_path, "rb").read()
assert len(payload) >= 4 and payload[:4] == b"GGUF", f"{in_path} does not start with GGUF magic"
assert len(payload) <= 512 * 1024 * 1024, f"{in_path} exceeds 512 MiB cap"

payload_crc32 = zlib.crc32(payload) & 0xffffffff
payload_sha256 = hashlib.sha256(payload).digest()
model_name = os.path.basename(in_path).encode("utf-8")[:63]

header = bytearray(512)
header[0:8] = b"BMLLMGGF"
struct.pack_into("<IIQI", header, 8, 1, 0, len(payload), payload_crc32)
header[32:64] = payload_sha256
header[64:64 + len(model_name)] = model_name
header_crc32 = zlib.crc32(header) & 0xffffffff
struct.pack_into("<I", header, 28, header_crc32)

pad_len = (512 - (len(payload) % 512)) % 512
with open(out_path, "wb") as f:
    f.write(header)
    f.write(payload)
    if pad_len:
        f.write(b"\x00" * pad_len)

# Read-back verification
out_size = os.path.getsize(out_path)
assert out_size == 512 + len(payload) + pad_len and out_size % 512 == 0
with open(out_path, "rb") as f:
    h2 = bytearray(f.read(512))
    p2 = f.read(len(payload))
    tail = f.read()
assert h2[0:8] == b"BMLLMGGF"
ver, flags, pbytes, pcrc, hcrc = struct.unpack_from("<IIQII", h2, 8)
assert ver == 1 and flags == 0 and pbytes == len(payload) and pcrc == payload_crc32
h_check = bytearray(h2)
h_check[28:32] = b"\x00\x00\x00\x00"
assert (zlib.crc32(h_check) & 0xffffffff) == hcrc
assert p2 == payload and tail == b"\x00" * pad_len
out_sha256 = hashlib.sha256(open(out_path, "rb").read()).hexdigest()

print(f"pack-emmc-model: OK")
print(f"  input_gguf     : {in_path} ({len(payload)} bytes)")
print(f"  output_bin     : {out_path} ({out_size} bytes, {out_size // 512} sectors, pad={pad_len} B)")
print(f"  payload_crc32  : 0x{payload_crc32:08x}")
print(f"  header_crc32   : 0x{header_crc32:08x}")
print(f"  payload_sha256 : {payload_sha256.hex()}")
print(f"  output_sha256  : {out_sha256}")
PY
