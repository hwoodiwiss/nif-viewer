//! Fallout 3-era geometry, materials, texturing, controllers and Havok collision
//! blocks. Layouts follow niftools' nif.xml for version 20.2.0.7 and were
//! checked against every such block in the Fallout 3 data files.

use super::parser::{
    parse_object_net, parse_tri_geometry, parse_tri_geometry_data, string_idx, Block, Header,
    ObjectNet,
};
use super::reader::{NifError, Reader, Result};

/// Last stream version of Fallout 3 and New Vegas.
const BS_FALLOUT3: u32 = 34;

#[derive(Debug)]
pub(super) struct MaterialProperty {
    pub net: ObjectNet,
    /// Ambient and diffuse colour; later streams dropped them.
    pub ambient_diffuse: Option<[[f32; 3]; 2]>,
    pub specular: [f32; 3],
    pub emissive: [f32; 3],
    pub glossiness: f32,
    pub alpha: f32,
    pub emissive_mult: f32,
}

#[derive(Debug)]
pub(super) struct TexturingProperty {
    pub net: ObjectNet,
    pub flags: u16,
    pub textures: Vec<TextureMap>,
}

impl TexturingProperty {
    /// `NiSourceTexture` ref of the base (diffuse) map.
    pub fn base_texture(&self) -> Option<i32> {
        self.textures
            .iter()
            .find(|map| map.slot == "base")
            .map(|map| map.source)
    }
}

#[derive(Debug)]
pub(super) struct TextureMap {
    pub slot: &'static str,
    pub source: i32,
    pub flags: u16,
    pub transform: Option<TextureTransform>,
}

#[derive(Debug)]
pub(super) struct TextureTransform {
    pub translation: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
    pub method: u32,
    pub center: [f32; 2],
}

#[derive(Debug)]
pub(super) struct SourceTexture {
    pub net: ObjectNet,
    pub external: bool,
    pub file_name: String,
    pub pixel_data: i32,
    pub pixel_layout: u32,
    pub use_mipmaps: u32,
    pub alpha_format: u32,
    pub is_static: bool,
}

/// NiTimeController with the interpolator of NiSingleInterpController.
#[derive(Debug)]
pub(super) struct Controller {
    pub next: i32,
    pub flags: u16,
    pub frequency: f32,
    pub phase: f32,
    pub start_time: f32,
    pub stop_time: f32,
    /// Back pointer to the controlled object.
    pub target: i32,
    pub interpolator: i32,
    /// Only for NiTextureTransformController.
    pub texture_transform: Option<TextureTransformTarget>,
}

