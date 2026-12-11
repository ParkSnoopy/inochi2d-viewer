use std::cell::Cell;

use glam::{Vec2, vec2};
use glow::HasContext;
use inox2d::{
    formats::inp::parse_inp,
    model::Model,
    node::{
        InoxNodeUuid,
        components::{Mask, Masks},
        drawables::{CompositeComponents, TexturedMeshComponents},
    },
    puppet::Puppet,
    render::{CompositeRenderCtx, InoxRenderer, InoxRendererExt, TexturedMeshRenderCtx},
};
use inox2d_opengl::OpenglRenderer;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

use crate::rig::ParamInfo;

#[derive(Clone)]
pub struct ModelInfo {
    pub name: String,
    pub artist: Option<String>,
    pub rigger: Option<String>,
    pub version: String,
    pub nodes: usize,
    pub textures: usize,
}

pub struct Loaded {
    pub params: Vec<ParamInfo>,
}

/// A loaded puppet plus everything needed to draw it on one canvas.
pub struct Scene {
    gl: glow::Context,
    webgl: WebGl2RenderingContext,
    canvas: HtmlCanvasElement,
    renderer: Option<ProbeRenderer>,
    puppet: Option<Puppet>,
    model: Option<ModelInfo>,
    viewport: (u32, u32),
    camera_pos: Vec2,
    camera_scale: f32,
    bounds: Option<(Vec2, Vec2)>,
    probed: bool,
    /// The camera still matches the whole puppet; keep it that way across resizes.
    fitted: bool,
    /// Screen-space insets for the overlays that sit above the canvas (panel, top bar).
    insets: Vec2,
}

impl Scene {
    pub fn new(canvas: HtmlCanvasElement) -> Result<Self, String> {
        let options = js_sys::Object::new();
        for (key, value) in [
            ("alpha", true),
            ("premultipliedAlpha", true),
            ("antialias", true),
            ("stencil", true),
            ("depth", false),
            ("preserveDrawingBuffer", false),
        ] {
            js_sys::Reflect::set(
                &options,
                &JsValue::from_str(key),
                &JsValue::from_bool(value),
            )
            .map_err(|_| format!("Could not set WebGL context attribute {key}"))?;
        }

        let context = canvas
            .get_context_with_context_options("webgl2", &options)
            .map_err(|_| "Could not create a WebGL2 context".to_string())?
            .ok_or_else(|| "WebGL2 is not supported by this browser".to_string())?;
        let webgl: WebGl2RenderingContext = context
            .dyn_into()
            .map_err(|_| "Could not use the WebGL2 context".to_string())?;
        let gl = glow::Context::from_webgl2_context(webgl.clone());

        unsafe {
            // Match the light Airtable canvas behind the transparent WebGL stage.
            gl.clear_color(1.0, 1.0, 1.0, 0.0);
        }

        Ok(Self {
            gl,
            webgl,
            canvas,
            renderer: None,
            puppet: None,
            model: None,
            viewport: (0, 0),
            camera_pos: Vec2::ZERO,
            camera_scale: 0.3,
            bounds: None,
            probed: false,
            fitted: false,
            insets: Vec2::ZERO,
        })
    }

    /// Parse a puppet and prepare it for transforms, params, physics and rendering.
    pub fn load(&mut self, bytes: &[u8], fallback_name: &str) -> Result<Loaded, String> {
        let mut model = parse_inp(bytes).map_err(|e| format!("Could not parse puppet: {e}"))?;
        model.puppet.init_transforms();
        model.puppet.init_rendering();
        model.puppet.init_params();
        model.puppet.init_physics();

        let info = ModelInfo {
            name: model
                .puppet
                .meta
                .name
                .clone()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| fallback_name.to_string()),
            artist: model.puppet.meta.artist.clone(),
            rigger: model.puppet.meta.rigger.clone(),
            version: model.puppet.meta.version.clone(),
            nodes: model.puppet.node_count(),
            textures: model.textures.len(),
        };

        let physics = model.puppet.physics_param_names();
        let mut params: Vec<ParamInfo> = model
            .puppet
            .params()
            .map(|p| ParamInfo::from_param(p, physics.contains(&p.name)))
            .collect();
        params.sort_by(|a, b| a.name.cmp(&b.name));

        let gl = glow::Context::from_webgl2_context(self.webgl.clone());
        let mut renderer = OpenglRenderer::new(gl, &model)
            .map_err(|e| format!("Could not create the renderer: {e}"))?;
        if self.viewport.0 > 0 && self.viewport.1 > 0 {
            renderer.resize(self.viewport.0, self.viewport.1);
        }

