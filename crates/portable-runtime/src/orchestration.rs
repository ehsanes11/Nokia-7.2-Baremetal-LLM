//! Hardware-independent inference orchestration, parity checking, and
//! structured timing/heap telemetry (`#![no_std]`, `#![forbid(unsafe_code)]`).

use alloc::vec::Vec;
use arm64_feature_policy::{
    common_features, select_backend_for_pool, Backend as PolicyBackend,
    CpuFeatures as PolicyCpuFeatures,
};
use backend_aarch64::Aarch64;
use backend_scalar::Scalar;
use compute::Backend as ComputeBackend;
use inference_core::{Model, NoHook, Session, SessionOptions};
use platform_api::{CpuFeatures as PlatformCpuFeatures, WorkerPool};
use tokenizer::Tokenizer;

/// Fail-closed CPU feature gate derived from per-core decoded feature records.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FeatureGate {
    common: PolicyCpuFeatures,
    policy: PolicyBackend,
}

impl FeatureGate {
    /// Compute the conservative common feature set and backend policy across
    /// all participating worker CPUs. An empty slice fails closed to `Scalar`.
    pub fn from_per_core(per_core: &[PolicyCpuFeatures]) -> Self {
        let common = common_features(per_core);
        let policy = select_backend_for_pool(per_core);
        Self { common, policy }
    }

    pub const fn common_features(&self) -> PolicyCpuFeatures {
        self.common
    }

    pub const fn platform_features(&self) -> PlatformCpuFeatures {
        PlatformCpuFeatures {
            neon: self.common.neon,
            fp16: self.common.fp16,
            dotprod: self.common.dotprod,
            i8mm: self.common.i8mm,
            sve: self.common.sve,
        }
    }

    pub const fn policy(&self) -> PolicyBackend {
        self.policy
    }

    /// Instantiate the compute backend authorized by this feature gate.
    pub const fn select_backend(&self) -> SelectedBackend {
        match self.policy {
            PolicyBackend::Aarch64Neon => {
                SelectedBackend::Aarch64Neon(Aarch64::new(self.platform_features()))
            }
            PolicyBackend::Scalar => SelectedBackend::Scalar(Scalar),
        }
    }
}

/// Concrete compute backend selected by [`FeatureGate`].
#[derive(Clone, Copy, Debug)]
pub enum SelectedBackend {
    Scalar(Scalar),
    Aarch64Neon(Aarch64),
}

impl SelectedBackend {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Scalar(backend) => backend.name(),
            Self::Aarch64Neon(backend) => backend.name(),
        }
    }

    pub const fn is_neon_policy(&self) -> bool {
        matches!(self, Self::Aarch64Neon(_))
    }
}

/// Errors returned by [`run_bounded_session`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunError {
    EmptyPrompt,
    SessionInit,
    PrefillFailed,
    DecodeFailed,
    NonFiniteLogits,
    TimerWentBackwards,
}

/// Output of one bounded prefill + multi-step greedy decode session.
#[derive(Clone, Debug)]
pub struct MultiStepRun {
    pub prefill_logits: Vec<f32>,
    pub decode_step_logits: Vec<Vec<f32>>,
    pub generated_tokens: Vec<u32>,
    pub decoded: Vec<u8>,
    pub prefill_ticks: u64,
    pub decode_ticks: u64,
}

/// Select the argmax token ID from a non-empty finite logit slice.
pub fn greedy_token(logits: &[f32]) -> Option<u32> {
    let first = *logits.first()?;
    if !first.is_finite() {
        return None;
    }
    let mut best_idx = 0usize;
    let mut best_val = first;
    for (index, &value) in logits.iter().enumerate().skip(1) {
        if !value.is_finite() {
            return None;
        }
        if value > best_val {
            best_val = value;
            best_idx = index;
        }
    }
    u32::try_from(best_idx).ok()
}

