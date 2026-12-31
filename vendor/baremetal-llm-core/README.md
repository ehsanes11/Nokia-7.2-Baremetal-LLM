# Vendored inference core

This directory contains the minimal local crate set needed to build and test
the upstream GGUF model loader, tokenizer, scalar backend, and inference core.
It is copied from `baremetal.llm` snapshot
`16e472e92fab852ebe6f63e9db72990e352784dc` and retains the upstream Apache-2.0
license and source notices. QEMU/Nokia hardware constants are not included.

The subset is deliberately a separate Cargo workspace because the upstream
manifests inherit package metadata and dependency aliases from their own root.
`cargo test --manifest-path vendor/baremetal-llm-core/Cargo.toml -p
inference-core synthetic_model_loads_and_runs` runs the upstream deterministic
GGUF fixture test without downloading model weights.
