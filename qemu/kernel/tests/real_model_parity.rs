//! Host parity tests for real open-weight GGUF models downloaded into `models/`.
//!
//! Marked `#[ignore]` so offline `cargo test --workspace` and
//! `scripts/validate-portable-crates.sh` never require external downloads.
//! Run explicitly with:
//!   cargo +1.94.0 test -p bmllm-qemu-memory-kernel --test real_model_parity -- --ignored --nocapture

use backend_scalar::Scalar;
use inference_core::{KvType, Model, SessionOptions};
use model_format::{Gguf, Limits};
use platform_api::InlinePool;
use portable_runtime::run_bounded_session;
use std::fs;
use std::path::PathBuf;
use tokenizer::Tokenizer;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

/// Minimal parser for the checked-in `tests/vectors/*.json` fields needed here
/// (`prompt`, `prompt_tokens`, `generated`, and step-0..3 top-1 logits).
fn parse_u32_array(json: &str, key: &str) -> Vec<u32> {
    let needle = format!("\"{key}\":");
    let start = json.find(&needle).expect("missing JSON array key") + needle.len();
    let rest = &json[start..];
    let open = rest.find('[').expect("missing '['") + 1;
    let close = rest[open..].find(']').expect("missing ']'") + open;
    rest[open..close]
        .split(',')
        .filter_map(|part| {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.parse::<u32>().expect("valid u32 token id"))
            }
        })
        .collect()
}

fn parse_prompt(json: &str) -> String {
    let needle = "\"prompt\":";
    let start = json.find(needle).expect("missing prompt") + needle.len();
    let rest = json[start..].trim_start();
    assert!(rest.starts_with('"'));
    let end = rest[1..].find('"').expect("unterminated prompt string");
    rest[1..1 + end].to_string()
}

