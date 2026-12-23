//! Viewer entry points: wires `nif-scene` (NIF parsing, dependency loading and
//! conversion) to the `nif-viewer-bevy` viewer for the native app and the
//! WebAssembly exports.

#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub mod regression;

pub use nif_scene;
/// Compatibility path for the NIF parser, now in the `nif-scene` crate.
pub use nif_scene::nif;
pub use nif_viewer_bevy;

#[cfg(not(target_arch = "wasm32"))]
use nif_viewer_bevy::{LightSettings, ViewerEvent, ViewerHandle};

#[cfg(not(target_arch = "wasm32"))]
fn convert_and_queue(
    handle: &ViewerHandle,
    name: &str,
    nif_bytes: &[u8],
    files: &std::collections::HashMap<String, Vec<u8>>,
) -> anyhow::Result<u64> {
    let converted = nif_scene::nif_to_scene(nif_bytes, files)?;
    log::info!(
        "converted NIF {}: {} mesh(es), {} material(s), {} image(s), {} diagnostic(s)",
        name,
        converted.meshes.len(),
        converted.materials.len(),
        converted.images.len(),
        converted.diagnostics.len()
    );
    Ok(handle.replace_scene(converted, true))
}

// ---------------------------------------------------------------------------
// Native host
// ---------------------------------------------------------------------------

/// Run the native viewer. The NIF is the first `.nif` CLI argument or
/// `NIF_PATH`.
///
/// Debug environment: `NIF_LIGHT_{COLOR,DIR,INTENSITY,AMBIENT}`,
/// `NIF_CAM_SPEED`, `NIF_LIGHTBOX=1`, `NIF_CAPTURE=<frame>`. Backspace captures PNG screenshots.
#[cfg(not(target_arch = "wasm32"))]
pub fn run() -> anyhow::Result<()> {
    use nif_viewer_bevy::bevy::prelude::{App, AppExit, Last, MessageWriter, Res, Window};
    use nif_viewer_bevy::bevy::window::WindowResolution;
    use nif_viewer_bevy::SaveScreenshot;

    futures::executor::block_on(nif_viewer_bevy::check_adapter()).map_err(anyhow::Error::msg)?;

    let mut light = LightSettings::default();
    apply_light_env(&mut light);
    let handle = ViewerHandle::new();
    handle.set_lightbox(std::env::var("NIF_LIGHTBOX").is_ok_and(|v| v == "1"));

    // Captures wait until the model, if any, is on screen.
    let mut drawn = true;
    let nif_path = nif_path_from_env_or_args();
    if let Some(nif_path) = &nif_path {
        match nif_scene::disk::load_nif_with_dependencies(std::path::Path::new(nif_path)) {
            Ok((nif_bytes, files)) => {
                match convert_and_queue(&handle, nif_path, &nif_bytes, &files) {
                    Ok(_) => drawn = false,
                    Err(e) => log::error!("failed to load NIF model {}: {:#}", nif_path, e),
                }
            }
            Err(e) => log::error!("failed to read NIF {}: {:#}", nif_path, e),
        }
    }
    let model_name = nif_path.unwrap_or_default();

    let cam_speed = std::env::var("NIF_CAM_SPEED")
        .ok()
        .and_then(|s| s.trim().parse::<f32>().ok());
    let mut capture_frame = std::env::var("NIF_CAPTURE")
        .ok()
        .and_then(|s| s.parse::<u64>().ok());

    let mut frame = 0u64;
    let host_events = move |handle: Res<ViewerHandle>, mut save: MessageWriter<SaveScreenshot>| {
        if drawn && capture_frame.is_some_and(|capture| frame >= capture) {
            capture_frame = None;
            save.write(SaveScreenshot);
        }
        frame += 1;
        for event in handle.drain_events() {
            match event {
                ViewerEvent::SceneUploaded { ticket } => {
                    log::info!("loaded NIF model: {}", model_name);
                    log::info!("scene {} uploaded", ticket);
                    if let Some(speed) = cam_speed {
                        handle.set_camera_speed(speed);
                    }
                }
                ViewerEvent::SceneFailed { error, .. } => {
                    log::error!("failed to load NIF model {}: {}", model_name, error);
                    drawn = true;
                }
                ViewerEvent::FirstFrameSubmitted { .. } => drawn = true,
                ViewerEvent::StateChanged(state) => log::info!("viewer state: {}", state.name()),
                ViewerEvent::SceneSuperseded { .. } => {}
            }
        }
    };
    let mut app: App = nif_viewer_bevy::viewer_app(
        Window {
            title: "NIF Viewer".into(),
            // Physical pixels, whatever the display scale.
            resolution: WindowResolution::new(1920, 1080).with_scale_factor_override(1.0),
            ..Default::default()
        },
        nif_viewer_bevy::ViewerPlugin {
            handle,
            light,
            exit_on_escape: true,
            ..Default::default()
        },
        nif_viewer_bevy::ControlPanelPlugin { visible: true },
    );
    app.add_systems(Last, host_events);
    match app.run() {
        AppExit::Success => Ok(()),
        AppExit::Error(code) => anyhow::bail!("viewer exited with code {}", code),
    }
}

/// Leniently parse "x,y,z" (also accepts spaces/semicolons as separators).
#[cfg(not(target_arch = "wasm32"))]
fn parse_vec3(s: &str) -> Option<[f32; 3]> {
    let parts: Vec<f32> = s
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.trim().parse::<f32>().ok())
        .collect();
    (parts.len() == 3).then(|| [parts[0], parts[1], parts[2]])
}

/// Apply NIF_LIGHT_* env var overrides. Setting NIF_LIGHT_DIR disables auto-orbit.
#[cfg(not(target_arch = "wasm32"))]
fn apply_light_env(settings: &mut LightSettings) {
    if let Some(c) = std::env::var("NIF_LIGHT_COLOR")
        .ok()
        .as_deref()
        .and_then(parse_vec3)
    {
        settings.colour = c;
        log::info!("NIF_LIGHT_COLOR applied: {:?}", c);
    }
    if let Some(d) = std::env::var("NIF_LIGHT_DIR")
        .ok()
        .as_deref()
        .and_then(parse_vec3)
    {
        settings.direction = d.into();
        settings.direction = settings.normalized_direction();
        settings.auto_orbit = false;
        log::info!(
            "NIF_LIGHT_DIR applied: {:?} (auto-orbit off)",
            settings.direction
        );
    }
    if let Some(i) = std::env::var("NIF_LIGHT_INTENSITY")
        .ok()
        .and_then(|s| s.trim().parse::<f32>().ok())
    {
        settings.intensity = i;
        log::info!("NIF_LIGHT_INTENSITY applied: {}", i);
    }
    if let Some(a) = std::env::var("NIF_LIGHT_AMBIENT")
        .ok()
        .and_then(|s| s.trim().parse::<f32>().ok())
    {
        settings.ambient = a;
        log::info!("NIF_LIGHT_AMBIENT applied: {}", a);
    }
}

/// The NIF to load at startup: first CLI arg, falling back to `NIF_PATH`.
#[cfg(not(target_arch = "wasm32"))]
fn nif_path_from_env_or_args() -> Option<String> {
    std::env::args()
        .nth(1)
        .filter(|a| a.to_lowercase().ends_with(".nif"))
        .or_else(|| std::env::var("NIF_PATH").ok())
}

// ---------------------------------------------------------------------------
// WebAssembly host (single-viewer facade over nif-viewer-bevy)
// ---------------------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::*;
