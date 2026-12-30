//! NIF 20.2.0.7 block/scene parser (spec §1–§3, §5–§6).

use std::convert::TryFrom;

use bitflags::bitflags;
use log::{debug, info, warn};

use super::bgsm;
use super::blocks;
use super::mesh::{parse_mesh_reader, MeshData};
use super::reader::{NifError, Reader, Result};
use super::skin;
use super::{Falloff, Geometry, MaterialInfo, NifMeshInstance, NifScene, Unlit};

const NIF_VERSION: u32 = 0x1402_0007;

#[derive(Debug)]
pub(super) struct Header {
    pub header_string: String,
    pub version: u32,
    pub endian: u8,
    pub user_version: u32,
    pub bs_version: u32,
    pub num_blocks: usize,
    pub block_types: Vec<String>,
    pub block_type_index: Vec<u16>,
    pub block_sizes: Vec<u32>,
    pub strings: Vec<String>,
}

pub(super) fn parse_header(r: &mut Reader<'_>) -> Result<Header> {
    let magic = r.line()?;
    if !magic.starts_with("Gamebryo File Format") && !magic.starts_with("NetImmerse File Format") {
        return Err(NifError::InvalidMagic(magic));
    }
    let version = r.u32()?;
    if version != NIF_VERSION {
        return Err(NifError::UnsupportedVersion(version));
    }
    let endian = r.u8()?;
    let user_version = r.u32()?;
    let num_blocks = r.u32()? as usize;

    // BSStreamHeader
    let bs_version = r.u32()?;
    let _author = r.export_string()?;
    if bs_version > 130 {
        let _unknown_int = r.u32()?;
    }
    if bs_version < 131 {
        let _process_script = r.export_string()?;
    }
    let _export_script = r.export_string()?;
    if (103..170).contains(&bs_version) {
        let _max_filepath = r.export_string()?;
    }
    if bs_version >= 170 {
        let len = r.u8()? as usize;
        r.skip(len)?;
    }

    let num_block_types = r.u16()? as usize;
    let mut block_types = Vec::with_capacity(num_block_types);
    for _ in 0..num_block_types {
        block_types.push(r.sized_string()?);
    }
    let mut block_type_index = Vec::with_capacity(num_blocks);
    for _ in 0..num_blocks {
        block_type_index.push(r.u16()? & 0x7FFF);
    }
    let mut block_sizes = Vec::with_capacity(num_blocks);
    for _ in 0..num_blocks {
        block_sizes.push(r.u32()?);
    }
    let num_strings = r.u32()? as usize;
    let _max_string_len = r.u32()?;
    let mut strings = Vec::with_capacity(num_strings);
    for _ in 0..num_strings {
        strings.push(r.sized_string()?);
    }
    let num_groups = r.u32()? as usize;
    r.skip(num_groups * 4)?;

    Ok(Header {
        header_string: magic,
        version,
        endian,
        user_version,
        bs_version,
        num_blocks,
        block_types,
        block_type_index,
        block_sizes,
        strings,
    })
}

/// NiObjectNET shared fields.
#[derive(Debug, Clone, Default)]
pub(super) struct ObjectNet {
    pub name: String,
    pub extra_data: Vec<i32>,
    pub controller: i32,
}

/// NiAVObject shared fields.
#[derive(Debug, Clone)]
pub(super) struct AvObject {
    pub net: ObjectNet,
    pub flags: AvFlags,
    pub translation: [f32; 3],
    /// Row-major 3x3 rotation (rows of basis vectors).
    pub rotation: [[f32; 3]; 3],
    pub scale: f32,
    /// Legacy rendering properties (`NiMaterialProperty`,
    /// `NiTexturingProperty`, shader properties, etc). Only present for
    /// `bs_version <= 34` (Oblivion/Fallout 3/NV and non-Bethesda streams);
    /// later Bethesda streams attach shader/alpha properties directly on
    /// the geometry block instead.
    pub properties: Vec<i32>,
    pub collision: i32,
}

impl AvObject {
    pub fn name(&self) -> &str {
        &self.net.name
    }
}

/// A single BSGeometry LOD entry (for structure introspection).
#[derive(Debug, Clone)]
pub(super) struct GeoLod {
    pub indices_count: u32,
    pub num_verts: u32,
    pub flags: u32,
    /// Normalized external path; `None` for embedded LODs.
    pub path: Option<String>,
}

#[derive(Debug)]
pub(super) enum GeoSource {
    Embedded(MeshData),
    External {
        path: String,
        indices_count: u32,
        num_verts: u32,
    },
    None,
}

#[derive(Debug)]
pub(super) enum TriIndices {
    /// Vertex indices of each strip.
    Strips(Vec<Vec<u16>>),
    Triangles(Vec<[u16; 3]>),
}

/// A range of a BSSegmentedTriShape's triangles that can be hidden.
#[derive(Debug)]
pub(super) struct Segment {
    pub flags: u8,
    pub start_index: u32,
    pub num_triangles: u32,
}

/// Fields of the unlit shaders.
#[derive(Debug)]
pub(super) struct EffectShader {
    pub texture: String,
    pub falloff: Option<Falloff>,
    /// Base colour and its multiplier, from Skyrim on. Before, these are in the
    /// `NiMaterialProperty`.
    pub base: Option<([f32; 4], f32)>,
}

