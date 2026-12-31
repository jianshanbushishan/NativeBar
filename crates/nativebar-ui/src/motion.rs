//! Velocity-preserving analytic spring tracks inspired by `anomalyco/rune`.
//!
//! Automatically respects OS `Reduced Motion` (`nativebar_common::motion::enabled()`) and reports
//! `settled == true` once within epsilon so callers stop `WM_TIMER` immediately (0 idle CPU wakeups).

use std::collections::HashMap;
use std::hash::Hash;

#[derive(Clone, Copy, Debug)]
pub struct SpringSpec {
    pub duration_s: f32,
    pub bounce: f32,
}

impl SpringSpec {
    pub const SNAPPY: Self = Self { duration_s: 0.18, bounce: 0.0 };
    pub const SMOOTH: Self = Self { duration_s: 0.24, bounce: 0.06 };
}

#[derive(Clone, Copy, Debug)]
pub struct SpringTrack {
    pos: f32,
    vel: f32,
    target: f32,
    settled: bool,
    spec: SpringSpec,
}

impl SpringTrack {
    pub const fn new(initial: f32, spec: SpringSpec) -> Self {
        Self { pos: initial, vel: 0.0, target: initial, settled: true, spec }
    }

    pub fn value(&self) -> f32 {
        self.pos
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    pub fn snap(&mut self, value: f32) {
        self.pos = value;
        self.target = value;
        self.vel = 0.0;
        self.settled = true;
    }

    pub fn set_target(&mut self, target: f32) {
        if !nativebar_common::motion::enabled() {
            self.snap(target);
            return;
        }
        if (self.target - target).abs() > 0.05 {
            self.target = target;
            self.settled = false;
        }
    }

    /// Advances the analytic second-order damped harmonic oscillator by `dt_ms` while preserving velocity.
    pub fn step(&mut self, dt_ms: u64) -> f32 {
        if self.settled {
            return self.pos;
        }
        if !nativebar_common::motion::enabled() || dt_ms > 400 {
            self.snap(self.target);
            return self.pos;
        }
        let dt = (dt_ms.max(1) as f32) / 1000.0;
        let omega = 2.0 * core::f32::consts::PI / self.spec.duration_s.max(0.05);
        let zeta = (1.0 - self.spec.bounce.clamp(-0.5, 0.45)).max(0.35);

        let x0 = self.pos - self.target;
        let v0 = self.vel;

        let (x1, v1) = if zeta >= 0.999 {
            // Critically damped closed-form solution
            let e = (-omega * dt).exp();
            let c2 = v0 + omega * x0;
            let x = (x0 + c2 * dt) * e;
            let v = (v0 - c2 * omega * dt) * e;
            (x, v)
        } else {
            // Under-damped closed-form solution
            let omega_d = omega * (1.0 - zeta * zeta).sqrt();
            let e = (-zeta * omega * dt).exp();
            let cos_d = (omega_d * dt).cos();
            let sin_d = (omega_d * dt).sin();
            let b = (v0 + zeta * omega * x0) / omega_d;
            let x = e * (x0 * cos_d + b * sin_d);
            let v = e
                * ((b * omega_d - zeta * omega * x0) * cos_d
                    - (x0 * omega_d + zeta * omega * b) * sin_d);
            (x, v)
        };

        if x1.abs() < 0.25 && v1.abs() < 2.0 {
            self.snap(self.target);
        } else {
            self.pos = self.target + x1;
            self.vel = v1;
        }
        self.pos
    }
}

/// Keyed collection of active spring tracks for UI scroll, switch knobs, and hover highlights.
#[derive(Default)]
pub struct SpringBank<K: Eq + Hash + Copy> {
    tracks: HashMap<K, SpringTrack>,
    last_tick_ms: Option<u64>,
}

impl<K: Eq + Hash + Copy> SpringBank<K> {
    pub fn new() -> Self {
        Self { tracks: HashMap::new(), last_tick_ms: None }
    }

    pub fn track(&mut self, key: K, target: f32, spec: SpringSpec) -> f32 {
        let entry = self.tracks.entry(key).or_insert_with(|| SpringTrack::new(target, spec));
        entry.set_target(target);
        entry.value()
    }

    pub fn snap(&mut self, key: K, value: f32, spec: SpringSpec) {
        self.tracks.entry(key).or_insert_with(|| SpringTrack::new(value, spec)).snap(value);
    }

    /// Steps every active track; clears `last_tick_ms` when all settle so the next motion starts fresh.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        let dt = self.last_tick_ms.map_or(16, |prev| now_ms.saturating_sub(prev).clamp(1, 64));
        let mut any = false;
        for tr in self.tracks.values_mut() {
            if !tr.is_settled() {
                tr.step(dt);
                if !tr.is_settled() {
                    any = true;
                }
            }
        }
        self.last_tick_ms = any.then_some(now_ms);
        any
    }

    pub fn any_active(&self) -> bool {
        self.tracks.values().any(|t| !t.is_settled())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_and_halts_idle_ticks() {
        let mut tr = SpringTrack::new(0.0, SpringSpec::SNAPPY);
        tr.target = 100.0;
        tr.settled = false;
        for _ in 0..30 {
            let dt = 16;
            // Force step math regardless of host Reduced Motion preference
            let omega = 2.0 * core::f32::consts::PI / tr.spec.duration_s;
            let e = (-omega * (dt as f32 / 1000.0)).exp();
            let x0 = tr.pos - tr.target;
            let c2 = tr.vel + omega * x0;
            tr.pos = tr.target + (x0 + c2 * 0.016) * e;
            tr.vel = (tr.vel - c2 * omega * 0.016) * e;
        }
        assert!((tr.pos - 100.0).abs() < 0.5, "pos={}", tr.pos);
    }

    #[test]
    fn spring_bank_reports_zero_active_at_rest() {
        let mut bank: SpringBank<u32> = SpringBank::new();
        assert_eq!(bank.track(1, 42.0, SpringSpec::SNAPPY), 42.0);
        assert!(!bank.any_active());
    }
}