/// Run a bounded `Session` for `prompt` followed by `decode_steps` greedy
/// autoregressive decode steps, collecting logits and caller-supplied timer ticks.
#[allow(clippy::too_many_arguments)]
pub fn run_bounded_session<B, P, F>(
    model: &Model<'_>,
    tokenizer: &Tokenizer,
    opts: SessionOptions,
    prompt: &[u32],
    decode_steps: usize,
    backend: &B,
    pool: &P,
    now_ticks: &mut F,
) -> Result<MultiStepRun, RunError>
where
    B: ComputeBackend,
    P: WorkerPool,
    F: FnMut() -> u64,
{
    if prompt.is_empty() {
        return Err(RunError::EmptyPrompt);
    }
    let mut session = Session::new(model, opts).map_err(|_| RunError::SessionInit)?;
    let mut hook = NoHook;

    let prefill_start = now_ticks();
    session
        .prefill(prompt, backend, pool, &mut hook)
        .map_err(|_| RunError::PrefillFailed)?;
    let prefill_end = now_ticks();
    let prefill_ticks = prefill_end
        .checked_sub(prefill_start)
        .ok_or(RunError::TimerWentBackwards)?;

    let prefill_logits = session.logits().to_vec();
    let mut next_token = greedy_token(&prefill_logits).ok_or(RunError::NonFiniteLogits)?;

    let mut generated_tokens = Vec::with_capacity(decode_steps + 1);
    generated_tokens.push(next_token);
    let mut decode_step_logits = Vec::with_capacity(decode_steps);

    let decode_start = now_ticks();
    for _ in 0..decode_steps {
        session
            .decode(next_token, backend, pool, &mut hook)
            .map_err(|_| RunError::DecodeFailed)?;
        let step_logits = session.logits().to_vec();
        next_token = greedy_token(&step_logits).ok_or(RunError::NonFiniteLogits)?;
        generated_tokens.push(next_token);
        decode_step_logits.push(step_logits);
    }
    let decode_end = now_ticks();
    let decode_ticks = decode_end
        .checked_sub(decode_start)
        .ok_or(RunError::TimerWentBackwards)?;

    let mut decoded = Vec::new();
    tokenizer.decode(&generated_tokens, &mut decoded);

    Ok(MultiStepRun {
        prefill_logits,
        decode_step_logits,
        generated_tokens,
        decoded,
        prefill_ticks,
        decode_ticks,
    })
}

/// Dispatch [`run_bounded_session`] through a [`SelectedBackend`].
#[allow(clippy::too_many_arguments)]
pub fn run_bounded_session_selected<P, F>(
    model: &Model<'_>,
    tokenizer: &Tokenizer,
    opts: SessionOptions,
    prompt: &[u32],
    decode_steps: usize,
    selected: &SelectedBackend,
    pool: &P,
    now_ticks: &mut F,
) -> Result<MultiStepRun, RunError>
where
    P: WorkerPool,
    F: FnMut() -> u64,
{
    match selected {
        SelectedBackend::Scalar(backend) => run_bounded_session(
            model,
            tokenizer,
            opts,
            prompt,
            decode_steps,
            backend,
            pool,
            now_ticks,
        ),
        SelectedBackend::Aarch64Neon(backend) => run_bounded_session(
            model,
            tokenizer,
            opts,
            prompt,
            decode_steps,
            backend,
            pool,
            now_ticks,
        ),
    }
}

