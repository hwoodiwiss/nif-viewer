//! Keyboard navigation for a camera that looks at a target point.

use bevy::input::keyboard::Key;
use bevy::prelude::*;

/// Turns the camera entity it is attached to around `target`. WASD
/// orbits/dollies, Space/Ctrl move vertically, `[`/`]` halve/double the speed.
#[derive(Component, Debug, Clone)]
pub struct NavigationCamera {
    pub target: Vec3,
    speed: f32,
}

impl NavigationCamera {
    pub fn new(target: Vec3, speed: f32) -> Self {
        Self {
            target,
            speed: speed.max(1e-6),
        }
    }

    /// World units per frame.
    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed.max(1e-6);
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Movement {
    forward: bool,
    backward: bool,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
}

/// Camera transform and far plane that frame a bounding sphere from slightly
/// above and in front (+Z).
pub(crate) fn framing(center: Vec3, radius: f32) -> (Transform, f32) {
    let distance = radius * 2.5;
    let eye = center + Vec3::new(0.0, distance * 0.35, distance);
    (
        Transform::from_translation(eye).looking_at(center, Vec3::Y),
        (distance * 10.0).max(1000.0),
    )
}

fn step(mut eye: Vec3, target: Vec3, speed: f32, movement: Movement) -> Vec3 {
    let forward = target - eye;
    let direction = forward.normalize();
    if movement.forward && forward.length() > speed {
        eye += direction * speed;
    }
    if movement.backward {
        eye -= direction * speed;
    }

    let right = direction.cross(Vec3::Y);
    let forward = target - eye;
    let distance = forward.length();
    if movement.right {
        eye = target - (forward + right * speed).normalize() * distance;
    }
    if movement.left {
        eye = target - (forward - right * speed).normalize() * distance;
    }
    if movement.up {
        eye += Vec3::Y * speed;
    }
    if movement.down {
        eye -= Vec3::Y * speed;
    }
    eye
}

pub(crate) fn navigate(
    keys: Res<ButtonInput<Key>>,
    mut camera: Single<(&mut NavigationCamera, &mut Transform)>,
) {
    let character = |c: &str| Key::Character(c.into());
    let (navigation, transform) = &mut *camera;
    for (key, factor) in [("[", 0.5), ("]", 2.0)] {
        if keys.just_pressed(character(key)) {
            let speed = navigation.speed() * factor;
            navigation.set_speed(speed);
            log::info!("camera speed: {}", navigation.speed());
        }
    }
    let movement = Movement {
        forward: keys.pressed(character("w")),
        backward: keys.pressed(character("s")),
        left: keys.pressed(character("a")),
        right: keys.pressed(character("d")),
        up: keys.pressed(Key::Space),
        down: keys.pressed(Key::Control),
    };
    let target = navigation.target;
    let eye = step(transform.translation, target, navigation.speed(), movement);
    if eye != transform.translation {
        **transform = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbiting_keeps_the_distance_and_dollying_stops_at_the_target() {
        let eye = Vec3::new(0.0, 0.0, 10.0);
        let right = Movement {
            right: true,
            ..Default::default()
        };
        let orbited = step(eye, Vec3::ZERO, 1.0, right);
        assert!((orbited.length() - 10.0).abs() < 1e-4);
        assert!(orbited.x < 0.0);

        let forward = Movement {
            forward: true,
            ..Default::default()
        };
        assert_eq!(step(eye, Vec3::ZERO, 1.0, forward).z, 9.0);
        assert_eq!(step(eye, Vec3::ZERO, 11.0, forward), eye);
    }

    #[test]
    fn framing_looks_at_the_centre() {
        let center = Vec3::new(1.0, 2.0, 3.0);
        let (transform, far) = framing(center, 2.0);
        assert_eq!(transform.translation, Vec3::new(1.0, 3.75, 8.0));
        let to_center = (center - transform.translation).normalize();
        assert!(transform.forward().dot(to_center) > 0.9999);
        assert_eq!(far, 1000.0);
    }
}