#[derive(Debug)]
pub(super) enum Block {
    Node {
        av: AvObject,
        children: Vec<i32>,
        /// Index of the one child that is drawn, for nodes that choose, such as
        /// a plant before and after it is picked.
        shown_child: Option<u32>,
    },
    TriShape {
        av: AvObject,
        skin: i32,
        shader: i32,
        alpha: i32,
        vertex_desc: u64,
        num_triangles: u32,
        num_vertices: u32,
        /// BSDynamicTriShape.
        dynamic: bool,
        mesh: MeshData,
    },
    /// NiTriShape and NiTriStrips.
    TriGeometry {
        av: AvObject,
        data: i32,
        skin: i32,
        shader: i32,
        alpha: i32,
        /// Only for BSSegmentedTriShape.
        segments: Vec<Segment>,
    },
    /// NiTriShapeData and NiTriStripsData.
    TriGeometryData {
        keep_flags: TriShapeFlags,
        compress_flags: u8,
        vertices: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        vertex_colors: Vec<[f32; 4]>,
        uv_sets: Vec<Vec<[f32; 2]>>,
        indices: TriIndices,
    },
    Geometry {
        av: AvObject,
        skin: i32,
        shader: i32,
        alpha: i32,
        lods: Vec<GeoLod>,
        geo: GeoSource,
    },
    /// NiSkinInstance and BSDismemberSkinInstance.
    SkinInstance {
        data: i32,
        partition: i32,
    },
    SkinPartition {
        num_partitions: u32,
        /// Skyrim SE only.
        mesh: MeshData,
    },
    Shader {
        net: ObjectNet,
        texture_set: i32,
        /// Shader flags 1 and 2.
        flags: Option<[u32; 2]>,
        /// `TexClampMode`: bit 0 repeats V, bit 1 repeats U.
        clamp_mode: Option<u32>,
        effect: Option<EffectShader>,
    },
    TextureSet {
        textures: Vec<String>,
    },
    Alpha {
        net: ObjectNet,
        flags: u16,
        threshold: u8,
    },
    IntExtra {
        name: String,
        value: u32,
    },
    Material(blocks::MaterialProperty),
    Texturing(blocks::TexturingProperty),
    SourceTexture(blocks::SourceTexture),
    Controller(blocks::Controller),
    Interpolator {
        value: blocks::InterpolatorValue,
        data: i32,
    },
    Keys(blocks::KeyGroup),
    Collision(blocks::CollisionObject),
    RigidBody(Box<blocks::RigidBody>),
    ConvexVertices(blocks::ConvexVerticesShape),
    Unknown,
}

bitflags! {
    #[derive(Debug, Clone)]
    pub(super) struct AvFlags: u32 {
        const HIDDEN = 0x1;
        const SELECTABLE = 0x2;
        const RENDERABLE = 0x4;
        const CAST_SHADOWS = 0x8;
        const RECEIVE_SHADOWS = 0x10;
        const BOUNDS_VALID = 0x20;
        const BOUNDS_AUTO_UPDATE = 0x40;
        const BOUNDS_AUTO_COMPUTE = 0x80;
        const BOUNDS_VISIBLE = 0x100;
        const BOUNDS_SELECTABLE = 0x200;
        const BOUNDS_RENDERABLE = 0x400;
    }
}

bitflags! {
    #[derive(Debug, Clone)]
    pub(super) struct TriShapeFlags: u8 {
        const HAS_VERTICES = 1;
        const HAS_NORMALS = 2;
        const HAS_BINORMALS = 3;
        const HAS_TANGENTS = 4;
        const HAS_UVS = 5;
        const HAS_COLORS = 8;
    }
}

pub(super) fn string_idx(header: &Header, idx: u32) -> String {
    if idx == u32::MAX {
        return String::new();
    }
    header
        .strings
        .get(idx as usize)
        .cloned()
        .unwrap_or_default()
}

/// NiObjectNET fields: Name, extra data refs, controller.
pub(super) fn parse_object_net(r: &mut Reader<'_>, header: &Header) -> Result<ObjectNet> {
    let name = string_idx(header, r.u32()?);
    let num_extra = r.u32()? as usize;
    let mut extra_data = Vec::with_capacity(num_extra.min(1024));
    for _ in 0..num_extra {
        extra_data.push(r.i32()?);
    }
    let controller = r.i32()?;
    Ok(ObjectNet {
        name,
        extra_data,
        controller,
    })
}

fn parse_av_object(r: &mut Reader<'_>, header: &Header) -> Result<AvObject> {
    let net = parse_object_net(r, header)?;
    let flags = AvFlags::from_bits_retain(if header.bs_version > 26 {
        r.u32()?
    } else {
        r.u16()?.into()
    });
    let translation = [r.f32()?, r.f32()?, r.f32()?];
    let mut rotation = [[0.0f32; 3]; 3];
    for row in rotation.iter_mut() {
        for v in row.iter_mut() {
            *v = r.f32()?;
        }
    }
    let scale = r.f32()?;
    // NiAVObject::Num Properties/Properties (vercond `#NI_BS_LTE_FO3#`:
    // bs_version <= 34, i.e. non-Bethesda streams, Oblivion, Fallout 3/NV).
    // Removed for Skyrim (83) and later, where properties live on the
    // geometry block (shader/alpha refs) instead.
    let mut properties = Vec::new();
    if header.bs_version <= 34 {
        let num_properties = r.u32()? as usize;
        properties.reserve(num_properties.min(1024));
        for _ in 0..num_properties {
            properties.push(r.i32()?);
        }
    }
    let collision = r.i32()?;
    Ok(AvObject {
        net,
        flags,
        translation,
        rotation,
        scale,
        properties,
        collision,
    })
}

fn unpack_normbyte(b: u8) -> f32 {
    b as f32 / 255.0 * 2.0 - 1.0
}

/// Type name of the block a ref points to, resolved via the header's
/// block-type table (available for every block regardless of parse order).
fn ref_type_name(header: &Header, block_ref: i32) -> Option<&str> {
    let idx = usize::try_from(block_ref).ok()?;
    let type_idx = *header.block_type_index.get(idx)? as usize;
    header.block_types.get(type_idx).map(String::as_str)
}

/// Pre-Skyrim (`bs_version <= 34`) files attach shader/alpha properties to
/// the `NiAVObject`'s legacy `Properties` ref list instead of the dedicated
/// `Shader Property`/`Alpha Property` fields `NiGeometry` gained in Skyrim+.
/// Resolve them from that list so callers get a uniform `(shader, alpha)`
/// pair regardless of NIF era.
fn resolve_legacy_shader_alpha(header: &Header, properties: &[i32]) -> (i32, i32) {
    let mut shader = -1;
    let mut alpha = -1;
    for &prop in properties {
        match ref_type_name(header, prop) {
            Some(name) if name.contains("Shader") => shader = prop,
            Some("NiAlphaProperty") => alpha = prop,
            _ => {}
        }
    }
    (shader, alpha)
}