/// Compute the maximum absolute elementwise difference between two equal-length
/// non-empty finite slices.
pub fn max_abs_diff(lhs: &[f32], rhs: &[f32]) -> Option<f32> {
    if lhs.is_empty() || lhs.len() != rhs.len() {
        return None;
    }
    let mut max_diff = 0.0f32;
    for (&a, &b) in lhs.iter().zip(rhs.iter()) {
        if !a.is_finite() || !b.is_finite() {
            return None;
        }
        let diff = (a - b).abs();
        if diff > max_diff {
            max_diff = diff;
        }
    }
    Some(max_diff)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParityReport {
    pub decode_steps: usize,
    pub prefill_max_diff: f32,
    pub decode_max_diff: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParityError {
    InvalidTolerance,
    ShapeOrFiniteMismatch,
    StepCountMismatch,
    PrefillToleranceExceeded { max_diff: f32 },
    DecodeToleranceExceeded { step: usize, max_diff: f32 },
    TokenMismatch,
    DecodedTextMismatch,
}

/// Verify numerical logit parity and exact token/text agreement across prefill
/// and every decode step between a reference run (e.g. Scalar) and a candidate
/// run (e.g. NEON).
pub fn verify_multistep_parity(
    reference: &MultiStepRun,
    candidate: &MultiStepRun,
    max_abs_diff_tol: f32,
) -> Result<ParityReport, ParityError> {
    if !max_abs_diff_tol.is_finite() || max_abs_diff_tol < 0.0 {
        return Err(ParityError::InvalidTolerance);
    }
    let prefill_max_diff = max_abs_diff(&reference.prefill_logits, &candidate.prefill_logits)
        .ok_or(ParityError::ShapeOrFiniteMismatch)?;
    if prefill_max_diff > max_abs_diff_tol {
        return Err(ParityError::PrefillToleranceExceeded {
            max_diff: prefill_max_diff,
        });
    }
    if reference.decode_step_logits.len() != candidate.decode_step_logits.len() {
        return Err(ParityError::StepCountMismatch);
    }

    let mut decode_max_diff = 0.0f32;
    for (step, (ref_logits, cand_logits)) in reference
        .decode_step_logits
        .iter()
        .zip(candidate.decode_step_logits.iter())
        .enumerate()
    {
        let diff =
            max_abs_diff(ref_logits, cand_logits).ok_or(ParityError::ShapeOrFiniteMismatch)?;
        if diff > max_abs_diff_tol {
            return Err(ParityError::DecodeToleranceExceeded {
                step,
                max_diff: diff,
            });
        }
        if diff > decode_max_diff {
            decode_max_diff = diff;
        }
    }

    if reference.generated_tokens != candidate.generated_tokens {
        return Err(ParityError::TokenMismatch);
    }
    if reference.decoded != candidate.decoded {
        return Err(ParityError::DecodedTextMismatch);
    }

    Ok(ParityReport {
        decode_steps: reference.decode_step_logits.len(),
        prefill_max_diff,
        decode_max_diff,
    })
}

/// Convert timer ticks into integer microseconds using checked `u128` math.
pub const fn ticks_to_us(ticks: u64, freq_hz: u64) -> Option<u64> {
    if freq_hz == 0 {
        return None;
    }
    let us = ((ticks as u128) * 1_000_000u128) / (freq_hz as u128);
    if us > u64::MAX as u128 {
        None
    } else {
        Some(us as u64)
    }
}

/// Convert timer ticks into integer nanoseconds using checked `u128` math.
pub const fn ticks_to_ns(ticks: u64, freq_hz: u64) -> Option<u64> {
    if freq_hz == 0 {
        return None;
    }
    let ns = ((ticks as u128) * 1_000_000_000u128) / (freq_hz as u128);
    if ns > u64::MAX as u128 {
        None
    } else {
        Some(ns as u64)
    }
}

/// Structured timing measurements for prefill and decode stages.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimingTelemetry {
    pub cntfrq_hz: u64,
    pub prefill_ticks: u64,
    pub decode_ticks: u64,
    pub prefill_us: u64,
    pub decode_us: u64,
}

impl TimingTelemetry {
    pub const fn from_ticks(cntfrq_hz: u64, prefill_ticks: u64, decode_ticks: u64) -> Option<Self> {
        let Some(prefill_us) = ticks_to_us(prefill_ticks, cntfrq_hz) else {
            return None;
        };
        let Some(decode_us) = ticks_to_us(decode_ticks, cntfrq_hz) else {
            return None;
        };
        Some(Self {
            cntfrq_hz,
            prefill_ticks,
            decode_ticks,
            prefill_us,
            decode_us,
        })
    }
}

/// Platform-agnostic snapshot of bounded heap accounting.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HeapTelemetry {
    pub capacity_bytes: usize,
    pub live_bytes: usize,
    pub live_block_bytes: usize,
    pub peak_live_bytes: usize,
    pub peak_block_bytes: usize,
    pub free_bytes: usize,
    pub free_blocks: usize,
    pub alloc_count: u64,
    pub dealloc_count: u64,
}

impl HeapTelemetry {
    pub const fn live_allocs(self) -> u64 {
        self.alloc_count.saturating_sub(self.dealloc_count)
    }