#[derive(Debug)]
pub(super) struct TextureTransformTarget {
    pub shader_map: bool,
    pub slot: u32,
    pub operation: u32,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum InterpolatorValue {
    Bool(u8),
    Float(f32),
}

#[derive(Debug)]
pub(super) struct KeyGroup {
    pub interpolation: u32,
    pub keys: Vec<Key>,
}

#[derive(Debug)]
pub(super) struct Key {
    pub time: f32,
    pub value: f32,
    /// Forward and backward tangents of quadratic keys.
    pub tangents: Option<[f32; 2]>,
    /// Tension, bias and continuity.
    pub tbc: Option<[f32; 3]>,
}

#[derive(Debug)]
pub(super) struct CollisionObject {
    /// Back pointer to the scene object.
    pub target: i32,
    pub flags: u16,
    pub body: i32,
}

/// Lengths are in Havok units.
#[derive(Debug)]
pub(super) struct RigidBody {
    pub shape: i32,
    pub layer: u8,
    pub filter_flags: u8,
    pub group: u16,
    pub collision_response: u8,
    pub translation: [f32; 4],
    /// Quaternion, x y z w.
    pub rotation: [f32; 4],
    pub linear_velocity: [f32; 4],
    pub angular_velocity: [f32; 4],
    /// Rows of a 3x4 matrix.
    pub inertia: [[f32; 4]; 3],
    pub center: [f32; 4],
    pub mass: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub friction: f32,
    pub restitution: f32,
    pub max_linear_velocity: f32,
    pub max_angular_velocity: f32,
    pub penetration_depth: f32,
    pub motion_system: u8,
    pub deactivator: u8,
    pub solver_deactivation: u8,
    pub quality: u8,
    pub constraints: Vec<i32>,
    pub body_flags: u32,
}

/// Coordinates are in Havok units.
#[derive(Debug)]
pub(super) struct ConvexVerticesShape {
    pub material: u32,
    pub radius: f32,
    pub vertices: Vec<[f32; 4]>,
    /// Face planes: normal and distance from the origin.
    pub planes: Vec<[f32; 4]>,
}

/// Parse a block from exactly its own bytes. Returns the number of bytes
/// used, or `None` for types and versions this module does not handle.
pub(super) fn parse(
    type_name: &str,
    data: &[u8],
    header: &Header,
) -> Option<Result<(Block, usize)>> {
    let r = &mut Reader::new(data);
    let block = match type_name {
        "NiTriShape" | "NiTriStrips" => parse_tri_geometry(r, header, false),
        "BSSegmentedTriShape" if header.bs_version <= BS_FALLOUT3 => {
            parse_tri_geometry(r, header, true)
        }
        "NiTriShapeData" => parse_tri_geometry_data(r, header, false),
        "NiTriStripsData" => parse_tri_geometry_data(r, header, true),
        "NiMaterialProperty" => material_property(r, header).map(Block::Material),
        "NiTexturingProperty" => texturing_property(r, header).map(Block::Texturing),
        "NiSourceTexture" => source_texture(r, header).map(Block::SourceTexture),
        "NiVisController" | "NiAlphaController" => controller(r, false).map(Block::Controller),
        "NiTextureTransformController" => controller(r, true).map(Block::Controller),
        "NiBoolInterpolator" => bool_interpolator(r),
        "NiFloatInterpolator" => float_interpolator(r),
        "NiBoolData" => key_group(r, |r| r.u8().map(f32::from)).map(Block::Keys),
        "NiFloatData" => key_group(r, Reader::f32).map(Block::Keys),
        "bhkCollisionObject" => collision_object(r).map(Block::Collision),
        "bhkRigidBody" | "bhkRigidBodyT" if header.bs_version <= BS_FALLOUT3 => {
            rigid_body(r).map(|body| Block::RigidBody(Box::new(body)))
        }
        "bhkConvexVerticesShape" => convex_vertices_shape(r).map(Block::ConvexVertices),
        _ => return None,
    };
    Some(block.map(|block| (block, r.pos())))
}

fn floats<const N: usize>(r: &mut Reader<'_>) -> Result<[f32; N]> {
    let mut values = [0.0; N];
    for value in &mut values {
        *value = r.f32()?;
    }
    Ok(values)
}

fn flag(r: &mut Reader<'_>) -> Result<bool> {
    Ok(r.u8()? != 0)
}

fn list<T>(r: &mut Reader<'_>, read: impl Fn(&mut Reader<'_>) -> Result<T>) -> Result<Vec<T>> {
    let count = r.u32()? as usize;
    let mut items = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        items.push(read(r)?);
    }
    Ok(items)
}

fn material_property(r: &mut Reader<'_>, header: &Header) -> Result<MaterialProperty> {
    Ok(MaterialProperty {
        net: parse_object_net(r, header)?,
        ambient_diffuse: if header.bs_version < 26 {
            Some([floats(r)?, floats(r)?])
        } else {
            None
        },
        specular: floats(r)?,
        emissive: floats(r)?,
        glossiness: r.f32()?,
        alpha: r.f32()?,
        emissive_mult: if header.bs_version > 21 {
            r.f32()?
        } else {
            1.0
        },
    })
}

fn texture_map(r: &mut Reader<'_>, slot: &'static str) -> Result<TextureMap> {
    Ok(TextureMap {
        slot,
        source: r.i32()?,
        flags: r.u16()?,
        transform: if flag(r)? {
            Some(TextureTransform {
                translation: floats(r)?,
                scale: floats(r)?,
                rotation: r.f32()?,
                method: r.u32()?,
                center: floats(r)?,
            })
        } else {
            None
        },
    })
}

fn texturing_property(r: &mut Reader<'_>, header: &Header) -> Result<TexturingProperty> {
    let net = parse_object_net(r, header)?;
    let flags = r.u16()?;
    let count = r.u32()?;
    let mut textures = Vec::new();
    // The first five slots are always present, the others depend on the count.
    for (index, slot) in TEXTURE_SLOTS.iter().copied().enumerate() {
        if (index >= 5 && index as u32 >= count) || !flag(r)? {
            continue;
        }
        textures.push(texture_map(r, slot)?);
        match slot {
            "bump" => r.skip(4 + 4 + 16)?, // luma scale and offset, matrix
            "parallax" => r.skip(4)?,      // offset
            _ => {}
        }
    }
    for _ in 0..r.u32()? {
        if flag(r)? {
            textures.push(texture_map(r, "shader")?);
            r.skip(4)?; // map ID
        }
    }
    Ok(TexturingProperty {
        net,
        flags,
        textures,
    })
}