/// NiMain::MaterialData (version 20.2.0.7: no legacy `Has Shader` block,
/// since that field was removed after 20.1.0.3). Consumes the bytes and
/// returns the active material index (rarely useful, but kept for parity).
fn parse_material_data(r: &mut Reader<'_>) -> Result<i32> {
    let num_materials = r.u32()? as usize;
    for _ in 0..num_materials {
        let _material_name = r.u32()?; // NiFixedString ref
        let _material_extra_data = r.i32()?;
    }
    let active_material = r.i32()?;
    let _material_needs_update = r.u8()?;
    Ok(active_material)
}

/// NiTriStrips/NiTriShape : NiTriBasedGeom : NiGeometry : NiAVObject.
pub(super) fn parse_tri_geometry(
    r: &mut Reader<'_>,
    header: &Header,
    segmented: bool,
) -> Result<Block> {
    let bsver = header.bs_version;
    let av = parse_av_object(r, header)?;
    let data = r.i32()?;
    let skin = r.i32()?;
    let _active_material = parse_material_data(r)?;
    let (shader, alpha) = if bsver > 34 {
        (r.i32()?, r.i32()?)
    } else {
        resolve_legacy_shader_alpha(header, &av.properties)
    };

    let mut segments = Vec::new();
    if segmented {
        for _ in 0..r.u32()? {
            segments.push(Segment {
                flags: r.u8()?,
                start_index: r.u32()?,
                num_triangles: r.u32()?,
            });
        }
    }

    Ok(Block::TriGeometry {
        av,
        data,
        skin,
        shader,
        alpha,
        segments,
    })
}

/// NiTriStripsData/NiTriShapeData : NiTriBasedGeomData : NiGeometryData : NiObject.
///
/// Note: unlike `BSTriShape`, this is *not* an `NiAVObject`
/// and has no name/transform fields of its own — those live on the owning
/// `NiTriStrips` node.
pub(super) fn parse_tri_geometry_data(
    r: &mut Reader<'_>,
    header: &Header,
    strips: bool,
) -> Result<Block> {
    let bsver = header.bs_version;

    // Group ID (since 10.1.0.114; always present for our supported version).
    let _group_id = r.i32()?;
    let num_vertices = r.u16()? as usize;
    let keep_flags = TriShapeFlags::from_bits_retain(r.u8()?);
    let compress_flags = r.u8()?;

    let has_vertices = r.u8()? != 0;
    let mut vertices = Vec::with_capacity(if has_vertices { num_vertices } else { 0 });
    if has_vertices {
        for _ in 0..num_vertices {
            vertices.push([r.f32()?, r.f32()?, r.f32()?]);
        }
    }

    // BS Data Flags (version 20.2.0.7 + Bethesda stream always uses this
    // form rather than the generic `NiGeometryDataFlags`).
    let bs_data_flags = r.u16()?;
    let has_uv = (bs_data_flags & 0x1) != 0;
    let has_tangents = (bs_data_flags & 0x1000) != 0;

    if bsver > 34 {
        let _material_crc = r.u32()?;
    }

    let has_normals = r.u8()? != 0;
    let mut normals = Vec::with_capacity(if has_normals { num_vertices } else { 0 });
    if has_normals {
        for _ in 0..num_vertices {
            normals.push([r.f32()?, r.f32()?, r.f32()?]);
        }
    }
    if has_normals && has_tangents {
        for _ in 0..num_vertices {
            r.skip(12)?; // tangents (Vector3), unused for now
        }
        for _ in 0..num_vertices {
            r.skip(12)?; // bitangents (Vector3), unused for now
        }
    }

    r.skip(16)?; // Bounding Sphere (NiBound: Vector3 center + float radius)

    let has_vertex_colors = r.u8()? != 0;
    let mut vertex_colors = Vec::with_capacity(if has_vertex_colors { num_vertices } else { 0 });
    if has_vertex_colors {
        for _ in 0..num_vertices {
            vertex_colors.push([r.f32()?, r.f32()?, r.f32()?, r.f32()?]);
        }
    }

    let num_uv_sets = if has_uv { 1 } else { 0 };
    let mut uv_sets = Vec::with_capacity(num_uv_sets);
    for _ in 0..num_uv_sets {
        let mut set = Vec::with_capacity(num_vertices);
        for _ in 0..num_vertices {
            set.push([r.f32()?, r.f32()?]);
        }
        uv_sets.push(set);
    }

    let _consistency_flags = r.u16()?;
    let _additional_data = r.i32()?;

    // NiTriBasedGeomData
    let num_triangles = r.u16()? as usize;

    let indices = if strips {
        TriIndices::Strips(parse_strips(r)?)
    } else {
        TriIndices::Triangles(parse_triangles(r, num_triangles)?)
    };
    Ok(Block::TriGeometryData {
        keep_flags,
        compress_flags,
        vertices,
        normals,
        vertex_colors,
        uv_sets,
        indices,
    })
}

/// NiTriShapeData fields.
fn parse_triangles(r: &mut Reader<'_>, num_triangles: usize) -> Result<Vec<[u16; 3]>> {
    let _num_triangle_points = r.u32()?;
    let has_triangles = r.u8()? != 0;
    let mut triangles = Vec::new();
    if has_triangles {
        triangles.reserve(num_triangles);
        for _ in 0..num_triangles {
            triangles.push([r.u16()?, r.u16()?, r.u16()?]);
        }
    }
    // Match groups: vertices that share a position.
    for _ in 0..r.u16()? {
        let count = r.u16()? as usize;
        r.skip(count * 2)?;
    }
    Ok(triangles)
}

/// NiTriStripsData fields.
fn parse_strips(r: &mut Reader<'_>) -> Result<Vec<Vec<u16>>> {
    let num_strips = r.u16()? as usize;
    let mut strip_lengths = Vec::with_capacity(num_strips);
    for _ in 0..num_strips {
        strip_lengths.push(r.u16()? as usize);
    }
    let has_points = r.u8()? != 0;
    let mut strips = Vec::with_capacity(num_strips);
    if has_points {
        for &len in &strip_lengths {
            let mut points = Vec::with_capacity(len);
            for _ in 0..len {
                points.push(r.u16()?);
            }
            strips.push(points);
        }
    }
    Ok(strips)
}

