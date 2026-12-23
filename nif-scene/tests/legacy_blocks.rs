//! Generated Fallout 3-style NIFs with geometry, node, material, texturing, animation and
//! collision blocks; no proprietary fixture is needed.
use nif_scene::nif::{nif_structure, parse_nif, Falloff, Geometry, MaterialInfo, NifScene, Unlit};
use serde_json::{json, Value};

const NONE: i32 = -1;

/// Little-endian block writer.
#[derive(Default, Clone)]
struct Out(Vec<u8>);

impl Out {
    fn u8(mut self, values: &[u8]) -> Self {
        self.0.extend(values);
        self
    }
    fn u16(mut self, value: u16) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }
    fn i32(mut self, values: &[i32]) -> Self {
        for value in values {
            self.0.extend(value.to_le_bytes());
        }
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
    /// Name, no extra data, controller.
    fn net(self, name: i32, controller: i32) -> Self {
        self.i32(&[name, 0, controller])
    }
    /// NiTimeController and interpolator ref.
    fn controller(self, target: i32, interpolator: i32) -> Self {
        self.i32(&[NONE])
            .u16(0x8)
            .f32(&[1.0, 0.0, 0.0, 2.5])
            .i32(&[target, interpolator])
    }
}

fn out() -> Out {
    Out::default()
}

fn blocks() -> Vec<(&'static str, Out)> {
    vec![
        (
            "NiTriStrips",
            out()
                .net(0, 5)
                .i32(&[14])
                .f32(&[0.0, 0.0, 0.0])
                .f32(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0])
                .f32(&[1.0])
                .i32(&[2, 2, 3]) // material and texturing properties
                .i32(&[8, 1, NONE]) // collision, data, skin
                .i32(&[0, NONE])
                .u8(&[0]),
        ),
        (
            "NiTriStripsData",
            out()
                .i32(&[0])
                .u16(3)
                .u8(&[0, 0, 1])
                .f32(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])
                .u16(0)
                .u8(&[0])
                .u8(&[0; 16])
                .u8(&[0])
                .u16(0)
                .i32(&[NONE])
                .u16(1)
                .u16(1)
                .u16(3)
                .u8(&[1])
                .u16(0)
                .u16(1)
                .u16(2),
        ),
        (
            "NiMaterialProperty",
            out()
                .net(1, NONE)
                .f32(&[0.5, 0.25, 0.125]) // specular
                .f32(&[1.0, 0.0, 0.5]) // emissive
                .f32(&[60.0, 0.75, 2.0]), // glossiness, alpha, emissive multiplier
        ),
        (
            "NiTexturingProperty",
            out()
                .net(NONE, 9)
                .u16(0)
                .i32(&[7])
                .u8(&[1]) // base, with a transform
                .i32(&[4])
                .u16(0)
                .u8(&[1])
                .f32(&[0.5, 0.0, 1.0, 2.0, 0.0])
                .i32(&[1])
                .f32(&[0.5, 0.5])
                .u8(&[0, 0, 0, 0]) // dark, detail, gloss, glow
                .u8(&[1]) // bump
                .i32(&[NONE])
                .u16(0)
                .u8(&[0])
                .f32(&[1.0, 0.0, 1.0, 0.0, 0.0, 1.0])
                .u8(&[0]) // normal
                .i32(&[0]),
        ),
        (
            "NiSourceTexture",
            out()
                .net(NONE, NONE)
                .u8(&[1])
                .i32(&[2, NONE])
                .i32(&[5, 1, 3])
                .u8(&[1, 1, 0]),
        ),
        ("NiVisController", out().controller(0, 6)),
        ("NiBoolInterpolator", out().u8(&[1]).i32(&[7])),
        (
            "NiBoolData",
            out().i32(&[2, 5]).f32(&[0.0]).u8(&[1]).f32(&[1.5]).u8(&[0]),
        ),
        ("bhkCollisionObject", out().i32(&[0]).u16(1).i32(&[12])),
        (
            "NiTextureTransformController",
            out().controller(3, 10).u8(&[0]).i32(&[0, 1]),
        ),
        ("NiFloatInterpolator", out().f32(&[0.5]).i32(&[11])),
        (
            "NiFloatData",
            out()
                .i32(&[2, 2])
                .f32(&[0.0, 1.0, 2.0, 3.0])
                .f32(&[4.0, 5.0, 6.0, 7.0]),
        ),
        (
            "bhkRigidBody",
            out()
                .i32(&[13])
                .u8(&[4, 0])
                .u16(9)
                .u8(&[0; 20])
                .u8(&[1, 0, 0, 0])
                .u8(&[0; 12])
                .u8(&[1, 0, 0, 0, 0, 0, 0, 0])
                .f32(&[1.0, 2.0, 3.0, 0.0]) // translation
                .f32(&[0.0, 0.0, 0.0, 1.0]) // rotation
                .f32(&[0.0; 8]) // velocities
                .f32(&[0.0; 12]) // inertia
                .f32(&[0.0; 4]) // centre
                .f32(&[12.5, 0.1, 0.05, 0.3, 0.4, 104.0, 31.0, 0.15])
                .u8(&[7, 1, 1, 1])
                .u8(&[0; 12])
                .i32(&[0]) // constraints
                .i32(&[1]),
        ),
        (
            "bhkConvexVerticesShape",
            out()
                .i32(&[5])
                .f32(&[0.05])
                .u8(&[0; 24])
                .i32(&[1])
                .f32(&[1.0, 2.0, 3.0, 0.0])
                .i32(&[1])
                .f32(&[0.0, 0.0, 1.0, -3.0]),
        ),
    ]
}

