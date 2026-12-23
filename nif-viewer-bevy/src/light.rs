//! The viewer's single directional light plus ambient term.

use bevy::prelude::*;

use crate::lightbox::{Lightbox, REFLECTED_LIGHT};

/// Directional and ambient light, optionally animated.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct LightSettings {
    /// Direction the light travels.
    pub direction: Vec3,
    /// Linear RGB.
    pub colour: [f32; 3],
    pub intensity: f32,
    /// Ambient term, scaled by colour, albedo and occlusion.
    pub ambient: f32,
    /// Rotate the direction 0.5° per frame about +Y.
    pub auto_orbit: bool,
}

impl Default for LightSettings {
    fn default() -> Self {
        Self {
            direction: Vec3::new(-0.4, -0.8, -0.45).normalize(),
            colour: [1.0; 3],
            intensity: 8.0,
            ambient: 0.25,
            auto_orbit: true,
        }
    }
}

impl LightSettings {
    /// The travel direction as a unit vector, or straight down when unusable.
    pub fn normalized_direction(&self) -> Vec3 {
        self.direction.try_normalize().unwrap_or(Vec3::NEG_Y)
    }
}

pub(crate) fn update_light(
    mut settings: ResMut<LightSettings>,
    lightbox: Res<Lightbox>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut light: Single<(&mut DirectionalLight, &mut Transform)>,
) {
    if settings.auto_orbit {
        settings.direction = Quat::from_rotation_y(0.5_f32.to_radians()) * settings.direction;
    }
    let [r, g, b] = settings.colour;
    let colour = Color::linear_rgb(r, g, b);
    let (light, transform) = &mut *light;
    light.color = colour;
    light.illuminance = settings.intensity;
    **transform = Transform::default().looking_to(settings.normalized_direction(), Vec3::Y);
    ambient.color = colour;
    ambient.brightness = settings.ambient + if lightbox.0 { REFLECTED_LIGHT } else { 0.0 };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unusable_directions_point_down() {
        let zero = LightSettings {
            direction: Vec3::ZERO,
            ..Default::default()
        };
        assert_eq!(zero.normalized_direction(), Vec3::NEG_Y);
    }
}
