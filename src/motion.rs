use glam::{Vec2, vec2};

use crate::rig::Rig;

const TAU: f32 = std::f32::consts::TAU;

/// Small xorshift generator, so animation timing stays deterministic per session.
struct Rng(u32);

impl Rng {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        // Build a float in [1, 2) from the low 23 bits, then shift it to [0, 1).
        f32::from_bits((self.0 & 0x007f_ffff) | 0x3f80_0000) - 1.0
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + self.unit() * (hi - lo)
    }
}

impl MotionFlags {
    const fn new(enabled: bool, follow: bool, blink: bool) -> Self {
        Self {
            enabled,
            follow,
            blink,
        }
    }
}

/// The three independently toggled parts of the idle animation.
#[derive(Clone, Copy)]
pub struct MotionFlags {
    pub enabled: bool,
    pub follow: bool,
    pub blink: bool,
}

impl Default for MotionFlags {
    fn default() -> Self {
        Self::new(true, true, true)
    }
}

/// Procedural idle animation: breathing, blinking, gaze saccades and a cursor-following look.
///
/// Every channel is optional and resolved from the puppet's parameter names, so models with a
/// partial rig still animate whatever they have.
pub struct Motion {
    flags: MotionFlags,

    t: f32,
    pointer: Vec2,
    pointer_active: bool,
    pointer_weight: f32,

    head: Vec2,
    body: Vec2,
    roll: f32,

    gaze: Vec2,
    saccade: Vec2,
    next_saccade: f32,
    next_blink: f32,
    blink_start: f32,
    blink_duration: f32,

    breath_phase: f32,
    rng: Rng,
}

impl Motion {
    pub fn new() -> Self {
        Self {
            flags: MotionFlags::new(true, true, true),
            t: 0.0,
            pointer: Vec2::ZERO,
            pointer_active: false,
            pointer_weight: 0.0,
            head: Vec2::ZERO,
            body: Vec2::ZERO,
            roll: 0.0,
            gaze: Vec2::ZERO,
            saccade: Vec2::ZERO,
            next_saccade: 0.6,
            next_blink: 1.4,
            blink_start: -1.0,
            blink_duration: 0.16,
            breath_phase: 0.0,
            rng: Rng(0x9e37_79b9),
        }
    }

    pub fn reset(&mut self, studio: bool) {
        let rng = std::mem::replace(&mut self.rng, Rng(0x9e37_79b9));
        *self = Self {
            rng,
            flags: self.flags,
            pointer: self.pointer,
            pointer_active: self.pointer_active,
            next_blink: if studio { 2.2 } else { 1.4 },
            ..Self::new()
        };
    }

