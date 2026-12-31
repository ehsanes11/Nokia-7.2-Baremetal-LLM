use backend_scalar::Scalar;
use inference_core::{KvType, Model, NoHook, Session, SessionOptions};
use model_format::{Gguf, Limits};
use platform_api::InlinePool;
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

fn greedy_token(logits: &[f32]) -> u32 {
    let mut best = 0usize;
    for index in 1..logits.len() {
        if logits[index] > logits[best] {
            best = index;
        }
    }
    best as u32
}
