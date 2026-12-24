//! CPU-side conversion of a parsed [`NifScene`] into Bevy meshes.
//!
//! Pure functions with no GPU dependency so the conversion can be unit tested.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::math::Vec3;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};

use crate::geometry::{compute_normals, generate_tangents, normalize_or};
use crate::nif::{Geometry, MaterialInfo, NifScene};

/// A converted mesh with world transform and Z-up → Y-up rotation baked in.
pub struct BuiltMesh {
    pub name: String,
    pub mesh: Mesh,
    /// Index into [`BuiltModel::materials`].
    pub material: usize,
}

/// CPU-side model: meshes plus deduplicated NIF material descriptors.
pub struct BuiltModel {
    pub meshes: Vec<BuiltMesh>,
    pub materials: Vec<MaterialInfo>,
    /// World-space bounds of all vertices.
    pub bounds: Aabb,
}

/// Rotate a Z-up vector into the renderer's Y-up space (-90 degrees about X).
fn z_up_to_y_up(v: [f32; 3]) -> [f32; 3] {
    [v[0], v[2], -v[1]]
}

fn transform_point(m: &[[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
    let v = transform_dir(m, p);
    [v[0] + m[3][0], v[1] + m[3][1], v[2] + m[3][2]]
}

fn transform_dir(m: &[[f32; 4]; 4], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[1][0] * v[1] + m[2][0] * v[2],
        m[0][1] * v[0] + m[1][1] * v[1] + m[2][1] * v[2],
        m[0][2] * v[0] + m[1][2] * v[1] + m[2][2] * v[2],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-8 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn finite<const N: usize>(values: &[[f32; N]]) -> bool {
    values.iter().all(|v| v.iter().all(|c| c.is_finite()))
}

/// Convert a parsed NIF scene into renderer-space meshes.
///
/// Positions are transformed by each instance's world transform, normals and
/// tangents by its linear part, and everything is rotated from Z-up into
/// Y-up. The result must be drawn with identity instance transforms. Mesh
/// instances whose geometry is still [`Geometry::External`] (unresolved) are
/// skipped with a warning. UVs, vertex colours and tangent handedness are
/// preserved; missing normals, tangents and colours are generated, so every
/// mesh has the attributes [`crate::materials::BethesdaMaterial`] needs.
///
/// Fails when nothing renderable remains or a mesh has out-of-range indices
/// or non-finite attributes.
pub fn build_model(scene: &NifScene) -> anyhow::Result<BuiltModel> {
    let mut meshes = Vec::new();
    let mut min = Vec3::INFINITY;
    let mut max = Vec3::NEG_INFINITY;
    let mut materials: Vec<MaterialInfo> = Vec::new();
    let mut material_index: HashMap<String, usize> = HashMap::new();
    for instance in &scene.meshes {
        let data = match &instance.geometry {
            Geometry::Embedded(d) => d,
            Geometry::External { path, .. } => {
                log::warn!(
                    "skipping mesh '{}': unresolved external geometry {}",
                    instance.name,
                    path
                );
                continue;
            }
        };
        if data.positions.is_empty() || data.indices.is_empty() {
            continue;
        }

        let m = &instance.transform;
        let n = data.positions.len();
        if data.indices.len() % 3 != 0 {
            anyhow::bail!(
                "mesh '{}' index count {} is not a multiple of 3",
                instance.name,
                data.indices.len()
            );
        }
        if let Some(index) = data.indices.iter().find(|&&i| i as usize >= n) {
            anyhow::bail!(
                "mesh '{}' index {} out of range for {} vertices",
                instance.name,
                index,
                n
            );
        }
        let has_normals = data.normals.len() == n;
        let has_tangents = has_normals && data.tangents.len() == n;

        let positions: Vec<[f32; 3]> = data
            .positions
            .iter()
            .map(|&p| z_up_to_y_up(transform_point(m, p)))
            .collect();

        let normals: Vec<[f32; 3]> = if has_normals {
            data.normals
                .iter()
                .map(|&v| normalize_or(z_up_to_y_up(transform_dir(m, v)), [0.0, 1.0, 0.0]))
                .collect()
        } else {
            compute_normals(&positions, &data.indices)
        };
        let uvs: Vec<[f32; 2]> = (0..n)
            .map(|i| data.uvs.get(i).copied().unwrap_or([0.0, 0.0]))
            .collect();
        let tangents: Vec<[f32; 4]> = if has_tangents {
            data.tangents
                .iter()
                .map(|t| {
                    let d = normalize(z_up_to_y_up(transform_dir(m, [t[0], t[1], t[2]])));
                    [d[0], d[1], d[2], if t[3] < 0.0 { -1.0 } else { 1.0 }]
                })
                .collect()
        } else {
            generate_tangents(&positions, &normals, &uvs, &data.indices)
        };
        let colors = if data.colors.len() == n {
            // Some of Skyrim's own meshes have NaN colours; draw them white.
            data.colors
                .iter()
                .map(|&c| if finite(&[c]) { c } else { [1.0; 4] })
                .collect()
        } else {
            vec![[1.0; 4]; n]
        };
        if !(finite(&positions)
            && finite(&normals)
            && finite(&uvs)
            && finite(&tangents)
            && finite(&colors))
        {
            anyhow::bail!("mesh '{}' contains non-finite values", instance.name);
        }
        for &p in &positions {
            min = min.min(p.into());
            max = max.max(p.into());
        }

        // Every field affects rendering, so meshes only share exact matches.
        let key = format!("{:?}", instance.material);
        let material = *material_index.entry(key).or_insert_with(|| {
            materials.push(instance.material.clone());
            materials.len() - 1
        });

        meshes.push(BuiltMesh {
            name: instance.name.clone(),
            mesh: Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::RENDER_WORLD,
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
            .with_inserted_indices(Indices::U32(data.indices.clone())),
            material,
        });
    }

    if meshes.is_empty() {
        anyhow::bail!("NIF contains no renderable meshes");
    }
    Ok(BuiltModel {
        meshes,
        materials,
        bounds: Aabb::from_min_max(min, max),
    })
}

/// Normalize a resource path: lowercase, forward slashes, and remove the
/// optional Data-root prefix used by some Creation Engine references.
pub fn normalize_path(path: &str) -> String {
    let mut normalized = path.to_lowercase().replace('\\', "/");
    while let Some(rest) = normalized.strip_prefix("data/") {
        normalized = rest.to_string();
    }
    normalized
}

/// Heuristic texture paths derived from a Starfield `.mat` path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureHintPaths {
    pub color: String,
    pub normal: String,
    pub rough: String,
    pub metal: String,
    pub ao: String,
    pub stem: String,
}

/// Derive heuristic texture paths from a Starfield `.mat` path, mirroring
/// `materials/<rel>/<stem>.mat` →
/// `textures/<rel>/<stem>_{color,normal,rough,metal,ao}.dds`.
///
/// Vanilla Starfield keeps materials in a binary cdb, so loose dumps often
/// lack `.mat` files entirely; the texture tree usually mirrors the material
/// tree, making this a useful fallback. All paths are normalized lowercase
/// with forward slashes.
pub fn material_texture_hints(mat_path: &str) -> TextureHintPaths {
    let norm = normalize_path(mat_path);
    // Strip the .mat (or any) extension.
    let no_ext = match norm.rfind('.') {
        Some(dot) if dot > norm.rfind('/').map_or(0, |s| s + 1) => &norm[..dot],
        _ => norm.as_str(),
    };
    // Mirror materials/ → textures/; otherwise keep the path as-is.
    let base = if let Some(rest) = no_ext.strip_prefix("materials/") {
        format!("textures/{rest}")
    } else {
        no_ext.to_string()
    };
    let stem = base.rsplit('/').next().unwrap_or(&base).to_string();
    TextureHintPaths {
        color: format!("{base}_color.dds"),
        normal: format!("{base}_normal.dds"),
        rough: format!("{base}_rough.dds"),
        metal: format!("{base}_metal.dds"),
        ao: format!("{base}_ao.dds"),
        stem,
    }
}

/// Look up `path` in `files`, trying the full normalized path first and then
/// just the filename (so loose file selections work).
pub fn lookup_file<'a>(files: &'a HashMap<String, Vec<u8>>, path: &str) -> Option<&'a Vec<u8>> {
    let norm = normalize_path(path);
    if let Some(bytes) = files.get(&norm) {
        return Some(bytes);
    }
    let filename = norm.rsplit('/').next().unwrap_or(&norm);
    files.get(filename)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    use crate::nif::{MeshData, NifMeshInstance};

    fn triangle(edit: impl FnOnce(&mut MeshData)) -> NifScene {
        let mut data = MeshData {
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            indices: vec![0, 1, 2],
            ..MeshData::default()
        };
        edit(&mut data);
        NifScene {
            meshes: vec![NifMeshInstance {
                name: "tri".into(),
                transform: [
                    [1.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                    [5.0, 0.0, 0.0, 1.0],
                ],
                geometry: Geometry::Embedded(data),
                material: MaterialInfo::default(),
            }],
        }
    }

    #[test]
    fn meshes_have_every_attribute_the_material_needs() {
        let built = build_model(&triangle(|_| {})).unwrap();
        for attribute in [
            Mesh::ATTRIBUTE_POSITION,
            Mesh::ATTRIBUTE_NORMAL,
            Mesh::ATTRIBUTE_UV_0,
            Mesh::ATTRIBUTE_TANGENT,
            Mesh::ATTRIBUTE_COLOR,
        ] {
            let values = built.meshes[0].mesh.attribute(attribute).unwrap();
            assert_eq!(values.len(), 3);
        }
        assert_eq!(built.bounds.min(), Vec3::new(5.0, 0.0, -1.0).into());
        assert_eq!(built.bounds.max(), Vec3::new(6.0, 0.0, 0.0).into());
    }

    #[test]
    fn non_finite_colours_become_white() {
        let built = build_model(&triangle(|m| {
            m.colors = vec![[0.5; 4], [f32::NAN, 0.0, 0.0, 1.0], [0.25; 4]];
        }))
        .unwrap();
        let Some(VertexAttributeValues::Float32x4(colors)) =
            built.meshes[0].mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("no colours")
        };
        assert_eq!(colors, &[[0.5; 4], [1.0; 4], [0.25; 4]]);
    }

    #[test]
    fn invalid_geometry_is_rejected() {
        let error = |edit: fn(&mut MeshData)| build_model(&triangle(edit)).err().unwrap();
        assert!(error(|m| m.indices[2] = 3)
            .to_string()
            .contains("out of range"));
        assert!(error(|m| m.indices.push(0))
            .to_string()
            .contains("multiple of 3"));
        assert!(error(|m| m.positions[1][0] = f32::NAN)
            .to_string()
            .contains("non-finite"));
        assert!(error(|m| m.indices.clear())
            .to_string()
            .contains("no renderable meshes"));
    }

    #[test]
    fn material_texture_hints_mirrors_materials_tree() {
        let h = material_texture_hints("Materials\\Weapons\\AR99\\AR99_Receiver.mat");
        assert_eq!(h.color, "textures/weapons/ar99/ar99_receiver_color.dds");
        assert_eq!(h.normal, "textures/weapons/ar99/ar99_receiver_normal.dds");
        assert_eq!(h.rough, "textures/weapons/ar99/ar99_receiver_rough.dds");
        assert_eq!(h.metal, "textures/weapons/ar99/ar99_receiver_metal.dds");
        assert_eq!(h.ao, "textures/weapons/ar99/ar99_receiver_ao.dds");
        assert_eq!(h.stem, "ar99_receiver");
    }

    #[test]
    fn material_texture_hints_without_materials_prefix() {
        let h = material_texture_hints("foo/bar/baz.mat");
        assert_eq!(h.color, "foo/bar/baz_color.dds");
        assert_eq!(h.normal, "foo/bar/baz_normal.dds");
        assert_eq!(h.stem, "baz");

        // No extension: still produces sensible hints.
        let h = material_texture_hints("materials/thing");
        assert_eq!(h.color, "textures/thing_color.dds");
        assert_eq!(h.stem, "thing");
    }

    #[test]
    fn lookup_falls_back_to_filename() {
        let mut files = HashMap::new();
        files.insert("hash.mesh".to_string(), vec![1u8]);
        files.insert("textures/foo_color.dds".to_string(), vec![2u8]);

        assert_eq!(
            lookup_file(&files, "geometries/ab/hash.mesh"),
            Some(&vec![1u8])
        );
        assert_eq!(
            lookup_file(&files, "Textures\\Foo_Color.DDS"),
            Some(&vec![2u8])
        );
        assert!(lookup_file(&files, "geometries/ab/missing.mesh").is_none());
    }

    #[test]
    fn normalize_strips_data_prefix() {
        assert_eq!(
            normalize_path("Data\\Textures\\Foo.DDS"),
            "textures/foo.dds"
        );
        assert_eq!(
            normalize_path("data/data/geometries/foo.mesh"),
            "geometries/foo.mesh"
        );
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod native_tests {
    use super::*;
    use crate::nif;
    use std::path::Path;

    fn load_scene(root: &Path, nif_rel: &str) -> nif::NifScene {
        let bytes = std::fs::read(root.join(nif_rel)).unwrap();
        let mut scene = nif::parse_nif(&bytes).unwrap();
        nif::resolve_external(&mut scene, &mut |path| std::fs::read(root.join(path)).ok()).unwrap();
        scene
    }

    #[test]
    #[ignore = "requires NIF_STARFIELD_DATA_ROOT (extracted Starfield data folder)"]
    fn builds_marker_north() {
        let root = crate::starfield_data_root();
        let scene = load_scene(&root, "meshes/marker_north.nif");
        assert!(!build_model(&scene).unwrap().meshes.is_empty());
    }

    #[test]
    #[ignore = "requires NIF_STARFIELD_DATA_ROOT (extracted Starfield data folder)"]
    fn builds_furniture_with_materials() {
        let root = crate::starfield_data_root();
        let scene = load_scene(&root, "meshes/furniture/sit_chairleatherlowback01.nif");
        let built = build_model(&scene).unwrap();

        // Verify .mat / .dds lookup logic against loose files on disk.
        let mut found_mat = 0usize;
        let mut found_dds = 0usize;
        for mat in &built.materials {
            let Some(mat_path) = &mat.mat_path else {
                continue;
            };
            let disk_path = root.join(mat_path);
            if !disk_path.exists() {
                eprintln!("note: .mat not present on disk: {}", mat_path);
                continue;
            }
            found_mat += 1;
            let mat_bytes = std::fs::read(&disk_path).unwrap();
            let (albedo, normal) = nif::extract_mat_textures(&mat_bytes);
            for tex in [albedo, normal].iter().flatten() {
                if root.join(tex).exists() {
                    found_dds += 1;
                } else {
                    eprintln!("note: dds referenced by .mat not on disk: {}", tex);
                }
            }
        }
        eprintln!(
            "materials: {}, .mat found on disk: {}, dds found: {}",
            built.materials.len(),
            found_mat,
            found_dds
        );
        // Missing .mat/.dds is acceptable — the renderer falls back to the
        // default material — but the scene itself must reference materials.
        assert!(!built.materials.is_empty());
    }

    #[test]
    #[ignore = "requires NIF_STARFIELD_DATA_ROOT (extracted Starfield data folder)"]
    fn decodes_sample_dds() {
        let root = crate::starfield_data_root();
        // Find a couple of real DDS files and decode their top mip.
        let mut decoded = 0usize;
        let mut stack = vec![root.join("textures")];
        'outer: while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("dds"))
                {
                    let bytes = std::fs::read(&path).unwrap();
                    let is_normal = path
                        .to_string_lossy()
                        .to_lowercase()
                        .ends_with("_normal.dds");
                    match crate::textures::decode_dds_rgba8(&bytes, is_normal) {
                        Ok(img) => {
                            assert_eq!(img.pixels.len(), (img.width * img.height * 4) as usize);
                            assert!(img.width > 0 && img.height > 0);
                            decoded += 1;
                        }
                        Err(e) => eprintln!("note: {} not decodable: {}", path.display(), e),
                    }
                    if decoded >= 4 {
                        break 'outer;
                    }
                }
            }
        }
        assert!(decoded > 0, "expected to decode at least one DDS");
    }
}
