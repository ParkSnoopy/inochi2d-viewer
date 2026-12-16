use std::collections::HashMap;

use glam::{Vec2, vec2};
use inox2d::{params::Param, puppet::Puppet};

use crate::{motion::Motion, studio::Studio};

/// One puppet parameter, with the bounds and default the model declares.
#[derive(Clone)]
pub struct ParamInfo {
    pub name: String,
    pub min: Vec2,
    pub max: Vec2,
    pub defaults: Vec2,
    pub is_vec2: bool,
    pub physics: bool,
}

impl ParamInfo {
    pub fn from_param(param: &Param, physics: bool) -> Self {
        Self {
            name: param.name.clone(),
            min: param.min,
            max: param.max,
            defaults: param.defaults,
            is_vec2: param.is_vec2,
            physics,
        }
    }

    /// Map a normalized [-1, 1] pair onto the parameter's value range.
    pub fn scaled_norm(&self, n: Vec2) -> Vec2 {
        let n = n.clamp(Vec2::splat(-1.0), Vec2::ONE);
        if self.is_vec2 {
            let mid = (self.min + self.max) * 0.5;
            let half = (self.max - self.min) * 0.5;
            mid + n * half
        } else {
            // Only the x component animates; keep y at its default.
            vec2(scaled_norm_x(self.min.x, self.max.x, n.x), self.defaults.y)
        }
    }

    /// Map a normalized [0, 1] pair onto the parameter's value range.
    pub fn scaled_unit(&self, u: Vec2) -> Vec2 {
        let u = u.clamp(Vec2::ZERO, Vec2::ONE);
        if self.is_vec2 {
            self.min + u * (self.max - self.min)
        } else {
            vec2(
                self.min.x + u.x * (self.max.x - self.min.x),
                self.defaults.y,
            )
        }
    }

    pub fn clamp(&self, v: Vec2) -> Vec2 {
        v.clamp(self.min, self.max)
    }
}

fn scaled_norm_x(min: f32, max: f32, n: f32) -> f32 {
    let mid = f32::midpoint(min, max);
    let half = (max - min) * 0.5;
    mid + n.clamp(-1.0, 1.0) * half
}

/// Parameter slots that the motion engine drives, resolved from parameter names.
///
/// Inochi2D models are not required to follow one naming scheme, so each slot is optional
/// and detection stays case-insensitive and prefix-tolerant.
#[derive(Default)]
pub struct Channels {
    pub head: Option<usize>,
    pub body: Option<usize>,
    pub head_roll: Option<usize>,
    pub body_roll: Option<usize>,
    /// (param index, closed value is the maximum)
    pub blink_l: Option<(usize, bool)>,
    pub blink_r: Option<(usize, bool)>,
    pub gaze_l: Option<usize>,
    pub gaze_r: Option<usize>,
    pub breath: Option<usize>,
    /// Parameter that opens the mouth; models commonly ship it open.
    pub mouth: Option<usize>,
}

impl Channels {
    fn detect(params: &[ParamInfo]) -> Self {
        let names: Vec<String> = params.iter().map(|p| p.name.to_lowercase()).collect();
        let mut channels = Self::default();

        for (i, param) in params.iter().enumerate() {
            if param.physics {
                continue;
            }
            let name = &names[i];
            let eye = name.contains("eye");
            let left = name.contains("left");
            let right = name.contains("right");

            if param.is_vec2 && name.contains("yaw") && name.contains("head") {
                channels.head.get_or_insert(i);
            } else if param.is_vec2 && name.contains("yaw") && name.contains("body") {
                channels.body.get_or_insert(i);
            } else if name.contains("roll") && name.contains("head") {
                channels.head_roll.get_or_insert(i);
            } else if name.contains("roll") && name.contains("body") {
                channels.body_roll.get_or_insert(i);
            } else if eye && name.contains("blink") {
                let closed_is_max = !name.contains("open");
                register_eye(
                    &mut channels.blink_l,
                    &mut channels.blink_r,
                    (i, closed_is_max),
                    left,
                    right,
                );
            } else if eye && name.contains("open") {
                register_eye(
                    &mut channels.blink_l,
                    &mut channels.blink_r,
                    (i, false),
                    left,
                    right,
                );
            } else if eye
                && (name.contains("move")
                    || name.contains("gaze")
                    || name.contains("ball")
                    || name.contains("pupil"))
            {
                register_eye(&mut channels.gaze_l, &mut channels.gaze_r, i, left, right);
            } else if name.contains("breath") {
                channels.breath.get_or_insert(i);
            } else if name.contains("mouth") && (name.contains("shape") || name.contains("open")) {
                channels.mouth.get_or_insert(i);
            }
        }

        channels
    }
}