        let Model { puppet, .. } = model;
        self.renderer = Some(ProbeRenderer::new(renderer));
        self.puppet = Some(puppet);
        self.model = Some(info);
        self.bounds = None;
        self.probed = false;
        self.fitted = false;
        self.camera_pos = Vec2::ZERO;
        self.camera_scale = 0.3;

        Ok(Loaded { params })
    }

    /// Match the drawing buffer to the canvas backing store, which the page keeps at device resolution.
    pub fn resize_to_canvas(&mut self) {
        let size = (self.canvas.width(), self.canvas.height());
        if size == self.viewport || size.0 == 0 || size.1 == 0 {
            return;
        }
        self.viewport = size;
        if let Some(renderer) = &mut self.renderer {
            renderer.inner.resize(size.0, size.1);
        }
        if self.fitted {
            self.fit();
        }
    }

    /// Draw one frame. `set_params` runs between `begin_frame` and `end_frame`.
    pub fn render(&mut self, dt: f32, set_params: impl FnOnce(&mut Puppet)) {
        self.resize_to_canvas();
        if self.viewport.0 == 0 || self.viewport.1 == 0 {
            return;
        }

        let (Some(puppet), Some(renderer)) = (self.puppet.as_mut(), self.renderer.as_mut()) else {
            self.clear();
            return;
        };

        if !self.probed
            && let Some(bounds) = probe(puppet, renderer)
        {
            self.bounds = Some(bounds);
            self.probed = true;
            self.fitted = true;
            let (scale, pos) = fit_camera(bounds, self.viewport);
            self.camera_scale = scale;
            self.camera_pos = pos;
        }

        renderer.inner.camera.position = self.camera_pos;
        renderer.inner.camera.scale = Vec2::splat(self.camera_scale);

        puppet.begin_frame();
        set_params(puppet);
        puppet.end_frame(dt);
        renderer.on_begin_draw(puppet);
        renderer.draw(puppet);
        renderer.on_end_draw(puppet);
    }

    pub fn clear(&self) {
        if let Some(renderer) = &self.renderer {
            renderer.clear();
        } else {
            unsafe {
                self.gl.clear(glow::COLOR_BUFFER_BIT);
            }
        }
    }

    pub fn has_model(&self) -> bool {
        self.puppet.is_some()
    }

    pub fn model(&self) -> Option<&ModelInfo> {
        self.model.as_ref()
    }

    /// Live value of a parameter, including the ones physics drives.
    pub fn param_value(&self, name: &str) -> Option<Vec2> {
        self.puppet
            .as_ref()
            .and_then(|p| p.param_ctx.as_ref())
            .and_then(|ctx| ctx.get(name))
    }

    pub fn camera_scale(&self) -> f32 {
        self.camera_scale
    }

    /// Frame the whole puppet, with a small margin, inside the area clear of the overlays.
    pub fn fit(&mut self) {
        if let Some(bounds) = self.bounds {
            let size = (bounds.1 - bounds.0).max(Vec2::splat(1.0));
            let usable = (viewport_vec2(self.viewport) - self.insets).max(Vec2::splat(1.0));
            let margin = 1.15;
            let scale = (usable.x / (size.x * margin)).min(usable.y / (size.y * margin));
            self.camera_scale = scale.clamp(0.005, 50.0);
            let center = (bounds.0 + bounds.1) * 0.5;
            // The canvas ortho maps the model through the camera origin, which sits at the
            // middle of the *full* viewport. Shifting the center by insets/2 in pixels keeps
            // the puppet centered in the part not covered by the panel and top bar.
            self.camera_pos = -center + self.insets * 0.5 / self.camera_scale;
            self.fitted = true;
        }
    }

    /// Screen-space overlay insets in canvas pixels, so `fit()` centers in the visible area.
    pub fn set_insets(&mut self, x: f32, y: f32) {
        let insets = vec2(x.max(0.0), y.max(0.0));
        if insets.abs_diff_eq(self.insets, f32::EPSILON) {
            return;
        }
        self.insets = insets;
        if self.fitted {
            self.fit();
        }
    }

    /// Zoom while keeping the world point under the cursor still.
    pub fn zoom_at(&mut self, factor: f32, x: f32, y: f32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let new_scale = (self.camera_scale * factor).clamp(0.005, 50.0);
        let viewport = viewport_vec2(self.viewport);
        let cursor = vec2(x, y);
        let world =
            cursor / self.camera_scale - viewport / self.camera_scale * 0.5 - self.camera_pos;
        self.camera_pos = cursor / new_scale - viewport / new_scale * 0.5 - world;
        self.camera_scale = new_scale;
        self.fitted = false;
    }

    /// Move the camera by a screen-space delta in pixels.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.camera_pos += vec2(dx, dy) / self.camera_scale;
        self.fitted = false;
    }
}

