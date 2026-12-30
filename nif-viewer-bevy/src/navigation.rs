//! Mouse, keyboard and controller control of the camera and the displayed model.
//!
//! See the README for the bindings. Keys are physical positions, so WASD
//! works on any layout.

use std::f32::consts::FRAC_PI_2;

use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::input_focus::InputFocus;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::window::WindowFocused;

use crate::gamepad::{self, Gamepads};
use crate::panel::ControlPanel;

/// Radians per logical pixel.
const LOOK_SENSITIVITY: f32 = 0.003;
const MODEL_SENSITIVITY: f32 = 0.01;
/// Radians per second.
const KEY_TURN_SPEED: f32 = 1.5;
const STICK_TURN_SPEED: f32 = 2.5;
const BOOST: f32 = 4.0;
const PRECISION: f32 = 0.2;
const MAX_PITCH: f32 = FRAC_PI_2 - 0.01;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NavigationMode {
    /// Move freely; looking turns the camera in place.
    #[default]
    Fly,
    /// Looking turns the camera around [`NavigationCamera::target`].
    Orbit,
}

/// Lets the user move the camera entity it is attached to.
#[derive(Component, Debug, Clone)]
pub struct NavigationCamera {
    /// Point the camera looks at, and orbits in [`NavigationMode::Orbit`].
    pub target: Vec3,
    pub mode: NavigationMode,
    speed: f32,
    default_speed: f32,
    /// Eye and target restored by the Home key.
    home: Option<(Vec3, Vec3)>,
}

impl NavigationCamera {
    pub fn new(target: Vec3, speed: f32) -> Self {
        Self {
            target,
            mode: NavigationMode::default(),
            speed: speed.max(1e-6),
            default_speed: speed.max(1e-6),
            home: None,
        }
    }

    /// World units per 1/60 second.
    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Speed chosen for the current model.
    pub fn default_speed(&self) -> f32 {
        self.default_speed
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed.max(1e-6);
    }

    /// Fit the view and speed to a new model, and make this the home view.
    pub(crate) fn show(&mut self, transform: &mut Transform, center: Vec3, radius: f32) {
        let distance = radius * 2.5;
        let eye = center + Vec3::new(0.0, distance * 0.35, distance);
        self.look(transform, eye, center);
        self.home = Some((eye, center));
        self.set_speed(radius / 50.0);
        self.default_speed = self.speed;
    }

    fn look(&mut self, transform: &mut Transform, eye: Vec3, target: Vec3) {
        self.target = target;
        *transform = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    }
}

/// The displayed model: local-space bounding sphere of its root entity.
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct ModelBounds {
    pub center: Vec3,
    pub radius: f32,
}

#[derive(Debug, Clone, Copy, Default)]
struct CameraInput {
    /// Right, up, forward; each -1 to 1.
    movement: Vec3,
    /// Radians to turn right and up.
    look: Vec2,
    /// Notches towards the scene.
    wheel: f32,
    /// Speed multiplier.
    factor: f32,
}

fn step(
    camera: &mut NavigationCamera,
    transform: &mut Transform,
    input: CameraInput,
    radius: f32,
    dt: f32,
) {
    if input.movement == Vec3::ZERO && input.look == Vec2::ZERO && input.wheel == 0.0 {
        return;
    }
    let mut distance = transform.translation.distance(camera.target).max(1e-5);
    let (yaw, pitch, _) = transform.rotation.to_euler(EulerRot::YXZ);
    let pitch = (pitch + input.look.y).clamp(-MAX_PITCH, MAX_PITCH);
    transform.rotation = Quat::from_euler(EulerRot::YXZ, yaw - input.look.x, pitch, 0.0);
    let (right, up, forward) = (*transform.right(), *transform.up(), *transform.forward());
    let speed = camera.speed * 60.0;
    match camera.mode {
        NavigationMode::Fly => {
            let direction =
                right * input.movement.x + Vec3::Y * input.movement.y + forward * input.movement.z;
            transform.translation += direction.clamp_length_max(1.0) * speed * input.factor * dt;
            transform.translation += forward * input.wheel * speed * 0.1;
            camera.target = transform.translation + forward * distance;
        }
        NavigationMode::Orbit => {
            // Pan and zoom in proportion to the distance, so that they stay
            // usable both close up and far away.
            let rate = speed / (radius * 1.2) * input.factor * dt;
            let pan = right * input.movement.x + up * input.movement.y;
            camera.target += pan.clamp_length_max(1.0) * distance * rate;
            distance *= (-input.movement.z * rate - input.wheel * 0.15).exp();
            distance = distance.clamp(radius * 1e-3, radius * 1e4);
            transform.translation = camera.target - forward * distance;
        }
    }
}

