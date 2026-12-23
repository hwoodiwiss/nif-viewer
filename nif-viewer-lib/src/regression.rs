//! Stable test seam for the renderer regression suite (`tests/regression.rs`).
//!
//! Not a supported API: it exists so the same assertions can run against the
//! renderer before and after internal restructuring.

use std::collections::HashMap;

use nif_viewer_bevy::bevy::mesh::{Mesh, VertexAttributeValues};
use nif_viewer_bevy::headless::HeadlessViewer;
use nif_viewer_bevy::{LightSettings, ViewerEvent};

/// CPU conversion output for one mesh, in renderer (Y-up) space.
#[derive(Debug, Clone)]
pub struct ConvertedMesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub material: usize,
}

#[derive(Debug, Clone)]
pub struct ConvertedModel {
    pub meshes: Vec<ConvertedMesh>,
    /// `(mat_path, diffuse, normal)` per deduplicated material.
    pub materials: Vec<(Option<String>, Option<String>, Option<String>)>,
    pub bounds_center: [f32; 3],
    pub bounds_radius: f32,
}

fn float3(values: Option<&VertexAttributeValues>) -> Vec<[f32; 3]> {
    values
        .and_then(VertexAttributeValues::as_float3)
        .map(<[_]>::to_vec)
        .unwrap_or_default()
}

/// Parse, resolve external geometry and convert a NIF without the GPU.
pub fn convert_nif(nif: &[u8], files: &HashMap<String, Vec<u8>>) -> anyhow::Result<ConvertedModel> {
    let built = nif_scene::nif_scene::parse_and_build(nif, files)?;
    let materials = built
        .materials
        .iter()
        .map(|m| (m.mat_path.clone(), m.diffuse.clone(), m.normal.clone()))
        .collect();
    let converted = nif_scene::nif_scene::scene_from_built(built, files);
    Ok(ConvertedModel {
        meshes: converted
            .meshes
            .iter()
            .map(|m| ConvertedMesh {
                name: m.name.clone(),
                positions: float3(m.mesh.attribute(Mesh::ATTRIBUTE_POSITION)),
                normals: float3(m.mesh.attribute(Mesh::ATTRIBUTE_NORMAL)),
                uvs: match m.mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
                    Some(VertexAttributeValues::Float32x2(uvs)) => uvs.clone(),
                    _ => Vec::new(),
                },
                indices: m
                    .mesh
                    .indices()
                    .map(|indices| indices.iter().map(|i| i as u32).collect())
                    .unwrap_or_default(),
                material: m.material,
            })
            .collect(),
        materials,
        bounds_center: converted.bounds.center.into(),
        bounds_radius: converted.bounding_radius(),
    })
}

/// Fixed light used by regression renders (no auto-orbit).
#[derive(Debug, Clone, Copy)]
pub struct RegressionLight {
    pub direction: [f32; 3],
    pub colour: [f32; 3],
    pub intensity: f32,
    pub ambient: f32,
}

impl Default for RegressionLight {
    fn default() -> Self {
        let d = LightSettings::default();
        Self {
            direction: d.direction.into(),
            colour: d.colour,
            intensity: d.intensity,
            ambient: d.ambient,
        }
    }
}

pub type RenderedImage = nif_viewer_bevy::headless::CapturedImage;

/// Render the NIF as the viewer frames it (sRGB output). Returns `None` when
/// no wgpu adapter is available.
pub fn render_nif_offscreen(
    nif: &[u8],
    files: &HashMap<String, Vec<u8>>,
    width: u32,
    height: u32,
    light: RegressionLight,
) -> anyhow::Result<Option<RenderedImage>> {
    let light = LightSettings {
        direction: light.direction.into(),
        colour: light.colour,
        intensity: light.intensity,
        ambient: light.ambient,
        auto_orbit: false,
    };
    if futures::executor::block_on(nif_viewer_bevy::check_adapter()).is_err() {
        return Ok(None);
    }
    let mut viewer = HeadlessViewer::new(width, height, light).map_err(anyhow::Error::msg)?;
    viewer
        .handle()
        .replace_scene(nif_scene::nif_to_scene(nif, files)?, true);
    viewer
        .wait_for(|event| match event {
            ViewerEvent::FirstFrameSubmitted { .. } => Some(Ok(())),
            ViewerEvent::SceneFailed { error, .. } => Some(Err(error)),
            _ => None,
        })
        .and_then(|result| result)
        .map_err(anyhow::Error::msg)?;
    viewer.capture().map(Some).map_err(anyhow::Error::msg)
}
