//! NIF → Bevy adapter: resolves NIF material/texture semantics and produces
//! Bevy meshes, images and [`BethesdaMaterial`]s plus load diagnostics.

use std::collections::HashMap;

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use bevy::render::render_resource::{BlendFactor, TextureFormat};

use crate::materials::{block_texture, texture, BethesdaMaterial, Blend};
use crate::textures::{dds_blocks, decode_dds_rgba8, pack_orm, ImageError, Rgba8Image};

use crate::nif::{MatTextureSet, MaterialInfo};
use crate::nif_model::{build_model, lookup_file, material_texture_hints, BuiltMesh, BuiltModel};

pub struct NifImage {
    /// NIF resource path, or "ORM" for packed occlusion/roughness/metalness.
    pub path: String,
    /// Block-compressed if the file is in a format GPUs can sample. Use
    /// [`decompress`](crate::textures::decompress) for those that cannot.
    pub image: Image,
}

/// A material whose textures are indices into [`NifModel::images`]. `None`
/// uses the default texture of [`BethesdaMaterial`].
#[derive(Debug, Clone, Default)]
pub struct NifMaterial {
    pub name: String,
    pub diffuse: Option<usize>,
    pub normal: Option<usize>,
    pub orm: Option<usize>,
    /// Everything but the textures, which [`NifModel::spawn`] fills in.
    pub base: BethesdaMaterial,
}

/// A converted NIF: Bevy assets not yet added to a world. See
/// [`NifModel::spawn`].
pub struct NifModel {
    pub meshes: Vec<BuiltMesh>,
    pub images: Vec<NifImage>,
    pub materials: Vec<NifMaterial>,
    /// World-space bounds of all vertices.
    pub bounds: Aabb,
    /// Missing or undecodable textures/materials, with NIF resource paths,
    /// and unsupported features.
    pub diagnostics: Vec<String>,
}

/// Entities and assets created by [`NifModel::spawn`]. Despawning `root`
/// removes the model and frees its assets.
pub struct SpawnedNif {
    pub root: Entity,
    /// One per mesh, in the order of [`NifModel::meshes`].
    pub entities: Vec<Entity>,
    pub meshes: Vec<AssetId<Mesh>>,
    pub materials: Vec<AssetId<BethesdaMaterial>>,
}

impl NifModel {
    /// Radius of the sphere enclosing [`NifModel::bounds`], at least `1e-3`.
    pub fn bounding_radius(&self) -> f32 {
        self.bounds.half_extents.length().max(1e-3)
    }

    /// Add the assets and spawn one child entity per mesh under a new root.
    pub fn spawn(
        self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        images: &mut Assets<Image>,
        materials: &mut Assets<BethesdaMaterial>,
    ) -> SpawnedNif {
        let images: Vec<Handle<Image>> = self
            .images
            .into_iter()
            .map(|image| images.add(image.image))
            .collect();
        let materials: Vec<Handle<BethesdaMaterial>> = self
            .materials
            .iter()
            .map(|material| {
                let base = material.base.clone();
                let image = |index: Option<usize>, fallback: Handle<Image>| {
                    index.map_or(fallback, |i| images[i].clone())
                };
                materials.add(BethesdaMaterial {
                    diffuse: image(material.diffuse, base.diffuse),
                    normal: image(material.normal, base.normal),
                    orm: image(material.orm, base.orm),
                    ..base
                })
            })
            .collect();
        let root = commands
            .spawn((
                Name::new("NIF model"),
                Transform::default(),
                Visibility::default(),
            ))
            .id();
        let mut mesh_ids = Vec::with_capacity(self.meshes.len());
        let mut entities = Vec::with_capacity(self.meshes.len());
        for built in self.meshes {
            let mesh = meshes.add(built.mesh);
            mesh_ids.push(mesh.id());
            let entity = commands.spawn((
                Name::new(built.name),
                Mesh3d(mesh),
                MeshMaterial3d(materials[built.material].clone()),
                ChildOf(root),
            ));
            entities.push(entity.id());
        }
        SpawnedNif {
            root,
            entities,
            meshes: mesh_ids,
            materials: materials.iter().map(|m| m.id()).collect(),
        }
    }
}

/// Parse, resolve external geometry and convert to Bevy assets. Meshes carry
/// baked world transforms. Missing dependencies fall back to material
/// defaults and are reported in `diagnostics`.
pub fn nif_to_scene(
    nif_bytes: &[u8],
    files: &HashMap<String, Vec<u8>>,
) -> anyhow::Result<NifModel> {
    let built = parse_and_build(nif_bytes, files)?;
    Ok(scene_from_built(built, files))
}

