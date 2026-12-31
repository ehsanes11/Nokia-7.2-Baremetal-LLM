#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

cargo +1.94.0 build \
    --manifest-path qemu/kernel/Cargo.toml \
    --target aarch64-unknown-none \
    --features baremetal \
    --release --locked --offline

sysroot="$(rustc +1.94.0 --print sysroot)"
host="$(rustc +1.94.0 -vV | sed -n 's/^host: //p')"
objcopy="$sysroot/lib/rustlib/$host/bin/llvm-objcopy"
if [[ ! -x "$objcopy" ]]; then
    echo "qemu-memory-smoke: llvm-objcopy missing from Rust llvm-tools" >&2
    exit 1
fi

elf="target/aarch64-unknown-none/release/bmllm-qemu-memory-kernel"
image="target/aarch64-unknown-none/release/bmllm-qemu-memory-kernel.img"
"$objcopy" -O binary "$elf" "$image"

log="$(mktemp)"
trap 'rm -f "$log"' EXIT
set +e
timeout 8 qemu-system-aarch64 \
    -M virt,gic-version=3 -cpu cortex-a57 -smp 1 -m 256M \
    -display none -monitor none -serial stdio -net none -kernel "$image" \
    </dev/null >"$log" 2>&1
qemu_status=$?
set -e
cat "$log"

if [[ "$qemu_status" -ne 0 && "$qemu_status" -ne 124 ]]; then
    echo "qemu-memory-smoke: QEMU exited with status $qemu_status" >&2
    exit "$qemu_status"
fi
if ! grep -q 'MMU CACHE ENABLE PASS' "$log"; then
    echo "qemu-memory-smoke: MMU/cache enable pass marker missing" >&2
    exit 1
fi
if ! grep -q 'CPU FEATURE DECODE PASS' "$log"; then
    echo "qemu-memory-smoke: CPU feature decode pass marker missing" >&2
    exit 1
fi
if ! grep -q 'selected-backend=aarch64-neon' "$log"; then
    echo "qemu-memory-smoke: expected aarch64-neon backend selection missing" >&2
    exit 1
fi
if ! grep -q 'BACKEND SELECTION PASS' "$log"; then
    echo "qemu-memory-smoke: backend selection pass marker missing" >&2
    exit 1
fi
if ! grep -q 'SCALAR VS NEON MULTISTEP PARITY PASS' "$log"; then
    echo "qemu-memory-smoke: multi-step parity pass marker missing" >&2
    exit 1
fi
if ! grep -q 'SCALAR VS NEON PARITY PASS' "$log"; then
    echo "qemu-memory-smoke: scalar-vs-neon parity pass marker missing" >&2
    exit 1
fi
if ! grep -q 'TIMER BENCHMARK PASS' "$log"; then
    echo "qemu-memory-smoke: timer benchmark pass marker missing" >&2
    exit 1
fi
if ! grep -q 'HEAP RECLAMATION ZERO-LEAK PASS' "$log"; then
    echo "qemu-memory-smoke: heap reclamation zero-leak pass marker missing" >&2
    exit 1
fi
if ! grep -q 'BMLLM QEMU MEMORY CONTRACT PASS' "$log"; then
    echo "qemu-memory-smoke: pass marker missing" >&2
    exit 1
fi
if ! grep -q 'synthetic inference prompt=' "$log"; then
    echo "qemu-memory-smoke: synthetic inference output missing" >&2
    exit 1
fi
if ! grep -q 'bounded heap exhaustion check=PASS' "$log"; then
    echo "qemu-memory-smoke: bounded heap check missing" >&2
    exit 1
fi
if grep -q 'BMLLM QEMU MEMORY CONTRACT FAIL\|BMLLM QEMU PANIC' "$log"; then
    echo "qemu-memory-smoke: failure marker found" >&2
    exit 1
fi
echo "qemu-memory-smoke: PASS (QEMU halted in WFE; timeout status is expected)"