    /// Cursor position in [-1, 1] per axis, y pointing up.
    pub fn set_pointer(&mut self, x: f32, y: f32, active: bool) {
        self.pointer = vec2(x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
        self.pointer_active = active;
    }

    pub fn set_flags(&mut self, flags: MotionFlags) {
        self.flags = flags;
    }

    /// Advance the animation by `dt` seconds and return the parameter values to apply.
    pub fn update<'a>(&mut self, dt: f32, rig: &'a Rig) -> Vec<(&'a str, Vec2)> {
        if dt <= 0.0 || !self.flags.enabled {
            return Vec::new();
        }
        self.t += dt;
        if rig.studio.is_some() {
            return self.studio_pose(dt, rig);
        }
        let mut out = Vec::with_capacity(9);

        let channels = &rig.channels;

        // Cursor follow fades in and out so the head never snaps to a new target.
        let weight_target = if self.flags.follow && self.pointer_active {
            1.0
        } else {
            0.0
        };
        self.pointer_weight += (weight_target - self.pointer_weight) * (1.0 - (-2.5 * dt).exp());

        // Layered slow sines keep the idle alive when the cursor does not move.
        let idle = vec2(
            (self.t * 0.37).sin() * 0.55 + (self.t * 0.83 + 2.1).sin() * 0.16,
            (self.t * 0.29 + 1.3).sin() * 0.45 + (self.t * 0.61).sin() * 0.12,
        ) * 0.42;

        let look = (self.pointer * self.pointer_weight + idle * (1.0 - 0.65 * self.pointer_weight))
            .clamp(Vec2::splat(-1.0), Vec2::ONE);
        self.head = smooth2(self.head, look, 7.5, dt);
        self.body = smooth2(self.body, self.head * 0.42, 3.0, dt);

        let roll_target = (-0.26 * self.head.x + 0.07 * (self.t * 0.23).sin()).clamp(-0.45, 0.45);
        self.roll = smooth_f32(self.roll, roll_target, 5.0, dt);

        // Eyes jump between small targets (saccades), or track the cursor when it is active.
        self.next_saccade -= dt;
        if self.next_saccade <= 0.0 {
            self.next_saccade = self.rng.range(1.1, 3.4);
            let radius = self.rng.range(0.15, 0.55);
            let angle = self.rng.range(0.0, TAU);
            self.saccade = vec2(angle.cos() * radius, angle.sin() * radius * 0.7);
        }
        let gaze_target = if self.flags.follow && self.pointer_active {
            self.pointer * 0.85 + self.saccade * 0.15
        } else {
            self.saccade
        };
        self.gaze = smooth2(self.gaze, gaze_target, 18.0, dt);

        // Randomized blink schedule, with an occasional double blink.
        if self.flags.blink {
            self.next_blink -= dt;
            if self.next_blink <= 0.0 {
                self.blink_start = self.t;
                self.blink_duration = self.rng.range(0.13, 0.18);
                self.next_blink = if self.rng.unit() < 0.18 {
                    self.blink_duration + self.rng.range(0.07, 0.12)
                } else {
                    self.rng.range(2.4, 6.2)
                };
            }
        }
        let closed = if self.flags.blink && self.blink_start >= 0.0 {
            let u = (self.t - self.blink_start) / self.blink_duration;
            if u < 1.0 { blink_curve(u) } else { 0.0 }
        } else {
            0.0
        };

        self.breath_phase = (self.breath_phase + dt * TAU / 4.6) % TAU;
        let breath = 0.5 - 0.5 * self.breath_phase.cos();
        let breath = breath * breath * (3.0 - 2.0 * breath);

        if let Some(i) = channels.head {
            let param = &rig.params[i];
            // Inochi2D pitch is positive up: cursor below center looks down.
            out.push((
                param.name.as_str(),
                param.scaled_norm(vec2(self.head.x, self.head.y)),
            ));
        }
        if let Some(i) = channels.body {
            let param = &rig.params[i];
            out.push((
                param.name.as_str(),
                param.scaled_norm(vec2(self.body.x, self.body.y)),
            ));
        }
        if let Some(i) = channels.head_roll {
            let param = &rig.params[i];
            out.push((param.name.as_str(), param.scaled_norm(vec2(self.roll, 0.0))));
        }
        if let Some(i) = channels.body_roll {
            let param = &rig.params[i];
            out.push((
                param.name.as_str(),
                param.scaled_norm(vec2(self.roll * 0.6, 0.0)),
            ));
        }
        if let Some((i, closed_is_max)) = channels.blink_l {
            let param = &rig.params[i];
            let amount = if closed_is_max { closed } else { 1.0 - closed };
            out.push((param.name.as_str(), param.scaled_unit(vec2(amount, 0.0))));
        }
        if let Some((i, closed_is_max)) = channels.blink_r {
            let param = &rig.params[i];
            // A touch less closure on one eye reads as more natural than a perfect match.
            let amount = if closed_is_max {
                closed * 0.97
            } else {
                1.0 - closed * 0.97
            };
            out.push((param.name.as_str(), param.scaled_unit(vec2(amount, 0.0))));
        }
        if let Some(i) = channels.gaze_l {
            let param = &rig.params[i];
            out.push((
                param.name.as_str(),
                param.scaled_norm(vec2(self.gaze.x, self.gaze.y)),
            ));
        }
        if let Some(i) = channels.gaze_r {
            let param = &rig.params[i];
            out.push((
                param.name.as_str(),
                param.scaled_norm(vec2(self.gaze.x, self.gaze.y)),
            ));
        }
        if let Some(i) = channels.breath {
            let param = &rig.params[i];
            out.push((param.name.as_str(), param.scaled_unit(vec2(breath, 0.0))));
        }

        out
    }

