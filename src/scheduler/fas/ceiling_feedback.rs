use std::time::{Duration, Instant};

use log::debug;

const SETTLE_MS: f32 = 30.0;
const OBSERVATION_TIME: Duration = Duration::from_millis(150);
const RETRY_DELAY: Duration = Duration::from_secs(2);

struct CeilingTrial {
    previous_perf: f32,
    baseline_ms: f32,
    applied_at: Instant,
    total_ms: f32,
    frames: u32,
}

#[derive(Default)]
pub(super) struct CeilingFeedback {
    trial: Option<CeilingTrial>,
    retry_at: Option<Instant>,
}

impl CeilingFeedback {
    pub(super) fn can_raise(&self, now: Instant) -> bool {
        self.trial.is_none() && self.retry_at.is_none_or(|retry| now >= retry)
    }

    pub(super) fn ceiling_raised(
        &mut self,
        previous_perf: f32,
        baseline_ms: f32,
        applied_at: Instant,
    ) {
        // Policies can apply the same increase on different frames. Measure from
        // the last write while retaining the original baseline for rollback.
        if let Some(trial) = &mut self.trial {
            trial.applied_at = applied_at;
            trial.total_ms = 0.0;
            trial.frames = 0;
        } else {
            self.trial = Some(CeilingTrial {
                previous_perf,
                baseline_ms,
                applied_at,
                total_ms: 0.0,
                frames: 0,
            });
        }
    }

    pub(super) fn ceiling_lowered(&mut self) {
        self.trial = None;
    }

    pub(super) fn observe(
        &mut self,
        frame_ms: f32,
        budget_ms: f32,
        sampled_at: Instant,
        now: Instant,
    ) -> Option<f32> {
        let trial = self.trial.as_mut()?;
        let elapsed = sampled_at.checked_duration_since(trial.applied_at)?;
        if elapsed.as_secs_f32() * 1000.0 < frame_ms + SETTLE_MS {
            return None;
        }

        trial.total_ms += frame_ms;
        trial.frames += 1;
        if elapsed < OBSERVATION_TIME || trial.frames < 3 {
            return None;
        }

        let trial = self.trial.take().unwrap();
        let mean_ms = trial.total_ms / trial.frames as f32;
        if mean_ms <= budget_ms || mean_ms <= trial.baseline_ms * 0.95 {
            debug!(
                "[FAS] Ceiling increase kept: frame time {:.2} -> {mean_ms:.2} ms",
                trial.baseline_ms
            );
            return None;
        }

        self.retry_at = Some(now + RETRY_DELAY);
        debug!(
            "[FAS] Reverting ceiling increase: frame time {:.2} -> {mean_ms:.2} ms",
            trial.baseline_ms
        );
        Some(trial.previous_perf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(
        feedback: &mut CeilingFeedback,
        start: Instant,
        after_ms: u64,
        frame_ms: f32,
    ) -> Option<f32> {
        let sampled_at = start + Duration::from_millis(after_ms);
        feedback.observe(frame_ms, 17.5, sampled_at, sampled_at)
    }

    #[test]
    fn unchanged_slow_frames_restore_the_previous_ceiling_and_pause_increases() {
        let start = Instant::now();
        let mut feedback = CeilingFeedback::default();
        feedback.ceiling_raised(0.40, 33.0, start);
        assert!(!feedback.can_raise(start));
        for after_ms in [30, 70, 105] {
            assert_eq!(sample(&mut feedback, start, after_ms, 33.0), None);
        }
        assert_eq!(sample(&mut feedback, start, 150, 33.0), Some(0.40));
        assert!(!feedback.can_raise(start + Duration::from_secs(2)));
        assert!(feedback.can_raise(start + Duration::from_millis(2_150)));
    }

    #[test]
    fn improved_frames_allow_another_increase_without_waiting() {
        let start = Instant::now();
        let mut feedback = CeilingFeedback::default();
        feedback.ceiling_raised(0.40, 33.0, start);
        for after_ms in [65, 100, 150] {
            assert_eq!(sample(&mut feedback, start, after_ms, 27.0), None);
        }
        assert!(feedback.can_raise(start + OBSERVATION_TIME));
    }

    #[test]
    fn delayed_samples_and_later_policy_writes_do_not_pollute_the_measurement() {
        let start = Instant::now();
        let mut feedback = CeilingFeedback::default();
        feedback.ceiling_raised(0.40, 33.0, start);
        sample(&mut feedback, start, 100, 7.0);
        feedback.ceiling_raised(0.55, 20.0, start + Duration::from_millis(110));
        assert_eq!(sample(&mut feedback, start, 105, 7.0), None);
        for after_ms in [180, 215] {
            assert_eq!(sample(&mut feedback, start, after_ms, 33.0), None);
        }
        assert_eq!(sample(&mut feedback, start, 265, 33.0), Some(0.40));
    }
}
