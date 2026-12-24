//! Skin blocks. In Skyrim SE a skinned shape's vertices and triangles are in its
//! `NiSkinPartition`, not in the shape. Layouts follow niftools' nif.xml.

use super::parser::{parse_vertices, Block, Header};
use super::reader::{Reader, Result};
use super::MeshData;

/// Stream version of Skyrim SE.
const BS_SSE: u32 = 100;

/// Parse a skin block from exactly its own bytes.
pub(super) fn parse(type_name: &str, data: &[u8], header: &Header) -> Result<Block> {
    let r = &mut Reader::new(data);
    match type_name {
        "NiSkinPartition" => parse_partition(r, header),
        _ => parse_instance(r),
    }
}

/// NiSkinInstance, and the start of BSDismemberSkinInstance.
fn parse_instance(r: &mut Reader<'_>) -> Result<Block> {
    Ok(Block::SkinInstance {
        data: r.i32()?,
        partition: r.i32()?,
    })
}

/// NiSkinPartition. Before Skyrim SE it repeats geometry that the shape's data
/// block has, so only the number of partitions is read.
fn parse_partition(r: &mut Reader<'_>, header: &Header) -> Result<Block> {
    let num_partitions = r.u32()?;
    let mut mesh = MeshData::default();
    if header.bs_version == BS_SSE {
        let data_size = r.u32()? as usize;
        let stride = r.u32()? as usize;
        let desc = r.u64()?;
        // Check the size against the file before trusting it as a count.
        let data = r.bytes(data_size)?;
        if let Some(num_vertices) = data_size.checked_div(stride) {
            let vertices = &mut Reader::new(data);
            mesh = parse_vertices(vertices, desc, num_vertices, header.bs_version)?;
        }
        for _ in 0..num_partitions {
            parse_partition_triangles(r, &mut mesh.indices)?;
        }
    }
    Ok(Block::SkinPartition {
        num_partitions,
        mesh,
    })
}

/// One Skyrim SE `SkinPartition`. Its triangles come twice, and the second list
/// always indexes the shared vertices.
fn parse_partition_triangles(r: &mut Reader<'_>, indices: &mut Vec<u32>) -> Result<()> {
    let num_vertices = r.u16()? as usize;
    let num_triangles = r.u16()? as usize;
    let num_bones = r.u16()? as usize;
    let num_strips = r.u16()? as usize;
    let weights_per_vertex = r.u16()? as usize;
    r.skip(num_bones * 2)?;
    if r.u8()? != 0 {
        r.skip(num_vertices * 2)?; // vertex map
    }
    if r.u8()? != 0 {
        r.skip(num_vertices * weights_per_vertex * 4)?;
    }
    let mut strip_points = 0;
    for _ in 0..num_strips {
        strip_points += r.u16()? as usize;
    }
    if r.u8()? != 0 {
        r.skip(match num_strips {
            0 => num_triangles * 6,
            _ => strip_points * 2,
        })?;
    }
    if r.u8()? != 0 {
        r.skip(num_vertices * weights_per_vertex)?; // bone indices
    }
    r.skip(2 + 8)?; // LOD level, global vertex buffer, vertex description
    for _ in 0..num_triangles * 3 {
        indices.push(u32::from(r.u16()?));
    }
    Ok(())
}
