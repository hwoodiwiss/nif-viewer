//! Bevy plugin that displays NIF models converted by [`nif_scene`].
//!
//! Hosts talk to the viewer through a [`ViewerHandle`]: they queue models,
//! settings, and drain status events. [`viewer_app`] builds a
//! windowed app; [`headless::HeadlessViewer`] renders offscreen. Hosts with
//! their own Bevy app can add [`ViewerPlugin`] after `DefaultPlugins`.

mod draw_order;
mod first_frame;
mod gamepad;
mod handle;
#[cfg(not(target_arch = "wasm32"))]
pub mod headless;
mod light;
mod lightbox;
mod main_pass;
mod navigation;
mod panel;

use bevy::app::PluginGroupBuilder;
use bevy::asset::AssetMetaCheck;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::error_handler::{ErrorType, RenderErrorHandler, RenderErrorPolicy};
use bevy::render::renderer::RenderDevice;
use bevy::render::settings::{Backends, WgpuFeatures, WgpuSettings};
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::render::RenderPlugin;
use bevy::window::PrimaryWindow;
use bevy::winit::WinitSettings;
use nif_scene::textures::decompress;
use nif_scene::{BethesdaMaterial, BethesdaMaterialPlugin, NifModel};

pub use bevy;
pub use handle::{LoadTicket, ViewerEvent, ViewerHandle, ViewerState};
pub use light::LightSettings;
pub use lightbox::Lightbox;
pub use main_pass::SinglePass;
pub use navigation::{NavigationCamera, NavigationMode};
pub use panel::{ControlPanelPlugin, PanelVisible};

use draw_order::{DrawOrder, DrawOrderPlugin};
use first_frame::{AwaitedModel, FirstFramePlugin};
use handle::PendingScene;
use main_pass::SinglePassPlugin;
use navigation::{turned, ModelBounds};

/// Save the next frame as `screenshot_NNNN_frame_output.png`: to the working
/// directory natively, as a download in the browser. Backspace sends it too.
#[derive(Message, Default, Clone, Copy)]
pub struct SaveScreenshot;

/// Displays the models queued on `handle` with its own camera and light.
///
/// Changes how the whole app is drawn; see [`SinglePass`].
#[derive(Default)]
pub struct ViewerPlugin {
    pub handle: ViewerHandle,
    pub light: LightSettings,
    /// What the camera renders to and captures read from.
    pub target: RenderTarget,
    /// Exit the app on Escape.
    pub exit_on_escape: bool,
}

#[derive(Resource)]
struct ViewerTarget(RenderTarget);

impl Plugin for ViewerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.handle.clone())
            .insert_resource(self.light)
            .init_resource::<Lightbox>()
            .insert_resource(ViewerTarget(self.target.clone()))
            .insert_resource(ClearColor(Color::BLACK))
            .insert_resource(RenderErrorHandler(stop_on_render_error))
            .add_message::<SaveScreenshot>()
            .add_plugins((
                BethesdaMaterialPlugin,
                DrawOrderPlugin,
                FirstFramePlugin,
                SinglePassPlugin,
            ))
            .add_systems(Startup, (setup, lightbox::setup_lightbox))
            .add_systems(
                Update,
                (
                    update_state,
                    (screenshot_key, save_screenshot).chain(),
                    apply_commands,
                    lightbox_key,
                    light::update_light,
                    navigation::release_buttons_on_focus_loss,
                    navigation::navigate_camera,
                    navigation::move_model,
                    lightbox::update_lightbox,
                )
                    .chain(),
            );
        if self.exit_on_escape {
            app.add_systems(Update, exit_on_escape);
        }
    }
}

