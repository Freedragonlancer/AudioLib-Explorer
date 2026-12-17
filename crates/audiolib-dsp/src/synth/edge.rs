// crates/audiolib-dsp/src/synth/edge.rs
//! Fractional discontinuities for signed saw motion and both edges of PWM.
#[derive(Default)]
pub(super) struct Edge {
    pending: [f64; 3],
    history: [f64; 2],
    valid: usize,
    prev_phase: f64,
}

impl Edge {
    pub fn saw(&mut self, phase: f64, delta: f64) -> f64 {
        let p = phase.rem_euclid(1.);
        let turns = (self.prev_phase + delta - p).round();
        self.prev_phase = p;
        let mut out = 2. * p - 1. + self.pending[0];
        self.pending = [self.pending[1], self.pending[2], 0.];
        // Unresolved multi-turn jumps have zero cycle mean. Never loop
        // proportionally to arbitrary user-supplied modulation depths.
        if delta.abs() > 4. {
            self.valid = 0;
            return out - (2. * p - 1.);
        }
        for i in 0..if delta == 0. { 0 } else { turns.abs() as usize } {
            let distance = if delta > 0. {
                p + i as f64
            } else {
                p - 1. - i as f64
            };
            let d = self.age(distance, delta);
            let jump = -2. * delta.signum();
            // Match the first four Taylor moments of the continuous step
            // minus the sampled step: exp(z*d)/z - 1/(1-exp(-z)).
            // Causal taps leave the modulation graph free of path latency.
            let m0 = d - 0.5;
            let m1 = d * d / 2. - 1. / 12.;
            let m2 = d * d * d / 3.;
            let m3 = d.powi(4) / 4. + 1. / 120.;
            out += jump * (m0 + 11. / 6. * m1 + m2 + m3 / 6.);
            self.pending[0] += jump * (-3. * m1 - 2.5 * m2 - 0.5 * m3);
            self.pending[1] += jump * (1.5 * m1 + 2. * m2 + 0.5 * m3);
            self.pending[2] += jump * (-m1 / 3. - 0.5 * m2 - m3 / 6.);
        }
        self.history = [delta, self.history[0]];
        self.valid = (self.valid + 1).min(2);
        out
    }

    // Backward cubic phase trajectory. At reversals or abrupt steps fall
    // back to the bracketed linear crossing if Newton leaves the interval.
    fn age(&self, distance: f64, delta: f64) -> f64 {
        let linear = (distance / delta).clamp(0., 1.);
        if self.valid < 2 {
            return linear;
        }
        let b = (delta - self.history[0]) * 0.5;
        let c = (delta - 2. * self.history[0] + self.history[1]) / 6.;
        let mut t = linear;
        for _ in 0..3 {
            let error = t * (delta - (t - 1.) * (b - (t - 2.) * c)) - distance;
            let slope = delta - (2. * t - 1.) * b + (3. * t * t - 6. * t + 2.) * c;
            t -= error / slope;
            if !(0.0..=1.0).contains(&t) {
                return linear;
            }
        }
        t
    }
}
