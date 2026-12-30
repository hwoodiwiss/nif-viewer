//! Generated Skyrim SE-style NIFs with skinned, dynamic and LOD shapes; no
//! proprietary fixture is needed.
use nif_scene::nif::{nif_structure, parse_nif, Geometry, MeshData};

const NONE: i32 = -1;
/// Position, UV, normal and colour, 28 bytes. Positions are full floats even
/// without the full-precision bit.
const VERTEX_DESC: u64 = (0b10_1011 << 44) | 7;
/// The same without the position, 12 bytes.
const DYNAMIC_DESC: u64 = (0b10_1010 << 44) | 3;

#[derive(Default, Clone)]
struct Out(Vec<u8>);

impl Out {
    fn u8(mut self, values: &[u8]) -> Self {
        self.0.extend(values);
        self
    }
    fn u16(mut self, values: &[u16]) -> Self {
        for value in values {
            self.0.extend(value.to_le_bytes());
        }
        self
    }
    fn i32(mut self, values: &[i32]) -> Self {
        for value in values {
            self.0.extend(value.to_le_bytes());
        }
        self
    }
    fn u64(mut self, value: u64) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }
    fn f32(mut self, values: &[f32]) -> Self {
        for value in values {
            self.0.extend(value.to_le_bytes());
        }
        self
    }
    fn string(self, value: &str) -> Self {
        self.i32(&[value.len() as i32]).u8(value.as_bytes())
    }
}

fn out() -> Out {
    Out::default()
}

/// Vertices at x = 0, 1, 2 and so on.
fn vertices(mut file: Out, count: u16, positions: bool) -> Out {
    for i in 0..count {
        if positions {
            file = file.f32(&[f32::from(i), 0.0, 0.0, 0.0]);
        }
        file = file
            .u16(&[0x3C00, 0x3800]) // UV 1, 0.5 as half floats
            .u8(&[128, 128, 255, 128]) // normal, bitangent
            .u8(&[255, 0, 0, 255]); // colour
    }
    file
}

/// A BSTriShape without its geometry, up to the size of its vertex data.
fn shape(skin: i32, desc: u64, triangles: u16, vertices: u16) -> Out {
    out()
        .i32(&[0, 0, NONE, 14]) // name, extra data, controller, flags
        .f32(&[10.0, 0.0, 0.0])
        .f32(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0])
        .i32(&[NONE]) // collision
        .f32(&[0.0; 4]) // bounds
        .i32(&[skin, NONE, NONE])
        .u64(desc)
        .u16(&[triangles, vertices])
}

/// A BSTriShape of one triangle, drawn at `x`.
fn triangle(x: f32, shader: i32) -> Out {
    let mut shape = vertices(shape(NONE, VERTEX_DESC, 1, 3).i32(&[3 * 28 + 6]), 3, true)
        .u16(&[0, 1, 2])
        .i32(&[0]);
    shape.0[16..20].copy_from_slice(&x.to_le_bytes());
    shape.0[92..96].copy_from_slice(&shader.to_le_bytes());
    shape
}

/// Stands in for a shader, of which these tests only need that it exists.
fn shader() -> (&'static str, Out) {
    ("BSShaderTextureSet", out().i32(&[0]))
}

/// A NiNode with blocks 1 and 2 as its children.
fn parent_of_two() -> Out {
    out()
        .i32(&[NONE, 0, NONE, 14])
        .f32(&[0.0; 3])
        .f32(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0])
        .i32(&[NONE])
        .i32(&[2, 1, 2]) // children
        .i32(&[0]) // effects
}

fn skin_instance(partition: i32) -> Out {
    out().i32(&[NONE, partition, NONE, 0])
}

