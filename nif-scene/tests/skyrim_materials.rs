//! Generated Skyrim and Fallout 4-style shaders and materials; no proprietary
//! fixture is needed.
use std::collections::HashMap;

use nif_scene::load_session::LoadSession;
use nif_scene::nif::{nif_structure, parse_nif, Falloff, MaterialInfo, Unlit};
use nif_scene::nif_to_scene;

const NONE: i32 = -1;
const STREAMS: [i32; 3] = [83, 100, 130];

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

/// NiTriShape and its data: one triangle, drawn with block 2.
fn triangle() -> [(&'static str, Out); 2] {
    let shape = out()
        .i32(&[NONE, 0, NONE, 14])
        .f32(&[0.0; 3])
        .f32(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0])
        .i32(&[NONE, 1, NONE]) // collision, data, skin
        .i32(&[0, NONE])
        .u8(&[0])
        .i32(&[2, NONE]);
    let data = out()
        .i32(&[0])
        .u16(&[3])
        .u8(&[0, 0, 1])
        .f32(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])
        .u16(&[0])
        .i32(&[0]) // material CRC
        .u8(&[0])
        .f32(&[0.0; 4])
        .u8(&[0])
        .u16(&[0])
        .i32(&[NONE])
        .u16(&[1])
        .i32(&[3])
        .u8(&[1])
        .u16(&[0, 1, 2, 0]);
    [("NiTriShape", shape), ("NiTriShapeData", data)]
}

fn lit(bs_version: i32, clamp_mode: i32) -> Vec<(&'static str, Out)> {
    let mut shader = out()
        .i32(&[0]) // shader type, which comes before the name
        .i32(&[0, 0, NONE])
        .i32(&[0x8, 1])
        .f32(&[0.0, 0.0, 1.0, 1.0])
        .i32(&[3])
        .f32(&[0.0, 0.0, 0.0, 1.0]);
    if bs_version == 130 {
        shader = shader.i32(&[NONE]);
    }
    let textures = out()
        .i32(&[2])
        .string("Textures\\Own_d.dds")
        .string("Textures\\Own_n.dds");
    let mut blocks = triangle().to_vec();
    blocks.push(("BSLightingShaderProperty", shader.i32(&[clamp_mode])));
    blocks.push(("BSShaderTextureSet", textures));
    blocks
}

fn effect() -> Vec<(&'static str, Out)> {
    let shader = out()
        .i32(&[0, 0, NONE])
        .i32(&[0x48, 0])
        .f32(&[0.0, 0.0, 1.0, 1.0])
        .string("Textures\\Effects\\Glow.dds")
        .u8(&[1, 255, 0, 0])
        .f32(&[0.9, 0.2, 1.0, 0.0])
        .f32(&[0.5, 0.25, 1.0, 0.75, 2.0]);
    let mut blocks = triangle().to_vec();
    blocks.push(("BSEffectShaderProperty", shader));
    blocks
}

/// `name` is that of the shader.
fn nif(blocks: &[(&str, Out)], bs_version: i32, name: &str) -> Vec<u8> {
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
    file = file.i32(&[1, name.len() as i32]).string(name).i32(&[0]);
    for (_, block) in blocks {
        file = file.u8(&block.0);
    }
    file.i32(&[1, 0]).0
}

fn material(bytes: &[u8]) -> MaterialInfo {
    parse_nif(bytes).unwrap().meshes.remove(0).material
}

/// A version 2 `.bgsm` with a colour and a normal map.
fn bgsm(textures: [&str; 2]) -> Vec<u8> {
    let mut file = out().u8(b"BGSM").i32(&[2]);
    file.0.resize(63, 0);
    for texture in textures {
        file = file.string(&format!("{}\0", texture));
    }
    file.0
}

#[test]
fn texture_sets_are_used_from_skyrim_to_fallout_4() {
    for version in STREAMS {
        let m = material(&nif(&lit(version, 2), version, ""));
        assert_eq!(m.diffuse.as_deref(), Some("textures/own_d.dds"));
        assert_eq!(m.normal.as_deref(), Some("textures/own_n.dds"));
        assert_eq!(m.wrap, [true, false]);
        assert!(m.vertex_alpha && m.depth_write);
        assert_eq!((m.mat_path, m.unlit), (None, None));
    }
}

#[test]
fn effect_shaders_are_unlit_with_their_own_colour() {
    for version in STREAMS {
        let bytes = nif(&effect(), version, "");
        let m = material(&bytes);
        assert_eq!(m.diffuse.as_deref(), Some("textures/effects/glow.dds"));
        assert_eq!(m.wrap, [false, true]);
        assert_eq!(m.alpha, 0.75);
        let falloff = Falloff {
            start: 0.9,
            stop: 0.2,
            start_opacity: 1.0,
            stop_opacity: 0.0,
        };
        let unlit = Unlit {
            tint: [1.0, 0.5, 2.0],
            falloff: Some(falloff),
        };
        assert_eq!(m.unlit, Some(unlit));

        let structure = nif_structure(&bytes).unwrap();
        let fields = &structure["blocks"][2]["fields"];
        assert_eq!(fields["texture"], "Textures\\Effects\\Glow.dds");
        assert_eq!(fields["baseColorScale"], 2.0);
    }
}

#[test]
fn a_truncated_effect_shader_is_skipped() {
    let whole = effect();
    for length in 0..whole[2].1 .0.len() {
        let mut cut = whole.clone();
        cut[2].1 .0.truncate(length);
        assert_eq!(material(&nif(&cut, 100, "")).diffuse, None);
    }
}

#[test]
fn fallout_4_materials_lead_to_their_textures() {
    let bytes = nif(&lit(130, 3), 130, "Materials\\Props\\Clock.BGSM");
    let path = "materials/props/clock.bgsm";
    assert_eq!(material(&bytes).mat_path.as_deref(), Some(path));

    let (mut session, required) = LoadSession::begin("clock", &bytes).unwrap();
    assert!(required.contains(&path.to_string()));
    let file = bgsm(["Props\\Clock_d.dds", "Props\\Clock_n.dds"]);
    session.file_begin(path, file.len());
    session.file_chunk(path, &file).unwrap();
    session.file_end(path).unwrap();
    let pending = session.pending();
    assert!(pending.contains(&"textures/props/clock_d.dds".to_string()));
    assert!(pending.contains(&"textures/props/clock_n.dds".to_string()));
}

#[test]
fn a_missing_material_falls_back_to_the_texture_set() {
    let bytes = nif(&lit(130, 3), 130, "Materials\\Props\\Clock.BGSM");
    // Textures are not supplied, so the diagnostics say which were wanted.
    let wanted = |files: HashMap<String, Vec<u8>>| {
        nif_to_scene(&bytes, &files).unwrap().diagnostics.join("\n")
    };
    let missing = wanted(HashMap::new());
    assert!(missing.contains("material file not found: materials/props/clock.bgsm"));
    assert!(missing.contains("texture not found: textures/own_d.dds"));

    let file = bgsm(["Clock_d.dds", "Clock_n.dds"]);
    let found = wanted(HashMap::from([(
        "materials/props/clock.bgsm".to_string(),
        file,
    )]));
    assert!(found.contains("texture not found: textures/clock_d.dds"));
    assert!(!found.contains("own_d"));
}
