# NIF Viewer

## Repository layout

NIF files are converted to [Bevy](https://bevyengine.org) meshes, images and
materials, and displayed by a small Bevy plugin (wgpu natively, WebGPU in the
browser):

| Crate | Owns |
|---|---|
| `nif-scene` | NIF/`.mesh`/`.mat` parsing (`nif`), staged dependency sessions (`load_session`), DDS decoding and ORM packing (`textures`), NIF → `NifModel` conversion (`nif_scene::nif_to_scene`: Bevy `Mesh`/`Image` assets plus `NifModel::spawn`), `BethesdaMaterial` and its shader (`materials`), and native data-folder resolution (`disk`). No window or browser code. |
| `nif-viewer-bevy` | `ViewerPlugin`: camera, mouse, keyboard and controller navigation, light, light box, load status and capture, controlled through a `ViewerHandle` command/status queue. `ControlPanelPlugin` adds the on-screen controls. `viewer_app` builds a windowed app with both, `headless::HeadlessViewer` renders offscreen. |
| `nif-viewer-lib` | Entry points only: native `run()` and the wasm-bindgen exports. Re-exports `nif` for compatibility. |
| `nif-viewer-app` | Native executable (initialises logging, calls `nif_viewer_lib::run`). |

Dependency direction: `nif-viewer-lib → nif-viewer-bevy → nif-scene`.

### Using the models in another Bevy app

`nif-scene` does not need the viewer. Add `BethesdaMaterialPlugin` after
`DefaultPlugins`, convert with `nif_to_scene`, and call `NifModel::spawn` from a
system; despawning the returned root removes the model. `BethesdaMaterial`
tone-maps in its shader, so give the camera `Tonemapping::None`. To use another
material, spawn from the public `NifModel` fields instead.

## Prerequisites

### Build and release

- Rust

### Unpacking Resources

- Starfield
- Starfield Creation Kit

## Native viewer

Run the desktop app with a NIF path as the first CLI argument, or via the `NIF_PATH`
environment variable:

```powershell
cargo run -p nif-viewer-app -- "C:\path\to\data\meshes\weapons\ar99\ar99.nif"
# or
$env:NIF_PATH = 'C:\path\to\data\meshes\weapons\ar99\ar99.nif'; cargo run -p nif-viewer-app
```

Dependencies (`geometries\*.mesh`, `materials\*.mat`, `textures\*.dds`) are resolved
automatically by walking up from the NIF to find the data root. When `.mat` files are
absent (vanilla Starfield keeps materials in a binary cdb), textures are matched
heuristically from the material path stem against the `textures\` tree.

Native environment variables:

| Variable | Effect |
|---|---|
| `NIF_PATH` | NIF file to load at startup (CLI arg takes precedence) |
| `NIF_CAPTURE=<frame#>` | Capture that frame, or the first later one showing the model, to `screenshot_NNNN_frame_output.png` in the working directory; useful for scripted rendering checks |
| `NIF_CAM_SPEED=<f32>` | Camera navigation speed, in units per 1/60 second; overrides the automatic scale-aware default (`bounding radius / 50`) applied when a model loads |
| `NIF_LIGHTBOX=1` | Show the light box at startup |
| `NIF_LIGHT_COLOR="r,g,b"` | Directional light colour as 0-1 floats (e.g. `"1,0.2,0.2"`) |
| `NIF_LIGHT_DIR="x,y,z"` | Direction the light travels (normalized internally); setting this disables the slow auto-orbit |
| `NIF_LIGHT_INTENSITY=<f32>` | Light intensity (default 8.0) |
| `NIF_LIGHT_AMBIENT=<f32>` | Constant ambient term (default 0.25) |
| `RUST_LOG` | Standard `env_logger` filter (e.g. `info`); dependency resolution and heuristic texture hits are logged at `info`/`warn` |

`Backspace` captures the next frame interactively at any time. `[` / `]` halve /
double the camera speed at runtime (the new value is logged).

### Controls

These work in the native viewer and, after clicking the canvas, in the browser.

| Action | Mouse | Keyboard |
|---|---|---|
| Rotate the model | Left drag | I/J/K/L |
| Move the model | Shift + left drag, or middle drag | Shift + I/J/K/L |
| Look around | Right drag | Arrow keys |
| Move the camera | Wheel (forward/back) | WASD, E/Space up, Q/Ctrl down |
| Move faster / slower | | Hold Shift / C |
| Halve / double the speed | | `[` / `]` |
| Switch between Fly and Orbit | | O |
| Frame the model | | F |
| Reset the camera and model | | Home |
| Show / hide the light box | Control panel | B |
| Show / hide the control panel | | U |
| Screenshot | | Backspace |

In Fly mode (the default) the camera moves freely; in Orbit mode it turns
around the point it is looking at. Keys refer to positions on a US keyboard.

**Controller**

Connect a standard controller; browsers report it once a button is pressed.

| Input | Action |
|---|---|
| Left stick | Move the camera |
| Right stick | Look around |
| Left / right trigger | Move down / up |
| Hold a shoulder button + right stick | Rotate the model |
| A (Xbox) / Cross | Frame the model |
| B / Circle | Reset the camera and model |
| X / Square | Show / hide the light box |
| Y / Triangle | Switch between Fly and Orbit |

The control panel needs a mouse or keyboard.

Building the native app on Linux needs the `libudev` development files for this.

A panel drawn with Bevy's Feathers widgets controls the speed (relative to the
default for the model), light colour, intensity, ambient light, direction and auto-orbit, and
the light box: a white box around the model that also softens the light. "Single
render pass" is for testing: turn it off to draw transparent meshes in a second
pass, which some GPUs get wrong in the browser. The
panel is left out of screenshots. In the browser it is hidden until the page
calls `set_controls_visible(true)`.

