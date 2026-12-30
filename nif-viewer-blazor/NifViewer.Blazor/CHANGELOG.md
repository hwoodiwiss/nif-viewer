# NifViewer.Blazor changelog

## Unreleased

No C#, JavaScript or WASM API changes.

- Textures load faster and take less memory: BC1, BC2, BC3, BC5 and BC7 files are given to
  the GPU as they are. They are still decoded on devices that cannot sample them.
- **Behaviour:** the smaller versions stored in those files are used at a distance, which
  removes most speckling.
- Fixed surfaces in the same place showing a different one from load to load. The last in
  the file now shows.
- Fixed grey panels over some Skyrim Special Edition and Fallout 4 models. Parts without a
  shader, which the games do not draw, are now left out.

## 0.1.0-preview.15

No API changes.

- Fixed models with transparent parts filling the canvas with repeated blocks on some GPUs,
  seen in Edge on a Qualcomm Adreno X1-85. Solid and transparent meshes are now drawn in
  one render pass.
- The control panel has a "Single render pass" checkbox to turn this fix off for testing.

## 0.1.0-preview.14

No C#, JavaScript or WASM API changes. Mostly for Fallout 3 and New Vegas files:

- `NiTriShape` and `BSSegmentedTriShape` meshes are drawn, as are meshes below
  `NiBillboardNode`, `BSValueNode`, `BSMasterParticleSystem` and destructible-object
  nodes. Billboards do not turn towards the camera.
- **Behaviour:** meshes marked as hidden, such as later damage stages, are no longer
  drawn unless the file has nothing else to show.
- Meshes without a texture set, such as glows and beams, use the texture of their
  `NiTexturingProperty`.
- **Behaviour:** transparency is drawn. Glass, hair, fences, foliage and decals use the
  blending and cut-out settings of the file, for all games. They were drawn opaque before.
- **Behaviour:** glows, beams, electricity and painted shadows from Fallout 3 and New Vegas
  are drawn unlit in their own colours, where they were white or grey before.
- **Behaviour:** textures repeat where the file asks for it, as on most walls, floors and
  roofs. Their edge pixels were stretched before.
- Effects that an animation fades in stay invisible, with a message in the load diagnostics.
- The structure view decodes material, texturing, source texture, visibility, alpha and
  texture transform controller, bool and float interpolator and key, rigid body and
  convex collision blocks, and shows them below the block that uses them.
- Colours of lit materials, animation and collision shapes are not drawn yet.

## 0.1.0-preview.13

- **Breaking:** removed the `NifViewerControls` component. Use the control panel
  drawn by the viewer instead: remove `<NifViewerControls ... />` and call
  `SetControlsVisibleAsync(true)` on the canvas component, or let users press U.
- The control panel now also has an ambient light slider.
- The light box is larger, and centred on the model instead of standing it on the floor.
- Added game controller support for moving the camera and turning the model. See the
  README for the buttons.

| API | Kind |
|---|---|
| `NifViewerControls` | Removed |

## 0.1.0-preview.12

- Added an optional control panel on the canvas for speed, light colour,
  intensity, direction and auto-orbit. Hidden by default; the U key toggles it.
- Added an optional white light box around the model. The B key toggles it.
- The WASM module is larger again: 26.2 MB, about 6.2 MB with Brotli; previously 15.2 MB and 3.5 MB.
  As before, it is only downloaded when a viewer is first used.
- `NifViewerCanvas` shows download and startup progress, and the error if the
  viewer cannot start and `OnInitializationFailed` is not set. Disable with
  `ShowLoadingStatus="false"`.
- **Behaviour:** the canvas is now inside a `div`, and `Style` applies to that
  `div`. `Id` is still the canvas id.

| API | Kind |
|---|---|
| `NifViewerCanvas` / `NifViewerInterop`: `SetControlsVisibleAsync(bool)`, `SetLightboxAsync(bool)` | Added |
| `NifViewerCanvas`: `ShowLoadingStatus`, `LoadingContent` | Added |
| `NifViewerInterop.InitializeAsync(IProgress<NifViewerDownloadProgress>?)`, `NifViewerDownloadProgress` | Added |
| JS module: `setControlsVisible`, `setLightbox` | Added |
| JS module: `init` takes an optional progress object | Changed |
| WASM: `set_controls_visible`, `set_lightbox` | Added |

## 0.1.0-preview.11

No C#, JavaScript or WASM API changes.

- Added mouse control: drag to rotate or move the model, right drag to look
  around, wheel to move closer. While the cursor is over the canvas the wheel no
  longer scrolls the page.
