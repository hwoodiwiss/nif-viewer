//! Offscreen viewer behaviour on a real GPU. Skips without an adapter unless
//! `NIF_VIEWER_REQUIRE_GPU` is set.
#![cfg(not(target_arch = "wasm32"))]

use nif_scene::materials::Blend;
use nif_scene::nif_model::BuiltMesh;
use nif_scene::nif_scene::{NifImage, NifMaterial};
use nif_scene::textures::decompress;
use nif_scene::{BethesdaMaterial, NifModel};
use nif_viewer_bevy::bevy::asset::RenderAssetUsages;
use nif_viewer_bevy::bevy::camera::primitives::Aabb;
use nif_viewer_bevy::bevy::mesh::{Indices, PrimitiveTopology};
use nif_viewer_bevy::bevy::prelude::*;
use nif_viewer_bevy::bevy::render::render_resource::{
    BlendFactor, Extent3d, TextureDimension, TextureFormat,
};
use nif_viewer_bevy::headless::HeadlessViewer;
use nif_viewer_bevy::{LightSettings, LoadTicket, ViewerEvent};

fn viewer() -> Option<HeadlessViewer> {
    let light = LightSettings {
        direction: Vec3::NEG_Z,
        auto_orbit: false,
        ..Default::default()
    };
    match HeadlessViewer::new(32, 32, light) {
        Ok(viewer) => Some(viewer),
        Err(e) => {
            assert!(std::env::var_os("NIF_VIEWER_REQUIRE_GPU").is_none(), "{e}");
            eprintln!("{e}; skipping");
            None
        }
    }
}

/// Quad facing the camera with a solid sRGB texture.
fn quad(colour: [u8; 4], width: u32) -> NifModel {
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [-1.0, -1.0, 0.0],
            [1.0, -1.0, 0.0],
            [-1.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4])
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[0.0, 1.0], [1.0, 1.0], [0.0, 0.0], [1.0, 0.0]],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0, 0.0, 0.0, 1.0]; 4])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0; 4]; 4])
    .with_inserted_indices(Indices::U32(vec![0, 1, 2, 2, 1, 3]));
    NifModel {
        meshes: vec![BuiltMesh {
            name: "quad".into(),
            mesh,
            material: 0,
        }],
        images: vec![NifImage {
            path: "textures/solid.dds".into(),
            image: Image::new(
                Extent3d {
                    width,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                colour.repeat(width as usize),
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            ),
        }],
        materials: vec![NifMaterial {
            diffuse: Some(0),
            ..Default::default()
        }],
        bounds: Aabb::from_min_max(Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 0.0)),
        diagnostics: Vec::new(),
    }
}

fn wait_drawn(viewer: &mut HeadlessViewer, expected: LoadTicket) {
    let ticket = viewer
        .wait_for(|event| match event {
            ViewerEvent::FirstFrameSubmitted { ticket } => Some(ticket),
            _ => None,
        })
        .unwrap();
    assert_eq!(ticket, expected);
}

/// The frame captured right after the "first frame" event must already show
/// the model, and replacing a model must free the previous one.
#[test]
fn replacing_a_model_shows_the_new_one_and_frees_the_old() {
    let Some(mut viewer) = viewer() else {
        return;
    };
    let count = |viewer: &HeadlessViewer| {
        (
            viewer.world().resource::<Assets<BethesdaMaterial>>().len(),
            viewer.world().resource::<Assets<Image>>().len(),
        )
    };
    let red = viewer
        .handle()
        .replace_scene(quad([255, 0, 0, 255], 1), true);
    wait_drawn(&mut viewer, red);
    let image = viewer.capture().unwrap();
    let [r, g, b, _] = image.pixel(16, 16);
    assert!(r > g + 100 && r > b + 100, "{:?}", image.pixel(16, 16));
    assert_eq!(image.pixel(0, 0), [0, 0, 0, 255]);
    let with_one_model = count(&viewer);

    let blue = viewer
        .handle()
        .replace_scene(quad([0, 0, 255, 255], 1), true);
    wait_drawn(&mut viewer, blue);
    let image = viewer.capture().unwrap();
    let [r, g, b, _] = image.pixel(16, 16);
    assert!(b > r + 100 && b > g + 100, "{:?}", image.pixel(16, 16));
    assert_eq!(count(&viewer), with_one_model);
}

#[test]
fn a_model_the_gpu_cannot_hold_fails_and_keeps_the_previous_one() {
    let Some(mut viewer) = viewer() else {
        return;
    };
    let good = viewer
        .handle()
        .replace_scene(quad([255, 0, 0, 255], 1), true);
    wait_drawn(&mut viewer, good);

    let bad = viewer
        .handle()
        .replace_scene(quad([0, 0, 255, 255], 1 << 20), true);
    let (ticket, error) = viewer
        .wait_for(|event| match event {
            ViewerEvent::SceneFailed { ticket, error } => Some((ticket, error)),
            _ => None,
        })
        .unwrap();
    assert_eq!(ticket, bad);
    assert!(error.contains("textures/solid.dds"), "{error}");
    let image = viewer.capture().unwrap();
    let [r, _, b, _] = image.pixel(16, 16);
    assert!(r > b + 100, "{:?}", image.pixel(16, 16));
}

