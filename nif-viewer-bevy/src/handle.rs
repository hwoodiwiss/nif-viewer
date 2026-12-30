//! Viewer command queue and status events, shared between the host and the
//! Bevy app.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bevy::prelude::*;
use nif_scene::NifModel;

use crate::light::LightSettings;

/// Identifies a [`ViewerHandle::replace_scene`] request.
pub type LoadTicket = u64;

const MAX_EVENTS: usize = 256;

#[derive(Debug, Clone, PartialEq)]
pub enum ViewerState {
    Initializing,
    Ready,
    /// The window or canvas has no area to draw to.
    Suspended,
    DeviceLost(String),
    Failed(String),
    Disposed,
}

impl ViewerState {
    pub fn name(&self) -> &'static str {
        match self {
            ViewerState::Initializing => "initializing",
            ViewerState::Ready => "ready",
            ViewerState::Suspended => "suspended",
            ViewerState::DeviceLost(_) => "device-lost",
            ViewerState::Failed(_) => "failed",
            ViewerState::Disposed => "disposed",
        }
    }

    /// Rendering has stopped for good.
    fn is_terminal(&self) -> bool {
        matches!(
            self,
            ViewerState::DeviceLost(_) | ViewerState::Failed(_) | ViewerState::Disposed
        )
    }
}

#[derive(Debug, Clone)]
pub enum ViewerEvent {
    StateChanged(ViewerState),
    /// A queued scene was replaced by a newer request before upload.
    SceneSuperseded {
        ticket: LoadTicket,
    },
    /// The scene is spawned and now current; the previous one was removed.
    SceneUploaded {
        ticket: LoadTicket,
    },
    /// The scene cannot be displayed; the previous one remains visible.
    SceneFailed {
        ticket: LoadTicket,
        error: String,
    },
    /// A frame was submitted with the scene's meshes, materials and pipelines
    /// all ready (not proof of presentation or visual correctness).
    FirstFrameSubmitted {
        ticket: LoadTicket,
    },
}

pub(crate) struct PendingScene {
    pub ticket: LoadTicket,
    pub model: NifModel,
    pub frame_camera: bool,
}

#[derive(Default)]
pub(crate) struct Commands {
    pub scene: Option<PendingScene>,
    pub model_rotation: Option<Quat>,
    pub camera_speed: Option<f32>,
    pub light: Option<LightSettings>,
    pub lightbox: Option<bool>,
    pub single_pass: Option<bool>,
    pub panel_visible: Option<bool>,
}

struct Shared {
    state: ViewerState,
    commands: Commands,
    events: VecDeque<ViewerEvent>,
    next_ticket: LoadTicket,
    ready_waiters: Vec<futures::channel::oneshot::Sender<Result<(), String>>>,
}

/// Cloneable handle for issuing commands to one viewer and observing it.
///
/// Commands issued before the viewer is ready are queued: settings coalesce
/// to the latest value, and at most one scene is pending (older requests are
/// superseded).
#[derive(Resource, Clone)]
pub struct ViewerHandle {
    shared: Arc<Mutex<Shared>>,
}

impl Default for ViewerHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewerHandle {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared {
                state: ViewerState::Initializing,
                commands: Commands::default(),
                events: VecDeque::new(),
                next_ticket: 1,
                ready_waiters: Vec::new(),
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn state(&self) -> ViewerState {
        self.lock().state.clone()
    }

    /// Queue a model to replace the current one. With `frame_camera`, the
    /// camera and navigation speed are fitted to the model bounds.
    pub fn replace_scene(&self, model: NifModel, frame_camera: bool) -> LoadTicket {
        let mut shared = self.lock();
        let ticket = shared.next_ticket;
        // It was meant for the previous model.
        shared.commands.model_rotation = None;
        shared.next_ticket += 1;
        if let Some(old) = shared.commands.scene.replace(PendingScene {
            ticket,
            model,
            frame_camera,
        }) {
            push_event(
                &mut shared.events,
                ViewerEvent::SceneSuperseded { ticket: old.ticket },
            );
        }
        ticket
    }

    /// Turn the current model about the centre of its bounds, replacing any
    /// turn or move since it was loaded. A frame rendered after this shows it,
    /// so one model can be captured from several sides. New models start
    /// unturned, except for a call after [`ViewerHandle::replace_scene`].
    pub fn set_model_rotation(&self, rotation: Quat) {
        self.lock().commands.model_rotation = Some(rotation);
    }