fn nif(blocks: &[(&str, Out)]) -> Vec<u8> {
    nif_version(blocks, 34)
}

fn nif_version(blocks: &[(&str, Out)], bs_version: i32) -> Vec<u8> {
    let strings = ["mesh", "metal", "Textures\\Effects\\Glow.dds"];
    let mut file = out()
        .u8(b"Gamebryo File Format, Version 20.2.0.7\n")
        .i32(&[0x14020007])
        .u8(&[1])
        .i32(&[11, blocks.len() as i32, bs_version])
        .u8(&[1, 0, 1, 0, 1, 0])
        .u16(blocks.len() as u16);
    for (name, _) in blocks {
        file = file.string(name);
    }
    for index in 0..blocks.len() {
        file = file.u16(index as u16);
    }
    for (_, block) in blocks {
        file = file.i32(&[block.0.len() as i32]);
    }
    file = file.i32(&[strings.len() as i32, 25]);
    for string in strings {
        file = file.string(string);
    }
    file = file.i32(&[0]);
    for (_, block) in blocks {
        file = file.u8(&block.0);
    }
    file.i32(&[1, 0]).0
}

fn fields(structure: &Value, index: usize) -> &Value {
    &structure["blocks"][index]["fields"]
}

#[test]
fn every_block_is_decoded_and_reachable_from_the_root() {
    let structure = nif_structure(&nif(&blocks())).unwrap();
    let count = structure["numBlocks"].as_u64().unwrap() as usize;
    let mut seen = vec![false; count];
    let mut stack = vec![0];
    while let Some(index) = stack.pop() {
        if !std::mem::replace(&mut seen[index], true) {
            let children = structure["blocks"][index]["children"].as_array().unwrap();
            stack.extend(children.iter().map(|c| c.as_u64().unwrap() as usize));
        }
    }
    for (index, seen) in seen.iter().enumerate() {
        let block = &structure["blocks"][index];
        assert!(seen, "{} is unreferenced", block["type"]);
        assert!(
            block["fields"]["skipped"].is_null(),
            "{} skipped",
            block["type"]
        );
    }
}

