//! Optional white box around the model, like a photographer's light box.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::light::LightSettings;
use crate::navigation::ModelBounds;

/// Whether the light box is shown. Its walls also reflect soft light onto the
/// model.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Lightbox(pub bool);

/// Ambient light added by the walls.
pub(crate) const REFLECTED_LIGHT: f32 = 0.75;
/// Half the width of the box, relative to the model's bounding radius.
const SIZE: f32 = 2.0;
/// Quads along each wall, for the shading towards the edges.
const GRID: u32 = 16;

#[derive(Component)]
pub(crate) struct LightboxWalls;

pub(crate) fn setup_lightbox(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Name::new("Light box"),
        LightboxWalls,
        Mesh3d(meshes.add(walls())),
        MeshMaterial3d(materials.add(StandardMaterial {
            unlit: true,
            ..default()
        })),
        Visibility::Hidden,
    ));
}

/// A box spanning -1 to 1. Its faces point
/// inwards, so culling hides walls between the camera and the model.
fn walls() -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for (normal, brightness) in [
        (Vec3::Y, 0.80),
        (Vec3::NEG_Y, 0.90),
        (Vec3::X, 0.70),
        (Vec3::NEG_X, 0.70),
        (Vec3::Z, 0.74),
        (Vec3::NEG_Z, 0.74),
    ] {
        let (u, v) = normal.any_orthonormal_pair();
        let first = positions.len() as u32;
        for row in 0..=GRID {
            for column in 0..=GRID {
                let s = column as f32 / GRID as f32 * 2.0 - 1.0;
                let t = row as f32 / GRID as f32 * 2.0 - 1.0;
                // Less light reaches the edges.
                let shade = |c: f32| 1.0 - 0.25 * (-(1.0 - c.abs()) / 0.2).exp();
                let value = brightness * shade(s) * shade(t);
                positions.push((-normal + u * s + v * t).to_array());
                normals.push(normal.to_array());
                colors.push([value, value, value, 1.0]);
            }
        }
        for row in 0..GRID {
            for column in 0..GRID {
                let a = first + row * (GRID + 1) + column;
                let b = a + GRID + 1;
                indices.extend([a, a + 1, b, b, a + 1, b + 1]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// The box is centred on the model as loaded and stays put when it is moved.
fn placement(bounds: &ModelBounds) -> Transform {
    Transform::from_translation(bounds.center).with_scale(Vec3::splat(bounds.radius * SIZE))
}

pub(crate) fn update_lightbox(
    lightbox: Res<Lightbox>,
    light: Res<LightSettings>,
    model: Option<Single<&ModelBounds>>,
    mut walls: Single<
        (
            &mut Transform,
            &mut Visibility,
            &MeshMaterial3d<StandardMaterial>,
        ),
        With<LightboxWalls>,
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (transform, visibility, material) = &mut *walls;
    let Some(bounds) = model.filter(|_| lightbox.0) else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    visibility.set_if_neq(Visibility::Inherited);
    transform.set_if_neq(placement(&bounds));

    let [r, g, b] = light.colour;
    let colour = Color::linear_rgb(r, g, b);
    if materials
        .get(&material.0)
        .is_some_and(|material| material.base_color != colour)
    {
        if let Some(mut material) = materials.get_mut(&material.0) {
            material.base_color = colour;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walls_face_inwards() {
        let mesh = walls();
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|values| values.as_float3())
            .unwrap();
        let indices: Vec<usize> = mesh.indices().unwrap().iter().collect();
        for triangle in indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(positions[triangle[i]]));
            assert!((b - a).cross(c - a).dot(-a) > 0.0);
        }
    }

    #[test]
    fn the_model_is_centred_with_room_to_turn() {
        let bounds = ModelBounds {
            center: Vec3::new(1.0, 5.0, 2.0),
            radius: 4.0,
        };
        let placed = placement(&bounds);
        assert_eq!(placed.translation, bounds.center);
        assert!(placed.scale.min_element() > bounds.radius);
    }
}
