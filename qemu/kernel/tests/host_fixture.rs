use arm64_feature_policy::{decode_features, Backend as PolicyBackend};
use backend_scalar::Scalar;
use inference_core::{KvType, Model, SessionOptions};
use model_format::{Gguf, Limits};
use platform_api::InlinePool;
use portable_runtime::{
    run_bounded_session, run_bounded_session_selected, verify_multistep_parity, FeatureGate,
};
use tokenizer::Tokenizer;

const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/synthetic_qwen35.gguf");

#[test]
fn checked_in_fixture_runs_tokenizer_prefill_and_decode() {
    let gguf = Gguf::parse(FIXTURE, &Limits::default()).unwrap();
    let tokenizer = Tokenizer::from_gguf(&gguf).unwrap();
    let first = tokenizer.token_id("t1").unwrap();
    let second = tokenizer.token_id("t2").unwrap();
    assert_eq!((first, second), (1, 2));

    let model = Model::load(&gguf).unwrap();
    let opts = SessionOptions {
        context_len: 8,
        max_bytes: 16 * 1024 * 1024,
        kv_type: KvType::F32,
    };
    let mut ticks = 0u64;
    let mut clock = || {
        ticks += 10;
        ticks
    };
    let run = run_bounded_session(
        &model,
        &tokenizer,
        opts,
        &[first, second],
        1,
        &Scalar,
        &InlinePool,
        &mut clock,
    )
    .unwrap();
    assert_eq!(run.generated_tokens, [2, 2]);
    assert_eq!(run.decoded, b"t2t2");
}

#[test]
fn feature_policy_bridge_matches_scalar_oracle_on_fixture() {
    let decoded = decode_features(0, 0, 0);
    let gate = FeatureGate::from_per_core(&[decoded]);
    assert_eq!(gate.policy(), PolicyBackend::Aarch64Neon);
    let selected = gate.select_backend();

    let gguf = Gguf::parse(FIXTURE, &Limits::default()).unwrap();
    let tokenizer = Tokenizer::from_gguf(&gguf).unwrap();
    let model = Model::load(&gguf).unwrap();
    let opts = SessionOptions {
        context_len: 8,
        max_bytes: 16 * 1024 * 1024,
        kv_type: KvType::F32,
    };
    let mut ticks = 0u64;
    let mut clock = || {
        ticks += 25;
        ticks
    };

    let scalar_run = run_bounded_session(
        &model,
        &tokenizer,
        opts,
        &[1, 2],
        4,
        &Scalar,
        &InlinePool,
        &mut clock,
    )
    .unwrap();
    let selected_run = run_bounded_session_selected(
        &model,
        &tokenizer,
        opts,
        &[1, 2],
        4,
        &selected,
        &InlinePool,
        &mut clock,
    )
    .unwrap();

    let parity = verify_multistep_parity(&scalar_run, &selected_run, 1e-4).unwrap();
    assert_eq!(parity.decode_steps, 4);
    assert!(parity.prefill_max_diff <= 1e-4);
    assert!(parity.decode_max_diff <= 1e-4);
}
