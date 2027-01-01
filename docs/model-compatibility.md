# Model Format Compatibility and Sizing

**Scope:** Vendored `baremetal-llm-core` snapshot (`16e472e92fab852ebe6f63e9db72990e352784dc`, Apache-2.0) audited directly against source in `vendor/baremetal-llm-core/crates/{model-format,tokenizer,compute,inference-core}` and `vendor/baremetal-llm-core/backends/{scalar,aarch64}`.

**Evidence status:** Validated across host tests, bare-metal QEMU `virt`, and **physical Nokia 7.2 (`DDV_sprout`, Qualcomm SDM660, 8-core PSCI 1.0 SMP, EL1 MMU + I/D-caches, read-only 64-bit ADMA2 eMMC loader, live FT8719 touch chat)** on `stories15M-q4_0.gguf`, `SmolLM2-135M-Instruct-Q4_0.gguf`, `SmolLM2-360M-Instruct-Q4_0.gguf`, and `SmolLM2-1.7B-Instruct-Q4_0.gguf`. No pretrained model weights are committed to the repository or downloaded by default.

---

## 1. GGUF Container & Parser Bounds (`model-format`)

- **Container versions:** GGUF v2 and v3 (`Gguf::parse`, `Gguf::parse_shards` for `llama.cpp` `<base>-00001-of-0000N.gguf` splits with `split.no`, `split.count`, `split.tensors.count`).
- **Default parser limits (`model_format::Limits::default()`):**
  - `max_tensors`: `65,536`
  - `max_metadata_kv`: `65,536`
  - `max_string_len`: `1 MiB` (`1 << 20`)
  - `max_array_len`: `4,194,304` (`1 << 22`)
  - `max_dims`: `4`
- **Hard validation:** Rejects bad magic, unsupported GGUF version, duplicate metadata keys or tensor names, misaligned or overlapping tensor byte ranges, out-of-bounds offsets, and integer overflows with typed `GgufError` (never panics; `#![forbid(unsafe_code)]`).

---

## 2. Supported Model Architectures (`ModelArch`)

Selected by `general.architecture` in `vendor/baremetal-llm-core/crates/model-format/src/lib.rs` and `lfm3.rs`:

| `general.architecture` | Enum Variant | Summary | Required Metadata Keys (beyond `general.architecture` & `tokenizer.ggml.tokens`) | Explicit Refusals / Constraints |
|---|---|---|---|---|
| `"llama"` | `ModelArch::Llama` | Standard Llama-family decoder (SmolLM2, TinyLlama, TinyStories) | `llama.embedding_length`, `llama.feed_forward_length`, `llama.block_count`, `llama.attention.head_count`, `llama.context_length`, `llama.attention.layer_norm_rms_epsilon`; optional: `llama.attention.head_count_kv` (defaults to `head_count`), `llama.rope.freq_base` (defaults to `10000.0`), `llama.rope.dimension_count`, `llama.vocab_size` | Rejects non-trivial RoPE scaling (`rope.scaling.type` other than `"none"`/`"linear"` with factor `1.0`), non-zero `attention.sliding_window` / `sliding_window_pattern`, `key_length`/`value_length != dim / n_heads`; tied embeddings supported when `output.weight` is absent. |
| `"qwen35"` | `ModelArch::Qwen35` | Hybrid Gated DeltaNet (recurrent/conv) + gated attention | `qwen35.block_count`, `qwen35.nextn_predict_layers`, `qwen35.embedding_length`, `qwen35.feed_forward_length`, `qwen35.attention.{head_count,head_count_kv,key_length,value_length,layer_norm_rms_epsilon}`, `qwen35.rope.{dimension_count,freq_base,dimension_sections}`, `qwen35.context_length`, `qwen35.ssm.{conv_kernel,state_size,group_count,time_step_rank,inner_size}` | `value_length == key_length`, `rope.dimension_sections` must be 4 non-negative `i32`s summing `<= rope_dims / 2`; cancellation resets recurrent DeltaNet state. |
| `"granitemoe"` | `ModelArch::GraniteMoe` | Llama-style attention + top-k MoE FFN with Granite scales | `granitemoe.{embedding_length,feed_forward_length,block_count,context_length,expert_count,expert_used_count,logit_scale}`, `granitemoe.attention.{head_count,layer_norm_rms_epsilon}`; optional: `head_count_kv`, `rope.freq_base`, `expert_shared_feed_forward_length`, `embedding_scale`, `residual_scale`, `attention.scale` | `logit_scale > 0.0` required; rejects RoPE scaling and sliding window like `llama`. |
| `"lfm3"` | `ModelArch::Lfm3` | ShortConv + sliding/full attention hybrid | `lfm3.{block_count,embedding_length,feed_forward_length,context_length}`, `lfm3.attention.{head_count,head_count_kv[],key_length,value_length,sliding_window,sliding_window_pattern[],layer_norm_rms_epsilon}`, `lfm3.shortconv.l_cache`, `lfm3.rope.{dimension_count,freq_base,freq_base_swa}` | Per-layer `head_count_kv` & `sliding_window_pattern` arrays must match `block_count`; full attention layers require `rope_freqs.weight`. |

