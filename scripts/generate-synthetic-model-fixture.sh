#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

fixture="$repo_root/tests/fixtures/synthetic_qwen35.gguf"
mkdir -p "$(dirname -- "$fixture")"
BMLLM_EMIT_SYNTHETIC_GGUF="$fixture" \
    cargo +1.94.0 test \
        --manifest-path vendor/baremetal-llm-core/Cargo.toml \
        -p inference-core synthetic_model_loads_and_runs --locked --offline
sha256sum "$fixture"
