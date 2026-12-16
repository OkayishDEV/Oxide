use gpui::Animation;
use std::time::Duration;

/// Exponential ease-out (strictly within `0.0..=1.0` for GPUI `Animation::with_easing`).
/// Snappy launch with a silky, long deceleration tail for panels and drawers.
pub fn expo_out(delta: f32) -> f32 {
    let t = delta.clamp(0.0, 1.0);
    if t >= 1.0 {
        1.0
    } else {
        (1.0 - 2.0_f32.powf(-10.0 * t)).clamp(0.0, 1.0)
    }
}

/// Smooth ease-in-out cubic (strictly within `0.0..=1.0`) for closing/dismissal motions.
pub fn cubic_in_out(delta: f32) -> f32 {
    let t = delta.clamp(0.0, 1.0);
    let v = if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    };
    v.clamp(0.0, 1.0)
}

/// Critically-damped spring curve (strictly within `0.0..=1.0` so GPUI's `debug_assert!`
/// never fires). Fast initial impulse with crisp, zero-jitter settling.
pub fn spring_out(delta: f32) -> f32 {
    let t = delta.clamp(0.0, 1.0);
    if t >= 1.0 {
        return 1.0;
    }
    if t <= 0.0 {
        return 0.0;
    }
    // Critically damped spring: 1 - (1 + ωt) * e^(-ωt), normalized to reach 1.0 at t=1
    let omega = 9.0_f32;
    let raw = 1.0 - (1.0 + omega * t) * (-omega * t).exp();
    let end = 1.0 - (1.0 + omega) * (-omega).exp();
    (raw / end).clamp(0.0, 1.0)
}

/// True underdamped spring curve WITH subtle overshoot (~5%) for use inside animator closures
/// driven by linear `delta` (never passed directly to GPUI's `with_easing`).
pub fn spring_overshoot(delta: f32) -> f32 {
    let t = delta.clamp(0.0, 1.0);
    if t >= 1.0 {
        return 1.0;
    }
    if t <= 0.0 {
        return 0.0;
    }
    let raw = 1.0 - (-6.5 * t).exp() * (9.0 * t).cos();
    let end = 1.0 - (-6.5_f32).exp() * (9.0_f32).cos();
    raw / end
}

/// Compute staggered local progress `0.0..=1.0` for item `index` in a cascading list.
pub fn stagger_progress(delta: f32, index: usize, step: f32) -> f32 {
    let start = (index as f32 * step).min(0.55);
    let span = (1.0 - start).max(0.25);
    let local = ((delta - start) / span).clamp(0.0, 1.0);
    expo_out(local)
}

pub fn panel_slide_anim() -> Animation {
    Animation::new(Duration::from_millis(280)).with_easing(expo_out)
}

pub fn panel_close_anim() -> Animation {
    Animation::new(Duration::from_millis(200)).with_easing(cubic_in_out)
}

/// Linear timeline for modals/popups that compute `spring_overshoot(delta)` inside the animator.
pub fn modal_spring_anim() -> Animation {
    Animation::new(Duration::from_millis(260))
}

pub fn modal_exit_anim() -> Animation {
    Animation::new(Duration::from_millis(160)).with_easing(cubic_in_out)
}

pub fn micro_spring_anim() -> Animation {
    Animation::new(Duration::from_millis(220)).with_easing(spring_out)
}

pub fn quick_slide_anim() -> Animation {
    Animation::new(Duration::from_millis(210)).with_easing(expo_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpui_easings_strictly_within_unit_interval() {
        for i in 0..=1000 {
            let t = i as f32 / 1000.0;
            for v in [expo_out(t), cubic_in_out(t), spring_out(t)] {
                assert!((0.0..=1.0).contains(&v), "out of 0..=1 range: {v} at t={t}");
            }
        }
        assert_eq!(expo_out(1.0), 1.0);
        assert_eq!(cubic_in_out(1.0), 1.0);
        assert_eq!(spring_out(1.0), 1.0);
    }
}
