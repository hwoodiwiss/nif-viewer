//! Offscreen viewer for tests and scripted rendering.

use std::sync::mpsc;

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::{PollType, TextureFormat, TextureUsages};
use bevy::render::renderer::RenderDevice;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;

use crate::{
    check_adapter, default_plugins, LightSettings, ViewerEvent, ViewerHandle, ViewerPlugin,
    ViewerState, ViewerTarget,
};

/// Frames to wait for something to happen before giving up.
const MAX_FRAMES: usize = 1000;

/// Tightly packed RGBA8 pixels of a rendered frame.
#[derive(Debug, Clone, PartialEq)]
pub struct CapturedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl CapturedImage {
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
}

/// A viewer without a window that renders to an sRGB image, one frame per
/// [`HeadlessViewer::update`].
pub struct HeadlessViewer {
    app: App,
    handle: ViewerHandle,
}

impl HeadlessViewer {
    /// Fails when there is no GPU adapter.
    pub fn new(width: u32, height: u32, light: LightSettings) -> Result<Self, String> {
        futures::executor::block_on(check_adapter())?;
        let handle = ViewerHandle::new();
        let mut app = App::new();
        app.add_plugins(
            default_plugins()
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .disable::<WinitPlugin>()
                .disable::<bevy::gilrs::GilrsPlugin>()
                .disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>(),
        );
        let mut target =
            Image::new_target_texture(width, height, TextureFormat::Rgba8UnormSrgb, None);
        target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let target = app.world_mut().resource_mut::<Assets<Image>>().add(target);
        app.add_plugins(ViewerPlugin {
            handle: handle.clone(),
            light,
            target: RenderTarget::Image(target.into()),
            exit_on_escape: false,
        });
        app.finish();
        app.cleanup();
        Ok(Self { app, handle })
    }

    pub fn handle(&self) -> &ViewerHandle {
        &self.handle
    }

    pub fn world(&self) -> &World {
        self.app.world()
    }

    /// Render one frame and wait for the GPU.
    pub fn update(&mut self) {
        self.app.update();
        if let Err(e) = self
            .app
            .world()
            .resource::<RenderDevice>()
            .poll(PollType::wait_indefinitely())
        {
            log::warn!("waiting for the GPU failed: {}", e);
        }
    }

    /// Render frames until `found` accepts an event, and return its result.
    pub fn wait_for<T>(
        &mut self,
        mut found: impl FnMut(ViewerEvent) -> Option<T>,
    ) -> Result<T, String> {
        for _ in 0..MAX_FRAMES {
            self.update();
            for event in self.handle.drain_events() {
                if let Some(result) = found(event) {
                    return Ok(result);
                }
            }
            if let ViewerState::Failed(e) | ViewerState::DeviceLost(e) = self.handle.state() {
                return Err(e);
            }
        }
        Err(format!("nothing happened within {MAX_FRAMES} frames"))
    }

    /// Capture the next frame.
    pub fn capture(&mut self) -> Result<CapturedImage, String> {
        let (sender, receiver) = mpsc::channel();
        let world = self.app.world_mut();
        let target = world.resource::<ViewerTarget>().0.clone();
        world
            .spawn(Screenshot(target))
            .observe(move |captured: On<ScreenshotCaptured>| {
                let image = captured.image.clone().try_into_dynamic();
                let _ = sender.send(image.map(|image| image.to_rgba8()));
            });
        for _ in 0..MAX_FRAMES {
            self.update();
            if let Ok(image) = receiver.try_recv() {
                let image = image.map_err(|e| e.to_string())?;
                return Ok(CapturedImage {
                    width: image.width(),
                    height: image.height(),
                    rgba: image.into_raw(),
                });
            }
        }
        Err(format!("no capture within {MAX_FRAMES} frames"))
    }
}