fn register_eye<T: Copy>(
    left_slot: &mut Option<T>,
    right_slot: &mut Option<T>,
    value: T,
    left: bool,
    right: bool,
) {
    if left {
        left_slot.get_or_insert(value);
    } else if right {
        right_slot.get_or_insert(value);
    } else {
        left_slot.get_or_insert(value);
        right_slot.get_or_insert(value);
    }
}

/// The loaded puppet's parameter table plus the user's manual overrides.
pub struct Rig {
    pub studio: Option<Studio>,
    pub params: Vec<ParamInfo>,
    pub channels: Channels,
    overrides: HashMap<String, Vec2>,
    /// Values applied before the animation, to keep the rest pose neutral.
    rest: Vec<(String, Vec2)>,
}

impl Rig {
    pub fn new(puppet: &mut Puppet) -> Self {
        let physics = puppet.physics_param_names();
        let studio = Studio::detect(puppet, &physics);
        if studio.is_none() {
            puppet.init_physics();
        }
        let mut params: Vec<_> = puppet
            .params()
            .map(|p| ParamInfo::from_param(p, physics.contains(&p.name)))
            .collect();
        params.sort_by(|a, b| a.name.cmp(&b.name));
        let channels = Channels::detect(&params);
        let mut rest = Vec::new();
        if let Some(i) = channels.mouth {
            let param = &params[i];
            // Mouth parameters are usually exported wide open; start closed and centred.
            let closed = param.scaled_unit(Vec2::ZERO);
            rest.push((param.name.clone(), closed));
        }
        Self {
            studio,
            params,
            channels,
            overrides: HashMap::new(),
            rest,
        }
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.params.iter().position(|p| p.name == name)
    }

    /// Set a parameter by hand. The value is clamped to the model's declared range.
    pub fn set_manual(&mut self, name: &str, value: Vec2) {
        let Some(index) = self.index_of(name) else {
            return;
        };
        let param = &self.params[index];
        if param.physics {
            return;
        }
        let value = if param.is_vec2 {
            param.clamp(value)
        } else {
            vec2(param.clamp(value).x, param.defaults.y)
        };
        self.overrides.insert(param.name.clone(), value);
    }

    pub fn clear_manual(&mut self, name: &str) {
        self.overrides.remove(name);
    }

    pub fn clear_all_manual(&mut self) {
        self.overrides.clear();
    }

    pub fn is_manual(&self, name: &str) -> bool {
        self.overrides.contains_key(name)
    }

    /// Push the motion values, then the manual overrides, into the puppet for this frame.
    ///
    /// The physics driver reads the final pose, including manual overrides.
    pub fn apply(&mut self, puppet: &mut Puppet, motion: &mut Motion, dt: f32) {
        let Some(ctx) = puppet.param_ctx.as_mut() else {
            return;
        };
        for (name, value) in &self.rest {
            let _ = ctx.set(name, *value);
        }
        for (name, value) in motion.update(dt, self) {
            let _ = ctx.set(name, value);
        }
        for (name, value) in &self.overrides {
            let _ = ctx.set(name, *value);
        }
        if let Some(studio) = &mut self.studio {
            studio.step(ctx, dt);
        }
    }
}