fn tri_data_to_geometry(b: &Block) -> Option<Geometry> {
    match b {
        Block::TriGeometryData {
            vertices,
            normals,
            vertex_colors,
            uv_sets,
            indices,
            ..
        } => {
            let out_of_range = |&index: &u16| index as usize >= vertices.len();
            if match indices {
                TriIndices::Strips(strips) => strips.iter().flatten().any(out_of_range),
                TriIndices::Triangles(triangles) => triangles.iter().flatten().any(out_of_range),
            } {
                warn!("geometry data contains an out-of-range vertex index; skipping geometry");
                return None;
            }
            let strips = match indices {
                TriIndices::Strips(strips) => strips.as_slice(),
                TriIndices::Triangles(_) => &[],
            };
            let mut mesh = MeshData {
                positions: vertices.clone(),
                normals: normals.clone(),
                colors: vertex_colors.clone(),
                ..Default::default()
            };
            if !uv_sets.is_empty() {
                mesh.uvs = uv_sets[0].clone();
            }
            // Convert triangle strips to triangle list indices.
            for strip in strips {
                if strip.len() < 3 {
                    continue;
                }
                for i in 0..(strip.len() - 2) {
                    let a = strip[i];
                    let b = strip[i + 1];
                    let c = strip[i + 2];
                    // Degenerate connector triangles still advance strip parity.
                    if a == b || b == c || a == c {
                        continue;
                    }
                    if i % 2 == 0 {
                        mesh.indices.push(a as u32);
                        mesh.indices.push(b as u32);
                        mesh.indices.push(c as u32);
                    } else {
                        mesh.indices.push(b as u32);
                        mesh.indices.push(a as u32);
                        mesh.indices.push(c as u32);
                    }
                }
            }
            if let TriIndices::Triangles(triangles) = indices {
                mesh.indices
                    .extend(triangles.iter().flatten().map(|&index| u32::from(index)));
            }
            Some(Geometry::Embedded(mesh))
        }
        _ => None,
    }
}

/// Vertices packed as `desc` (`BSVertexDesc`) says, without any indices.
pub(super) fn parse_vertices(
    r: &mut Reader<'_>,
    desc: u64,
    num_vertices: usize,
    bsver: u32,
) -> Result<MeshData> {
    let mut mesh = MeshData::default();
    let stride = ((desc & 0xF) as usize) * 4;
    let mut a = ((desc >> 44) & 0xFFF) as u32;
    if bsver == 100 {
        a |= 0x400; // SSE: always full-precision positions
    }
    let base = r.pos();
    for i in 0..num_vertices {
        r.seek(base + i * stride)?;
        let mut bitangent = [0.0f32; 3];
        let mut has_bitangent = false;
        if (a & 0x401) == 0x401 {
            mesh.positions.push([r.f32()?, r.f32()?, r.f32()?]);
            if (a & 0x10) != 0 {
                bitangent[0] = r.f32()?;
                has_bitangent = true;
            } else {
                r.skip(4)?;
            }
        } else if (a & 0x401) == 0x001 {
            mesh.positions.push([r.f16()?, r.f16()?, r.f16()?]);
            if (a & 0x10) != 0 {
                bitangent[0] = r.f16()?;
                has_bitangent = true;
            } else {
                r.skip(2)?;
            }
        }
        if (a & 0x2) != 0 {
            mesh.uvs.push([r.f16()?, r.f16()?]);
        }
        let mut normal = [0.0f32; 3];
        if (a & 0x8) != 0 {
            normal = [
                unpack_normbyte(r.u8()?),
                unpack_normbyte(r.u8()?),
                unpack_normbyte(r.u8()?),
            ];
            mesh.normals.push(normal);
            bitangent[1] = unpack_normbyte(r.u8()?);
        }
        if (a & 0x18) == 0x18 {
            let tangent = [
                unpack_normbyte(r.u8()?),
                unpack_normbyte(r.u8()?),
                unpack_normbyte(r.u8()?),
            ];
            bitangent[2] = unpack_normbyte(r.u8()?);
            // w = sign of dot(bitangent, cross(normal, tangent)), default 1.0
            let w = if has_bitangent {
                let cx = normal[1] * tangent[2] - normal[2] * tangent[1];
                let cy = normal[2] * tangent[0] - normal[0] * tangent[2];
                let cz = normal[0] * tangent[1] - normal[1] * tangent[0];
                let dot = bitangent[0] * cx + bitangent[1] * cy + bitangent[2] * cz;
                if dot < 0.0 {
                    -1.0
                } else {
                    1.0
                }
            } else {
                1.0
            };
            mesh.tangents.push([tangent[0], tangent[1], tangent[2], w]);
        }
        if (a & 0x20) != 0 {
            let b = r.bytes(4)?;
            mesh.colors.push([
                b[0] as f32 / 255.0,
                b[1] as f32 / 255.0,
                b[2] as f32 / 255.0,
                b[3] as f32 / 255.0,
            ]);
        }
        // Skinning / eye data skipped via stride-based reseek.
    }
    r.seek(base + num_vertices * stride)?;
    Ok(mesh)
}

/// BSTriShape and the types that add fields to its end. `dynamic` is for
/// BSDynamicTriShape.
fn parse_tri_shape(r: &mut Reader<'_>, header: &Header, dynamic: bool) -> Result<Block> {
    let bsver = header.bs_version;
    let av = parse_av_object(r, header)?;
    r.skip(16)?; // bounding sphere
    if bsver >= 155 {
        r.skip(24)?; // bounding box
    }

    let skin = r.i32()?;
    let shader = r.i32()?;
    let alpha = r.i32()?;
    let desc = r.u64()?;
    let num_triangles = if bsver >= 130 {
        r.u32()?
    } else {
        r.u16()? as u32
    } as usize;
    let num_vertices = r.u16()? as usize;
    let data_size = r.u32()?;

    let mut mesh = MeshData::default();
    if data_size > 0 {
        mesh = parse_vertices(r, desc, num_vertices, bsver)?;
        mesh.indices.reserve(num_triangles * 3);
        for _ in 0..num_triangles * 3 {
            mesh.indices.push(r.u16()? as u32);
        }
    }
    if dynamic {
        let particle_data_size = r.u32()?;
        if particle_data_size > 0 {
            r.skip(num_vertices * 12 + num_triangles * 6)?;
        }
        // Positions that change at run time, such as those of a face, are kept
        // apart from the other attributes. The fourth value is a bitangent's.
        let count = r.u32()? as usize / 16;
        mesh.positions.clear();
        for _ in 0..count {
            mesh.positions.push([r.f32()?, r.f32()?, r.f32()?]);
            r.skip(4)?;
        }
    }
    // Other SSE particle data and LOD sizes are skipped by the caller's
    // block-size resync.
    Ok(Block::TriShape {
        av,
        skin,
        shader,
        alpha,
        vertex_desc: desc,
        num_triangles: num_triangles as u32,
        num_vertices: num_vertices as u32,
        dynamic,
        mesh,
    })
}