### Rendering

NIF materials use `BethesdaMaterial`: roughness/metalness PBR (Cook-Torrance
GGX) in `nif-scene/src/bethesda_pbr.wesl`.
Alongside `_color` and `_normal`, the `_rough`, `_metal` and `_ao` greyscale
maps are resolved from `.mat` files (or heuristically) and packed CPU-side
into a single linear ORM texture (R=AO, G=roughness, B=metalness); missing
channels fall back to AO=1, roughness≈0.78, metalness=0. Lighting is a
single configurable directional light plus constant ambient, Reinhard
tone-mapped in the shader, with 4x MSAA and per-sample shading. Missing
tangents are generated on the CPU from UVs, with handedness preserved.

Transparency follows `NiAlphaProperty`: its blend factors and alpha test, with
blended meshes drawn after the others, farthest first. Fallout 3-era unlit
shaders (`BSShaderNoLightingProperty`) show their texture, vertex colour and
emissive colour without lighting.

Known limitations: blended meshes are sorted as a whole, so overlapping parts of
one mesh can mix in the wrong order; materials that start with zero opacity stay
invisible because animations are not played (each load reports a diagnostic);
vertex colours are applied to unlit meshes only; NIF two-sided flags are not
interpreted (all materials draw both faces).

### Regression tests

`cargo test -p nif-viewer-lib --test regression` renders a generated NIF
offscreen and compares conversion values, pixel samples and coverage against
baselines recorded with the earlier custom renderer.
`cargo test -p nif-viewer-bevy --test offscreen` covers model replacement, load
failure and captures. GPU tests skip without an adapter unless
`NIF_VIEWER_REQUIRE_GPU=1`.

For the browser path, build the webapp and run
`node nif-viewer-webapp/scripts/webgpu-smoke.mjs <path to msedge/chrome>`; it
serves `dist/` under a nested URL, loads a generated NIF and samples the
presented WebGPU canvas.

Tests against real Starfield assets are opt-in: set `NIF_STARFIELD_DATA_ROOT`
to an extracted data folder and run `cargo test -p nif-scene -- --ignored`.

## C# / Blazor NuGet package

`nif-viewer-blazor/NifViewer.Blazor` is a Razor class library (net10.0 + net11.0 preview) that
packages the wasm viewer for BlazorWasm consumers, including the interop JS, as
static web assets. Build the wasm module and
pack it (or just run `./build.ps1`, which does both):

```pwsh
# from nif-viewer-lib:
wasm-pack build --release --target web --out-dir pkg-web
# from the repo root:
dotnet pack nif-viewer-blazor/NifViewer.Blazor -c Release -o artifacts/
```

Consumer sketch:

```csharp
builder.Services.AddScoped<NifViewerInterop>();           // Program.cs
// <NifViewerCanvas @ref="_viewer" />                     // page markup
await _viewer.LoadNifAsync("gun.nif", nifBytes, new HttpNifDependencyResolver(Http, "data"));
```

The package also ships `NifStructureView`, a collapsible tree view of a NIF's
raw block structure (header, block graph, per-block fields) fed by
`NifViewerInterop.ParseNifStructureAsync(nifBytes)` — no renderer needed.

See `nif-viewer-blazor/NifViewer.Blazor/README.md` for the full API.

## Using the wasm package from Blazor / JS


Build the package (from `nif-viewer-lib`):

```pwsh
wasm-pack build --release
```

