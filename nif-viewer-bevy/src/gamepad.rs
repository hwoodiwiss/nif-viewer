//! Game controller input. See the README for the bindings.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// Stick travel ignored around the centre, where worn sticks do not rest at 0.
const DEAD_ZONE: f32 = 0.15;

pub(crate) const FRAME: GamepadButton = GamepadButton::South;
pub(crate) const RESET: GamepadButton = GamepadButton::East;
pub(crate) const LIGHTBOX: GamepadButton = GamepadButton::West;
pub(crate) const MODE: GamepadButton = GamepadButton::North;
/// Holding either makes the right stick turn the model.
const TURN_MODEL: [GamepadButton; 2] = [GamepadButton::LeftTrigger, GamepadButton::RightTrigger];

/// Combined input of all connected controllers.
#[derive(SystemParam)]
pub(crate) struct Gamepads<'w, 's> {
    gamepads: Query<'w, 's, &'static Gamepad>,
    window: Option<Single<'w, 's, &'static Window, With<PrimaryWindow>>>,
}

impl Gamepads<'_, '_> {
    fn active(&self) -> impl Iterator<Item = &Gamepad> {
        // Controllers also report to native apps in the background. A browser
        // canvas often lacks focus while the user looks at it.
        let active = cfg!(target_arch = "wasm32")
            || self.window.as_ref().is_none_or(|window| window.focused);
        self.gamepads.iter().filter(move |_| active)
    }

    pub fn just_pressed(&self, button: GamepadButton) -> bool {
        self.active().any(|gamepad| gamepad.just_pressed(button))
    }

    /// Right, up, forward; each about -1 to 1.
    pub fn movement(&self) -> Vec3 {
        self.active()
            .map(|gamepad| {
                let stick = dead_zone(gamepad.left_stick());
                let trigger = |button| gamepad.get(button).unwrap_or(0.0);
                let up =
                    trigger(GamepadButton::RightTrigger2) - trigger(GamepadButton::LeftTrigger2);
                Vec3::new(stick.x, up, stick.y)
            })
            .sum()
    }

    /// Right and up, to turn the camera.
    pub fn look(&self) -> Vec2 {
        self.right_stick(false)
    }

    /// Right and up, to turn the model.
    pub fn turn_model(&self) -> Vec2 {
        self.right_stick(true)
    }

    fn right_stick(&self, for_model: bool) -> Vec2 {
        self.active()
            .filter(|gamepad| TURN_MODEL.iter().any(|button| gamepad.pressed(*button)) == for_model)
            .map(|gamepad| {
                let stick = dead_zone(gamepad.right_stick());
                // Finer control near the centre.
                stick * stick.length()
            })
            .sum()
    }
}

fn dead_zone(stick: Vec2) -> Vec2 {
    let length = stick.length();
    if length <= DEAD_ZONE {
        return Vec2::ZERO;
    }
    stick / length * ((length - DEAD_ZONE) / (1.0 - DEAD_ZONE)).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::SystemState;

    fn with_gamepads<T>(world: &mut World, read: impl FnOnce(Gamepads) -> T) -> T {
        let mut state = SystemState::<Gamepads>::new(world);
        read(state.get(world).unwrap())
    }

    #[test]
    fn the_dead_zone_hides_drift_but_keeps_the_full_range() {
        assert_eq!(dead_zone(Vec2::new(0.1, -0.1)), Vec2::ZERO);
        assert!((dead_zone(Vec2::X) - Vec2::X).length() < 1e-6);
        assert!(dead_zone(Vec2::new(0.0, 0.2)).y < 0.1);
    }

    #[test]
    fn a_shoulder_button_moves_the_right_stick_to_the_model() {
        let mut world = World::new();
        let mut gamepad = Gamepad::default();
        gamepad.analog_mut().set(GamepadAxis::RightStickX, 1.0);
        gamepad.analog_mut().set(GamepadButton::RightTrigger2, 1.0);
        let entity = world.spawn(gamepad).id();
        with_gamepads(&mut world, |pads| {
            assert!(pads.look().x > 0.99);
            assert_eq!(pads.turn_model(), Vec2::ZERO);
            assert_eq!(pads.movement(), Vec3::Y);
        });
        world
            .get_mut::<Gamepad>(entity)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::LeftTrigger);
        with_gamepads(&mut world, |pads| {
            assert_eq!(pads.look(), Vec2::ZERO);
            assert!(pads.turn_model().x > 0.99);
        });
    }

    #[test]
    fn a_window_in_the_background_ignores_controllers() {
        let mut world = World::new();
        let mut gamepad = Gamepad::default();
        gamepad.analog_mut().set(GamepadAxis::LeftStickX, 1.0);
        world.spawn(gamepad);
        let window = world.spawn((Window::default(), PrimaryWindow)).id();
        assert!(with_gamepads(&mut world, |pads| pads.movement().x) > 0.99);
        world.get_mut::<Window>(window).unwrap().focused = false;
        assert_eq!(
            with_gamepads(&mut world, |pads| pads.movement()),
            Vec3::ZERO
        );
    }
}
