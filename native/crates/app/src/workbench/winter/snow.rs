//! Bounded, time-based port of the approved winter scene. Only visible panel edges participate.
//! Depth profiles are sampled at a fixed spacing and retained across panel resizes.
use super::Geometry;

const MAX_FLAKES: usize = 440;
const MAX_DUST: usize = 80;
const MAX_SAMPLES: usize = 240;

#[derive(Clone, Copy, Default)]
pub(super) struct Breeze {
    pub point: Option<[f32; 2]>,
    pub velocity: [f32; 2],
    distance: f32,
}

impl Breeze {
    pub fn track(&mut self, point: Option<[f32; 2]>, dt: f32) {
        let [dx, dy] = match (self.point, point) {
            (Some([x, y]), Some([a, b])) if (x - a).hypot(y - b) < 320. => [a - x, b - y],
            _ => [0., 0.],
        };
        self.distance = dx.hypot(dy);
        let drag = (-dt * 7.).exp();
        self.velocity = [self.velocity[0] * drag + dx * 7., self.velocity[1] * drag + dy * 7.].map(|v| v.clamp(-1000., 1000.));
        self.point = point;
    }
}

struct Stream(u32);

impl Stream {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16_777_216.
    }
}

pub(super) struct Flake {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub alpha: f32,
    pub crystal: bool,
    phase: f32,
    speed: f32,
    vx: f32,
    vy: f32,
}

impl Flake {
    fn spawn(rng: &mut Stream, x: f32, y: f32) -> Self {
        let depth = rng.next().powf(1.45);
        let crystal = rng.next() < 0.052;
        Self {
            x,
            y,
            r: if crystal { 3.2 + 1.8 * rng.next() } else { 0.57 + depth * 1.12 },
            alpha: if crystal { 0.53 + depth * 0.18 } else { 0.27 + depth * 0.55 },
            crystal,
            phase: rng.next() * std::f32::consts::TAU,
            speed: 14. + depth * 26. + rng.next() * 5.,
            vx: 0.,
            vy: 0.,
        }
    }

    fn stir(&mut self, dt: f32, breeze: Breeze) {
        let Some([x, y]) = breeze.point else { return };
        let (dx, dy) = (self.x - x, self.y - y);
        if dx.abs() > 119. || dy.abs() > 119. { return; }
        let distance = dx.hypot(dy);
        let influence = (1. - distance / 119.).max(0.).powi(2) * dt;
        let [vx, vy] = breeze.velocity;
        let force = (300. + vx.abs() * 0.68) / (distance + 2.);
        self.vx += influence * (dx * force + vx * 3.7);
        self.vy += influence * (dy * force + vy * 2.35 - 126.);
    }
}

pub(super) struct Dust {
    pub x: f32,
    pub y: f32,
    pub age: f32,
    vx: f32,
    vy: f32,
}

pub(super) struct Bank {
    key: usize,
    pub x: f32,
    pub y: f32,
    pub step: f32,
    pub heights: Vec<f32>,
    caps: Vec<f32>,
    depth: f32,
}