/// Mouse and keyboard input meant for the scene rather than the panel.
#[derive(SystemParam)]
pub(crate) struct SceneInput<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
    moved: MessageReader<'w, 's, CursorMoved>,
    panel: Query<'w, 's, &'static Hovered, With<ControlPanel>>,
    focus: Option<Res<'w, InputFocus>>,
    widgets: Query<'w, 's, (), With<Node>>,
    /// The buttons now held were first pressed on the panel.
    panel_drag: Local<'s, bool>,
}

impl SceneInput<'_, '_> {
    fn over_panel(&self) -> bool {
        self.panel.iter().any(Hovered::get)
    }

    /// Logical pixels the cursor moved this frame, +Y down. Call once per
    /// frame, before `held`.
    fn cursor_delta(&mut self) -> Vec2 {
        if self.buttons.get_just_pressed().count() == self.buttons.get_pressed().count() {
            *self.panel_drag = self.over_panel();
        }
        self.moved.read().filter_map(|event| event.delta).sum()
    }

    fn held(&self, button: MouseButton) -> bool {
        !*self.panel_drag && self.buttons.pressed(button)
    }

    /// Keys a focused widget uses itself: arrows, Home and Space.
    fn widget_has_keys(&self) -> bool {
        self.focus
            .as_ref()
            .and_then(|focus| focus.get())
            .is_some_and(|entity| self.widgets.contains(entity))
    }
}

/// `positive` minus `negative`, as 1, 0 or -1.
fn axis(keys: &ButtonInput<KeyCode>, positive: &[KeyCode], negative: &[KeyCode]) -> f32 {
    let pressed = |codes: &[KeyCode]| f32::from(u8::from(keys.any_pressed(codes.iter().copied())));
    pressed(positive) - pressed(negative)
}

fn shift(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight])
}

/// The release of a button held while the window loses focus is never seen.
pub(crate) fn release_buttons_on_focus_loss(
    mut focus: MessageReader<WindowFocused>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
) {
    if focus.read().any(|event| !event.focused) {
        buttons.release_all();
    }
}

pub(crate) fn navigate_camera(
    mut scene: SceneInput,
    pads: Gamepads,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    model: Option<Single<(&ModelBounds, &Transform), Without<NavigationCamera>>>,
    mut camera: Single<(&mut NavigationCamera, &mut Transform, &mut Projection)>,
) {
    let (camera, transform, projection) = &mut *camera;
    let delta = scene.cursor_delta();
    let keys = &scene.keys;
    let widget_has_keys = scene.widget_has_keys();
    let (center, radius) = model.map_or((camera.target, 1.0), |model| {
        let (bounds, transform) = *model;
        (transform.transform_point(bounds.center), bounds.radius)
    });

    for (key, factor) in [(KeyCode::BracketLeft, 0.5), (KeyCode::BracketRight, 2.0)] {
        if keys.just_pressed(key) {
            let speed = camera.speed() * factor;
            camera.set_speed(speed);
            log::info!("camera speed: {}", camera.speed());
        }
    }
    if keys.just_pressed(KeyCode::KeyO) || pads.just_pressed(gamepad::MODE) {
        camera.mode = match camera.mode {
            NavigationMode::Fly => NavigationMode::Orbit,
            NavigationMode::Orbit => NavigationMode::Fly,
        };
        log::info!("camera mode: {:?}", camera.mode);
    }
    if (keys.just_pressed(KeyCode::Home) && !widget_has_keys) || pads.just_pressed(gamepad::RESET) {
        if let Some((eye, target)) = camera.home {
            camera.look(transform, eye, target);
        }
    }
    if keys.just_pressed(KeyCode::KeyF) || pads.just_pressed(gamepad::FRAME) {
        if let Projection::Perspective(perspective) = &**projection {
            let vertical = perspective.fov * 0.5;
            let horizontal = (vertical.tan() * perspective.aspect_ratio.max(0.01)).atan();
            let distance = radius * 1.15 / vertical.min(horizontal).sin();
            transform.translation = center - *transform.forward() * distance;
            camera.target = center;
        }
    }

    let dt = time.delta_secs().min(0.05);
    let mut look = pads.look() * STICK_TURN_SPEED * dt;
    if !widget_has_keys {
        look += Vec2::new(
            axis(keys, &[KeyCode::ArrowRight], &[KeyCode::ArrowLeft]),
            axis(keys, &[KeyCode::ArrowUp], &[KeyCode::ArrowDown]),
        ) * KEY_TURN_SPEED
            * dt;
    }
    if scene.held(MouseButton::Right) {
        look += Vec2::new(delta.x, -delta.y) * LOOK_SENSITIVITY;
    }
    let factor = if keys.pressed(KeyCode::KeyC) {
        PRECISION
    } else if shift(keys) {
        BOOST
    } else {
        1.0
    };
    let up: &[KeyCode] = if widget_has_keys {
        &[KeyCode::KeyE]
    } else {
        &[KeyCode::KeyE, KeyCode::Space]
    };
    let wheel = match scroll.unit {
        _ if scene.over_panel() => 0.0,
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 100.0,
    };
    let input = CameraInput {
        movement: Vec3::new(
            axis(keys, &[KeyCode::KeyD], &[KeyCode::KeyA]),
            axis(
                keys,
                up,
                &[KeyCode::KeyQ, KeyCode::ControlLeft, KeyCode::ControlRight],
            ),
            axis(keys, &[KeyCode::KeyW], &[KeyCode::KeyS]),
        ) + pads.movement(),
        look,
        wheel: wheel.clamp(-20.0, 20.0),
        factor,
    };
    step(camera, transform, input, radius, dt);

    // Keep a model of any size visible from wherever the camera or model went.
    if let Projection::Perspective(perspective) = &mut **projection {
        perspective.near = (radius * 1e-3).min(0.1);
        perspective.far = (transform.translation.distance(center) + radius * 4.0).max(1000.0);
    }
}

