//! Interruptible spring physics and easing curves inspired by anime keyframe timing.

/// Clamp `v` into `[a, b]`.
#[inline]
pub fn clamp(v: f32, a: f32, b: f32) -> f32 {
    if v < a {
        a
    } else if v > b {
        b
    } else {
        v
    }
}

/// Linear interpolation from `a` to `b` by `t`.
#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Cubic ease-out: `1 - (1 - t)^3`.
#[inline]
pub fn ease_out(t: f32) -> f32 {
    let t = clamp(t, 0.0, 1.0);
    let u = 1.0 - t;
    1.0 - u * u * u
}

/// Cubic ease-in: `t^3`.
#[inline]
pub fn ease_in(t: f32) -> f32 {
    let t = clamp(t, 0.0, 1.0);
    t * t * t
}

/// Back ease-out matching `sakuga-vfx/core.js`: overshoots slightly before settling.
#[inline]
pub fn ease_back(t: f32) -> f32 {
    let t = clamp(t, 0.0, 1.0);
    let u = t - 1.0;
    1.0 + 2.70158 * u * u * u + 1.70158 * u * u
}

/// Damped harmonic spring that can be interrupted at any frame without losing velocity.
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub const fn new(pos: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            pos,
            vel: 0.0,
            target: pos,
            stiffness,
            damping,
        }
    }

    /// Snappy anime-style scale spring (slight overshoot).
    pub const fn snappy(initial: f32) -> Self {
        Self::new(initial, 420.0, 22.0)
    }

    /// Punchy click/impact spring (stronger bounce).
    pub const fn punchy(initial: f32) -> Self {
        Self::new(initial, 540.0, 18.0)
    }

    /// Immediately apply an impulse velocity (e.g. press squash or release pop).
    pub fn impulse(&mut self, dv: f32) {
        self.vel += dv;
    }

    /// Set a new target while keeping current position and velocity.
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Advance the spring using semi-implicit Euler with sub-stepping for stability.
    pub fn step(&mut self, dt: f32) {
        let dt = clamp(dt, 0.0, 0.05);
        if dt == 0.0 {
            return;
        }
        let substeps = 4;
        let h = dt / substeps as f32;
        for _ in 0..substeps {
            let force = -self.stiffness * (self.pos - self.target) - self.damping * self.vel;
            self.vel += force * h;
            self.pos += self.vel * h;
        }
    }

    /// Returns `true` if both position error and velocity are within `eps`.
    pub fn is_settled(&self, eps: f32) -> bool {
        (self.pos - self.target).abs() <= eps && self.vel.abs() <= eps * 10.0
    }

    /// Snap cleanly to target once settled.
    pub fn settle_if_close(&mut self, eps: f32) -> bool {
        if self.is_settled(eps) {
            self.pos = self.target;
            self.vel = 0.0;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target() {
        let mut s = Spring::snappy(0.0);
        s.set_target(1.0);
        for _ in 0..240 {
            s.step(1.0 / 60.0);
        }
        assert!(s.is_settled(0.005), "spring did not settle: {s:?}");
        assert!((s.pos - 1.0).abs() < 0.005);
    }

    #[test]
    fn spring_overshoots_when_punchy() {
        let mut s = Spring::punchy(0.0);
        s.set_target(1.0);
        let mut max_pos = 0.0_f32;
        for _ in 0..60 {
            s.step(1.0 / 60.0);
            if s.pos > max_pos {
                max_pos = s.pos;
            }
        }
        assert!(max_pos > 1.05, "expected overshoot > 1.05, got {max_pos}");
    }

    #[test]
    fn spring_interrupt_preserves_continuity() {
        let mut s = Spring::snappy(0.0);
        s.set_target(10.0);
        for _ in 0..6 {
            s.step(1.0 / 60.0);
        }
        let pos_before = s.pos;
        let vel_before = s.vel;
        assert!(pos_before > 0.0 && vel_before > 0.0);
        s.set_target(0.0);
        assert_eq!(s.pos, pos_before);
        assert_eq!(s.vel, vel_before);
    }

    #[test]
    fn easings_match_endpoints() {
        assert!((ease_out(0.0) - 0.0).abs() < 1e-6);
        assert!((ease_out(1.0) - 1.0).abs() < 1e-6);
        assert!((ease_in(0.0) - 0.0).abs() < 1e-6);
        assert!((ease_in(1.0) - 1.0).abs() < 1e-6);
        assert!((ease_back(0.0) - 0.0).abs() < 1e-4);
        assert!((ease_back(1.0) - 1.0).abs() < 1e-4);
        assert!(ease_back(0.75) > 1.0);
    }
}