This produces `nif-viewer-lib/pkg`, an ES module exporting:

- `attach(canvasId: string, shaderBaseUrl?: string, materialBaseUrl?: string): Promise<void>` — attach the renderer to an existing `<canvas>` element by id. Resolves once the viewer is ready; rejects with the initialisation error (e.g. no WebGPU adapter). The URLs are ignored (shaders are embedded) and remain for compatibility. Calling it again re-homes the live canvas.
- `run_wasm()` — legacy entry point that creates and appends its own canvas.
- `viewer_status(): object` — `{ state, error, load: { ticket, name, state, error, diagnostics } }`. Viewer `state`: `initializing` / `ready` / `suspended` / `device-lost` / `failed` / `disposed`. Load `state`: `queued` / `uploaded` / `rendered` (first frame submitted) / `failed` / `superseded`.
- `set_camera_speed(speed: number)` — set the navigation speed (applied on the next frame; loading a model resets it to a scale-aware default of `bounding radius / 50`).
- `set_controls_visible(visible: boolean)`: show the control panel on the canvas (hidden by default).
- `set_lightbox(shown: boolean)`: show a white light box around the model.
- `set_light(r, g, b, x, y, z, intensity, ambient, autoOrbit: boolean)` — configure the directional light: colour (0-1 floats), travel direction (normalized internally), intensity, constant ambient, and whether the direction slowly auto-orbits about the Y axis.
- `parse_nif_structure(nifBytes: Uint8Array): object` — parse the raw block structure (header, block list with per-block fields and child refs, string table) without rendering; useful for introspection UIs.

Commands issued before `attach` resolves are queued and applied once the
viewer is ready.

### Recommended: streaming session API

Instead of reading every candidate dependency into memory up front, parse the
NIF first, then stream only the files it actually references, in chunks:

- `load_session_begin(name: string, nifBytes: Uint8Array): string[]` — parse the NIF and start a session; returns the required dependency paths (external `.mesh`, `.mat`, direct `.dds`), normalized lowercase forward slashes.
- `load_session_file_begin(path: string, size: number)` — start streaming one dependency file, pre-allocating `size` bytes in wasm memory.
- `load_session_file_chunk(path: string, chunk: Uint8Array)` — append a chunk (each chunk crosses the JS/wasm boundary once; no whole-file JS copy).
- `load_session_file_end(path: string)` — mark the file complete; completed `.mat` files immediately reveal the `.dds` textures they reference.
- `load_session_pending(): string[]` — paths still required but not yet provided (including `.dds` discovered from `.mat`s).
- `load_session_finish(): string[]` — convert the model, queue it for upload and clear the session; returns paths that were required but never provided. Missing dependencies never error — meshes without resolvable files fall back to the default material. Upload and first frame are reported later through `viewer_status()`; the previous model stays visible if the new one fails.

The loop: `begin` → stream each `pending()` file (`file_begin` → `file_chunk`… → `file_end`) → call `pending()` again (`.mat`s reveal `.dds`) → repeat until empty or nothing matches → `finish()`.

### Simple path (small models)

- `load_nif(name: string, bytes: Uint8Array, files: object)` — queue a NIF for rendering in one call. `files` is a plain object mapping lowercase forward-slash relative paths (or bare filenames) to `Uint8Array`s. Fine for small models; for large folders prefer the session API above.

### BlazorWasm sketch

```js
// wwwroot/nifViewer.js
import init, { attach, load_nif } from "./pkg/nif_viewer_lib.js";
export async function start(canvasId) {
  await init();
  await attach(canvasId);
}
export function load(name, bytes, files) { load_nif(name, bytes, files); }
```

```csharp
var module = await JS.InvokeAsync<IJSObjectReference>("import", "./nifViewer.js");
await module.InvokeVoidAsync("start", "nif-canvas"); // <canvas id="nif-canvas"> in the .razor markup
await module.InvokeVoidAsync("load", "model.nif", nifBytes, filesDict); // byte[] marshals as Uint8Array
```

`filesDict` can be a `Dictionary<string, byte[]>` — it marshals to a plain JS object of `Uint8Array`s.

For large models, use the session API from C#: call `load_session_begin` with
the nif `byte[]`, then for each pending path stream chunks read from a
`Stream` (or slices of a `byte[]`) through `load_session_file_begin` /
`load_session_file_chunk` / `load_session_file_end` via JS interop — each
chunk marshals as a `Uint8Array` directly into wasm memory, so no whole file
is ever materialized on the JS side. Loop on `load_session_pending()` (`.mat`
files reveal `.dds` requirements) and call `load_session_finish()` when done.