impl Bank {
    fn new(key: usize, x: f32, y: f32, width: f32, depth: f32, old: Option<&Self>) -> Self {
        let n = ((width / 3.5).ceil() as usize).clamp(3, MAX_SAMPLES);
        let step = width / n as f32;
        let phase = key as f32 * 2.371;
        let mut heights = Vec::with_capacity(n + 1);
        let mut caps = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let at = i as f32 * step;
            let taper = (at.min(width - at) / (width * 0.38).min(16.)).clamp(0., 1.);
            let patch = if width > 110. { (0.82 + 0.61 * (at * 0.046 + phase * 2.7).cos()).clamp(0.12, 1.) } else { 1. };
            let hill = 0.73 + 0.22 * (at * 0.077 + phase).sin() + 0.12 * (at * 0.17 + phase * 2.).sin() + 0.052 * (at * 0.43 + phase).cos();
            let cap = depth * taper * (hill * patch).clamp(0., 1.);
            caps.push(cap);
            // Old patches at startup, then only individual flake impacts change the shape.
            let initial = depth * (0.27 + 0.3 * (at * 0.075 + phase).cos() + 0.09 * (at * 0.19).sin()).max(0.);
            let prior = old.map(|bank| bank.sample(i as f32 * (bank.heights.len() - 1) as f32 / n as f32));
            heights.push(prior.unwrap_or(initial).min(cap));
        }
        Self { key, x, y, step, heights, caps, depth }
    }

    fn sample(&self, index: f32) -> f32 {
        let i = (index as usize).min(self.heights.len() - 2);
        self.heights[i] + (self.heights[i + 1] - self.heights[i]) * (index - i as f32)
    }

    fn catch(&mut self, flake: &Flake, last_y: f32, rng: &mut Stream) -> bool {
        if flake.y < self.y - self.depth - 1. || last_y > self.y || last_y > flake.y { return false; }
        let index = (flake.x - self.x) / self.step;
        if index < 0. || index > (self.heights.len() - 1) as f32 { return false; }
        let surface = self.y - self.sample(index) - flake.r.min(0.98);
        if last_y > surface || flake.y < surface || rng.next() > 0.73 { return false; }
        let radius = 3.7 + rng.next() * 4.1;
        for i in (index as usize).saturating_sub(6)..self.heights.len().min(index as usize + 8) {
            let dx = (index - i as f32) * self.step / radius;
            let added = (0.88 + flake.r.min(2.) * 0.54) * (-0.5 * dx * dx).exp();
            self.heights[i] = (self.heights[i] + added).min(self.caps[i]);
        }
        true
    }

    fn brush(&mut self, p: Breeze, dust: &mut Vec<Dust>, rng: &mut Stream) {
        let Some([x, y]) = p.point else { return };
        if (self.y - y).abs() > 21. || x < self.x - 26. || x > self.x + self.step * self.heights.len() as f32 + 26. { return; }
        let impulse = (p.distance * 0.033).min(0.94);
        let mut dislodged = 0.;
        for (i, h) in self.heights.iter_mut().enumerate() {
            let d = (self.x + i as f32 * self.step - x) / 19.;
            if d.abs() < 1.8 {
                let lost = *h * (-d * d).exp() * impulse;
                *h -= lost;
                dislodged += lost;
            }
        }
        for _ in 0..(dislodged * 0.45).round().min(10.) as usize {
            if dust.len() == MAX_DUST { break; }
            dust.push(Dust {
                x: x + rng.next() * 14. - 7.,
                y: self.y - 4.,
                vx: p.velocity[0] * 0.12 + (rng.next() - 0.5) * 95.,
                vy: -30. - rng.next() * 76.,
                age: 0.,
            });
        }
    }
}

pub(super) struct Sky {
    pub geometry: Geometry,
    pub flakes: Vec<Flake>,
    pub dust: Vec<Dust>,
    pub banks: Vec<Bank>,
    rng: Stream,
    time: f32,
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            geometry: Geometry::default(),
            flakes: Vec::with_capacity(MAX_FLAKES),
            dust: Vec::with_capacity(MAX_DUST),
            banks: Vec::with_capacity(32),
            rng: Stream(15122026),
            time: 0.,
        }
    }
}