/// Unlit quads at the given depths, drawn over each other. Returns the centre.
fn layers(viewer: &mut HeadlessViewer, layers: &[([u8; 4], f32, BethesdaMaterial)]) -> [u8; 4] {
    let mut model = quad([0; 4], 1);
    model.meshes.clear();
    model.images.clear();
    model.materials.clear();
    for (index, (colour, z, base)) in layers.iter().enumerate() {
        let mut layer = quad(*colour, 1);
        let mut mesh = layer.meshes.remove(0);
        mesh.mesh.translate_by(Vec3::Z * *z);
        mesh.material = index;
        model.meshes.push(mesh);
        model.images.append(&mut layer.images);
        model.materials.push(NifMaterial {
            diffuse: Some(index),
            base: BethesdaMaterial {
                unlit: 1.0,
                ..base.clone()
            },
            ..Default::default()
        });
    }
    let ticket = viewer.handle().replace_scene(model, true);
    wait_drawn(viewer, ticket);
    viewer.capture().unwrap().pixel(16, 16)
}

fn blended(src: BlendFactor, dst: BlendFactor, depth_write: bool) -> BethesdaMaterial {
    BethesdaMaterial {
        blend: Some(Blend {
            src,
            dst,
            depth_write,
        }),
        ..Default::default()
    }
}

#[track_caller]
fn assert_near(actual: [u8; 4], expected: [u8; 4]) {
    let near = actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 3);
    assert!(near, "{actual:?}, expected {expected:?}");
}

#[test]
fn materials_blend_with_what_is_behind() {
    use BlendFactor::{One, OneMinusSrcAlpha, Src, SrcAlpha, Zero};
    let Some(mut viewer) = viewer() else {
        return;
    };
    let v = &mut viewer;
    let opaque = BethesdaMaterial::default();
    let red = ([255, 0, 0, 255], 0.0, opaque.clone());
    let over = |colour, material| [(colour, 0.1, material), red.clone()];

    let add = blended(SrcAlpha, One, false);
    assert_near(
        layers(v, &over([0, 255, 0, 255], add.clone())),
        [255, 255, 0, 255],
    );
    assert_near(layers(v, &over([0, 255, 0, 0], add)), [255, 0, 0, 255]);
    let multiply = blended(Zero, Src, false);
    assert_near(
        layers(v, &over([128, 255, 255, 255], multiply)),
        [128, 0, 0, 255],
    );

    // Half-transparent green in front of blue, listed nearest first: only
    // back-to-front drawing gives this mix. 188 is half brightness in sRGB.
    let glass = blended(SrcAlpha, OneMinusSrcAlpha, true);
    let sorted = [
        ([0, 255, 0, 128], 0.2, glass.clone()),
        ([0, 0, 255, 255], 0.1, glass),
        red.clone(),
    ];
    assert_near(layers(v, &sorted), [0, 188, 188, 255]);
    v.handle().set_single_pass(false);
    assert_near(layers(v, &sorted), [0, 188, 188, 255]);
}

#[test]
fn alpha_tested_and_decal_materials_draw_in_the_right_places() {
    let Some(mut viewer) = viewer() else {
        return;
    };
    let v = &mut viewer;
    let red = ([255, 0, 0, 255], 0.0, BethesdaMaterial::default());
    let cutout = BethesdaMaterial {
        alpha_threshold: 0.5,
        ..Default::default()
    };
    for (alpha, expected) in [(100, [255, 0, 0, 255]), (200, [0, 255, 0, 255])] {
        let front = ([0, 255, 0, alpha], 0.1, cutout.clone());
        assert_near(layers(v, &[front, red.clone()]), expected);
    }
    let decal = BethesdaMaterial {
        decal: true,
        ..blended(BlendFactor::One, BlendFactor::Zero, false)
    };
    let decal = ([0, 255, 0, 255], 0.0, decal);
    assert_near(layers(v, &[decal, red]), [0, 255, 0, 255]);
}

#[test]
fn opacity_can_depend_on_the_viewing_angle() {
    let Some(mut viewer) = viewer() else {
        return;
    };
    // Seen face on, so only the start opacity counts.
    let facing = |start: f32, stop: f32| BethesdaMaterial {
        falloff: Vec4::new(0.9, 0.1, start, stop),
        ..blended(BlendFactor::SrcAlpha, BlendFactor::One, false)
    };
    let white = [255; 4];
    let shown = layers(&mut viewer, &[(white, 0.0, facing(1.0, 0.0))]);
    assert_near(shown, [255; 4]);
    let hidden = layers(&mut viewer, &[(white, 0.0, facing(0.0, 1.0))]);
    assert_near(hidden, [0, 0, 0, 255]);
}

