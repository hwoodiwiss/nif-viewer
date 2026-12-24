//! Bethesda NIF (20.2.0.7) and Starfield `.mesh` parsers.
//!
//! Pure Rust, no platform-specific code — compiles for wasm32.
//! See `docs/nif-format-spec.md` for the format reference.

pub(crate) mod bgsm;
mod blocks;
pub mod mat;
pub mod mesh;
mod parser;
pub mod reader;
mod skin;
mod structure;

pub use mat::{extract_mat_texture_set, extract_mat_textures, MatTextureSet};
pub use mesh::MeshData;
pub use reader::NifError;
pub use structure::nif_structure;

/// A parsed NIF scene: flattened mesh instances with world transforms.
pub struct NifScene {
    pub meshes: Vec<NifMeshInstance>,
}

pub struct NifMeshInstance {
    pub name: String,
    /// Column-major world transform.
    pub transform: [[f32; 4]; 4],
    pub geometry: Geometry,
    pub material: MaterialInfo,
}

pub enum Geometry {
    Embedded(MeshData),
    External {
        /// Normalized: `geometries/<path>.mesh`, lowercase, forward slashes.
        path: String,
        indices_count: u32,
        num_verts: u32,
    },
}

#[derive(Debug, Clone)]
pub struct MaterialInfo {
    /// Starfield `.mat` or Fallout 4 `.bgsm`/`.bgem` path (from shader property
    /// Name), normalized lowercase, forward slashes.
    pub mat_path: Option<String>,
    /// Texture set slot 0, the texture of an unlit shader, or the base map of
    /// a Fallout 3-era `NiTexturingProperty` when there is neither.
    pub diffuse: Option<String>,
    /// Slot 1.
    pub normal: Option<String>,
    /// Repeat the textures outside 0 to 1 across (U) and down (V), instead of
    /// stretching their edges.
    pub wrap: [bool; 2],
    pub alpha_blend: bool,
    /// `AlphaFunction` values of the `NiAlphaProperty`: 0 one, 1 zero,
    /// 2 source colour, 3 inverse source colour, 4 destination colour,
    /// 5 inverse destination colour, 6 source alpha, 7 inverse source alpha,
    /// 8 destination alpha, 9 inverse destination alpha, 10 saturated alpha.
    pub src_blend: u8,
    pub dst_blend: u8,
    /// Draw only where alpha is above `alpha_threshold`.
    pub alpha_test: bool,
    pub alpha_threshold: u8,
    /// Opacity from a Fallout 3-era `NiMaterialProperty`, for blended meshes.
    pub alpha: f32,
    /// Vertex colour alpha is opacity.
    pub vertex_alpha: bool,
    /// Whether a blended mesh hides what is drawn behind it later.
    pub depth_write: bool,
    /// Lies on another surface and must win against it.
    pub decal: bool,
    /// Set for unlit meshes such as glows, beams and painted shadows.
    pub unlit: Option<Unlit>,
}

impl Default for MaterialInfo {
    fn default() -> Self {
        Self {
            mat_path: None,
            diffuse: None,
            normal: None,
            wrap: [true; 2],
            alpha_blend: false,
            src_blend: 6,
            dst_blend: 7,
            alpha_test: false,
            alpha_threshold: 0,
            alpha: 1.0,
            vertex_alpha: false,
            depth_write: false,
            decal: false,
            unlit: None,
        }
    }
}

/// Appearance of a mesh that ignores lights.
#[derive(Debug, Clone, PartialEq)]
pub struct Unlit {
    /// Multiplies the texture and vertex colour, all in sRGB space.
    pub tint: [f32; 3],
    /// Opacity by viewing angle.
    pub falloff: Option<Falloff>,
}

/// Opacity goes from `start_opacity` to `stop_opacity` as the cosine of the
/// angle between the view and the normal goes from `start` to `stop`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Falloff {
    pub start: f32,
    pub stop: f32,
    pub start_opacity: f32,
    pub stop_opacity: f32,
}

/// Parse a NIF file into a flattened scene.
pub fn parse_nif(bytes: &[u8]) -> Result<NifScene, NifError> {
    parser::parse_nif(bytes)
}

/// Parse a standalone Starfield `.mesh` file.
pub fn parse_mesh(bytes: &[u8]) -> Result<MeshData, NifError> {
    mesh::parse_mesh(bytes)
}

/// Replace `Geometry::External` with `Geometry::Embedded` for every mesh
/// where `lookup` returns file bytes for the normalized path. Unresolved or
/// unparseable externals are left in place (a warning is logged); this
/// function only errors on internal invariant failures (currently never).
pub fn resolve_external(
    scene: &mut NifScene,
    lookup: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> Result<(), NifError> {
    for instance in &mut scene.meshes {
        let path = match &instance.geometry {
            Geometry::External { path, .. } => path.clone(),
            Geometry::Embedded(_) => continue,
        };
        let bytes = match lookup(&path) {
            Some(b) => b,
            None => {
                log::debug!("external mesh not found: {}", path);
                continue;
            }
        };
        match mesh::parse_mesh(&bytes) {
            Ok(data) => instance.geometry = Geometry::Embedded(data),
            Err(e) => log::warn!("failed to parse external mesh {}: {}", path, e),
        }
    }
    Ok(())
}