#[test]
fn fields_have_the_written_values() {
    let s = nif_structure(&nif(&blocks())).unwrap();
    assert_eq!(s["blocks"][2]["name"], "metal");
    assert_eq!(fields(&s, 2)["specularColor"], json!([0.5, 0.25, 0.125]));
    assert_eq!(fields(&s, 2)["emissiveColor"], json!([1.0, 0.0, 0.5]));
    assert_eq!(fields(&s, 2)["glossiness"], 60.0);
    assert_eq!(fields(&s, 2)["alpha"], 0.75);
    assert_eq!(fields(&s, 2)["emissiveMult"], 2.0);

    let textures = &fields(&s, 3)["textures"];
    assert_eq!(textures.as_array().unwrap().len(), 2);
    assert_eq!(textures[0]["slot"], "base");
    assert_eq!(textures[0]["transform"]["scale"], json!([1.0, 2.0]));
    assert_eq!(textures[1]["slot"], "bump");

    assert_eq!(fields(&s, 5)["stopTime"], 2.5);
    assert_eq!(fields(&s, 6)["value"], true);
    assert_eq!(fields(&s, 7)["interpolation"], "constant");
    assert_eq!(
        fields(&s, 7)["keys"][1],
        json!({ "time": 1.5, "value": 0.0 })
    );
    assert_eq!(fields(&s, 9)["textureSlot"], "base");
    assert_eq!(fields(&s, 9)["operation"], "translateV");
    assert_eq!(
        fields(&s, 11)["keys"][1],
        json!({ "time": 4.0, "value": 5.0, "forward": 6.0, "backward": 7.0 })
    );

    assert_eq!(fields(&s, 12)["layer"], 4);
    assert_eq!(fields(&s, 12)["group"], 9);
    assert_eq!(fields(&s, 12)["translation"], json!([1.0, 2.0, 3.0, 0.0]));
    assert_eq!(fields(&s, 12)["mass"], 12.5);
    assert_eq!(fields(&s, 12)["motionSystem"], "fixed");
    assert_eq!(fields(&s, 12)["bodyFlags"], 1);
    assert_eq!(fields(&s, 13)["vertices"], json!([[1.0, 2.0, 3.0, 0.0]]));
    assert_eq!(fields(&s, 13)["planes"], json!([[0.0, 0.0, 1.0, -3.0]]));
}

#[test]
fn the_base_texture_is_used_without_a_texture_set() {
    let scene = parse_nif(&nif(&blocks())).unwrap();
    assert_eq!(
        scene.meshes[0].material.diffuse.as_deref(),
        Some("textures/effects/glow.dds")
    );
}

#[test]
fn truncated_blocks_are_skipped_and_the_rest_still_load() {
    for index in 2..blocks().len() {
        let mut blocks = blocks();
        blocks[index].1 .0.pop();
        let bytes = nif(&blocks);
        let structure = nif_structure(&bytes).unwrap();
        for i in 0..blocks.len() {
            let skipped = fields(&structure, i)["skipped"] == true;
            assert_eq!(skipped, i == index, "{} cut short", blocks[index].0);
        }
        assert_eq!(parse_nif(&bytes).unwrap().meshes.len(), 1);
    }
}

#[test]
fn bad_counts_and_refs_do_not_panic() {
    let mut huge = blocks();
    huge[11].1 = out().i32(&[NONE, 1]).f32(&[0.0, 0.0]);
    assert_eq!(
        fields(&nif_structure(&nif(&huge)).unwrap(), 11)["skipped"],
        true
    );

    for texture in [NONE, 0, 99] {
        let mut wrong = blocks();
        let base = 12 + 2 + 4 + 1;
        wrong[3].1 .0[base..base + 4].copy_from_slice(&texture.to_le_bytes());
        let scene = parse_nif(&nif(&wrong)).unwrap();
        assert_eq!(scene.meshes[0].material.diffuse, None);
    }
}

const SHOWN: i32 = 14;
const HIDDEN: i32 = 15;

/// NiAVObject at height `z`.
fn av(flags: i32, z: f32) -> Out {
    out()
        .net(0, NONE)
        .i32(&[flags])
        .f32(&[0.0, 0.0, z])
        .f32(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0])
        .f32(&[1.0])
        .i32(&[0, NONE]) // properties, collision
}

fn node(flags: i32, z: f32, children: &[i32]) -> Out {
    av(flags, z)
        .i32(&[children.len() as i32])
        .i32(children)
        .i32(&[0]) // effects
}

fn shape(flags: i32, z: f32, data: i32) -> Out {
    av(flags, z)
        .i32(&[data, NONE])
        .i32(&[0, NONE]) // materials
        .u8(&[0])
}

fn shape_data(triangles: &[u16]) -> Out {
    let mut data = out()
        .i32(&[0])
        .u16(4)
        .u8(&[0, 0, 1])
        .f32(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0])
        .u16(1) // one UV set
        .u8(&[0])
        .u8(&[0; 16])
        .u8(&[0])
        .f32(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0])
        .u16(0)
        .i32(&[NONE])
        .u16(triangles.len() as u16 / 3)
        .i32(&[triangles.len() as i32])
        .u8(&[1]);
    for &index in triangles {
        data = data.u16(index);
    }
    data.u16(1).u16(2).u16(0).u16(1) // a match group of two vertices
}