    pub fn set_camera_speed(&self, speed: f32) {
        self.lock().commands.camera_speed = Some(speed);
    }

    pub fn set_light(&self, light: LightSettings) {
        self.lock().commands.light = Some(light);
    }

    /// Show the model in a white box with softer light.
    pub fn set_lightbox(&self, shown: bool) {
        self.lock().commands.lightbox = Some(shown);
    }

    /// See [`crate::SinglePass`].
    pub fn set_single_pass(&self, enabled: bool) {
        self.lock().commands.single_pass = Some(enabled);
    }

    /// Show the control panel, if the app has one.
    pub fn set_panel_visible(&self, visible: bool) {
        self.lock().commands.panel_visible = Some(visible);
    }

    /// Take queued events (oldest first). At most 256 are retained.
    pub fn drain_events(&self) -> Vec<ViewerEvent> {
        self.lock().events.drain(..).collect()
    }

    /// Resolves when the viewer is ready, or with an error if it fails.
    pub fn wait_ready(&self) -> impl std::future::Future<Output = Result<(), String>> {
        let (sender, receiver) = futures::channel::oneshot::channel();
        {
            let mut shared = self.lock();
            match ready_result(&shared.state) {
                Some(result) => {
                    let _ = sender.send(result);
                }
                None => shared.ready_waiters.push(sender),
            }
        }
        async move {
            receiver
                .await
                .unwrap_or_else(|_| Err("viewer dropped".into()))
        }
    }

    /// Set the viewer state. Ignored once the viewer has failed, lost its
    /// device or been disposed.
    pub(crate) fn set_state(&self, state: ViewerState) {
        let mut shared = self.lock();
        if shared.state == state || shared.state.is_terminal() {
            return;
        }
        shared.state = state.clone();
        if let Some(result) = ready_result(&state) {
            for waiter in shared.ready_waiters.drain(..) {
                let _ = waiter.send(result.clone());
            }
        }
        push_event(&mut shared.events, ViewerEvent::StateChanged(state));
    }

    pub(crate) fn take_commands(&self) -> Commands {
        std::mem::take(&mut self.lock().commands)
    }

    pub(crate) fn emit(&self, event: ViewerEvent) {
        push_event(&mut self.lock().events, event);
    }
}

fn ready_result(state: &ViewerState) -> Option<Result<(), String>> {
    match state {
        ViewerState::Ready | ViewerState::Suspended => Some(Ok(())),
        ViewerState::Failed(e) | ViewerState::DeviceLost(e) => Some(Err(e.clone())),
        ViewerState::Disposed => Some(Err("viewer disposed".into())),
        ViewerState::Initializing => None,
    }
}

fn push_event(events: &mut VecDeque<ViewerEvent>, event: ViewerEvent) {
    if events.len() >= MAX_EVENTS {
        events.pop_front();
    }
    events.push_back(event);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_model() -> NifModel {
        NifModel {
            meshes: Vec::new(),
            images: Vec::new(),
            materials: Vec::new(),
            bounds: Default::default(),
            diagnostics: Vec::new(),
        }
    }

    #[test]
    fn newer_scene_supersedes_pending_one() {
        let handle = ViewerHandle::new();
        let first = handle.replace_scene(empty_model(), true);
        let second = handle.replace_scene(empty_model(), true);
        assert!(second > first);
        let events = handle.drain_events();
        assert!(
            matches!(events.as_slice(), [ViewerEvent::SceneSuperseded { ticket }] if *ticket == first)
        );
        assert_eq!(handle.take_commands().scene.unwrap().ticket, second);
    }

    #[test]
    fn ready_waiters_resolve_on_state_change() {
        let handle = ViewerHandle::new();
        let wait = handle.wait_ready();
        handle.set_state(ViewerState::Ready);
        assert_eq!(futures::executor::block_on(wait), Ok(()));
        let failed = ViewerHandle::new();
        let wait = failed.wait_ready();
        failed.set_state(ViewerState::Failed("boom".into()));
        assert_eq!(futures::executor::block_on(wait), Err("boom".into()));
    }

    #[test]
    fn failure_is_final() {
        let handle = ViewerHandle::new();
        handle.set_state(ViewerState::DeviceLost("gone".into()));
        handle.set_state(ViewerState::Ready);
        assert_eq!(handle.state(), ViewerState::DeviceLost("gone".into()));
    }
}