- Added keys for moving the model, looking around, faster and slower movement,
  Fly and Orbit modes, framing and reset. See the README for the full list.
- **Behaviour:** WASD now flies the camera; previously A/D circled the model. Press
  O for Orbit mode. Keys are physical positions, so WASD works on any layout.
- **Behaviour:** movement no longer depends on the frame rate. Camera speed values
  keep their meaning at 60 frames per second.

## 0.1.0-preview.10

No C# API changes. The custom wgpu renderer is replaced by
[Bevy](https://bevyengine.org) 0.20 (still WebGPU). NIF materials keep the same
shading and the existing regression baselines still pass; edges are now
smoothed with 4x MSAA.

**Download size:** the WASM module is much larger than in preview.9
(15.1 MB, about 3.5 MB with Brotli; previously 0.96 MB and 0.38 MB).

### WASM exports

| Export | Kind | Details |
|---|---|---|
| `attach(canvasId, shaderBaseUrl?, materialBaseUrl?)` | Behaviour | Both URLs are ignored; shaders are embedded in the module. Existing calls keep working. |
| Screenshot (Backspace) | Behaviour | Downloads one `screenshot_NNNN_frame_output.png`, numbered from 0000; `frame_scene.png` is gone. |

### Static web assets

| Asset | Kind |
|---|---|
| `shaders/*`, `materials/nif/*` | **Removed** |

## 0.1.0-preview.9

No C# API changes. Rendering output is unchanged (same regression baselines).

### Material system

The core renderer no longer contains NIF shading. It owns the frame
(passes, camera/light uniforms, vertex layout, output encoding) and a WGSL
prelude; material types supply their own shaders and bindings and are
registered by key. NIF materials use the `bethesda-pbr` type shipped by
`nif-scene`. The renderer also ships a stock `basic` diffuse/normal type.

### WASM exports

| Export | Kind | Details |
|---|---|---|
| `attach(canvasId, shaderBaseUrl?, materialBaseUrl?)` | Added parameter | `materialBaseUrl` locates the NIF material package (default `"materials/nif/"`, page-relative). Existing calls are unaffected. |

### Static web assets

| Asset | Kind |
|---|---|
| `shaders/manifest.json` | Changed — shader ABI 2; lists `prelude`, `compose` and stock material `basic`. |
| `shaders/prelude.wgsl`, `shaders/basic.wgsl` | Added |
| `shaders/geometry.wgsl` | **Removed** — moved to `materials/nif/bethesda_pbr.wgsl`. |
| `materials/nif/manifest.json`, `materials/nif/bethesda_pbr.wgsl` | Added — NIF material package. |

Hosts serving the WASM module themselves (not through this package) must
serve both directories; `attach` rejects with the missing URL otherwise.

## 0.1.0-preview.8

No public C#, JavaScript or WASM API changes since preview.6; rebuilt WASM.

- NIF parsing, dependency sessions and NIF → scene conversion moved from
  `nif-viewer-lib` into a separate `nif-scene` crate. DDS decoding moved out of
  the renderer into `nif-scene`; the renderer only accepts decoded RGBA8 images.
- Restored the browser console messages `loaded NIF model: <name>` (on
  successful upload) and `failed to load NIF model <name>: <error>`, which
  preview.6 and the local-only preview.7 build stopped emitting. Hosts that
  watch the console for load completion (such as EsmParser's browser smoke
  test) work again; `GetStatusAsync` remains the structured alternative.
- Rendering output is unchanged (same regression baselines).

## 0.1.0-preview.6

The renderer was extracted into reusable `scene-types`, `scene-renderer` and
`scene-viewer` crates. NIF loading now converts to renderer-neutral scene
data; GPU code no longer lives in `nif-viewer-lib`. Existing C# code compiles
unchanged. The changes below affect behaviour, assets and the JS/WASM layer.

### C# API

| Change | Kind | Details |
|---|---|---|
| `NifViewerInterop.GetStatusAsync()` → `Task<NifViewerStatus>` | Added | Viewer lifecycle plus progress of the latest load. |
| `NifViewerCanvas.GetStatusAsync()` | Added | Forwards to the interop service. |
| `NifViewerCanvas.OnInitializationFailed` (`EventCallback<string>`) and `InitializationError` (`string?`) | Added | The canvas catches attach failures instead of throwing from `OnAfterRenderAsync`, so pages without WebGPU keep rendering; previously such failures were only logged to the browser console. |
| `NifViewerStatus(State, Error, Load)` record, `IsReady` | Added | `State`: `initializing`, `ready`, `suspended`, `device-lost`, `failed`, `disposed`. |
| `NifLoadStatus(Ticket, Name, State, Error, Diagnostics)` record | Added | `State`: `queued`, `uploaded`, `rendered`, `failed`, `superseded`. `Diagnostics` lists missing/undecodable textures and approximated features (e.g. alpha) with NIF paths. |
| `NifLoadResult.LoadTicket` (`long`, init-only) | Added | Correlates a load with `NifLoadStatus.Ticket`; `0` when conversion failed. The positional constructor `NifLoadResult(Missing)` is unchanged. |
| `NifViewerInterop.AttachAsync` | Behaviour | Now completes only when the GPU device, shaders and pipelines are ready, and throws `JSException` if initialisation fails (previously it returned immediately and failures were only logged to the console). Direct callers should handle the exception; `NifViewerCanvas` does so for you. |
| `NifViewerInterop.LoadNifAsync` / `NifViewerCanvas.LoadNifAsync` | Behaviour | Still return after the model is converted and queued (not after it is drawn). A load that fails to upload keeps the previous model visible; failure is reported via `GetStatusAsync()` rather than only the browser console. A newer load supersedes a queued older one. |

Unchanged: `INifDependencyResolver`, `HttpNifDependencyResolver`,
`NifLightSettings`, `SetCameraSpeedAsync`, `SetLightAsync`,
`ParseNifStructureAsync`, `NifStructureView`, `NifViewerControls`, target
frameworks (`net10.0`, `net11.0`).

### JavaScript module (`_content/NifViewer.Blazor/nifviewer.interop.js`)

| Change | Kind |
|---|---|
| `getStatus()` | Added |
| `attach(canvasId)` awaits readiness and rejects on failure | Behaviour |
| `loadNif(...)` returns `{ missing, ticket }` (was `{ missing }`) | Added field |
| Global `window.fetch` patch (`window.__nifViewerFetchPatched`) | **Removed** |

The fetch patch used to redirect any page request to top-level `shaders/…` or
`resources/…` paths into `_content/NifViewer.Blazor/`. Shaders are now fetched
from an explicit URL derived from the module's `import.meta.url`, so host apps
can serve their own `shaders/` and `resources/` paths again without them being
shadowed.

### WASM exports (`nif_viewer_lib.js`)

| Export | Kind | Details |
|---|---|---|
| `attach(canvasId, shaderBaseUrl?)` | **Changed** | Now `async` (returns a `Promise`) and accepts an optional shader base URL (default `"shaders/"`, page-relative). |
| `viewer_status()` | Added | `{ state, error, load: { ticket, name, state, error, diagnostics } }`. |
| `run_wasm()` | Behaviour | Now returns `Result` (throws on DOM failure); still creates and appends a canvas. |
| `load_nif`, `load_session_finish` | Behaviour | Convert the NIF immediately and queue the scene; return values unchanged. Conversion errors are reported through `viewer_status()` with load state `failed`. |
| `set_camera_speed`, `set_light`, `parse_nif_structure`, `load_session_*` | Unchanged | Commands sent before `attach` resolves are queued and applied when the viewer is ready. |

### Static web assets

| Asset | Kind |
|---|---|
| `shaders/manifest.json` | Added — declares shader ABI version 1, profile `nif-pbr-compat` and stage files. Loading fails with a clear error if it is missing or the ABI does not match. |
| `shaders/geometry.wgsl`, `shaders/compose.wgsl` | Added (replace the files below) |
| `shaders/shader.wgsl`, `shaders/draw_deferred.wgsl` | **Removed** |
| `shaders/compute_bitangents.wgsl` | **Removed** — tangents are now generated on the CPU. |

### Rendering

- Visual output is unchanged within ±1 per 8-bit channel on the regression
  fixtures. The scene-colour intermediate is now linear `Rgba16Float` instead of
  the swapchain format, and output gamma encoding happens once in the compose pass.
- Fixed: missing tangents were computed by a compute shader that dispatched
  64× too many invocations without bounds checks and divided by zero on
  degenerate UVs.
- Fixed: screenshot captures (Backspace) were submitted before the frame they
  were meant to capture. Captures are now encoded into the same frame after
  rendering; they produce `frame_scene.png` and, where the browser allows
  surface copies, `frame_output.png` (previously `ss_diffuse.png`/`ss_specular.png`).
- NIF alpha blend/test flags are preserved but still drawn opaque; each such
  load now lists a diagnostic in `NifLoadStatus.Diagnostics`.
