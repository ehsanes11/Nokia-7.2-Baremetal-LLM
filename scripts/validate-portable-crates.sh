#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

cargo +1.94.0 fmt --all -- --check
cargo +1.94.0 test --workspace --locked --offline
cargo +1.94.0 clippy --workspace --all-targets --locked --offline -- -D warnings
cargo +1.94.0 check --workspace --target aarch64-unknown-none --locked --offline
bash scripts/generate-synthetic-model-fixture.sh
cargo +1.94.0 test --manifest-path vendor/baremetal-llm-core/Cargo.toml \
    -p model-format -p tokenizer -p backend-scalar --locked --offline
cargo +1.94.0 test --manifest-path vendor/baremetal-llm-core/Cargo.toml \
    -p inference-core synthetic_model_loads_and_runs --locked --offline
cargo +1.94.0 test --manifest-path vendor/baremetal-llm-core/Cargo.toml \
    -p inference-core synthetic_graph_op_counters_match_logical_model --locked --offline
cargo +1.94.0 clippy --manifest-path qemu/kernel/Cargo.toml \
    --target aarch64-unknown-none --features baremetal --locked --offline -- -D warnings
cargo +1.94.0 clippy --manifest-path platform/nokia-probe/Cargo.toml \
    --target aarch64-unknown-none --features baremetal,splash-9d400000,fmt-rgb888 \
    --locked --offline -- -D warnings
cargo +1.94.0 build --manifest-path platform/nokia-probe/Cargo.toml \
    --target aarch64-unknown-none --features baremetal,splash-9d400000,fmt-rgb888 \
    --release --locked --offline
cargo +1.94.0 clippy --manifest-path platform/nokia-llm/Cargo.toml \
    --target aarch64-unknown-none --features baremetal \
    --locked --offline -- -D warnings
cargo +1.94.0 clippy --manifest-path platform/nokia-llm/Cargo.toml \
    --target aarch64-unknown-none --features emmc-gpt-probe \
    --locked --offline -- -D warnings
cargo +1.94.0 clippy --manifest-path platform/nokia-llm/Cargo.toml \
    --target aarch64-unknown-none --features emmc-model-loader \
    --locked --offline -- -D warnings
cargo +1.94.0 clippy --manifest-path platform/nokia-llm/Cargo.toml \
    --target aarch64-unknown-none --features touch-probe \
    --locked --offline -- -D warnings
cargo +1.94.0 clippy --manifest-path platform/nokia-llm/Cargo.toml \
    --target aarch64-unknown-none --features ai-chat \
    --locked --offline -- -D warnings
cargo +1.94.0 build --manifest-path platform/nokia-llm/Cargo.toml \
    --target aarch64-unknown-none --features baremetal \
    --release --locked --offline
bash scripts/qemu-memory-smoke.sh
