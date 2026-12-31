#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

if [[ $# -eq 0 ]]; then
    models=("models/stories260K.gguf" "models/stories15M-q4_0.gguf")
else
    models=("$@")
fi

for model in "${models[@]}"; do
    if [[ ! -f "$model" ]]; then
        echo "qemu-real-model-smoke: missing model file: $model" >&2
        exit 1
    fi
done

cargo +1.94.0 build \
    --manifest-path qemu/kernel/Cargo.toml \
    --target aarch64-unknown-none \
    --features baremetal \
    --release --locked --offline

sysroot="$(rustc +1.94.0 --print sysroot)"
host="$(rustc +1.94.0 -vV | sed -n 's/^host: //p')"
objcopy="$sysroot/lib/rustlib/$host/bin/llvm-objcopy"
if [[ ! -x "$objcopy" ]]; then
    echo "qemu-real-model-smoke: llvm-objcopy missing from Rust llvm-tools" >&2
    exit 1
fi

elf="target/aarch64-unknown-none/release/bmllm-qemu-memory-kernel"
image="target/aarch64-unknown-none/release/bmllm-qemu-memory-kernel.img"
"$objcopy" -O binary "$elf" "$image"

run_one() {
    local model="$1"
    local size_bytes
    size_bytes="$(stat -c%s "$model")"
    local mem="${QEMU_MEM:-}"
    if [[ -z "$mem" ]]; then
        if (( size_bytes > 33554432 )); then
            mem="512M"
        else
            mem="256M"
        fi
    fi
    local log
    log="$(mktemp)"
    trap 'rm -f "$log"' RETURN

    echo "=== QEMU REAL MODEL SMOKE: $model (mem=$mem, size=$size_bytes) ==="
    qemu-system-aarch64 \
        -M virt,gic-version=3 -cpu cortex-a57 -smp 1 -m "$mem" \
        -display none -monitor none -serial stdio -net none \
        -kernel "$image" -initrd "$model" \
        </dev/null >"$log" 2>&1 &
    local qpid=$!

    local deadline=$((SECONDS + 300))
    while kill -0 "$qpid" 2>/dev/null; do
        if grep -q 'BMLLM QEMU MEMORY CONTRACT PASS\|BMLLM QEMU MEMORY CONTRACT FAIL\|BMLLM QEMU PANIC' "$log" 2>/dev/null; then
            kill "$qpid" 2>/dev/null || true
            break
        fi
        if (( SECONDS >= deadline )); then
            kill "$qpid" 2>/dev/null || true
            echo "qemu-real-model-smoke: timed out on $model" >&2
            cat "$log"
            return 1
        fi
        sleep 0.2
    done
    wait "$qpid" 2>/dev/null || true
    cat "$log"

    for marker in \
        'MMU CACHE ENABLE PASS' \
        'CPU FEATURE DECODE PASS' \
        'selected-backend=aarch64-neon' \
        'BACKEND SELECTION PASS' \
        'SCALAR VS NEON MULTISTEP PARITY PASS' \
        'TIMER BENCHMARK PASS' \
        'HEAP RECLAMATION ZERO-LEAK PASS' \
        'QEMU REAL MODEL INFERENCE PASS' \
        'BMLLM QEMU MEMORY CONTRACT PASS'; do
        if ! grep -q "$marker" "$log"; then
            echo "qemu-real-model-smoke: marker missing for $model: $marker" >&2
            return 1
        fi
    done
    if grep -q 'BMLLM QEMU MEMORY CONTRACT FAIL\|BMLLM QEMU PANIC' "$log"; then
        echo "qemu-real-model-smoke: failure marker found for $model" >&2
        return 1
    fi
    echo "qemu-real-model-smoke: PASS ($model)"
}

for model in "${models[@]}"; do
    run_one "$model"
done