/// First half of [`nif_to_scene`]: parse, resolve external geometry from
/// `files` and convert meshes. Fails when nothing renderable remains or the
/// geometry is invalid.
pub fn parse_and_build(
    nif_bytes: &[u8],
    files: &HashMap<String, Vec<u8>>,
) -> anyhow::Result<BuiltModel> {
    let mut scene = crate::nif::parse_nif(nif_bytes).map_err(|e| anyhow::anyhow!("{}", e))?;
    crate::nif::resolve_external(&mut scene, &mut |path| lookup_file(files, path).cloned())
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    build_model(&scene)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Role {
    Albedo,
    Normal,
}

/// The image as it is in the file if a GPU can sample it, otherwise RGBA8.
fn convert_texture(bytes: &[u8], role: Role, wrap: [bool; 2]) -> Result<Image, ImageError> {
    if let Some(blocks) = dds_blocks(bytes, role == Role::Albedo) {
        return Ok(block_texture(blocks, wrap));
    }
    let format = match role {
        Role::Normal => TextureFormat::Rgba8Unorm,
        Role::Albedo => TextureFormat::Rgba8UnormSrgb,
    };
    let image = decode_dds_rgba8(bytes, role == Role::Normal)?;
    Ok(texture(image, format, wrap))
}

struct Builder<'a> {
    files: &'a HashMap<String, Vec<u8>>,
    images: Vec<NifImage>,
    cache: HashMap<(String, Role, [bool; 2]), Option<usize>>,
    diagnostics: Vec<String>,
}

impl Builder<'_> {
    fn texture(
        &mut self,
        path: &Option<String>,
        role: Role,
        wrap: [bool; 2],
    ) -> Option<usize> {
        let path = path.as_ref()?;
        let key = (crate::nif_model::normalize_path(path), role, wrap);
        if let Some(cached) = self.cache.get(&key) {
            return *cached;
        }
        let image = match lookup_file(self.files, path) {
            None => {
                self.diagnostics
                    .push(format!("texture not found: {}", path));
                None
            }
            Some(bytes) => match convert_texture(bytes, role, wrap) {
                Ok(image) => Some(self.push_image(path.clone(), image)),
                Err(e) => {
                    self.diagnostics
                        .push(format!("failed to decode {}: {}", path, e));
                    None
                }
            },
        };
        self.cache.insert(key, image);
        image
    }

    fn push_image(&mut self, path: String, image: Image) -> usize {
        self.images.push(NifImage { path, image });
        self.images.len() - 1
    }

    fn gray(&mut self, path: &Option<String>) -> Option<Rgba8Image> {
        let path = path.as_ref()?;
        let bytes = lookup_file(self.files, path)?;
        match decode_dds_rgba8(bytes, false) {
            Ok(img) => Some(img),
            Err(e) => {
                self.diagnostics
                    .push(format!("failed to decode {}: {}", path, e));
                None
            }
        }
    }

    fn texture_set(&mut self, info: &MaterialInfo) -> MatTextureSet {
        // Starfield .mat or SSE/FO4 texture-set slots.
        let mut set = match &info.mat_path {
            Some(mat_path) => match lookup_file(self.files, mat_path) {
                Some(bytes) => crate::nif::extract_mat_texture_set(bytes),
                None => {
                    self.diagnostics
                        .push(format!("material file not found: {}", mat_path));
                    // Fallout 4 models also have a texture set, often the same.
                    MatTextureSet {
                        albedo: info.diffuse.clone(),
                        normal: info.normal.clone(),
                        ..Default::default()
                    }
                }
            },
            None => MatTextureSet {
                albedo: info.diffuse.clone(),
                normal: info.normal.clone(),
                ..Default::default()
            },
        };
        // Heuristic fallback: mirrored texture paths derived from the .mat path.
        if let Some(mat_path) = &info.mat_path {
            let hints = material_texture_hints(mat_path);
            for (slot, hint) in [
                (&mut set.albedo, &hints.color),
                (&mut set.normal, &hints.normal),
                (&mut set.rough, &hints.rough),
                (&mut set.metal, &hints.metal),
                (&mut set.ao, &hints.ao),
            ] {
                if slot.is_none() && lookup_file(self.files, hint).is_some() {
                    log::info!("heuristic texture match for {}: {}", mat_path, hint);
                    *slot = Some(hint.clone());
                }
            }
        }
        set
    }

    fn material(&mut self, info: &MaterialInfo) -> NifMaterial {
        let set = self.texture_set(info);
        let diffuse = self.texture(&set.albedo, Role::Albedo, info.wrap);
        let normal = self.texture(&set.normal, Role::Normal, info.wrap);
        let (ao, rough, metal) = (
            self.gray(&set.ao),
            self.gray(&set.rough),
            self.gray(&set.metal),
        );
        let orm = if ao.is_some() || rough.is_some() || metal.is_some() {
            let orm = pack_orm(ao.as_ref(), rough.as_ref(), metal.as_ref());
            Some(self.push_image(
                "ORM".to_string(),
                texture(orm, TextureFormat::Rgba8Unorm, info.wrap),
            ))
        } else {
            None
        };
        let name = info
            .mat_path
            .clone()
            .or_else(|| info.diffuse.clone())
            .unwrap_or_else(|| "NIF Material".to_string());
        // Effects often start invisible and are faded in by an animation.
        if info.alpha_blend && info.alpha == 0.0 {
            self.diagnostics.push(format!(
                "material '{}' is fully transparent until animated",
                name
            ));
        }
        NifMaterial {
            name,
            diffuse,
            normal,
            orm,
            base: base_material(info),
        }
    }
}