/// Two partitions, one triangle each.
fn skin_partition(desc: u64, stride: i32) -> Out {
    let mut file = out().i32(&[2, 4 * stride, stride]).u64(desc);
    file = vertices(file, 4, stride == 28);
    for triangle in [[0, 1, 2], [1, 3, 2]] {
        file = file
            .u16(&[3, 1, 1, 0, 4]) // vertices, triangles, bones, strips, weights
            .u16(&[0])
            .u8(&[1])
            .u16(&triangle) // vertex map
            .u8(&[1])
            .f32(&[0.25; 12])
            .u8(&[1])
            .u16(&[0, 1, 2]) // triangle in the partition's own vertices
            .u8(&[1])
            .u8(&[0; 12])
            .u8(&[0, 1])
            .u64(desc)
            .u16(&triangle);
    }
    file
}

fn nif(blocks: &[(&str, Out)], bs_version: i32) -> Vec<u8> {
    let mut file = out()
        .u8(b"Gamebryo File Format, Version 20.2.0.7\n")
        .i32(&[0x1402_0007])
        .u8(&[1])
        .i32(&[12, blocks.len() as i32, bs_version])
        .u8(&[1, 0, 1, 0, 1, 0]);
    if bs_version == 130 {
        file = file.u8(&[1, 0]);
    }
    file = file.u16(&[blocks.len() as u16]);
    for (name, _) in blocks {
        file = file.string(name);
    }
    for index in 0..blocks.len() {
        file = file.u16(&[index as u16]);
    }
    for (_, block) in blocks {
        file = file.i32(&[block.0.len() as i32]);
    }
    file = file.i32(&[1, 4]).string("part").i32(&[0]);
    for (_, block) in blocks {
        file = file.u8(&block.0);
    }
    file.i32(&[1, 0]).0
}

fn skinned(shape_type: &'static str, shape: Out, partition: Out) -> Vec<(&'static str, Out)> {
    vec![
        (shape_type, shape),
        ("BSDismemberSkinInstance", skin_instance(2)),
        ("NiSkinPartition", partition),
    ]
}

/// The mesh, which has to be drawn at `x`.
fn only_mesh(bytes: &[u8], x: f32) -> MeshData {
    let mut scene = parse_nif(bytes).unwrap();
    assert_eq!(scene.meshes.len(), 1);
    let instance = scene.meshes.remove(0);
    assert_eq!(instance.name, "part");
    assert_eq!(instance.transform[3], [x, 0.0, 0.0, 1.0]);
    let Geometry::Embedded(mesh) = instance.geometry else {
        panic!("not embedded")
    };
    mesh
}

#[test]
fn a_skinned_shape_uses_the_geometry_of_its_partitions() {
    let shape = shape(1, VERTEX_DESC, 2, 4).i32(&[0, 0]);
    let bytes = nif(
        &skinned("BSTriShape", shape, skin_partition(VERTEX_DESC, 28)),
        100,
    );
    let mesh = only_mesh(&bytes, 10.0);
    assert_eq!(mesh.indices, [0, 1, 2, 1, 3, 2]);
    assert_eq!(mesh.positions[3], [3.0, 0.0, 0.0]);
    assert_eq!(mesh.uvs, [[1.0, 0.5]; 4]);
    assert_eq!(mesh.colors, [[1.0, 0.0, 0.0, 1.0]; 4]);
    assert_eq!(mesh.normals[0][2], 1.0);

    let structure = nif_structure(&bytes).unwrap();
    assert_eq!(structure["blocks"][1]["children"][0], 2);
    let fields = &structure["blocks"][2]["fields"];
    assert_eq!(fields["numPartitions"], 2);
    assert_eq!(fields["numVertices"], 4);
    assert_eq!(fields["numTriangles"], 2);
}

#[test]
fn a_dynamic_shape_has_its_own_positions() {
    let mut shape = shape(1, DYNAMIC_DESC, 2, 4).i32(&[0, 0, 4 * 16]);
    for i in 0..4 {
        shape = shape.f32(&[0.0, 5.0 + i as f32, 0.0, 0.0]);
    }
    let partition = skin_partition(DYNAMIC_DESC, 12);
    let bytes = nif(&skinned("BSDynamicTriShape", shape, partition), 100);
    // Face parts are not moved by their own transform.
    let mesh = only_mesh(&bytes, 0.0);
    assert_eq!(mesh.indices, [0, 1, 2, 1, 3, 2]);
    assert_eq!(mesh.positions[3], [0.0, 8.0, 0.0]);
    assert_eq!(mesh.uvs.len(), 4);
}