fn fit_camera(bounds: (Vec2, Vec2), viewport: (u32, u32)) -> (f32, Vec2) {
    let size = (bounds.1 - bounds.0).max(Vec2::splat(1.0));
    let viewport = viewport_vec2(viewport);
    let margin = 1.15;
    let scale = (viewport.x / (size.x * margin)).min(viewport.y / (size.y * margin));
    let center = (bounds.0 + bounds.1) * 0.5;
    (scale.clamp(0.005, 50.0), -center)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "canvas sizes never approach f32 precision limits"
)]
fn viewport_vec2(viewport: (u32, u32)) -> Vec2 {
    vec2(viewport.0 as f32, viewport.1 as f32)
}

/// Draws like `OpenglRenderer` and records the world-space bounds of the visible geometry.
struct ProbeRenderer {
    pub inner: OpenglRenderer,
    bounds: Cell<Option<(Vec2, Vec2)>>,
    probing: Cell<bool>,
}

impl ProbeRenderer {
    fn new(inner: OpenglRenderer) -> Self {
        Self {
            inner,
            bounds: Cell::new(None),
            probing: Cell::new(false),
        }
    }

    fn reset_probe(&self) {
        self.bounds.set(None);
        self.probing.set(true);
    }

    fn take_bounds(&self) -> Option<(Vec2, Vec2)> {
        self.probing.set(false);
        self.bounds.get()
    }

    fn clear(&self) {
        self.inner.clear();
    }

    fn on_begin_draw(&self, puppet: &Puppet) {
        self.inner.on_begin_draw(puppet);
    }

    fn on_end_draw(&self, puppet: &Puppet) {
        self.inner.on_end_draw(puppet);
    }

    fn probe(&self, components: &TexturedMeshComponents) {
        if !self.probing.get() {
            return;
        }
        let mut acc = self
            .bounds
            .get()
            .unwrap_or((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)));
        for vertex in &components.mesh.vertices {
            let world = components.transform.transform_point3(vertex.extend(0.0));
            acc.0 = acc.0.min(world.truncate());
            acc.1 = acc.1.max(world.truncate());
        }
        self.bounds.set(Some(acc));
    }
}

/// Render once at rest to learn how much world space the puppet occupies.
fn probe(puppet: &mut Puppet, renderer: &ProbeRenderer) -> Option<(Vec2, Vec2)> {
    renderer.reset_probe();
    puppet.begin_frame();
    puppet.end_frame(0.0);
    renderer.on_begin_draw(puppet);
    renderer.draw(puppet);
    renderer.on_end_draw(puppet);
    renderer.take_bounds()
}

impl InoxRenderer for ProbeRenderer {
    fn on_begin_masks(&self, masks: &Masks) {
        self.inner.on_begin_masks(masks);
    }

    fn on_begin_mask(&self, mask: &Mask) {
        self.inner.on_begin_mask(mask);
    }

    fn on_begin_masked_content(&self) {
        self.inner.on_begin_masked_content();
    }

    fn on_end_mask(&self) {
        self.inner.on_end_mask();
    }

    fn draw_textured_mesh_content(
        &self,
        as_mask: bool,
        components: &TexturedMeshComponents,
        render_ctx: &TexturedMeshRenderCtx,
        id: InoxNodeUuid,
    ) {
        self.probe(components);
        self.inner
            .draw_textured_mesh_content(as_mask, components, render_ctx, id);
    }

    fn begin_composite_content(
        &self,
        as_mask: bool,
        components: &CompositeComponents,
        render_ctx: &CompositeRenderCtx,
        id: InoxNodeUuid,
    ) {
        self.inner
            .begin_composite_content(as_mask, components, render_ctx, id);
    }

    fn finish_composite_content(
        &self,
        as_mask: bool,
        components: &CompositeComponents,
        render_ctx: &CompositeRenderCtx,
        id: InoxNodeUuid,
    ) {
        self.inner
            .finish_composite_content(as_mask, components, render_ctx, id);
    }
}
