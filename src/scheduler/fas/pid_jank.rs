/*
 * Copyright (C) 2026 yuki
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

use log::info;

use crate::i18n::t_with_args;
use crate::fluent_args;

use super::pid::scale_frames;
use super::FasController;

pub(super) fn upper_increase_factor(actual_ms: f32, budget_ms: f32, util: Option<f32>) -> f32 {
    if actual_ms <= budget_ms {
        return 0.0;
    }

    // 有新样本时按 CPU 压力决定升幅。缺少样本时允许帧时间独立触发恢复。
    const LOW_UTIL: f32 = 0.30;
    const HIGH_UTIL: f32 = 0.65;
    util.map_or(1.0, |util| ((util - LOW_UTIL) / (HIGH_UTIL - LOW_UTIL)).clamp(0.0, 1.0))
}

impl FasController {
    pub(super) fn cancel_boost(&mut self) {
        if self.downgrade_boost_active {
            self.downgrade_boost_active = false;
            self.downgrade_boost_remaining = 0;
        }
    }

    pub(super) fn scaled_boost_inc(&self) -> f32 {
        let base = self.cfg.downgrade_boost_perf_inc;
        let fps_ratio = 60.0 / self.current_target_fps.max(30.0);
        (base * fps_ratio.sqrt()).clamp(0.06, 0.20)
    }

    // ════════════════════════════════════════════════════════════
    //  Phase 4: PID + Jank
    // ════════════════════════════════════════════════════════════

    pub(super) fn update_pid_and_jank(&mut self, actual_ms: f32, raise_factor: f32) -> &'static str {
        let norm = self.cached_norm;
        let damped = self.gear_dampen_frames > 0;
        let ceil = self.effective_perf_ceil();
        let floor = self.effective_perf_floor().min(ceil);
        let ceil = if damped { self.cfg.damped_perf_cap.clamp(floor, ceil) } else { ceil };
        let budget_ms = self.cached_budget_ms;
        let ema_budget = self.cached_ema_budget;
        let late = actual_ms > ema_budget;

        let ema_err = ema_budget - self.ema_actual_ms;
        let inst_err = budget_ms - actual_ms;
        let old_perf = self.perf_index;

        let crit_ratio = (0.40 + (1.0 - norm) * 0.60).clamp(0.40, 0.80);
        let crit_ms = budget_ms * crit_ratio;
        let heavy_ms = (ema_budget * (0.15 + (1.0 - norm) * 0.20).clamp(0.15, 0.35)).max(2.0);
        let jank_scale = norm;

        let mut act;
        let mut jank_guard: Option<(f32, f32, u32)> = None;

        if inst_err < -crit_ms {
            self.jank_streak += 1;
            let streak_m = (1.0 - (-0.4 * self.jank_streak as f32).exp()).clamp(0.30, 0.85);
            let fps_urgency = (self.current_target_fps / 60.0).sqrt().clamp(1.0, 1.6);
            let inc = if damped { 0.050 * fps_urgency } else { 0.080 * fps_urgency };
            self.perf_index += inc * jank_scale * streak_m;
            act = "crit";
            self.consecutive_normal_frames = 0;
            self.jank_cooldown = scale_frames(self.cfg.jank_cooldown_frames * 3, self.current_target_fps);
            // [紧急跳频] 超大帧 (>50ms, 即掉了 6+ 个 120fps vsync) 直接跳到较高 perf，
            // 不走渐进式爬升，因为按 max_inc ≈ 0.09/帧 从 floor=0.40 爬到 0.70 需要 3-4 帧，
            // 在 120fps 下意味着 25-33ms 的额外卡顿窗口。
            if actual_ms > 50.0 && self.perf_index < 0.70 {
                self.perf_index = 0.70;
            }

            jank_guard = Some((0.55, 0.50, scale_frames(60, self.current_target_fps)));
        } else if late && ema_err < -heavy_ms {
            self.jank_streak += 1;
            let streak_m = (1.0 - (-0.35 * self.jank_streak as f32).exp()).clamp(0.30, 0.70);
            let fps_urgency = (self.current_target_fps / 60.0).sqrt().clamp(1.0, 1.4);
            let inc = if damped { 0.025 * fps_urgency } else { 0.040 * fps_urgency };
            self.perf_index += inc * jank_scale * streak_m;
            act = "heavy";
            self.consecutive_normal_frames = 0;
            let fps_cd_scale = (self.current_target_fps / 60.0).clamp(1.0, 2.5);
            self.jank_cooldown = self.jank_cooldown.max(
                (scale_frames(self.cfg.jank_cooldown_frames, self.current_target_fps) as f32 * fps_cd_scale) as u32);
            jank_guard = Some((0.50, 0.45, scale_frames(30, self.current_target_fps)));
        } else {
            self.jank_streak = 0;
            if late {
                self.consecutive_normal_frames = 0;
            } else {
                self.consecutive_normal_frames += 1;
            }
            let raw = self.pid.compute(ema_err, inst_err, norm, raise_factor > 0.0);
            if raw > 0.0 && !late {
                let d = if self.downgrade_boost_active { 0.0 } else { 1.0 };
                let floor_guard = if self.perf_index < floor + 0.15 { 0.3 } else { 1.0 };
                self.perf_index -= raw * d * norm * floor_guard;
                act = "pid-decay";
            } else if raw < 0.0 && raise_factor > 0.0 {
                // 冷却期内限制常规 PID 升幅，给严重卡顿处理留出恢复时间。
                let jd = if self.jank_cooldown > 0 { 0.25 } else { 1.0 };
                let bd = if self.downgrade_boost_active { 0.0 } else { 1.0 };
                let dd = if damped { 0.5 } else { 1.0 };
                self.perf_index += (-raw) * jd * bd * dd * norm;
                act = "pid-inc";
            } else {
                act = "hold";
            }
        }

        // 紧急兜底
        if raise_factor > 0.0
            && self.fps_window.count() >= 10
            && self.ema_actual_ms > budget_ms / 0.65
            && self.perf_index < 0.50
            && !self.is_loading
            && self.init_time.elapsed().as_millis() > self.cfg.cold_boot_ms as u128
        {
            let deficit_ratio = 1.0 - budget_ms / self.ema_actual_ms;
            let emergency_inc = (0.06 * deficit_ratio * norm).clamp(0.02, 0.10);
            self.perf_index += emergency_inc;
            act = "emergency-inc";
        }

        // 持续慢帧且有提频依据时，允许跳出性能地板。
        let stuck_threshold = (self.current_target_fps * 2.0) as u32;
        if raise_factor > 0.0
            && old_perf <= floor + 0.01
            && self.ema_actual_ms > budget_ms * 1.5
        {
            self.floor_stuck_frames += 1;
            if self.floor_stuck_frames >= stuck_threshold {
                self.perf_index = self.perf_index.max(self.cfg.perf_cold_boot);
                self.pid.reset();
                self.floor_stuck_frames = 0;
                act = "floor-rescue";
            }
        } else {
            self.floor_stuck_frames = 0;
        }

        self.perf_index = self.perf_index.clamp(floor, ceil);
        // base * (fps/60)^0.3，高刷时允许更大的单帧增量。
        let scale = (self.current_target_fps / 60.0).powf(0.3).clamp(0.8, 1.8);
        // crit 和 emergency 不受常规 max_inc 限制，允许单帧大幅拉升
        // 原版 max_inc ≈ 0.092 在 120fps 下需要 7-8 帧才能从 floor 爬到 1.0，
        // 超大帧(139ms)已经卡了 16+ 个 vsync，不能再用渐进式爬升
        let max_inc = if act == "crit" || act == "emergency-inc" {
            (self.cfg.max_inc_normal * scale * 2.5).max(0.15)
        } else if damped {
            (self.cfg.max_inc_damped * scale).max(0.040)
        } else {
            (self.cfg.max_inc_normal * scale).max(0.065)
        };
        // floor-rescue 是死锁自救：必须能真正跳出 perf_floor，
        // 否则会被 max_inc 截断成一次无效的小幅抬升
        if act != "floor-rescue" && self.perf_index > old_perf + max_inc {
            self.perf_index = old_perf + max_inc;
        }
        if self.perf_index > old_perf {
            self.perf_index = old_perf + (self.perf_index - old_perf) * raise_factor;
        }
        self.perf_index = self.perf_index.max(floor);

        if let Some((ratio, minimum, frames)) = jank_guard
            && raise_factor > 0.0 && self.perf_index > old_perf
        {
            let guard = (self.perf_index * ratio).clamp(minimum.min(self.perf_index), self.perf_index);
            self.post_jank_perf_floor = self.post_jank_perf_floor.max(guard);
            self.post_jank_guard_frames = self.post_jank_guard_frames.max(frames);
        }
        if self.post_jank_guard_frames > 0 {
            self.post_jank_guard_frames -= 1;
            let guard_ratio = (self.post_jank_guard_frames as f32
                / scale_frames(60, self.current_target_fps).max(1) as f32).min(1.0);
            let guard = floor + (self.post_jank_perf_floor - floor) * guard_ratio;
            // 恢复地板只限制回落，不能单独驱动再次升频。
            self.perf_index = self.perf_index.max(guard.min(old_perf).min(ceil));
            if self.post_jank_guard_frames == 0 {
                self.post_jank_perf_floor = 0.0;
            }
        }

        if act == "floor-rescue" {
            info!("{}", t_with_args("fas-floor-rescue", &fluent_args!(
                "frames" => stuck_threshold.to_string(),
                "old" => format!("{:.2}", old_perf),
                "avg" => format!("{:.1}", self.fps_window.mean()),
                "new" => format!("{:.2}", self.perf_index)
            )));
        }

        act
    }
}

#[cfg(test)]
mod tests {
    use super::{FasController, upper_increase_factor};
    use std::time::{Duration, Instant};

    #[test]
    fn upper_limit_requires_a_late_frame_and_scales_with_cpu_load() {
        let budget_ms = 17.5;
        assert_eq!(upper_increase_factor(16.0, budget_ms, Some(1.0)), 0.0);
        assert_eq!(upper_increase_factor(25.0, budget_ms, Some(0.0)), 0.0);
        assert!(upper_increase_factor(25.0, budget_ms, Some(0.45)) > 0.0);
        assert!(upper_increase_factor(25.0, budget_ms, Some(0.45)) < 1.0);
        assert_eq!(upper_increase_factor(25.0, budget_ms, Some(0.80)), 1.0);
        assert_eq!(upper_increase_factor(25.0, budget_ms, None), 1.0);
    }

    #[test]
    fn stale_cpu_load_cannot_suppress_an_upper_limit_increase() {
        let mut controller = FasController::new();
        let sampled_at = Instant::now();
        controller.update_cpu_util(0.0, sampled_at);
        assert_eq!(controller.foreground_util(sampled_at), Some(0.0));
        assert_eq!(controller.foreground_util(sampled_at + Duration::from_millis(501)), None);
    }

    #[test]
    fn critical_frame_with_low_cpu_keeps_the_upper_limit() {
        let mut controller = FasController::new();
        controller.perf_index = 0.35;
        assert_eq!(controller.update_pid_and_jank(70.0, 0.0), "crit");
        assert_eq!(controller.perf_index, 0.35);
        assert_eq!(controller.post_jank_guard_frames, 0);
        assert_eq!(controller.update_pid_and_jank(70.0, 1.0), "crit");
        assert!(controller.perf_index > 0.35);
        assert!(controller.perf_index <= controller.cfg.perf_ceil);
    }

    #[test]
    fn downgrade_confirmation_advances_when_cpu_load_blocks_a_boost() {
        let mut controller = FasController::new();
        let before = controller.perf_index;
        controller.evaluate_gear(40.0, 40.0, 0.0);
        assert_eq!(controller.perf_index, before);
        assert!(!controller.downgrade_boost_active);
        assert_eq!(controller.downgrade_confirm_frames, 1);
    }
}
