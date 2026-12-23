//! Offscreen viewer behaviour on a real GPU. Skips without an adapter unless
//! `NIF_VIEWER_REQUIRE_GPU` is set.
#![cfg(not(target_arch = "wasm32"))]

use nif_scene::nif_model::BuiltMesh;
use nif_scene::nif_scene::{NifImage, NifMaterial};
use nif_scene::{BethesdaMaterial, NifModel};
use nif_viewer_bevy::bevy::asset::RenderAssetUsages;
use nif_viewer_bevy::bevy::camera::primitives::Aabb;
use nif_viewer_bevy::bevy::mesh::{Indices, PrimitiveTopology};
use nif_viewer_bevy::bevy::prelude::*;
use nif_viewer_bevy::bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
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