fn normalize_mesh_path(path: &str) -> String {
    let p = path.to_lowercase().replace('\\', "/");
    format!("geometries/{}.mesh", p.trim_start_matches('/'))
}

fn parse_bs_geometry(r: &mut Reader<'_>, header: &Header) -> Result<Block> {
    let av = parse_av_object(r, header)?;
    r.skip(16)?; // bounding sphere
    r.skip(24)?; // bounding box
    let skin = r.i32()?;
    let shader = r.i32()?;
    let alpha = r.i32()?;

    let embedded = av.flags.contains(AvFlags::BOUNDS_SELECTABLE);
    let mut geo = GeoSource::None;
    let mut lods = Vec::new();
    for _lod in 0..4 {
        let has_mesh = r.u8()?;
        if has_mesh != 1 {
            continue;
        }
        let indices_count = r.u32()?;
        let num_verts = r.u32()?;
        let mesh_flags = r.u32()?;
        if embedded {
            let mesh = parse_mesh_reader(r)?;
            lods.push(GeoLod {
                indices_count,
                num_verts,
                flags: mesh_flags,
                path: None,
            });
            if matches!(geo, GeoSource::None) {
                geo = GeoSource::Embedded(mesh);
            }
        } else {
            let path = r.sized_string()?;
            let norm = normalize_mesh_path(&path);
            lods.push(GeoLod {
                indices_count,
                num_verts,
                flags: mesh_flags,
                path: Some(norm.clone()),
            });
            if matches!(geo, GeoSource::None) {
                geo = GeoSource::External {
                    path: norm,
                    indices_count,
                    num_verts,
                };
            }
        }
    }
    Ok(Block::Geometry {
        av,
        skin,
        shader,
        alpha,
        lods,
        geo,
    })
}

fn parse_shader_property(r: &mut Reader<'_>, header: &Header, is_lighting: bool) -> Result<Block> {
    let bsver = header.bs_version;
    if is_lighting && (83..=130).contains(&bsver) {
        let _shader_type = r.u32()?;
    }
    let net = parse_object_net(r, header)?;

    let mut texture_set = -1;
    let mut flags = None;
    let mut clamp_mode = None;

    if is_lighting && bsver == 34 {
        let legacy = parse_legacy_shader(r)?;
        flags = Some(legacy.0);
        clamp_mode = Some(legacy.1);
        texture_set = r.i32()?;
    }

    // The layout is the same in Skyrim LE (83), SE (100) and Fallout 4 (130).
    if is_lighting && matches!(bsver, 83 | 100 | 130) {
        // Shader Flags 1/2, UV Offset, UV Scale, then Texture Set ref.
        flags = Some([r.u32()?, r.u32()?]);
        r.skip(8 + 8)?;
        texture_set = r.i32()?;
        // Emissive colour and multiple, and from Fallout 4 the root material.
        r.skip(12 + 4 + if bsver == 130 { 4 } else { 0 })?;
        clamp_mode = Some(r.u32()?);
    }
    let mut effect = None;
    if !is_lighting && matches!(bsver, 83 | 100 | 130) {
        flags = Some([r.u32()?, r.u32()?]);
        r.skip(8 + 8)?; // UV offset and scale
        let texture = r.sized_string()?;
        clamp_mode = Some(u32::from(r.u8()?));
        r.skip(3)?; // lighting influence, environment map LOD, unused
        effect = Some(EffectShader {
            texture,
            falloff: Some(parse_falloff(r)?),
            base: Some(([r.f32()?, r.f32()?, r.f32()?, r.f32()?], r.f32()?)),
        });
    }
    // Remainder skipped via block-size resync.
    Ok(Block::Shader {
        net,
        texture_set,
        flags,
        clamp_mode,
        effect,
    })
}

fn parse_falloff(r: &mut Reader<'_>) -> Result<Falloff> {
    Ok(Falloff {
        start: r.f32()?,
        stop: r.f32()?,
        start_opacity: r.f32()?,
        stop_opacity: r.f32()?,
    })
}

/// NiShadeProperty flags to BSShaderLightingProperty clamp mode, for
/// `bs_version <= 34`. Returns shader flags 1 and 2, and the clamp mode.
fn parse_legacy_shader(r: &mut Reader<'_>) -> Result<([u32; 2], u32)> {
    r.skip(2 + 4)?; // shade flags, shader type
    let flags = [r.u32()?, r.u32()?];
    r.skip(4)?; // environment map scale
    Ok((flags, r.u32()?))
}

/// BSShaderNoLightingProperty, TileShaderProperty and SkyShaderProperty.
fn parse_effect_shader(r: &mut Reader<'_>, header: &Header, type_name: &str) -> Result<Block> {
    let net = parse_object_net(r, header)?;
    let (flags, clamp_mode) = parse_legacy_shader(r)?;
    let texture = r.sized_string()?;
    let falloff = if type_name == "BSShaderNoLightingProperty" && header.bs_version > 26 {
        Some(parse_falloff(r)?)
    } else {
        None
    };
    Ok(Block::Shader {
        net,
        texture_set: -1,
        flags: Some(flags),
        clamp_mode: Some(clamp_mode),
        effect: Some(EffectShader {
            texture,
            falloff,
            base: None,
        }),
    })
}

fn parse_texture_set(r: &mut Reader<'_>) -> Result<Block> {
    let count = r.u32()? as usize;
    let mut textures = Vec::with_capacity(count);
    for _ in 0..count {
        textures.push(r.sized_string()?);
    }
    Ok(Block::TextureSet { textures })
}