    pub const fn conserved(self) -> bool {
        self.live_block_bytes.saturating_add(self.free_bytes) == self.capacity_bytes
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReclamationError {
    ConservationViolated,
    LeakedBytes,
    NoDeallocationsObserved,
    NonDeterministicPeak,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReclamationReport {
    pub baseline_live_bytes: usize,
    pub session1_peak_live: usize,
    pub session2_peak_live: usize,
    pub session1_peak_block: usize,
    pub session2_peak_block: usize,
    pub after_session1_live: usize,
    pub after_session2_live: usize,
    pub free_bytes: usize,
    pub free_blocks: usize,
    pub alloc_count: u64,
    pub dealloc_count: u64,
}

/// Verify that two consecutive bounded sessions reclaimed every allocation back
/// to `baseline` with deterministic peak usage and exact heap conservation.
#[allow(clippy::too_many_arguments)]
pub fn verify_reclamation_cycle(
    baseline: HeapTelemetry,
    after_prev: HeapTelemetry,
    after_s1: HeapTelemetry,
    s1_peak_live: usize,
    s1_peak_block: usize,
    after_s2: HeapTelemetry,
    s2_peak_live: usize,
    s2_peak_block: usize,
) -> Result<ReclamationReport, ReclamationError> {
    if !baseline.conserved()
        || !after_prev.conserved()
        || !after_s1.conserved()
        || !after_s2.conserved()
    {
        return Err(ReclamationError::ConservationViolated);
    }
    let matches_baseline = |snap: HeapTelemetry| {
        snap.live_bytes == baseline.live_bytes
            && snap.live_block_bytes == baseline.live_block_bytes
            && snap.free_bytes == baseline.free_bytes
            && snap.live_allocs() == baseline.live_allocs()
    };
    if !matches_baseline(after_prev) || !matches_baseline(after_s1) || !matches_baseline(after_s2) {
        return Err(ReclamationError::LeakedBytes);
    }
    if after_s1.dealloc_count <= after_prev.dealloc_count
        || after_s2.dealloc_count <= after_s1.dealloc_count
    {
        return Err(ReclamationError::NoDeallocationsObserved);
    }
    if s1_peak_live != s2_peak_live || s1_peak_block != s2_peak_block {
        return Err(ReclamationError::NonDeterministicPeak);
    }
    Ok(ReclamationReport {
        baseline_live_bytes: baseline.live_bytes,
        session1_peak_live: s1_peak_live,
        session2_peak_live: s2_peak_live,
        session1_peak_block: s1_peak_block,
        session2_peak_block: s2_peak_block,
        after_session1_live: after_s1.live_bytes,
        after_session2_live: after_s2.live_bytes,
        free_bytes: after_s2.free_bytes,
        free_blocks: after_s2.free_blocks,
        alloc_count: after_s2.alloc_count,
        dealloc_count: after_s2.dealloc_count,
    })
}

/// Combined structured telemetry for one validated runtime execution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunTelemetry {
    pub backend_name: &'static str,
    pub timing: TimingTelemetry,
    pub parity: Option<ParityReport>,
    pub reclamation: ReclamationReport,
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use arm64_feature_policy::decode_features;
    use inference_core::KvType;
    use model_format::{Gguf, Limits};
    use platform_api::InlinePool;

    const SYNTHETIC_GGUF: &[u8] = include_bytes!("../../../tests/fixtures/synthetic_qwen35.gguf");

    #[test]
    fn feature_gate_selects_neon_only_when_all_cores_support_it() {
        let empty = FeatureGate::from_per_core(&[]);
        assert_eq!(empty.policy(), PolicyBackend::Scalar);
        assert!(!empty.select_backend().is_neon_policy());
        assert_eq!(empty.select_backend().name(), "scalar");

        let mixed = FeatureGate::from_per_core(&[
            PolicyCpuFeatures {
                neon: true,
                dotprod: true,
                ..PolicyCpuFeatures::default()
            },
            PolicyCpuFeatures {
                neon: false,
                ..PolicyCpuFeatures::default()
            },
        ]);
        assert_eq!(mixed.policy(), PolicyBackend::Scalar);
        assert!(!mixed.common_features().neon);

        let all_neon =
            FeatureGate::from_per_core(&[decode_features(0, 1 << 44, 0), decode_features(0, 0, 0)]);
        assert_eq!(all_neon.policy(), PolicyBackend::Aarch64Neon);
        assert!(all_neon.common_features().neon);
        assert!(!all_neon.common_features().dotprod);
        assert!(all_neon.select_backend().is_neon_policy());
    }

    #[test]
    fn greedy_token_and_max_abs_diff_handle_edge_cases() {
        assert_eq!(greedy_token(&[]), None);
        assert_eq!(greedy_token(&[1.0, f32::NAN]), None);
        assert_eq!(greedy_token(&[-2.0, 0.5, 3.25, 3.0]), Some(2));

        assert_eq!(max_abs_diff(&[], &[]), None);
        assert_eq!(max_abs_diff(&[1.0], &[1.0, 2.0]), None);
        assert_eq!(max_abs_diff(&[1.0, f32::INFINITY], &[1.0, 2.0]), None);
        assert_eq!(max_abs_diff(&[1.0, 2.5], &[1.25, 2.0]), Some(0.5));
    }

    #[test]
    fn parity_verification_reports_pass_and_all_failure_modes() {
        let base = MultiStepRun {
            prefill_logits: vec![0.1, 0.9],
            decode_step_logits: vec![vec![0.2, 0.8], vec![0.3, 0.7]],
            generated_tokens: vec![1, 1, 1],
            decoded: b"t1t1t1".to_vec(),
            prefill_ticks: 100,
            decode_ticks: 200,
        };
        let mut close = base.clone();
        close.prefill_logits[1] += 1e-6;
        close.decode_step_logits[1][0] -= 2e-6;

        let report = verify_multistep_parity(&base, &close, 1e-4).unwrap();
        assert_eq!(report.decode_steps, 2);
        assert!(report.prefill_max_diff <= 1e-4);
        assert!(report.decode_max_diff <= 1e-4);

        assert_eq!(
            verify_multistep_parity(&base, &close, -1.0),
            Err(ParityError::InvalidTolerance)
        );

        let mut bad_prefill = base.clone();
        bad_prefill.prefill_logits[0] += 1.0;
        assert!(matches!(
            verify_multistep_parity(&base, &bad_prefill, 1e-4),
            Err(ParityError::PrefillToleranceExceeded { .. })
        ));

        let mut bad_step = base.clone();
        bad_step.decode_step_logits[1][1] += 0.5;
        assert!(matches!(
            verify_multistep_parity(&base, &bad_step, 1e-4),
            Err(ParityError::DecodeToleranceExceeded { step: 1, .. })
        ));

        let mut bad_count = base.clone();
        bad_count.decode_step_logits.pop();
        assert_eq!(
            verify_multistep_parity(&base, &bad_count, 1e-4),
            Err(ParityError::StepCountMismatch)
        );

        let mut bad_tokens = base.clone();
        bad_tokens.generated_tokens[0] = 0;
        assert_eq!(
            verify_multistep_parity(&base, &bad_tokens, 1e-4),
            Err(ParityError::TokenMismatch)
        );

        let mut bad_text = base.clone();
        bad_text.decoded = b"other".to_vec();
        assert_eq!(
            verify_multistep_parity(&base, &bad_text, 1e-4),
            Err(ParityError::DecodedTextMismatch)
        );
    }

    #[test]
    fn timing_and_reclamation_telemetry_validate_invariants() {
        assert_eq!(ticks_to_us(62_500, 62_500_000), Some(1_000));
        assert_eq!(ticks_to_ns(62_500, 62_500_000), Some(1_000_000));
        assert_eq!(TimingTelemetry::from_ticks(0, 10, 20), None);
        let timing = TimingTelemetry::from_ticks(62_500_000, 62_500, 125_000).unwrap();
        assert_eq!(timing.prefill_us, 1_000);
        assert_eq!(timing.decode_us, 2_000);

        let baseline = HeapTelemetry {
            capacity_bytes: 1000,
            live_bytes: 100,
            live_block_bytes: 128,
            peak_live_bytes: 100,
            peak_block_bytes: 128,
            free_bytes: 872,
            free_blocks: 1,
            alloc_count: 10,
            dealloc_count: 2,
        };
        let after_prev = HeapTelemetry {
            alloc_count: 20,
            dealloc_count: 12,
            ..baseline
        };
        let after_s1 = HeapTelemetry {
            alloc_count: 30,
            dealloc_count: 22,
            ..baseline
        };
        let after_s2 = HeapTelemetry {
            alloc_count: 40,
            dealloc_count: 32,
            ..baseline
        };
        let rep =
            verify_reclamation_cycle(baseline, after_prev, after_s1, 500, 544, after_s2, 500, 544)
                .unwrap();
        assert_eq!(rep.baseline_live_bytes, 100);
        assert_eq!(rep.session1_peak_live, 500);
        assert_eq!(rep.session2_peak_live, 500);

        // Non-deterministic peak rejected.
        assert_eq!(
            verify_reclamation_cycle(baseline, after_prev, after_s1, 500, 544, after_s2, 512, 544),
            Err(ReclamationError::NonDeterministicPeak)
        );
        // Leak rejected.
        let leaked = HeapTelemetry {
            live_bytes: 116,
            live_block_bytes: 144,
            free_bytes: 856,
            alloc_count: 41,
            dealloc_count: 32,
            ..baseline
        };
        assert_eq!(
            verify_reclamation_cycle(baseline, after_prev, after_s1, 500, 544, leaked, 500, 544),
            Err(ReclamationError::LeakedBytes)
        );
        // Conservation violation rejected.
        let corrupt = HeapTelemetry {
            free_bytes: 800,
            ..after_s2
        };
        assert_eq!(
            verify_reclamation_cycle(baseline, after_prev, after_s1, 500, 544, corrupt, 500, 544),
            Err(ReclamationError::ConservationViolated)
        );
        // Missing deallocations rejected.
        assert_eq!(
            verify_reclamation_cycle(
                baseline, after_prev, after_prev, 500, 544, after_s2, 500, 544
            ),
            Err(ReclamationError::NoDeallocationsObserved)
        );
    }

    #[test]
    fn bounded_session_runner_executes_and_verifies_parity_on_fixture() {
        let gguf = Gguf::parse(SYNTHETIC_GGUF, &Limits::default()).unwrap();
        let tokenizer = Tokenizer::from_gguf(&gguf).unwrap();
        let model = Model::load(&gguf).unwrap();
        let opts = SessionOptions {
            context_len: 8,
            max_bytes: 16 * 1024 * 1024,
            kv_type: KvType::F32,
        };
        let mut clock = 1000u64;
        let mut tick = || {
            clock += 50;
            clock
        };

        assert_eq!(
            run_bounded_session(
                &model,
                &tokenizer,
                opts,
                &[],
                2,
                &Scalar,
                &InlinePool,
                &mut tick
            )
            .unwrap_err(),
            RunError::EmptyPrompt
        );

        let scalar_run = run_bounded_session(
            &model,
            &tokenizer,
            opts,
            &[1, 2],
            4,
            &Scalar,
            &InlinePool,
            &mut tick,
        )
        .unwrap();
        assert_eq!(scalar_run.generated_tokens, vec![2, 2, 2, 2, 2]);
        assert_eq!(scalar_run.decoded, b"t2t2t2t2t2");
        assert_eq!(scalar_run.prefill_ticks, 50);
        assert_eq!(scalar_run.decode_ticks, 50);

        let gate = FeatureGate::from_per_core(&[decode_features(0, 0, 0)]);
        let selected = gate.select_backend();
        let selected_run = run_bounded_session_selected(
            &model,
            &tokenizer,
            opts,
            &[1, 2],
            4,
            &selected,
            &InlinePool,
            &mut tick,
        )
        .unwrap();
        let parity = verify_multistep_parity(&scalar_run, &selected_run, 1e-4).unwrap();
        assert_eq!(parity.decode_steps, 4);
        assert!(parity.prefill_max_diff <= 1e-4);
        assert!(parity.decode_max_diff <= 1e-4);
    }
}