fn verify_model_against_vector(model_rel: &str, vector_rel: &str) {
    let root = repo_root();
    let model_path = root.join(model_rel);
    let vector_path = root.join(vector_rel);

    let model_bytes = fs::read(&model_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", model_path.display()));
    let vector_json = fs::read_to_string(&vector_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", vector_path.display()));

    let prompt = parse_prompt(&vector_json);
    let expected_prompt_tokens = parse_u32_array(&vector_json, "prompt_tokens");
    let expected_generated = parse_u32_array(&vector_json, "generated");
    assert_eq!(expected_generated.len(), 64);

    let gguf = Gguf::parse(&model_bytes, &Limits::default()).expect("GGUF parse");
    let tokenizer = Tokenizer::from_gguf(&gguf).expect("tokenizer load");
    let mut encoded = Vec::new();
    tokenizer
        .encode(&prompt, tokenizer.add_bos, 64, &mut encoded)
        .expect("prompt encode");
    assert_eq!(
        encoded, expected_prompt_tokens,
        "tokenizer parity mismatch for {model_rel}"
    );

    let model = Model::load(&gguf).expect("model load");
    let opts = SessionOptions {
        context_len: 128,
        max_bytes: 64 * 1024 * 1024,
        kv_type: KvType::F32,
    };
    let mut ticks = 0u64;
    let mut clock = || {
        ticks += 1;
        ticks
    };
    let run = run_bounded_session(
        &model,
        &tokenizer,
        opts,
        &encoded,
        expected_generated.len() - 1,
        &Scalar,
        &InlinePool,
        &mut clock,
    )
    .expect("bounded session run");

    assert_eq!(
        run.generated_tokens, expected_generated,
        "generated token sequence diverged from llama.cpp vector for {model_rel}"
    );

    let text = String::from_utf8_lossy(&run.decoded);
    println!(
        "[HOST PARITY PASS] {model_rel} ({} bytes): prompt={prompt:?} matched all {}/{} tokens vs {vector_rel}\n  generated: {prompt}{text}",
        model_bytes.len(),
        run.generated_tokens.len(),
        expected_generated.len(),
    );
}

#[test]
#[ignore = "requires models/stories260K.gguf downloaded with user approval"]
fn stories260k_f32_matches_checked_in_vector() {
    verify_model_against_vector(
        "models/stories260K.gguf",
        "vendor/baremetal-llm-core/tests/vectors/stories260K-f32.json",
    );
}

#[test]
#[ignore = "requires models/stories15M-q4_0.gguf downloaded with user approval"]
fn stories15m_q4_0_matches_checked_in_vector() {
    verify_model_against_vector(
        "models/stories15M-q4_0.gguf",
        "vendor/baremetal-llm-core/tests/vectors/stories15M-q4_0.json",
    );
}

#[test]
#[ignore = "requires models/SmolLM2-135M-Instruct-Q4_0.gguf downloaded with user approval"]
fn smollm2_135m_instruct_q4_0_against_checked_in_vector() {
    let root = repo_root();
    let model_path = root.join("models/SmolLM2-135M-Instruct-Q4_0.gguf");
    let vector_path = root.join("vendor/baremetal-llm-core/tests/vectors/smollm2-135m-q4_0.json");

    let model_bytes = fs::read(&model_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", model_path.display()));
    let vector_json = fs::read_to_string(&vector_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", vector_path.display()));

    let prompt = parse_prompt(&vector_json);
    let expected_prompt_tokens = parse_u32_array(&vector_json, "prompt_tokens");
    let expected_generated = parse_u32_array(&vector_json, "generated");

    let gguf = Gguf::parse(&model_bytes, &Limits::default()).expect("GGUF parse");
    let tokenizer = Tokenizer::from_gguf(&gguf).expect("tokenizer load");
    let mut encoded = Vec::new();
    tokenizer
        .encode(&prompt, tokenizer.add_bos, 64, &mut encoded)
        .expect("prompt encode");
    assert_eq!(
        encoded, expected_prompt_tokens,
        "tokenizer parity mismatch for SmolLM2-135M-Instruct-Q4_0"
    );

    let model = Model::load(&gguf).expect("model load");
    let opts = SessionOptions {
        context_len: 128,
        max_bytes: 128 * 1024 * 1024,
        kv_type: KvType::F32,
    };
    let mut ticks = 0u64;
    let mut clock = || {
        ticks += 1;
        ticks
    };
    let run = run_bounded_session(
        &model,
        &tokenizer,
        opts,
        &encoded,
        expected_generated.len() - 1,
        &Scalar,
        &InlinePool,
        &mut clock,
    )
    .expect("bounded session run");

    let run2 = run_bounded_session(
        &model,
        &tokenizer,
        opts,
        &encoded,
        15,
        &Scalar,
        &InlinePool,
        &mut clock,
    )
    .expect("second deterministic session run");
    assert_eq!(
        &run.generated_tokens[..16],
        run2.generated_tokens.as_slice(),
        "SmolLM2-135M-Instruct-Q4_0 must be bit-deterministic across sessions"
    );

    let matched = run
        .generated_tokens
        .iter()
        .zip(expected_generated.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let text = String::from_utf8_lossy(&run.decoded);
    println!(
        "[HOST SMOLLM2-INSTRUCT PASS] models/SmolLM2-135M-Instruct-Q4_0.gguf ({} bytes): tokenizer=EXACT ({}/{} tokens vs smollm2-135m-q4_0.json), deterministic=16/16, base-vector-prefix={}/{} (vector is base SmolLM2-135M, model is Instruct)\n  prompt={prompt:?}\n  generated: {prompt}{text}",
        model_bytes.len(),
        encoded.len(),
        expected_prompt_tokens.len(),
        matched,
        expected_generated.len(),
    );
}

#[test]
#[ignore = "requires models/SmolLM2-1.7B-Instruct-Q4_0.gguf downloaded with user approval"]
fn smollm2_1_7b_instruct_q4_0_loads_and_generates() {
    let root = repo_root();
    let model_path = root.join("models/SmolLM2-1.7B-Instruct-Q4_0.gguf");
    let model_bytes = fs::read(&model_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", model_path.display()));

    let gguf = Gguf::parse(&model_bytes, &Limits::default()).expect("GGUF parse");
    let tokenizer = Tokenizer::from_gguf(&gguf).expect("tokenizer load");
    let model = Model::load(&gguf).expect("Model::load");

    // Test exact ChatML prompt used by platform/nokia-llm `ai-chat`.
    let im_start = tokenizer.token_id("<|im_start|>").expect("im_start");
    let im_end = tokenizer.token_id("<|im_end|>").expect("im_end");
    let mut encoded = Vec::new();
    encoded.push(im_start);
    tokenizer
        .encode(
            "system\nYou are a helpful, concise AI assistant.",
            false,
            200,
            &mut encoded,
        )
        .unwrap();
    encoded.push(im_end);
    tokenizer.encode("\n", false, 200, &mut encoded).unwrap();
    encoded.push(im_start);
    tokenizer
        .encode(
            "user\nWhat is the capital of France?",
            false,
            200,
            &mut encoded,
        )
        .unwrap();
    encoded.push(im_end);
    tokenizer.encode("\n", false, 200, &mut encoded).unwrap();
    encoded.push(im_start);
    tokenizer
        .encode("assistant\n", false, 200, &mut encoded)
        .unwrap();

    let mut ticks = 0u64;
    let mut clock = || {
        ticks += 1;
        ticks
    };
    let opts_f16 = SessionOptions {
        context_len: 384,
        max_bytes: 192 * 1024 * 1024,
        kv_type: KvType::F16,
    };
    let run_f16 = run_bounded_session(
        &model,
        &tokenizer,
        opts_f16,
        &encoded,
        15,
        &Scalar,
        &InlinePool,
        &mut clock,
    )
    .expect("F16 bounded session run");
    let text_f16 = String::from_utf8_lossy(&run_f16.decoded);
    println!(
        "[HOST SMOLLM2-1.7B F16-KV] tokens={:?}\n  reply: {text_f16:?}",
        run_f16.generated_tokens
    );

    let opts_f32 = SessionOptions {
        context_len: 128,
        max_bytes: 192 * 1024 * 1024,
        kv_type: KvType::F32,
    };
    let run_f32 = run_bounded_session(
        &model,
        &tokenizer,
        opts_f32,
        &encoded,
        15,
        &Scalar,
        &InlinePool,
        &mut clock,
    )
    .expect("F32 bounded session run");
    let text_f32 = String::from_utf8_lossy(&run_f32.decoded);
    println!(
        "[HOST SMOLLM2-1.7B F32-KV] tokens={:?}\n  reply: {text_f32:?}",
        run_f32.generated_tokens
    );
    assert!(
        text_f16.contains("Paris"),
        "expected coherent answer containing 'Paris', got: {text_f16:?}"
    );
    assert_eq!(
        run_f16.generated_tokens, run_f32.generated_tokens,
        "F16 KV and F32 KV diverged on SmolLM2-1.7B"
    );
}