fn parse_alpha_property(r: &mut Reader<'_>, header: &Header) -> Result<Block> {
    let net = parse_object_net(r, header)?;
    let flags = r.u16()?;
    let threshold = r.u8()?;
    Ok(Block::Alpha {
        net,
        flags,
        threshold,
    })
}

/// NiIntegerExtraData / BSXFlags: name string ref + u32 value.
fn parse_int_extra(r: &mut Reader<'_>, header: &Header) -> Result<Block> {
    let name = string_idx(header, r.u32()?);
    let value = r.u32()?;
    Ok(Block::IntExtra { name, value })
}

#[allow(dead_code)]
fn print_block_debug(
    r: &mut Reader<'_>,
    index: usize,
    offset: usize,
    size: usize,
    type_name: &str,
) {
    let bytes = r.bytes(size).unwrap_or_default();
    info!(
        "block {} ({}) at offset {:02X?}, size {}, content: {:02X?}",
        index, type_name, offset, size, bytes
    );
    r.seek(offset).expect("");
}

#[allow(dead_code)]
fn print_block_remaining(r: &mut Reader<'_>, offset: usize, size: usize) {
    let curr_offset = r.pos();
    let block_offset = curr_offset.saturating_sub(offset);
    let remaining_size = size.saturating_sub(block_offset);
    let bytes = r.bytes(remaining_size).unwrap_or_default();
    info!(
        "remaining block content at offset {:02X?}, size {}, content: {:02X?}",
        offset, remaining_size, bytes
    );
    r.seek(curr_offset).expect("");
}

fn handle_unknown_block(offset: usize, type_name: &str) -> Result<Block> {
    info!(
        "skipping unknown block type: {} at offset {:02X?}",
        type_name, offset
    );
    Ok(Block::Unknown)
}

// ---- transforms (column-major [[f32;4];4], m[col][row]) ----

const IDENTITY: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

fn mat_mul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for (col, out_col) in out.iter_mut().enumerate() {
        for (row, v) in out_col.iter_mut().enumerate() {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[k][row] * b[col][k];
            }
            *v = sum;
        }
    }
    out
}

fn local_transform(av: &AvObject) -> [[f32; 4]; 4] {
    // v' = R * (v * scale) + t; column-major: m[col][row] = R[row][col] * scale
    let mut m = IDENTITY;
    for (col, m_col) in m.iter_mut().enumerate().take(3) {
        for (row, v) in m_col.iter_mut().enumerate().take(3) {
            *v = av.rotation[row][col] * av.scale;
        }
    }
    m[3] = [av.translation[0], av.translation[1], av.translation[2], 1.0];
    m
}

// ---- top level ----

/// Fully parsed file: header tables, per-block parse results, footer roots.
pub(super) struct ParsedNif {
    pub header: Header,
    pub blocks: Vec<Block>,
    pub roots: Vec<i32>,
}

pub(super) fn parse_blocks(bytes: &[u8]) -> Result<ParsedNif> {
    let mut r = Reader::new(bytes);
    let header = parse_header(&mut r)?;

    info!("parsed header: {:?}", header);
    let mut blocks = Vec::with_capacity(header.num_blocks);
    let mut offset = r.pos();
    for i in 0..header.num_blocks {
        let size = header.block_sizes[i] as usize;
        let type_name = header
            .block_types
            .get(header.block_type_index[i] as usize)
            .map(String::as_str)
            .unwrap_or("");
        r.seek(offset)?;
        let end = offset + size;
        let mut parse_checkpoint = r.pos();
        info!(
            "parsing block {} ({}) at offset {:02X?}, size {}",
            i, type_name, offset, size
        );
        let parsed: Result<Block> = match type_name {
            "NiNode" | "BSFadeNode" | "BSLeafAnimNode" | "BSOrderedNode" | "BSMultiBoundNode"
            | "BSTreeNode" | "NiBillboardNode" | "BSValueNode" | "BSMasterParticleSystem"
            | "BSRangeNode" | "BSBlastNode" | "BSDamageStage" | "BSDebrisNode" | "NiSwitchNode"
            | "NiLODNode" => {
                let av = parse_av_object(&mut r, &header);
                av.and_then(|av| {
                    parse_checkpoint = r.pos();
                    let num_children = r.u32()? as usize;
                    let num_children: usize = if num_children == 0xFFFFFFFF {
                        0
                    } else {
                        num_children
                    };
                    let mut children = Vec::with_capacity(num_children);
                    for _ in 0..num_children {
                        children.push(r.i32()?);
                    }
                    // Num Effects (bsver < 130) skipped via resync.
                    let shown_child = match type_name {
                        "NiSwitchNode" => Some(parse_switch_index(&mut r, &header)?),
                        // The first is the most detailed.
                        "NiLODNode" => Some(0),
                        _ => None,
                    };
                    Ok(Block::Node {
                        av,
                        children,
                        shown_child,
                    })
                })
            }
            "BSTriShape" | "BSSubIndexTriShape" | "BSMeshLODTriShape" => {
                parse_tri_shape(&mut r, &header, false)
            }
            "BSDynamicTriShape" => parse_tri_shape(&mut r, &header, true),
            "NiSkinInstance" | "BSDismemberSkinInstance" | "NiSkinPartition" => r
                .bytes(size)
                .and_then(|data| skin::parse(type_name, data, &header)),
            "BSGeometry" => parse_bs_geometry(&mut r, &header),
            "BSShaderPPLightingProperty" => parse_shader_property(&mut r, &header, true),
            "BSLightingShaderProperty" => parse_shader_property(&mut r, &header, true),
            "BSEffectShaderProperty" => r
                .bytes(size)
                .and_then(|data| parse_shader_property(&mut Reader::new(data), &header, false)),
            "BSShaderNoLightingProperty" | "TileShaderProperty" | "SkyShaderProperty"
                if header.bs_version <= 34 =>
            {
                parse_effect_shader(&mut r, &header, type_name)
            }
            "BSShaderTextureSet" => parse_texture_set(&mut r),
            "NiAlphaProperty" => parse_alpha_property(&mut r, &header),
            "NiIntegerExtraData" | "BSXFlags" => parse_int_extra(&mut r, &header),
            _ => r.bytes(size).and_then(|data| {
                match blocks::parse(type_name, data, &header) {
                    Some(result) => result.map(|(block, _)| block),
                    None => handle_unknown_block(offset, type_name),
                }
            }),
        };
        let block = match parsed {
            Ok(b) => {
                if !matches!(b, Block::Unknown) && r.pos() != end {
                    debug!(
                        "block {} ({}) consumed {} of {} bytes; resyncing",
                        i,
                        type_name,
                        r.pos() as isize - offset as isize,
                        size
                    );
                }
                b
            }
            Err(e) => {
                r.seek(parse_checkpoint)?;
                let bytes = r.bytes(size).unwrap_or_default();
                info!("offset {:02X?}, bytes: {:02X?}", parse_checkpoint, bytes);
                warn!(
                    "failed to parse block {} ({}): {}; skipping",
                    i, type_name, e
                );
                Block::Unknown
            }
        };
        blocks.push(block);
        offset = end;
        if offset > bytes.len() {
            return Err(NifError::UnexpectedEof {
                needed: offset - bytes.len(),
                at: bytes.len(),
            });
        }
    }

    // Footer: u32 num roots + i32 refs.
    let mut roots: Vec<i32> = Vec::new();
    if r.seek(offset).is_ok() {
        if let Ok(num_roots) = r.u32() {
            for _ in 0..num_roots.min(1024) {
                match r.i32() {
                    Ok(root) => roots.push(root),
                    Err(_) => break,
                }
            }
        }
    }
    if roots.is_empty() {
        roots.push(0);
    }

    Ok(ParsedNif {
        header,
        blocks,
        roots,
    })
}