    fn studio_pose(&mut self, dt: f32, rig: &Rig) -> Vec<(&'static str, Vec2)> {
        let t = self.t;
        let tracking = self.flags.follow && self.pointer_active;
        let target = if tracking { self.pointer } else { Vec2::ZERO };
        self.head = smooth2(self.head, target, 8.5, dt);
        let x = self.head.x;
        let y = self.head.y;
        // Fade the demo into cursor tracking without adding drift to a held pose.
        self.pointer_weight = smooth_f32(self.pointer_weight, f32::from(!tracking), 8.5, dt);
        let idle = self.pointer_weight;
        let head = vec2(0.8 * x, 0.6 * y)
            + idle
                * vec2(
                    (16.0 * (t * 0.92).sin() + 4.0 * (t * 0.37).sin()) / 30.0,
                    8.0 * (t * 1.2).sin() / 30.0,
                );
        let body = vec2(9.5 * x / 15.0, 0.45 * y)
            + idle * vec2(0.5 * (t * 0.92 - 0.35).sin(), 0.35 * (t * 1.2 - 0.4).sin());
        let gaze =
            vec2(0.88 * x, 0.75 * y) + idle * vec2(0.7 * (t * 1.35).sin(), 0.32 * (t * 0.85).sin());
        let roll = -0.25 * x + idle * 0.25 * (t * 0.78).cos();
        let lean = (-5.5 * x + idle * 5.2 * (t * 0.78 - 0.32).cos()) / 12.0;
        let left = -0.14 * x + 0.08 * y + idle * 0.2 * (t * 1.15).sin();
        let right = 0.14 * x + 0.08 * y + idle * 0.2 * (t * 1.15 + 0.6).sin();
        let blink = self.studio_blink(dt);
        let mut values = vec![
            ("Head:: Yaw-Pitch", head),
            ("Head:: Roll", vec2(roll, 0.0)),
            ("Body:: Yaw-Pitch", body),
            ("Body:: Roll", vec2(lean, 0.0)),
            ("Body:: Left Arm", vec2(left, 0.0)),
            ("Body:: Right Arm", vec2(right, 0.0)),
            ("Eye:: Gaze", gaze),
            ("Eye:: Left:: Blink", vec2(blink, 0.0)),
            ("Eye:: Right:: Blink", vec2(blink, 0.0)),
            ("Breath", vec2(0.5 + 0.5 * (t * 1.82).sin(), 0.0)),
        ];
        values.retain(|(name, _)| rig.index_of(name).is_some());
        values
    }

    fn studio_blink(&mut self, dt: f32) -> f32 {
        if !self.flags.blink {
            return 0.0;
        }
        self.next_blink -= dt;
        if self.next_blink <= 0.0 {
            self.blink_start = self.t;
            self.next_blink = 0.19
                + if self.rng.unit() < 0.16 {
                    0.28
                } else {
                    3.4 * self.rng.range(0.65, 1.35)
                };
        }
        let phase = (self.t - self.blink_start) / 0.19;
        let fraction = if phase < 0.36 {
            phase / 0.36
        } else {
            (1.0 - phase).max(0.0) / 0.64
        };
        (fraction * std::f32::consts::FRAC_PI_2).sin()
    }
}

fn smooth_f32(current: f32, target: f32, rate: f32, dt: f32) -> f32 {
    current + (target - current) * (1.0 - (-rate * dt).exp())
}

fn smooth2(current: Vec2, target: Vec2, rate: f32, dt: f32) -> Vec2 {
    let k = 1.0 - (-rate * dt).exp();
    current + (target - current) * k
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn blink_curve(u: f32) -> f32 {
    if u < 0.35 {
        smoothstep(u / 0.35)
    } else if u < 0.5 {
        1.0
    } else {
        1.0 - smoothstep((u - 0.5) / 0.5)
    }
}