/// The placement of a model turned about its centre and not moved.
pub(crate) fn turned(bounds: &ModelBounds, rotation: Quat) -> Transform {
    Transform::from_translation(bounds.center - rotation * bounds.center).with_rotation(rotation)
}

/// Turn the model around its centre as if dragging its front surface.
/// `angles` are radians to the right and down, as seen by the camera.
fn rotate_model(model: &mut Transform, center: Vec3, camera: &Transform, angles: Vec2) {
    let rotation = Quat::from_axis_angle(*camera.up(), angles.x)
        * Quat::from_axis_angle(*camera.right(), angles.y);
    let pivot = model.transform_point(center);
    model.rotate_around(pivot, rotation);
    model.rotation = model.rotation.normalize();
}

/// World units covered by one logical pixel at the depth of `point`.
fn units_per_pixel(camera: &Transform, point: Vec3, fov: f32, viewport_height: f32) -> f32 {
    let depth = (point - camera.translation).dot(*camera.forward()).max(0.0);
    2.0 * depth * (fov * 0.5).tan() / viewport_height.max(1.0)
}

pub(crate) fn move_model(
    mut scene: SceneInput,
    pads: Gamepads,
    time: Res<Time>,
    camera: Single<(&NavigationCamera, &Transform, &Projection, &Camera)>,
    model: Option<Single<(&ModelBounds, &mut Transform), Without<NavigationCamera>>>,
) {
    let delta = scene.cursor_delta();
    let keys = &scene.keys;
    let Some(mut model) = model else {
        return;
    };
    let (bounds, model) = &mut *model;
    let (navigation, view, projection, camera) = *camera;
    if (keys.just_pressed(KeyCode::Home) && !scene.widget_has_keys())
        || pads.just_pressed(gamepad::RESET)
    {
        **model = Transform::default();
    }

    let dt = time.delta_secs().min(0.05);
    let mut turn = pads.turn_model() * Vec2::new(1.0, -1.0) * STICK_TURN_SPEED * dt;
    let mut shift_by = Vec2::ZERO;
    let shift = shift(keys);
    if scene.held(MouseButton::Middle) || (scene.held(MouseButton::Left) && shift) {
        if let (Projection::Perspective(perspective), Some(viewport)) =
            (projection, camera.logical_viewport_size())
        {
            let center = model.transform_point(bounds.center);
            shift_by += delta * units_per_pixel(view, center, perspective.fov, viewport.y);
        }
    } else if scene.held(MouseButton::Left) {
        turn += delta * MODEL_SENSITIVITY;
    }
    let direction = Vec2::new(
        axis(keys, &[KeyCode::KeyL], &[KeyCode::KeyJ]),
        axis(keys, &[KeyCode::KeyK], &[KeyCode::KeyI]),
    ) * dt;
    if shift {
        shift_by += direction * navigation.speed() * 60.0;
    } else {
        turn += direction * KEY_TURN_SPEED;
    }

    if turn != Vec2::ZERO {
        rotate_model(model, bounds.center, view, turn);
    }
    if shift_by != Vec2::ZERO {
        model.translation += *view.right() * shift_by.x - *view.up() * shift_by.y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(mode: NavigationMode) -> (NavigationCamera, Transform) {
        let mut camera = NavigationCamera::new(Vec3::ZERO, 1.0 / 60.0);
        camera.mode = mode;
        let transform = Transform::from_xyz(0.0, 0.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y);
        (camera, transform)
    }

    fn input() -> CameraInput {
        CameraInput {
            factor: 1.0,
            ..Default::default()
        }
    }

    #[test]
    fn flying_moves_at_the_set_speed_and_looking_turns_in_place() {
        let (mut camera, mut transform) = camera(NavigationMode::Fly);
        let forward = CameraInput {
            movement: Vec3::Z,
            ..input()
        };
        step(&mut camera, &mut transform, forward, 1.0, 0.5);
        assert!(transform.translation.distance(Vec3::new(0.0, 0.0, 9.5)) < 1e-4);

        let right = CameraInput {
            look: Vec2::new(FRAC_PI_2, 0.0),
            ..input()
        };
        let eye = transform.translation;
        step(&mut camera, &mut transform, right, 1.0, 0.5);
        assert_eq!(transform.translation, eye);
        assert!(transform.forward().dot(Vec3::X) > 0.9999);
    }

    #[test]
    fn orbiting_keeps_the_target_and_distance() {
        let (mut camera, mut transform) = camera(NavigationMode::Orbit);
        let look = CameraInput {
            look: Vec2::new(1.0, -0.5),
            ..input()
        };
        step(&mut camera, &mut transform, look, 1.0, 0.1);
        assert_eq!(camera.target, Vec3::ZERO);
        assert!((transform.translation.length() - 10.0).abs() < 1e-3);
        assert!(transform.forward().dot(-transform.translation.normalize()) > 0.9999);

        let zoom = CameraInput {
            wheel: 1.0,
            ..input()
        };
        step(&mut camera, &mut transform, zoom, 1.0, 0.1);
        assert!(transform.translation.length() < 9.0);
    }

    #[test]
    fn looking_up_stops_before_flipping_over() {
        let (mut camera, mut transform) = camera(NavigationMode::Fly);
        let up = CameraInput {
            look: Vec2::new(0.0, 10.0),
            ..input()
        };
        step(&mut camera, &mut transform, up, 1.0, 0.1);
        assert!(transform.up().y > 0.0);
        assert!(transform.forward().y > 0.99);
    }

    #[test]
    fn a_new_model_is_framed_from_above_and_in_front() {
        let (mut camera, mut transform) = camera(NavigationMode::Fly);
        let center = Vec3::new(1.0, 2.0, 3.0);
        camera.show(&mut transform, center, 2.0);
        assert_eq!(transform.translation, Vec3::new(1.0, 3.75, 8.0));
        let to_center = (center - transform.translation).normalize();
        assert!(transform.forward().dot(to_center) > 0.9999);
    }

    #[test]
    fn the_model_turns_around_its_centre_with_the_drag() {
        let (_, view) = camera(NavigationMode::Fly);
        let center = Vec3::new(5.0, 0.0, 0.0);
        let mut model = Transform::from_xyz(-5.0, 1.0, 0.0);
        let front = center + Vec3::Z;
        rotate_model(&mut model, center, &view, Vec2::new(0.5, 0.0));
        assert!(model.transform_point(center).distance(Vec3::Y) < 1e-5);
        assert!(model.transform_point(front).x > 0.4);
        rotate_model(&mut model, center, &view, Vec2::new(-0.5, 0.5));
        assert!(model.transform_point(front).y < 0.6);
    }

    #[test]
    fn a_pixel_spans_the_view_height_divided_by_the_viewport() {
        let (_, view) = camera(NavigationMode::Fly);
        let units = units_per_pixel(&view, Vec3::ZERO, FRAC_PI_2, 100.0);
        assert!((units - 0.2).abs() < 1e-5);
    }
}