/// The rest of a NiSwitchNode after its children.
fn parse_switch_index(r: &mut Reader<'_>, header: &Header) -> Result<u32> {
    if header.bs_version < 130 {
        let num_effects = r.u32()? as usize;
        r.skip(num_effects.saturating_mul(4))?;
    }
    let _switch_flags = r.u16()?;
    r.u32()
}

pub(super) fn parse_nif(bytes: &[u8]) -> Result<NifScene> {
    let parsed = parse_blocks(bytes)?;
    let mut scene = NifScene { meshes: Vec::new() };
    let mut visited = vec![false; parsed.blocks.len()];
    let mut hidden = NifScene { meshes: Vec::new() };
    for root in parsed.roots {
        traverse(
            &parsed.blocks,
            root,
            &IDENTITY,
            false,
            &mut visited,
            [&mut scene, &mut hidden],
        );
    }
    // Rather show hidden meshes than nothing.
    Ok(if scene.meshes.is_empty() {
        hidden
    } else {
        scene
    })
}

fn get_block(blocks: &[Block], block_ref: i32) -> Option<&Block> {
    usize::try_from(block_ref).ok().and_then(|i| blocks.get(i))
}

/// Base texture of a legacy `NiTexturingProperty`, which effect meshes use
/// instead of a texture set.
fn legacy_base_texture(blocks: &[Block], properties: &[i32]) -> Option<String> {
    properties.iter().find_map(|&property| {
        let Some(Block::Texturing(texturing)) = get_block(blocks, property) else {
            return None;
        };
        match get_block(blocks, texturing.base_texture()?) {
            Some(Block::SourceTexture(texture))
                if texture.external && !texture.file_name.is_empty() =>
            {
                Some(texture.file_name.to_lowercase().replace('\\', "/"))
            }
            _ => None,
        }
    })
}

/// Shader flags 1, with the same bits from Fallout 3 to Fallout 4, except that
/// `SHADER_FALLOFF` is only used for unlit shaders.
const SHADER_VERTEX_ALPHA: u32 = 1 << 3;
const SHADER_FALLOFF: u32 = 1 << 6;
/// Single-pass and dynamic decals.
const SHADER_DECAL: u32 = 0b11 << 26;
/// Shader flags 2.
const SHADER2_DEPTH_WRITE: u32 = 1;

fn material_info(blocks: &[Block], shader: i32, alpha: i32, properties: &[i32]) -> MaterialInfo {
    let mut info = MaterialInfo::default();
    let mut depth_write = None;
    let material = properties.iter().find_map(|&p| match get_block(blocks, p) {
        Some(Block::Material(material)) => Some(material),
        _ => None,
    });
    if let Some(material) = material {
        info.alpha = material.alpha.clamp(0.0, 1.0);
    }
    if let Some(Block::Shader {
        net,
        texture_set,
        flags,
        clamp_mode,
        effect,
    }) = get_block(blocks, shader)
    {
        // Unknown values repeat, as nearly all files do.
        if let Some(mode @ 0..=3) = clamp_mode {
            info.wrap = [mode & 2 != 0, mode & 1 != 0];
        }
        if let Some([flags1, flags2]) = flags {
            info.vertex_alpha = flags1 & SHADER_VERTEX_ALPHA != 0;
            info.decal = flags1 & SHADER_DECAL != 0;
            depth_write = Some(flags2 & SHADER2_DEPTH_WRITE != 0);
        }
        if let Some(effect) = effect {
            if !effect.texture.is_empty() {
                info.diffuse = Some(effect.texture.to_lowercase().replace('\\', "/"));
            }
            let tint = if let Some(([red, green, blue, alpha], scale)) = effect.base {
                info.alpha = alpha.clamp(0.0, 1.0);
                [red, green, blue].map(|c| c * scale)
            } else {
                // Painted shadows and dirt have a black emissive colour, with the
                // wanted colour in their vertices, so black means "no tint".
                material
                    .filter(|m| m.emissive != [0.0; 3])
                    .map_or([1.0; 3], |m| m.emissive.map(|c| c * m.emissive_mult))
            };
            info.unlit = Some(Unlit {
                tint,
                falloff: effect
                    .falloff
                    .filter(|_| flags.is_some_and(|f| f[0] & SHADER_FALLOFF != 0)),
            });
        }
        let norm = net.name.to_lowercase().replace('\\', "/");
        if norm.ends_with(".mat") {
            info.mat_path = Some(norm);
        } else if bgsm::is_material(&norm) {
            info.mat_path = Some(bgsm::material_path(&norm));
        }
        if let Some(Block::TextureSet { textures }) = usize::try_from(*texture_set)
            .ok()
            .and_then(|i| blocks.get(i))
        {
            let slot = |n: usize| -> Option<String> {
                textures
                    .get(n)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_lowercase().replace('\\', "/"))
            };
            info.diffuse = slot(0);
            info.normal = slot(1);
        }
    }
    if info.diffuse.is_none() {
        info.diffuse = legacy_base_texture(blocks, properties);
    }
    if let Some(Block::Alpha {
        flags, threshold, ..
    }) = usize::try_from(alpha).ok().and_then(|i| blocks.get(i))
    {
        info.alpha_blend = (flags & 0x1) != 0;
        info.src_blend = ((flags >> 1) & 0xF) as u8;
        info.dst_blend = ((flags >> 5) & 0xF) as u8;
        // Test function 0 always passes. Every tested Fallout 3 mesh uses 4,
        // "greater", so the others are treated as that.
        info.alpha_test = (flags & 0x200) != 0 && (flags >> 10) & 0x7 != 0;
        info.alpha_threshold = *threshold;
    }
    // Without known shader flags, assume cut-outs with soft edges, such as
    // hair, write depth and plain glass does not.
    info.depth_write = depth_write.unwrap_or(info.alpha_test);
    info
}

