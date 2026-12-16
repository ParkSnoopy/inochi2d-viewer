# inochi2d-viewer

A WebAssembly Inochi2D viewer that runs in the browser.

Load a `.inp` or `.inx` puppet and it comes alive on its own:
breathing, blinking, small gaze saccades, and a head that follows
the cursor — on top of the puppet's own rigging and physics.

## Quick start

```sh
git submodule update --init --recursive
rustup target add wasm32-unknown-unknown
cargo install trunk wasm-bindgen-cli
./scripts/fetch-example.sh      # optional: downloads the Aka example puppet
trunk serve
```

Then open <http://127.0.0.1:8080/>.

## Usage

- **Open puppet** (or drag and drop, or `?model=<url>`) loads a
  `.inp` or `.inx` file.
- **Example** loads `assets/example.inx` (the Aka puppet) when it
  is present.
- **Fit** frames the whole puppet in the area clear of the panel
  and top bar.
- Drag pans, the mouse wheel zooms around the cursor, and double
  click fits again.
- The side panel lists every parameter with a live slider. Moving
  one holds it by hand until **Reset all** is pressed.

## Motion

With **Idle animation**, **Follow cursor**, and **Auto blink**
enabled, the viewer drives whatever channels the puppet exposes:

- head and body yaw/pitch, head roll, gaze, breathing, and blink,
  resolved by parameter name;
- gaze saccades every 1–3 seconds when the cursor is idle;
- the puppet's own physics, stepped with the real frame delta.

Each channel is optional, so a partially rigged puppet still
animates what it has. Parameters named for physics are left to
the physics step and are never overridden by idle motion.

For LangCore Studio exports, the viewer uses Studio's cursor response,
blink timing, breathing and coupled springs. It selects channels from
the exported rig, not the character name. Other rigs and unknown
physics bindings use the puppet's native physics. Studio exports store
sampled poses, not the original continuous deformation functions or
all shader effects, so combined poses can differ from the preview.

To check a Studio export, run `tests/studio.js` as a browser DevTools
snippet on the viewer page. In a fresh tab with the default controls,
call `checkStudio(window.viewer, bytes, name)` with a `Uint8Array` and
the filename. The check replaces the current puppet and compares its
motion with a recorded Studio cursor response.

## Notes on this viewer

- **Mouth rest pose.** Many puppets are exported with the mouth
  wide open at rest. The viewer starts mouth parameters closed
  and centered, so the first frame looks like a neutral face.
  Move the slider to open it.
- **Framing.** `fit()` accounts for the page chrome (side panel
  and top bar) and stays fitted across resizes until you pan or
  zoom by hand.
- **Inox2D is vendored as a submodule** under `crates/inox2d`
  and patched locally (see below). The viewer depends on it by
  path, so fixes land here first.

## Local Inox2D changes

`crates/inox2d` carries one local commit on top of upstream
`main` (`3502a6b`, "fix(inox2d): zero-value params and opacity
bindings"):

- Parameters whose value range includes zero are quantized
  against the nearest keypoint, not the range start, so default
  values are not skewed (upstream `params.rs`).
- `opacity` is a bindable property, applied to parts and
  composites the way upstream Inochi2D does it (multiplicative
  offset), so opacity-keyframed expressions render correctly.
- `physics_param_names()` exposes which parameters the physics
  step drives, plus param get accessors the viewer uses.
- The OpenGL renderer uses mipmaps when the model allows smoothing
  and clamps texture edges with a WebGL-compatible mode.

See `crates/inox2d` history for the diff.

## Layout

| Path | What it is |
| --- | --- |
| `src/lib.rs` | The `Viewer` wasm-bindgen class the page talks to |
| `src/scene.rs` | GL context, puppet loading, camera, render loop |
| `src/rig.rs` | Parameter metadata and the channel resolver |
| `src/motion.rs` | Procedural idle animation (breath, blink, saccades) |
| `src/studio.rs` | Studio rig detection and coupled physics |
| `static/js/ui.js` | DOM controls: file picker, sliders, HUD, toasts |
| `templates/index.html`, `static/css/style.css` | Page shell and styles |
| `crates/inox2d` | Inox2D submodule (patched locally, see above) |

## Example puppet

`./scripts/fetch-example.sh` downloads Inochi2D's CC-BY 4.0
"Aka" example puppet to `assets/example.inx`. Puppet files are
gitignored and are not committed.

## License

The viewer code is LGPL-3.0 (see `LICENSE`). The Inox2D
submodule keeps its own license (see `crates/inox2d/LICENSE`).
The Aka example puppet is CC-BY 4.0 by its original author.