fn heights(scene: &NifScene) -> Vec<f32> {
    scene
        .meshes
        .iter()
        .map(|mesh| mesh.transform[3][2])
        .collect()
}

#[test]
fn a_triangle_list_keeps_its_order_and_attributes() {
    let scene = parse_nif(&nif(&[
        ("NiNode", node(SHOWN, 1.0, &[1])),
        ("NiTriShape", shape(SHOWN, 2.0, 2)),
        ("NiTriShapeData", shape_data(&[0, 1, 2, 2, 1, 3])),
    ]))
    .unwrap();
    assert_eq!(heights(&scene), [3.0]);
    let Geometry::Embedded(mesh) = &scene.meshes[0].geometry else {
        panic!("not embedded")
    };
    assert_eq!(mesh.indices, [0, 1, 2, 2, 1, 3]);
    assert_eq!(mesh.positions[3], [1.0, 1.0, 0.0]);
    assert_eq!(mesh.uvs[2], [0.0, 1.0]);
}

#[test]
fn a_triangle_list_with_a_bad_index_is_not_drawn() {
    let scene = parse_nif(&nif(&[
        ("NiTriShape", shape(SHOWN, 0.0, 1)),
        ("NiTriShapeData", shape_data(&[0, 1, 4])),
    ]))
    .unwrap();
    assert!(scene.meshes.is_empty());
}

#[test]
fn segments_are_listed_and_the_whole_shape_is_drawn() {
    let segments = |shape: Out| shape.i32(&[1]).u8(&[2]).i32(&[3, 1]);
    let file = nif(&[
        ("BSSegmentedTriShape", segments(shape(SHOWN, 0.0, 1))),
        ("NiTriShapeData", shape_data(&[0, 1, 2, 2, 1, 3])),
    ]);
    assert_eq!(parse_nif(&file).unwrap().meshes.len(), 1);
    let s = nif_structure(&file).unwrap();
    assert_eq!(
        fields(&s, 0)["segments"],
        json!([{ "flags": 2, "startIndex": 3, "numTriangles": 1 }])
    );
    assert_eq!(fields(&s, 1)["numTriangles"], 2);
}

#[test]
fn hidden_meshes_and_damage_stages_are_not_drawn() {
    let files = |shown: i32| {
        nif(&[
            ("NiNode", node(SHOWN, 0.0, &[1, 2, 3, 5])),
            ("NiTriShape", shape(shown, 1.0, 4)),
            ("NiTriShape", shape(HIDDEN, 2.0, 4)),
            // Billboard mode after the node fields.
            ("NiBillboardNode", node(shown, 0.0, &[6]).u16(0)),
            ("NiTriShapeData", shape_data(&[0, 1, 2])),
            // Damage stages 1 to 3, now 0.
            ("BSDamageStage", node(HIDDEN, 0.0, &[7]).u8(&[1, 3, 0])),
            ("NiTriShape", shape(SHOWN, 3.0, 4)),
            ("NiTriShape", shape(SHOWN, 4.0, 4)),
        ])
    };
    assert_eq!(heights(&parse_nif(&files(SHOWN)).unwrap()), [1.0, 3.0]);
    // Nothing would be left, so draw the hidden ones.
    let all = parse_nif(&files(HIDDEN)).unwrap();
    assert_eq!(heights(&all), [1.0, 2.0, 3.0, 4.0]);
}

#[test]
fn early_streams_have_16_bit_object_flags() {
    let mut block = shape(SHOWN, 5.0, 1);
    block.0.drain(14..16);
    let file = [
        ("NiTriShape", block),
        ("NiTriShapeData", shape_data(&[0, 1, 2])),
    ];
    let scene = parse_nif(&nif_version(&file, 21)).unwrap();
    assert_eq!(heights(&scene), [5.0]);
}