/// Coplanar surfaces show the last one in the file, whatever was displayed
/// before. Bevy orders them by asset ids that it reuses.
#[test]
fn surfaces_in_the_same_place_draw_in_file_order() {
    let Some(mut viewer) = viewer() else {
        return;
    };
    let v = &mut viewer;
    let cutout = BethesdaMaterial {
        alpha_threshold: 0.5,
        ..Default::default()
    };
    let glass = blended(BlendFactor::One, BlendFactor::Zero, true);
    let colours = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
    ];
    for material in [BethesdaMaterial::default(), cutout, glass] {
        for count in [2, 4, 3, 4, 2, 3] {
            let same_place: Vec<_> = colours[..count]
                .iter()
                .map(|&colour| (colour, 0.0, material.clone()))
                .collect();
            assert_near(layers(v, &same_place), colours[count - 1]);
        }
    }
}

/// A red quad with a green one behind it, away from the origin.
fn two_sided() -> NifModel {
    let mut model = quad([255, 0, 0, 255], 1);
    let mut back = quad([0, 255, 0, 255], 1);
    let mut mesh = back.meshes.remove(0);
    mesh.mesh.translate_by(Vec3::NEG_Z);
    mesh.material = 1;
    model.meshes.push(mesh);
    model.images.append(&mut back.images);
    let mut material = back.materials.remove(0);
    material.diffuse = Some(1);
    model.materials.push(material);
    for material in &mut model.materials {
        material.base.unlit = 1.0;
    }
    for mesh in &mut model.meshes {
        mesh.mesh.translate_by(Vec3::new(5.0, 3.0, 0.5));
    }
    let center = Vec3::new(5.0, 3.0, 0.0);
    let half = Vec3::new(1.0, 1.0, 0.5);
    model.bounds = Aabb::from_min_max(center - half, center + half);
    model
}

#[test]
fn a_model_turns_without_being_loaded_again() {
    let Some(mut viewer) = viewer() else {
        return;
    };
    let (red, green) = ([255, 0, 0, 255], [0, 255, 0, 255]);
    let ticket = viewer.handle().replace_scene(two_sided(), true);
    wait_drawn(&mut viewer, ticket);
    assert_near(viewer.capture().unwrap().pixel(16, 16), red);
    for (degrees, expected) in [(180.0f32, green), (0.0, red), (180.0, green)] {
        let rotation = Quat::from_rotation_y(degrees.to_radians());
        viewer.handle().set_model_rotation(rotation);
        assert_near(viewer.capture().unwrap().pixel(16, 16), expected);
    }

    // The turn belongs to the model it was set for.
    viewer
        .handle()
        .set_model_rotation(Quat::from_rotation_y(std::f32::consts::PI));
    let ticket = viewer.handle().replace_scene(two_sided(), true);
    wait_drawn(&mut viewer, ticket);
    assert_near(viewer.capture().unwrap().pixel(16, 16), red);
    let ticket = viewer.handle().replace_scene(two_sided(), true);
    viewer
        .handle()
        .set_model_rotation(Quat::from_rotation_y(std::f32::consts::PI));
    wait_drawn(&mut viewer, ticket);
    assert_near(viewer.capture().unwrap().pixel(16, 16), green);
}

/// 4x4 texture of one block.
fn block(format: TextureFormat, data: &[u8]) -> NifImage {
    let size = Extent3d {
        width: 4,
        height: 4,
        depth_or_array_layers: 1,
    };
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data.to_vec());
    NifImage {
        path: "textures/block.dds".into(),
        image,
    }
}

/// Compressed textures must look the same as decoded ones, including normal
/// maps without a blue channel.
#[test]
fn compressed_textures_look_like_decoded_ones() {
    let Some(mut viewer) = viewer() else {
        return;
    };
    let orange = [0x00, 0xfc, 0x00, 0xfc, 0, 0, 0, 0];
    // Each half is a channel: two endpoints, then indices that all pick the first.
    let normal = |x: u8, y: u8| [x, x, 0, 0, 0, 0, 0, 0, y, y, 0, 0, 0, 0, 0, 0];
    let mut render = |x: u8, y: u8, decode: bool| {
        let mut model = quad([255; 4], 1);
        model.images = vec![
            block(TextureFormat::Bc1RgbaUnormSrgb, &orange),
            block(TextureFormat::Bc5RgUnorm, &normal(x, y)),
        ];
        model.materials[0].normal = Some(1);
        if decode {
            for image in &mut model.images {
                decompress(&mut image.image).unwrap();
            }
        }
        let ticket = viewer.handle().replace_scene(model, true);
        wait_drawn(&mut viewer, ticket);
        viewer.capture().unwrap().pixel(16, 16)
    };
    let flat = render(128, 128, false);
    let [r, g, b, _] = flat;
    assert!(r > g && g > b + 30, "{flat:?}");
    let tilted = render(220, 128, false);
    assert!(
        tilted[1] + 10 < flat[1],
        "{tilted:?} is as bright as {flat:?}"
    );
    assert_near(render(128, 128, true), flat);
    assert_near(render(220, 128, true), tilted);
}