fn setup(mut commands: Commands, target: Res<ViewerTarget>) {
    commands.spawn((
        Camera3d::default(),
        target.0.clone(),
        // BethesdaMaterial tone-maps in its shader and shades every sample.
        Tonemapping::None,
        DebandDither::Disabled,
        Msaa::Sample4,
        NavigationCamera::new(Vec3::ZERO, 0.2),
        Transform::from_xyz(0.0, 1.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn(DirectionalLight::default());
}

fn update_state(handle: Res<ViewerHandle>, window: Option<Single<&Window, With<PrimaryWindow>>>) {
    let suspended =
        window.is_some_and(|window| window.physical_width() == 0 || window.physical_height() == 0);
    handle.set_state(if suspended {
        ViewerState::Suspended
    } else {
        ViewerState::Ready
    });
}

fn stop_on_render_error(
    error: &bevy::render::error_handler::RenderError,
    main_world: &mut World,
    _render_world: &mut World,
) -> RenderErrorPolicy {
    let description = format!("{:?}: {}", error.ty, error.description);
    main_world
        .resource::<ViewerHandle>()
        .set_state(match error.ty {
            ErrorType::DeviceLost => ViewerState::DeviceLost(description),
            _ => ViewerState::Failed(description),
        });
    RenderErrorPolicy::StopRendering
}

fn lightbox_key(
    keys: Res<ButtonInput<KeyCode>>,
    pads: gamepad::Gamepads,
    mut lightbox: ResMut<Lightbox>,
) {
    if keys.just_pressed(KeyCode::KeyB) || pads.just_pressed(gamepad::LIGHTBOX) {
        lightbox.0 = !lightbox.0;
    }
}

fn screenshot_key(keys: Res<ButtonInput<KeyCode>>, mut save: MessageWriter<SaveScreenshot>) {
    if keys.just_pressed(KeyCode::Backspace) {
        save.write(SaveScreenshot);
    }
}

fn save_screenshot(
    mut commands: Commands,
    mut requests: MessageReader<SaveScreenshot>,
    target: Res<ViewerTarget>,
    mut counter: Local<u32>,
) {
    // Bevy allows one screenshot per target and frame.
    if requests.read().count() > 0 {
        commands
            .spawn(Screenshot(target.0.clone()))
            .observe(save_to_disk(format!(
                "screenshot_{:04}_frame_output.png",
                *counter
            )));
        *counter += 1;
    }
}

fn exit_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    handle: Res<ViewerHandle>,
    mut exit: MessageWriter<AppExit>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        handle.set_state(ViewerState::Disposed);
        exit.write(AppExit::Success);
    }
}

/// Bevy treats GPU limit violations as fatal, so check them up front.
fn check_limits(model: &NifModel, device: &RenderDevice) -> Result<(), String> {
    let max = device.limits().max_texture_dimension_2d;
    for image in &model.images {
        let (width, height) = (image.image.width(), image.image.height());
        if width == 0 || height == 0 || width > max || height > max {
            return Err(format!(
                "texture {} is {}x{}, outside the supported 1..={} range",
                image.path, width, height, max
            ));
        }
    }
    Ok(())
}

/// Decode compressed textures if the GPU cannot, as on many phones.
fn adapt_textures(model: &mut NifModel, device: &RenderDevice) -> Result<(), String> {
    if device
        .features()
        .contains(WgpuFeatures::TEXTURE_COMPRESSION_BC)
    {
        return Ok(());
    }
    for image in &mut model.images {
        decompress(&mut image.image)
            .map_err(|e| format!("failed to decode {}: {}", image.path, e))?;
    }
    Ok(())
}

#[derive(SystemParam)]
struct DisplayedModel<'w, 's> {
    device: Res<'w, RenderDevice>,
    meshes: ResMut<'w, Assets<Mesh>>,
    images: ResMut<'w, Assets<Image>>,
    materials: ResMut<'w, Assets<BethesdaMaterial>>,
    awaited: ResMut<'w, AwaitedModel>,
    order: ResMut<'w, DrawOrder>,
    root: Local<'s, Option<Entity>>,
    current:
        Query<'w, 's, (&'static ModelBounds, &'static mut Transform), Without<NavigationCamera>>,
}

fn apply_commands(
    mut commands: Commands,
    handle: Res<ViewerHandle>,
    mut displayed: DisplayedModel,
    mut light: ResMut<LightSettings>,
    (mut lightbox, mut single_pass): (ResMut<Lightbox>, ResMut<SinglePass>),
    panel: Option<ResMut<PanelVisible>>,
    mut camera: Single<(&mut NavigationCamera, &mut Transform)>,
) {
    let queued = handle.take_commands();
    let mut rotation = queued.model_rotation;
    if let Some(PendingScene {
        ticket,
        mut model,
        frame_camera,
    }) = queued.scene
    {
        let rotation = rotation.take().unwrap_or_default();
        let fits = check_limits(&model, &displayed.device)
            .and_then(|()| adapt_textures(&mut model, &displayed.device));
        match fits {
            Ok(()) => {
                let bounds = ModelBounds {
                    center: model.bounds.center.into(),
                    radius: model.bounding_radius(),
                };
                if frame_camera {
                    let (navigation, transform) = &mut *camera;
                    navigation.show(transform, bounds.center, bounds.radius);
                }
                let spawned = model.spawn(
                    &mut commands,
                    &mut displayed.meshes,
                    &mut displayed.images,
                    &mut displayed.materials,
                );
                commands
                    .entity(spawned.root)
                    .insert((bounds, turned(&bounds, rotation)));
                for &entity in &spawned.entities {
                    commands.entity(entity).insert(draw_order::OWN_DRAW_CALL);
                }
                *displayed.order = DrawOrder::new(&spawned);
                *displayed.awaited = AwaitedModel::new(ticket, &spawned);
                if let Some(previous) = displayed.root.replace(spawned.root) {
                    commands.entity(previous).despawn();
                }
                handle.emit(ViewerEvent::SceneUploaded { ticket });
            }
            Err(error) => {
                log::error!("scene upload failed: {}", error);
                handle.emit(ViewerEvent::SceneFailed { ticket, error });
            }
        }
    }
    if let Some(rotation) = rotation {
        for (bounds, mut transform) in &mut displayed.current {
            *transform = turned(bounds, rotation);
        }
    }
    if let Some(speed) = queued.camera_speed {
        camera.0.set_speed(speed);
    }
    if let Some(settings) = queued.light {
        *light = settings;
    }
    if let Some(shown) = queued.lightbox {
        lightbox.0 = shown;
    }
    if let Some(enabled) = queued.single_pass {
        single_pass.0 = enabled;
    }
    if let (Some(visible), Some(mut panel)) = (queued.panel_visible, panel) {
        panel.0 = visible;
    }
}

/// Windows on ARM64 uses DX12 only because its Vulkan drivers have been
/// observed to crash; `WGPU_BACKEND` overrides the choice.
fn wgpu_settings() -> WgpuSettings {
    let mut settings = WgpuSettings::default();
    if cfg!(all(target_arch = "aarch64", target_os = "windows")) {
        settings.backends = Some(Backends::from_env().unwrap_or(Backends::DX12));
    }
    settings
}

fn default_plugins() -> PluginGroupBuilder {
    DefaultPlugins
        .set(RenderPlugin {
            render_creation: wgpu_settings().into(),
            synchronous_pipeline_compilation: true,
            ..default()
        })
        .set(AssetPlugin {
            meta_check: AssetMetaCheck::Never,
            ..default()
        })
}

/// Check that a GPU adapter exists. Bevy panics without one, so hosts should
/// call this before building an app.
pub async fn check_adapter() -> Result<(), String> {
    let settings = wgpu_settings();
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = settings.backends.unwrap_or(Backends::all());
    descriptor.flags = settings.instance_flags;
    wgpu::Instance::new(descriptor)
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: settings.power_preference,
            ..Default::default()
        })
        .await
        .map(|_| ())
        .map_err(|e| format!("no suitable GPU adapter: {e}"))
}

/// A Bevy app showing the viewer and its control panel in `window`. Call
/// [`check_adapter`] first.
pub fn viewer_app(window: Window, viewer: ViewerPlugin, panel: ControlPanelPlugin) -> App {
    let mut app = App::new();
    app.add_plugins(default_plugins().set(WindowPlugin {
        primary_window: Some(window),
        ..default()
    }))
    .insert_resource(WinitSettings::continuous())
    .add_plugins((viewer, panel));
    app
}