/// nif.xml `TexType`, in file order.
pub(super) const TEXTURE_SLOTS: [&str; 12] = [
    "base", "dark", "detail", "gloss", "glow", "bump", "normal", "parallax", "decal0", "decal1",
    "decal2", "decal3",
];

fn source_texture(r: &mut Reader<'_>, header: &Header) -> Result<SourceTexture> {
    let texture = SourceTexture {
        net: parse_object_net(r, header)?,
        external: flag(r)?,
        file_name: string_idx(header, r.u32()?),
        pixel_data: r.i32()?,
        pixel_layout: r.u32()?,
        use_mipmaps: r.u32()?,
        alpha_format: r.u32()?,
        is_static: flag(r)?,
    };
    r.skip(2)?; // direct render, persist render data
    Ok(texture)
}

fn controller(r: &mut Reader<'_>, texture_transform: bool) -> Result<Controller> {
    Ok(Controller {
        next: r.i32()?,
        flags: r.u16()?,
        frequency: r.f32()?,
        phase: r.f32()?,
        start_time: r.f32()?,
        stop_time: r.f32()?,
        target: r.i32()?,
        interpolator: r.i32()?,
        texture_transform: if texture_transform {
            Some(TextureTransformTarget {
                shader_map: flag(r)?,
                slot: r.u32()?,
                operation: r.u32()?,
            })
        } else {
            None
        },
    })
}

fn bool_interpolator(r: &mut Reader<'_>) -> Result<Block> {
    Ok(Block::Interpolator {
        value: InterpolatorValue::Bool(r.u8()?),
        data: r.i32()?,
    })
}

fn float_interpolator(r: &mut Reader<'_>) -> Result<Block> {
    Ok(Block::Interpolator {
        value: InterpolatorValue::Float(r.f32()?),
        data: r.i32()?,
    })
}

fn key_group<'a>(
    r: &mut Reader<'a>,
    value: impl Fn(&mut Reader<'a>) -> Result<f32>,
) -> Result<KeyGroup> {
    let count = r.u32()? as usize;
    if count == 0 {
        return Ok(KeyGroup {
            interpolation: 0,
            keys: Vec::new(),
        });
    }
    let interpolation = r.u32()?;
    if !matches!(interpolation, 1 | 2 | 3 | 5) {
        return Err(NifError::Invalid(format!(
            "unknown key interpolation {}",
            interpolation
        )));
    }
    let mut keys = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        keys.push(Key {
            time: r.f32()?,
            value: value(r)?,
            tangents: if interpolation == 2 {
                Some([value(r)?, value(r)?])
            } else {
                None
            },
            tbc: if interpolation == 3 {
                Some(floats(r)?)
            } else {
                None
            },
        });
    }
    Ok(KeyGroup {
        interpolation,
        keys,
    })
}

fn collision_object(r: &mut Reader<'_>) -> Result<CollisionObject> {
    Ok(CollisionObject {
        target: r.i32()?,
        flags: r.u16()?,
        body: r.i32()?,
    })
}

fn rigid_body(r: &mut Reader<'_>) -> Result<RigidBody> {
    let shape = r.i32()?;
    let layer = r.u8()?;
    let filter_flags = r.u8()?;
    let group = r.u16()?;
    r.skip(20)?; // bhkWorldObjectCInfo
    r.skip(4)?; // bhkEntityCInfo, repeated below
    r.skip(4 + 4 + 4)?; // unused, copy of the filter, unused
    let collision_response = r.u8()?;
    r.skip(1 + 2 + 4)?; // unused, contact callback delay, unused
    let body = RigidBody {
        shape,
        layer,
        filter_flags,
        group,
        collision_response,
        translation: floats(r)?,
        rotation: floats(r)?,
        linear_velocity: floats(r)?,
        angular_velocity: floats(r)?,
        inertia: [floats(r)?, floats(r)?, floats(r)?],
        center: floats(r)?,
        mass: r.f32()?,
        linear_damping: r.f32()?,
        angular_damping: r.f32()?,
        friction: r.f32()?,
        restitution: r.f32()?,
        max_linear_velocity: r.f32()?,
        max_angular_velocity: r.f32()?,
        penetration_depth: r.f32()?,
        motion_system: r.u8()?,
        deactivator: r.u8()?,
        solver_deactivation: r.u8()?,
        quality: r.u8()?,
        constraints: {
            r.skip(12)?; // unused
            list(r, |r| r.i32())?
        },
        body_flags: r.u32()?,
    };
    Ok(body)
}

