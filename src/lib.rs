mod motion;
mod rig;
mod scene;
mod studio;

use std::fmt::Write as _;

use glam::vec2;
use motion::{Motion, MotionFlags};
use rig::Rig;
use scene::Scene;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

/// A puppet viewer bound to one canvas. All state lives on the Rust side.
#[wasm_bindgen]
pub struct Viewer {
    scene: Scene,
    rig: Option<Rig>,
    motion: Motion,
    motion_flags: MotionFlags,
    last_time: f64,
    smooth_dt: f32,
}

#[wasm_bindgen]
impl Viewer {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement) -> Result<Self, JsValue> {
        let scene = Scene::new(canvas).map_err(|e| JsValue::from_str(&e))?;
        let mut viewer = Self {
            scene,
            rig: None,
            motion: Motion::new(),
            motion_flags: MotionFlags::default(),
            last_time: -1.0,
            smooth_dt: 1.0 / 60.0,
        };
        viewer.resize();
        Ok(viewer)
    }

    pub fn resize(&mut self) {
        self.scene.resize_to_canvas();
    }

    /// Size of the page chrome over the stage, so framing stays clear of the panel and top bar.
    pub fn set_insets(&mut self, x: f32, y: f32) {
        self.scene.set_insets(x, y);
    }

    /// Load an `.inp` or `.inx` puppet from raw bytes. Returns the model info as JSON.
    pub fn load(&mut self, bytes: &[u8], name: &str) -> Result<String, JsValue> {
        let file = name.rsplit('/').next().unwrap_or(name);
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        let rig = self
            .scene
            .load(bytes, stem)
            .map_err(|e| JsValue::from_str(&e))?;
        self.motion.reset(rig.studio.is_some());
        self.rig = Some(rig);
        self.last_time = -1.0;
        Ok(self.model_json())
    }

    /// Advance and draw one frame. `time` is the animation frame timestamp in seconds.
    pub fn frame(&mut self, time: f64) {
        // A repeated timestamp would reset the puppet without advancing its pose.
        if time <= self.last_time {
            return;
        }
        let dt = if self.last_time < 0.0 {
            0.0
        } else {
            to_f32((time - self.last_time).clamp(0.0, 0.05))
        };
        self.last_time = time;
        if dt > 0.0 {
            self.smooth_dt = self.smooth_dt.mul_add(0.9, dt * 0.1);
        }

        let Some(rig) = self.rig.as_mut() else {
            self.scene.clear();
            return;
        };
        self.scene
            .render(dt, |puppet| rig.apply(puppet, &mut self.motion, dt));
    }

    /// Parameter metadata for the model, as used by the side panel.
    pub fn params_json(&self) -> String {
        let Some(rig) = &self.rig else {
            return "[]".to_string();
        };
        let mut out = String::from("[");
        for (i, param) in rig.params.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(
                out,
                "{{\"name\":\"{}\",\"min\":[{},{}],\"max\":[{},{}],\"defaults\":[{},{}],\"vec2\":{},\"physics\":{}}}",
                escape(&param.name),
                param.min.x,
                param.min.y,
                param.max.x,
                param.max.y,
                param.defaults.x,
                param.defaults.y,
                param.is_vec2,
                param.physics
            );
        }
        out.push(']');
        out
    }

    pub fn model_json(&self) -> String {
        let Some(model) = self.scene.model() else {
            return "null".to_string();
        };
        format!(
            "{{\"name\":\"{}\",\"artist\":{},\"rigger\":{},\"version\":\"{}\",\"nodes\":{},\"textures\":{},\"params\":{}}}",
            escape(&model.name),
            optional(model.artist.as_deref()),
            optional(model.rigger.as_deref()),
            escape(&model.version),
            model.nodes,
            model.textures,
            self.rig.as_ref().map_or(0, |rig| rig.params.len())
        )
    }

    /// Live parameter values, plus which parameters the user is holding by hand.
    pub fn values_json(&self) -> String {
        let Some(rig) = &self.rig else {
            return "{\"values\":{},\"manual\":[]}".to_string();
        };
        let mut out = String::from("{\"values\":{");
        for (i, param) in rig.params.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let value = self
                .scene
                .param_value(&param.name)
                .unwrap_or(param.defaults);
            let _ = write!(out, "\"{}\":[{},{}]", escape(&param.name), value.x, value.y);
        }
        out.push_str("},\"manual\":[");
        let mut first = true;
        for param in &rig.params {
            if !rig.is_manual(&param.name) {
                continue;
            }
            if !first {
                out.push(',');
            }
            first = false;
            let _ = write!(out, "\"{}\"", escape(&param.name));
        }
        out.push_str("]}");
        out
    }

    pub fn stats_json(&self) -> String {
        let fps = if self.smooth_dt > 0.0 {
            1.0 / self.smooth_dt
        } else {
            0.0
        };
        format!(
            "{{\"fps\":{},\"zoom\":{},\"hasModel\":{}}}",
            fps,
            self.scene.camera_scale() * 100.0,
            self.scene.has_model()
        )
    }

    /// Set a parameter by hand. Normalized sliders call this with values in the model's own range.
    pub fn set_param(&mut self, name: &str, x: f32, y: f32) {
        if let Some(rig) = &mut self.rig {
            rig.set_manual(name, vec2(x, y));
        }
    }

    pub fn reset_param(&mut self, name: &str) {
        if let Some(rig) = &mut self.rig {
            rig.clear_manual(name);
        }
    }

    pub fn reset_params(&mut self) {
        if let Some(rig) = &mut self.rig {
            rig.clear_all_manual();
        }
    }

    pub fn set_auto_motion(&mut self, enabled: bool) {
        let mut flags = self.motion_flags;
        flags.enabled = enabled;
        self.motion_flags = flags;
        self.motion.set_flags(flags);
    }

    pub fn set_follow_cursor(&mut self, enabled: bool) {
        let mut flags = self.motion_flags;
        flags.follow = enabled;
        self.motion_flags = flags;
        self.motion.set_flags(flags);
    }

    pub fn set_auto_blink(&mut self, enabled: bool) {
        let mut flags = self.motion_flags;
        flags.blink = enabled;
        self.motion_flags = flags;
        self.motion.set_flags(flags);
    }

    /// Cursor position in [-1, 1] per axis, y pointing up.
    pub fn pointer(&mut self, x: f32, y: f32, active: bool) {
        self.motion.set_pointer(x, y, active);
    }

    /// Zoom by `factor` around a canvas pixel.
    pub fn zoom(&mut self, factor: f32, x: f32, y: f32) {
        self.scene.zoom_at(factor, x, y);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.scene.pan(dx, dy);
    }

    pub fn fit(&mut self) {
        self.scene.fit();
    }
}

fn quote(value: &str) -> String {
    format!("\"{}\"", escape(value))
}

fn optional(value: Option<&str>) -> String {
    value.map_or_else(|| "null".to_string(), quote)
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the delta is clamped to 50 ms before narrowing"
)]
const fn to_f32(value: f64) -> f32 {
    value as f32
}