Any other `general.architecture` string returns `GgufError::UnsupportedArchitecture`.

---

## 3. Supported Tensor Quantization Types (`compute::GgmlType`)

From `vendor/baremetal-llm-core/crates/compute/src/lib.rs` and `backends/{scalar,aarch64}/src/lib.rs`:

| GGUF `ggml_type` ID | Name | Block Elems | Bytes / Block | Activation Kind | `backend-scalar` | `backend-aarch64` (NEON only, no DotProd) | `backend-aarch64` (NEON + DotProd / FP16) |
|---:|---|---:|---:|---|---|---|---|
| `0` | `F32` | 1 | 4 | F32 | Supported | NEON FMA | NEON FMA |
| `1` | `F16` | 1 | 2 | F32 | Supported | NEON widen-to-F32 | Hardware FP16 widen (`+fp16`) |
| `2` | `Q4_0` | 32 | 18 | `Q8_0` | Supported | NEON widening mul | `SDOT` (`+dotprod`) |
| `3` | `Q4_1` | 32 | 20 | `Q8_0` | Supported | Scalar fallback | `SDOT` (`+dotprod`) |
| `8` | `Q8_0` | 32 | 34 | `Q8_0` | Supported | NEON widening mul | `SDOT` (`+dotprod`) |
| `10` | `Q2_K` | 256 | 84 | `Q8_K` | Supported | NEON low-bit path | NEON + DotProd low-bit path |
| `11` | `Q3_K` | 256 | 110 | `Q8_K` | Supported | NEON low-bit path | NEON + DotProd low-bit path |
| `12` | `Q4_K` | 256 | 144 | `Q8_K` | Supported | Scalar canonical fallback | NEON + `SDOT` (`+dotprod`) |
| `13` | `Q5_K` | 256 | 176 | `Q8_K` | Supported | Scalar canonical fallback | NEON + `SDOT` (`+dotprod`) |
| `14` | `Q6_K` | 256 | 210 | `Q8_K` | Supported | Scalar canonical fallback | NEON + `SDOT` (`+dotprod`) |
| `34` | `TQ1_0` | 256 | 54 | `Q8_K` | Supported | NEON ternary path | NEON + DotProd ternary path |

Internal repacked layouts (`Q4_0x4`, `Q8_0x4`, `Q4_Kx4`, `Q6_Kx4`) are in-memory only and never appear in GGUF files; they accelerate `neon + dotprod` paths and fall back to scalar when DotProd is absent. Any GGUF tensor type ID not listed above (e.g., `Q4_K_S` non-standard IDs, `IQ*`, `BF16`) is rejected at parse time with `GgufError::UnsupportedTensorType`.

**Hardware-policy implication:** Because neither QEMU `cortex-a57` nor the live Nokia 7.2 `/proc/cpuinfo` advertises `asimddp` (DotProd), **`Q4_0`, `Q8_0`, `F16`, and `F32`** are the best-accelerated formats on baseline NEON without DotProd (with `Q4_0` offering the smallest footprint and native NEON widening-multiply kernels).

---

## 4. Tokenizer Modes (`tokenizer`)

Built strictly from GGUF metadata (`tokenizer.ggml.*`):

| `tokenizer.ggml.model` | Mode | Required Keys | Optional Keys | Pre-Tokenizer (`tokenizer.ggml.pre`) |
|---|---|---|---|---|
| `"llama"` | SentencePiece-style (`llm_tokenizer_spm`) | `tokenizer.ggml.tokens` (string array) | `tokenizer.ggml.scores`, `tokenizer.ggml.token_type`, `bos_token_id`, `eos_token_id`, `unknown_token_id`, `add_bos_token` (default `true`), `add_space_prefix` (default `true`) | N/A |
| `"gpt2"` | Byte-level BPE (`llm_tokenizer_bpe`) | `tokenizer.ggml.tokens` (string array), `tokenizer.ggml.merges` (string array) | `tokenizer.ggml.scores`, `tokenizer.ggml.token_type`, `bos_token_id`, `eos_token_id`, `unknown_token_id`, `add_bos_token` (default `false`), `add_space_prefix` (default `false`) | `"default"` (or absent), `"smollm"`, `"refact"`, `"qwen35"`, `"lfm2"` (Llama 3 rules). Any other value returns `TokenizerError::UnsupportedModel`. |

---

## 5. Memory Sizing & Admission Constraints (`inference-core`)

1. **Zero-copy weights:** `Model::load(&gguf)` borrows tensor data slices directly from the GGUF byte buffer (`&'a [u8]`); only small 1-D norm vectors and layer descriptor tables are heap-allocated.
2. **Up-front bounded session admission:** `Session::plan(&model, &opts)` computes exact KV-cache, recurrent/conv state, and scratch buffer totals using checked arithmetic before allocating. `Session::new` refuses any session whose total exceeds `SessionOptions::max_bytes` with `InferenceError::OutOfMemoryBudget`.
3. **KV-cache storage types (`KvType`):**
   - `KvType::F32` (4 bytes/elem, default)
   - `KvType::F16` (2 bytes/elem, halves KV memory)
   - `KvType::Q8_0` (34 bytes per 32 elements, requires `head_dim % 32 == 0`)