/// A shape's own geometry, or that of its skin partition when it has none.
fn shape_mesh(blocks: &[Block], skin: i32, own: &MeshData) -> MeshData {
    if !own.indices.is_empty() {
        return own.clone();
    }
    let Some(Block::SkinInstance { partition, .. }) = get_block(blocks, skin) else {
        return own.clone();
    };
    let Some(Block::SkinPartition { mesh, .. }) = get_block(blocks, *partition) else {
        return own.clone();
    };
    let mut mesh = mesh.clone();
    if !own.positions.is_empty() {
        // BSDynamicTriShape. The stored tangents lack their handedness, so
        // leave them to be generated.
        mesh.positions = own.positions.clone();
        mesh.tangents.clear();
    }
    mesh
}

/// Collect the meshes below `block_ref` into the first scene, or into the
/// second when they or a parent are hidden, such as later damage stages, are not
/// the child that a switch shows, or have no shader.
fn traverse(
    blocks: &[Block],
    block_ref: i32,
    parent: &[[f32; 4]; 4],
    parent_hidden: bool,
    visited: &mut [bool],
    scenes: [&mut NifScene; 2],
) {
    let idx = match usize::try_from(block_ref) {
        Ok(i) if i < blocks.len() => i,
        _ => return,
    };
    if visited[idx] {
        return;
    }
    visited[idx] = true;
    let hidden = parent_hidden
        || match &blocks[idx] {
            // Without a shader the game draws nothing. Particles start from such
            // shapes, and mods remove the shader to hide a part they do not want.
            Block::TriShape { av, shader, .. } => {
                av.flags.contains(AvFlags::HIDDEN) || get_block(blocks, *shader).is_none()
            }
            Block::Node { av, .. } | Block::TriGeometry { av, .. } | Block::Geometry { av, .. } => {
                av.flags.contains(AvFlags::HIDDEN)
            }
            _ => false,
        };
    let [shown_scene, hidden_scene] = scenes;
    let scene = if hidden {
        &mut *hidden_scene
    } else {
        &mut *shown_scene
    };
    match &blocks[idx] {
        Block::Node {
            av,
            children,
            shown_child,
        } => {
            let world = mat_mul(parent, &local_transform(av));
            for (index, &child) in (0u32..).zip(children) {
                traverse(
                    blocks,
                    child,
                    &world,
                    hidden || shown_child.is_some_and(|shown| shown != index),
                    visited,
                    [&mut *shown_scene, &mut *hidden_scene],
                );
            }
        }
        Block::TriShape {
            av,
            skin,
            shader,
            alpha,
            dynamic,
            mesh,
            ..
        } => {
            // The parts of a face share the space of the head bone. Games place
            // skinned shapes by their bones, so nothing keeps the shapes' own
            // transforms consistent: only the head's puts it at head height.
            let world = if *dynamic && *skin >= 0 {
                *parent
            } else {
                mat_mul(parent, &local_transform(av))
            };
            let mesh = shape_mesh(blocks, *skin, mesh);
            if mesh
                .indices
                .iter()
                .any(|&i| i as usize >= mesh.positions.len())
            {
                warn!(
                    "mesh '{}' has an out-of-range vertex index; skipping",
                    av.name()
                );
                return;
            }
            scene.meshes.push(NifMeshInstance {
                name: av.name().to_string(),
                transform: world,
                geometry: Geometry::Embedded(mesh),
                material: material_info(blocks, *shader, *alpha, &av.properties),
            });
        }
        Block::Geometry {
            av,
            shader,
            alpha,
            geo,
            ..
        } => {
            let world = mat_mul(parent, &local_transform(av));
            let geometry = match geo {
                GeoSource::Embedded(mesh) => Geometry::Embedded(mesh.clone()),
                GeoSource::External {
                    path,
                    indices_count,
                    num_verts,
                } => Geometry::External {
                    path: path.clone(),
                    indices_count: *indices_count,
                    num_verts: *num_verts,
                },
                GeoSource::None => return,
            };
            scene.meshes.push(NifMeshInstance {
                name: av.name().to_string(),
                transform: world,
                geometry,
                material: material_info(blocks, *shader, *alpha, &av.properties),
            });
        }
        Block::TriGeometry {
            av,
            data,
            shader,
            alpha,
            ..
        } => {
            let world = mat_mul(parent, &local_transform(av));
            let tri_geometry = usize::try_from(*data)
                .ok()
                .and_then(|index| blocks.get(index))
                .and_then(tri_data_to_geometry);
            if let Some(geometry) = tri_geometry {
                scene.meshes.push(NifMeshInstance {
                    name: av.name().to_string(),
                    transform: world,
                    geometry,
                    material: material_info(blocks, *shader, *alpha, &av.properties),
                });
            }
        }
        _ => {}
    }
}