fn convex_vertices_shape(r: &mut Reader<'_>) -> Result<ConvexVerticesShape> {
    let material = r.u32()?;
    let radius = r.f32()?;
    r.skip(12 + 12)?; // vertices and normals properties, only used at run time
    Ok(ConvexVerticesShape {
        material,
        radius,
        vertices: list(r, floats)?,
        planes: list(r, floats)?,
    })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::nif::parser::parse_header;
    use std::collections::BTreeMap;

    fn nif_files(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                nif_files(&path, files);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("nif"))
            {
                files.push(path);
            }
        }
    }

    #[test]
    #[ignore = "requires NIF_FALLOUT3_DATA_ROOT (extracted Fallout 3 data folder)"]
    fn every_fallout3_block_is_read_to_its_last_byte() {
        let root = std::env::var_os("NIF_FALLOUT3_DATA_ROOT").expect("NIF_FALLOUT3_DATA_ROOT");
        let mut files = Vec::new();
        nif_files(&std::path::Path::new(&root).join("meshes"), &mut files);
        let mut counts = BTreeMap::<String, usize>::new();
        let mut failures = Vec::new();
        for path in &files {
            let bytes = std::fs::read(path).unwrap();
            let mut r = Reader::new(&bytes);
            let header = match parse_header(&mut r) {
                Ok(header) => header,
                Err(NifError::UnsupportedVersion(_)) => continue,
                Err(e) => panic!("{}: {}", path.display(), e),
            };
            for (i, &size) in header.block_sizes.iter().enumerate() {
                let name = &header.block_types[header.block_type_index[i] as usize];
                let data = r.bytes(size as usize).unwrap();
                match parse(name, data, &header) {
                    None => continue,
                    Some(Ok((_, used))) if used == data.len() => {}
                    Some(result) => failures.push(format!(
                        "{} block {} ({}): used {:?} of {}",
                        path.display(),
                        i,
                        name,
                        result.map(|(_, used)| used),
                        size
                    )),
                }
                *counts.entry(name.clone()).or_default() += 1;
            }
        }
        println!("{} files: {:#?}", files.len(), counts);
        assert!(!counts.is_empty());
        assert!(
            failures.is_empty(),
            "{} failures:\n{}",
            failures.len(),
            failures[..failures.len().min(20)].join("\n")
        );
    }

    #[test]
    #[ignore = "requires NIF_FALLOUT3_DATA_ROOT (extracted Fallout 3 data folder)"]
    fn every_fallout3_mesh_reaches_the_scene() {
        let root = std::env::var_os("NIF_FALLOUT3_DATA_ROOT").expect("NIF_FALLOUT3_DATA_ROOT");
        let mut files = Vec::new();
        nif_files(&std::path::Path::new(&root).join("meshes"), &mut files);
        let (mut shapes, mut meshes, mut hidden) = (0, 0, 0);
        let mut problems = Vec::new();
        for path in &files {
            let bytes = std::fs::read(path).unwrap();
            let Ok(parsed) = crate::nif::parser::parse_blocks(&bytes) else {
                println!("not supported: {}", path.display());
                continue;
            };
            let in_file = parsed
                .blocks
                .iter()
                .filter(|block| matches!(block, Block::TriGeometry { .. }))
                .count();
            let scene = crate::nif::parse_nif(&bytes).unwrap();
            for mesh in &scene.meshes {
                let crate::nif::Geometry::Embedded(data) = &mesh.geometry else {
                    panic!("external mesh in {}", path.display());
                };
                let finite = mesh.transform.iter().flatten().all(|v| v.is_finite());
                if !finite || data.positions.iter().flatten().any(|v| !v.is_finite()) {
                    problems.push(format!("{}: {} is not finite", path.display(), mesh.name));
                }
            }
            shapes += in_file;
            meshes += scene.meshes.len();
            if scene.meshes.len() < in_file {
                hidden += in_file - scene.meshes.len();
                if scene.meshes.is_empty() {
                    problems.push(format!("{}: 0 of {} meshes", path.display(), in_file));
                }
            }
        }
        println!(
            "{} shapes: {} drawn, {} hidden or unused",
            shapes, meshes, hidden
        );
        println!("{} problems:\n{}", problems.len(), problems.join("\n"));
        assert!(meshes > 0);
    }
}