fn base_material(info: &MaterialInfo) -> BethesdaMaterial {
    let mut material = BethesdaMaterial {
        alpha_threshold: if info.alpha_test {
            info.alpha_threshold as f32 / 255.0
        } else {
            -1.0
        },
        vertex_alpha_weight: if info.vertex_alpha { 1.0 } else { 0.0 },
        decal: info.decal,
        ..default()
    };
    if info.alpha_blend {
        material.base_color_factor.alpha = info.alpha;
        material.blend = Some(Blend {
            src: blend_factor(info.src_blend),
            dst: blend_factor(info.dst_blend),
            depth_write: info.depth_write,
        });
    }
    if let Some(unlit) = &info.unlit {
        let [r, g, b] = unlit.tint.map(|c| c.max(0.0).powf(SRGB_GAMMA));
        material.base_color_factor = LinearRgba::new(r, g, b, material.base_color_factor.alpha);
        material.unlit = 1.0;
        material.vertex_color_weight = 1.0;
        if let Some(f) = unlit.falloff {
            material.falloff = Vec4::new(f.start, f.stop, f.start_opacity, f.stop_opacity);
        }
    }
    material
}

/// Matches the vertex colour conversion in the shader.
const SRGB_GAMMA: f32 = 2.2;

/// See [`MaterialInfo::src_blend`].
fn blend_factor(value: u8) -> BlendFactor {
    match value {
        0 => BlendFactor::One,
        1 => BlendFactor::Zero,
        2 => BlendFactor::Src,
        3 => BlendFactor::OneMinusSrc,
        4 => BlendFactor::Dst,
        5 => BlendFactor::OneMinusDst,
        6 => BlendFactor::SrcAlpha,
        7 => BlendFactor::OneMinusSrcAlpha,
        8 => BlendFactor::DstAlpha,
        9 => BlendFactor::OneMinusDstAlpha,
        10 => BlendFactor::SrcAlphaSaturated,
        _ => BlendFactor::One,
    }
}

/// Second half of [`nif_to_scene`]: resolve materials and textures from
/// `files` and assemble the model.
pub fn scene_from_built(built: BuiltModel, files: &HashMap<String, Vec<u8>>) -> NifModel {
    let missing_mats = built
        .materials
        .iter()
        .filter_map(|m| m.mat_path.as_ref())
        .filter(|p| lookup_file(files, p).is_none())
        .collect::<Vec<_>>();
    if !missing_mats.is_empty() {
        let hits = missing_mats
            .iter()
            .filter(|p| {
                let hints = material_texture_hints(p);
                lookup_file(files, &hints.color).is_some()
                    || lookup_file(files, &hints.normal).is_some()
            })
            .count();
        log::info!(
            "{} of {} missing materials resolved via heuristic textures",
            hits,
            missing_mats.len()
        );
    }

    let mut builder = Builder {
        files,
        images: Vec::new(),
        cache: HashMap::new(),
        diagnostics: Vec::new(),
    };
    let materials: Vec<NifMaterial> = built
        .materials
        .iter()
        .map(|m| builder.material(m))
        .collect();
    for d in &builder.diagnostics {
        log::warn!("{}", d);
    }
    NifModel {
        meshes: built.meshes,
        images: builder.images,
        materials,
        bounds: built.bounds,
        diagnostics: builder.diagnostics,
    }
}