impl Sky {
    pub fn layout(&mut self, next: Geometry) {
        if next == self.geometry { return; }
        let old = std::mem::replace(&mut self.geometry, next);
        let (w, h) = (next.width, next.height);
        let mut prior = std::mem::take(&mut self.banks);
        if w < 1. || h < 1. {
            self.flakes.clear();
            self.dust.clear();
            return;
        }
        let count = ((w * h / 3680.).round() as usize).clamp(24, MAX_FLAKES);
        self.flakes.truncate(count);
        if old.width > 0. && old.height > 0. {
            for flake in &mut self.flakes {
                flake.x *= w / old.width;
                flake.y *= h / old.height;
            }
        }
        let columns = ((count as f32 * w / h).sqrt().ceil() as usize).clamp(1, count);
        let rows = count.div_ceil(columns);
        for i in self.flakes.len()..count {
            let x = w * ((i % columns) as f32 + self.rng.next()) / columns as f32;
            let y = h * ((i / columns) as f32 + self.rng.next()) / rows as f32;
            self.flakes.push(Flake::spawn(&mut self.rng, x, y));
        }
        // Keep individual banks tied to their owner when the panel moves or is hidden.
        self.banks.reserve(32);
        let mut edge = |key: usize, x: f32, y: f32, width: f32, depth: f32| {
            if width < 10. || y < 1. || y > h || x < 0. || x + width > w + 0.5 { return; }
            if let Some(i) = prior.iter().position(|b| b.key == key) {
                let mut bank = prior.swap_remove(i);
                if (bank.step * (bank.heights.len() - 1) as f32 - width).abs() < 0.2 && bank.depth == depth {
                    bank.x = x;
                    bank.y = y;
                    self.banks.push(bank);
                } else {
                    self.banks.push(Bank::new(key, x, y, width, depth, Some(&bank)));
                }
            } else {
                self.banks.push(Bank::new(key, x, y, width, depth, None));
            }
        };
        if next.title > 0. && w > 640. {
            edge(0, 115., next.title * 0.27, 85., 3.8);
            edge(1, w * 0.5 - 125., (next.title - 35.) * 0.5, 192., 5.);
            edge(2, w - 134., next.title * 0.27, 86., 3.5);
        }
        if let Some([x, y, width, height]) = next.rail {
            for (i, dy) in [2., 49., 93., height - 90.].into_iter().enumerate() {
                if dy < height && dy >= 0. { edge(3 + i, x + width * 0.23, y + dy, width * 0.53, 3.7); }
            }
        }
        for (i, panel) in [next.side, next.auxiliary].into_iter().enumerate() {
            if let Some([x, y, width, _]) = panel {
                edge(7 + i * 2, x + 7., y + 1., width * 0.45, 5.);
                edge(30 + i, x + width * 0.50, y + 1., width * 0.11, 3.2);
                edge(8 + i * 2, x + width * 0.64, y + 1., width * 0.32, 3.7);
            }
        }
        if let Some([x, y, width, height]) = next.editor {
            let tab = (width / 5.).min(151.);
            for i in 0..4 {
                edge(11 + i, x + tab * (i as f32 + 0.12), y + 2., tab * 0.75, if i == 1 { 7.2 } else { 4. });
            }
            edge(15, x + width * 0.89, y + 3., width * 0.09, 3.7);
            if height > 80. {
                for i in 0..3 {
                    edge(16 + i, x + width * (0.54 + 0.15 * i as f32), y + 38., width * 0.125, 3.6);
                }
            }
        }
        if let Some([x, y, width, _]) = next.panel {
            for (i, (start, end, depth)) in [(0.01, 0.16, 7.4), (0.19, 0.36, 4.2), (0.43, 0.67, 5.), (0.76, 0.99, 7.7)].into_iter().enumerate() {
                edge(19 + i, x + width * start, y, width * (end - start), depth);
            }
        }
        if next.status > 0. {
            for (i, (start, span)) in [(0.012, 0.14), (0.18, 0.08), (0.30, 0.14), (0.48, 0.11), (0.66, 0.12), (0.81, 0.08), (0.93, 0.067)].into_iter().enumerate() {
                edge(23 + i, w * start, h - next.status, w * span, 4.);
            }
        }
    }

    pub fn advance(&mut self, dt: f32, p: Breeze) {
        self.time = (self.time + dt) % (std::f32::consts::TAU * 100.);
        if p.distance > 0.6 {
            for bank in &mut self.banks { bank.brush(p, &mut self.dust, &mut self.rng); }
        }
        let drag = (-dt * 1.5).exp();
        self.dust.retain_mut(|f| {
            f.age += dt;
            f.vy += 250. * dt;
            f.vx *= drag;
            f.x += f.vx * dt;
            f.y += f.vy * dt;
            f.age < 0.83
        });
        let drift = (self.time * 0.47).sin() * 5. + (self.time * 1.2).cos() * 2.1;
        let friction = (-3.9 * dt).exp();
        for f in &mut self.flakes {
            f.stir(dt, p);
            f.vx *= friction;
            f.vy *= friction;
            let last_y = f.y;
            f.x += dt * (drift + 7. * (self.time * 0.93 + f.phase).sin() + f.vx);
            f.y += dt * (f.speed + f.vy + (self.time + f.phase).cos() * 2.4);
            f.x = (f.x + 6.).rem_euclid(self.geometry.width + 12.) - 6.;
            if f.y > self.geometry.height + 6. || f.y < -145. || self.banks.iter_mut().any(|b| b.catch(f, last_y, &mut self.rng)) {
                let x = self.rng.next() * self.geometry.width;
                let y = -6. - self.rng.next() * 12.;
                *f = Flake::spawn(&mut self.rng, x, y);
            }
        }
        let compact = (-dt / 63.).exp();
        for bank in &mut self.banks {
            for h in &mut bank.heights { *h *= compact; }
        }
    }
}
