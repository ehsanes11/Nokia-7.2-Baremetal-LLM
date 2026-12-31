use arm64_feature_policy::{
    common_features, decode_features, select_backend_for_pool, Backend as PolicyBackend,
};
use backend_aarch64::Aarch64;
use backend_scalar::Scalar;
use inference_core::{KvType, Model, NoHook, Session, SessionOptions};
use model_format::{Gguf, Limits};
use platform_api::{CpuFeatures as PlatformCpuFeatures, InlinePool};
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
    let mut session = Session::new(
        &model,
        SessionOptions {
            context_len: 8,
            max_bytes: 16 * 1024 * 1024,
            kv_type: KvType::F32,
        },
    )
    .unwrap();
    let mut hook = NoHook;
    session
        .prefill(&[first, second], &Scalar, &InlinePool, &mut hook)
        .unwrap();
    assert_eq!(session.position(), 2);
    assert!(session.logits().iter().all(|value| value.is_finite()));

    let generated = greedy_token(session.logits());
    assert_eq!(generated, 2);
    session
        .decode(generated, &Scalar, &InlinePool, &mut hook)
        .unwrap();
    assert_eq!(session.position(), 3);
    let mut decoded = Vec::new();
    tokenizer.decode(&[generated], &mut decoded);
    assert_eq!(decoded, b"t2");
}

#[test]
fn feature_policy_bridge_matches_scalar_oracle_on_fixture() {
    // Synthetic Cortex-A57-like ID registers: AdvSIMD present (0), FP16/DP/I8MM/SVE absent.
    let decoded = decode_features(0, 0, 0);
    assert!(decoded.neon);
    assert!(!decoded.fp16 && !decoded.dotprod && !decoded.i8mm && !decoded.sve);
    assert_eq!(
        select_backend_for_pool(&[decoded]),
        PolicyBackend::Aarch64Neon
    );
    let pool_features = common_features(&[decoded]);
    let aarch64_backend = Aarch64::new(PlatformCpuFeatures {
        neon: pool_features.neon,
        fp16: pool_features.fp16,
        dotprod: pool_features.dotprod,
        i8mm: pool_features.i8mm,
        sve: pool_features.sve,
    });

    let gguf = Gguf::parse(FIXTURE, &Limits::default()).unwrap();
    let model = Model::load(&gguf).unwrap();
    let opts = SessionOptions {
        context_len: 8,
        max_bytes: 16 * 1024 * 1024,
        kv_type: KvType::F32,
    };

    let mut scalar_session = Session::new(&model, opts).unwrap();
    let mut neon_session = Session::new(&model, opts).unwrap();
    let mut hook = NoHook;

    scalar_session
        .prefill(&[1, 2], &Scalar, &InlinePool, &mut hook)
        .unwrap();
    neon_session
        .prefill(&[1, 2], &aarch64_backend, &InlinePool, &mut hook)
        .unwrap();

    let prefill_max_diff = scalar_session
        .logits()
        .iter()
        .zip(neon_session.logits().iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(prefill_max_diff <= 1e-4, "prefill diff={prefill_max_diff}");
    let mut next_token = greedy_token(scalar_session.logits());
    assert_eq!(next_token, greedy_token(neon_session.logits()));

    for step in 0..4 {
        scalar_session
            .decode(next_token, &Scalar, &InlinePool, &mut hook)
            .unwrap();
        neon_session
            .decode(next_token, &aarch64_backend, &InlinePool, &mut hook)
            .unwrap();
        let step_diff = scalar_session
            .logits()
            .iter()
            .zip(neon_session.logits().iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(step_diff <= 1e-4, "step {step} diff={step_diff}");
        let scalar_next = greedy_token(scalar_session.logits());
        let neon_next = greedy_token(neon_session.logits());
        assert_eq!(scalar_next, neon_next, "step {step} token mismatch");
        next_token = scalar_next;
    }
    assert_eq!(scalar_session.position(), 6);
    assert_eq!(neon_session.position(), 6);
}

fn greedy_token(logits: &[f32]) -> u32 {
    let mut best = 0usize;
    for index in 1..logits.len() {
        if logits[index] > logits[best] {
            best = index;
        }
    }
    best as u32
}