/// Shape with an alpha, a material and an unlit shader property.
fn effect(alpha_flags: u16, flags: [i32; 2], emissive: [f32; 3]) -> Vec<(&'static str, Out)> {
    vec![
        (
            "NiTriShape",
            out()
                .net(0, NONE)
                .i32(&[SHOWN])
                .f32(&[0.0, 0.0, 0.0])
                .f32(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0])
                .f32(&[1.0])
                .i32(&[3, 2, 3, 4, NONE]) // properties, collision
                .i32(&[1, NONE])
                .i32(&[0, NONE]) // materials
                .u8(&[0]),
        ),
        ("NiTriShapeData", shape_data(&[0, 1, 2])),
        (
            "NiAlphaProperty",
            out().net(NONE, NONE).u16(alpha_flags).u8(&[100]),
        ),
        (
            "NiMaterialProperty",
            out()
                .net(1, NONE)
                .f32(&[0.0; 3])
                .f32(&emissive)
                .f32(&[10.0, 0.25, 2.0]), // glossiness, alpha, emissive multiplier
        ),
        (
            "BSShaderNoLightingProperty",
            out()
                .net(NONE, NONE)
                .u16(1)
                .i32(&[33])
                .i32(&flags)
                .f32(&[1.0])
                .i32(&[3])
                .string("Textures\\Effects\\Beam.dds")
                .f32(&[0.9, 0.2, 1.0, 0.0]),
        ),
    ]
}

fn effect_material(alpha_flags: u16, flags: [i32; 2], emissive: [f32; 3]) -> MaterialInfo {
    let mut scene = parse_nif(&nif(&effect(alpha_flags, flags, emissive))).unwrap();
    scene.meshes.remove(0).material
}

#[test]
fn an_unlit_shader_gives_texture_tint_opacity_and_blending() {
    // Blend source alpha with one; vertex alpha and falloff flags.
    let m = effect_material(0x100D, [0x48, 0], [0.5, 0.25, 0.0]);
    assert_eq!(m.diffuse.as_deref(), Some("textures/effects/beam.dds"));
    assert!(m.alpha_blend && !m.alpha_test);
    assert_eq!((m.src_blend, m.dst_blend, m.alpha), (6, 0, 0.25));
    assert!(m.vertex_alpha && !m.depth_write && !m.decal);
    let falloff = Falloff {
        start: 0.9,
        stop: 0.2,
        start_opacity: 1.0,
        stop_opacity: 0.0,
    };
    assert_eq!(
        m.unlit,
        Some(Unlit {
            tint: [1.0, 0.5, 0.0],
            falloff: Some(falloff)
        })
    );
}

#[test]
fn shader_and_alpha_flags_are_told_apart() {
    // Blend source alpha with its inverse, test "greater"; decal, depth write.
    let m = effect_material(0x12ED, [1 << 26, 1], [0.0; 3]);
    assert_eq!((m.src_blend, m.dst_blend), (6, 7));
    assert!(m.alpha_blend && m.alpha_test && m.depth_write && m.decal);
    assert_eq!(m.alpha_threshold, 100);
    assert!(!m.vertex_alpha);
    let unlit = m.unlit.unwrap();
    assert_eq!((unlit.tint, unlit.falloff), ([1.0; 3], None));

    // The "always" test function never discards.
    assert!(!effect_material(0x0200, [0, 0], [0.0; 3]).alpha_test);
}

#[test]
fn unlit_shader_fields_are_listed() {
    let blocks = effect(0x100D, [0x48, 1], [0.0; 3]);
    let s = nif_structure(&nif(&blocks)).unwrap();
    assert_eq!(fields(&s, 4)["shaderFlags1"], 0x48);
    assert_eq!(fields(&s, 4)["shaderFlags2"], 1);
    assert_eq!(fields(&s, 4)["texture"], "Textures\\Effects\\Beam.dds");
    assert_eq!(fields(&s, 4)["falloff"]["startOpacity"], 1.0);
}

#[test]
fn the_clamp_mode_says_which_way_textures_repeat() {
    let expected = [[false, false], [false, true], [true, false], [true, true]];
    for (mode, wrap) in expected.iter().enumerate() {
        let mut blocks = effect(0, [0, 0], [0.0; 3]);
        let clamp = 12 + 2 + 4 + 8 + 4;
        blocks[4].1 .0[clamp] = mode as u8;
        let file = nif(&blocks);
        assert_eq!(parse_nif(&file).unwrap().meshes[0].material.wrap, *wrap);
        let s = nif_structure(&file).unwrap();
        assert_eq!(fields(&s, 4)["textureClampMode"], mode);
    }
    // Without a shader, textures repeat.
    let scene = parse_nif(&nif(&blocks())).unwrap();
    assert_eq!(scene.meshes[0].material.wrap, [true, true]);
}