4. **Total RAM estimate (resident GGUF):**
   $$\text{RAM} \approx \text{GGUF file bytes} + \text{Tokenizer tables} + \text{Session KV/state/scratch}(\text{context\_len}, \text{KvType}) + \text{Kernel/FDT overhead}$$
   For Llama-family models, KV cache bytes scale linearly with `2 * n_layers * context_len * n_kv_heads * head_dim * bytes_per_kv_elem`.

---

## 6. Recommended Smallest Open-Weight GGUF Models (Not Downloaded)

Checked-in upstream parity vectors exist under `vendor/baremetal-llm-core/tests/vectors/` for these models. **None are downloaded automatically; explicit user approval is required before fetching any external model file.**

| Tier | Model / File | Source Repository | Arch / Tokenizer | Quant | Exact File Size | Estimated QEMU RAM Footprint (`context_len=256`, `F32` KV) | Why It Fits |
|---|---|---|---|---|---:|---:|---|
| **Smallest open-weight smoke model (Recommended first real test)** | `stories260K.gguf` | `ggml-org/tiny-llamas` (Hugging Face) | `llama` / `llama` (SPM) | `F32` | `1,185,376` bytes (~1.13 MiB) | ~4–6 MiB total (weights + tokenizer + KV/scratch) | Tiny footprint fits inside current 256 MiB QEMU `virt` RAM and 64 MiB heap with huge margin; exercises full Llama transformer + SPM tokenizer; checked-in vector `stories260K-f32.json` exists. |
| **Smallest quantized open-weight model (Recommended quantized test)** | `stories15M-q4_0.gguf` | `ggml-org/tiny-llamas` (Hugging Face) | `llama` / `llama` (SPM) | `Q4_0` | `19,077,344` bytes (~18.19 MiB) | ~26–34 MiB total | Exercises `Q4_0` NEON widening-multiply kernels + `Q8_0` activation quantization; fits comfortably in current 256 MiB QEMU RAM; checked-in vector `stories15M-q4_0.json` exists. |
| **Smallest real instruct LLM (Verified on physical Nokia 7.2 via eMMC)** | `SmolLM2-135M-Instruct-Q4_0.gguf` | `bartowski/SmolLM2-135M-Instruct-GGUF` (Hugging Face) | `llama` / `gpt2` (`pre="smollm"`) | `Q4_0` | `91,893,088` bytes (~87.64 MiB) | ~110–135 MiB total (QEMU `-m 512M`; physical Nokia 7.2 Bank 1 + 128 MiB heap: `9.90 MiB` peak live) | Verified on physical Nokia 7.2 (`boot_b` + `system_a` eMMC at `61.7 MiB/s`): **`54.69 tok/s` prefill / `32.31 tok/s` decode (`6.34×`)** across 8 cores, `32/32` parity, zero leaks. |
| **Mid-size instruct LLM (Verified on physical Nokia 7.2 via eMMC + live touch chat)** | `SmolLM2-360M-Instruct-Q4_0.gguf` | `bartowski/SmolLM2-360M-Instruct-GGUF` (Hugging Face) | `llama` / `gpt2` (`pre="smollm"`) | `Q4_0` (`220` Q4_0, `65` F32, `4` Q4_1, `1` Q8_0) | `229,733,280` bytes (~219.09 MiB) | ~245–265 MiB total (physical Nokia 7.2 Bank 1 + 128/256 MiB heap: `14.84 MiB` peak live) | Verified on physical Nokia 7.2 (`boot_b` + `system_a` eMMC at `61.8 MiB/s`, `3,540 ms`, `CRC32=OK`): **`19.56 tok/s` prefill / `11.82 tok/s` decode (`6.53×`)** bench, **`11.5 tok/s` live touch chat**, `32/32` parity, zero leaks. |
| **1.7B instruct LLM (Verified on physical Nokia 7.2 via eMMC + live touch chat)** | `SmolLM2-1.7B-Instruct-Q4_0.gguf` | `bartowski/SmolLM2-1.7B-Instruct-GGUF` (Hugging Face) | `llama` / `gpt2` (`pre="smollm"`) | `Q4_0` (`165` Q4_0, `49` F32, `3` Q4_1, `1` Q6_K tied head) | `993,874,912` bytes (~947.83 MiB) | ~1.05 GiB total (physical Nokia 7.2 Bank 1 `0x1_1800_0000` + `256 MiB` heap, `KvType::F16` = `72 MiB` @ `ctx=384`) | Verified on physical Nokia 7.2 (`boot_b` + `system_a` eMMC `16,681 ms @ 56.8 MiB/s`, `CRC32=OK`, split `Q8_0` layers / `Q8_K` tied `Q6_K` head): **`2.4 tok/s` live touch chat** across 8 cores (`16/16` exact `F16`/`F32` KV host ChatML parity). |