#[test]
fn a_lod_shape_is_read_like_any_other() {
    let shape = vertices(shape(NONE, VERTEX_DESC, 1, 3).i32(&[3 * 28 + 6]), 3, true)
        .u16(&[0, 1, 2])
        .i32(&[0, 1, 0, 0]); // particle data, LOD sizes
    let mesh = only_mesh(&nif(&[("BSMeshLODTriShape", shape)], 100), 10.0);
    assert_eq!(mesh.indices, [0, 1, 2]);
    assert_eq!(mesh.positions[2], [2.0, 0.0, 0.0]);
}

#[test]
fn a_shape_without_a_shader_is_not_drawn() {
    let drawn = |shaders: [i32; 2]| {
        let blocks = [
            ("NiNode", parent_of_two()),
            ("BSTriShape", triangle(1.0, shaders[0])),
            ("BSTriShape", triangle(2.0, shaders[1])),
            shader(),
        ];
        let scene = parse_nif(&nif(&blocks, 100)).unwrap();
        let drawn = scene.meshes.iter().map(|m| m.transform[3][0]);
        drawn.collect::<Vec<_>>()
    };
    assert_eq!(drawn([3, 3]), [1.0, 2.0]);
    assert_eq!(drawn([NONE, 3]), [2.0]);
    // Rather show everything than nothing.
    assert_eq!(drawn([NONE, NONE]), [1.0, 2.0]);
}

#[test]
fn a_switch_shows_one_child() {
    let switch = |node_type, index| {
        let node = parent_of_two().u16(&[3]).i32(&[index]);
        let blocks = [
            (node_type, node),
            ("BSTriShape", triangle(1.0, 3)),
            ("BSTriShape", triangle(2.0, 3)),
            shader(),
        ];
        let scene = parse_nif(&nif(&blocks, 100)).unwrap();
        let shown = scene.meshes.iter().map(|m| m.transform[3][0]);
        shown.collect::<Vec<_>>()
    };
    assert_eq!(switch("NiSwitchNode", 0), [1.0]);
    assert_eq!(switch("NiSwitchNode", 1), [2.0]);
    // Rather show everything than nothing.
    assert_eq!(switch("NiSwitchNode", NONE), [1.0, 2.0]);
    assert_eq!(switch("NiLODNode", 1), [1.0]);
}

#[test]
fn damaged_skins_do_not_panic_or_reach_the_renderer() {
    let shape = |skin| shape(skin, VERTEX_DESC, 2, 4).i32(&[0, 0]);
    let whole = skin_partition(VERTEX_DESC, 28);
    let empty = |bytes: &[u8]| {
        parse_nif(bytes)
            .unwrap()
            .meshes
            .iter()
            .all(|m| match &m.geometry {
                Geometry::Embedded(mesh) => mesh.indices.is_empty(),
                Geometry::External { .. } => false,
            })
    };
    // Missing, wrong-type and out-of-range references.
    for skin in [NONE, 0, 2, 99] {
        let blocks = skinned("BSTriShape", shape(skin), whole.clone());
        assert!(empty(&nif(&blocks, 100)));
    }
    // Cut short anywhere.
    for length in 0..whole.0.len() {
        let cut = Out(whole.0[..length].to_vec());
        assert!(empty(&nif(&skinned("BSTriShape", shape(1), cut), 100)));
    }
    // A size far beyond the file.
    let mut huge = whole.clone();
    huge.0[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(empty(&nif(&skinned("BSTriShape", shape(1), huge), 100)));
    // A triangle with a vertex that does not exist.
    let mut wrong = whole.clone();
    let end = wrong.0.len();
    wrong.0[end - 2..].copy_from_slice(&9u16.to_le_bytes());
    let blocks = skinned("BSTriShape", shape(1), wrong);
    assert!(parse_nif(&nif(&blocks, 100)).unwrap().meshes.is_empty());
}
