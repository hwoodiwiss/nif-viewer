//! Raw NIF structure introspection: a JSON view of the block graph for
//! debugging / UI tree views. Reuses the block parser in `parser.rs`.

use serde_json::{json, Value};

use super::blocks::{InterpolatorValue, KeyGroup, RigidBody, TextureMap, TEXTURE_SLOTS};
use super::parser::{parse_blocks, AvFlags, AvObject, Block, GeoSource, ObjectNet, TriIndices};
use super::reader::NifError;

/// Parse a NIF and return a JSON description of its raw block structure.
///
/// Schema:
/// ```json
/// {
///   "headerString": "...", "version": "20.2.0.7", "bsVersion": 173,
///   "endian": 1, "userVersion": 12, "numBlocks": N,
///   "blocks": [ { "index", "type", "size", "name"?, "fields", "children" } ],
///   "roots": [0],
///   "strings": ["..."]
/// }
/// ```
/// Blocks the parser does not understand still appear with `index`/`type`/
/// `size` and `"fields": {"skipped": true}`. `children` lists block refs
/// (child nodes, extra data, controllers, shader/alpha/skin/texture-set refs)
/// so a UI can render the graph.
pub fn nif_structure(bytes: &[u8]) -> Result<Value, NifError> {
    let parsed = parse_blocks(bytes)?;
    let header = &parsed.header;

    let blocks: Vec<Value> = parsed
        .blocks
        .iter()
        .enumerate()
        .map(|(i, block)| {
            let type_name = header
                .block_types
                .get(header.block_type_index[i] as usize)
                .map(String::as_str)
                .unwrap_or("");
            let size = header.block_sizes.get(i).copied().unwrap_or(0);
            let (name, fields, children) = block_details(block);
            json!({
                "index": i,
                "type": type_name,
                "size": size,
                "name": name,
                "fields": fields,
                "children": children,
            })
        })
        .collect();

    let v = header.version;
    Ok(json!({
        "headerString": header.header_string,
        "version": format!(
            "{}.{}.{}.{}",
            (v >> 24) & 0xFF, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF
        ),
        "bsVersion": header.bs_version,
        "endian": header.endian,
        "userVersion": header.user_version,
        "numBlocks": header.num_blocks,
        "blocks": blocks,
        "roots": parsed.roots,
        "strings": header.strings,
    }))
}

/// Collect valid (>= 0) block refs into a children list.
fn push_refs(children: &mut Vec<i32>, refs: &[i32]) {
    children.extend(refs.iter().copied().filter(|&r| r >= 0));
}

fn net_children(net: &ObjectNet) -> Vec<i32> {
    let mut c = Vec::new();
    push_refs(&mut c, &net.extra_data);
    push_refs(&mut c, &[net.controller]);
    c
}

/// Refs owned directly by a `NiAVObject`: NiObjectNET's extra data/controller
/// plus its legacy properties list (bs_version <= 34 only) and collision ref.
fn av_children(av: &AvObject) -> Vec<i32> {
    let mut c = net_children(&av.net);
    push_refs(&mut c, &av.properties);
    push_refs(&mut c, &[av.collision]);
    c
}

fn av_fields(av: &AvObject) -> Value {
    json!({
        "name": av.net.name,
        "flags": av.flags.bits(),
        "hidden": av.flags.contains(AvFlags::HIDDEN),
        "translation": av.translation,
        "rotation": av.rotation,
        "scale": av.scale,
        "collisionRef": av.collision,
        "controllerRef": av.net.controller,
        "extraDataRefs": av.net.extra_data,
        "propertyRefs": av.properties,
    })
}

fn merge(base: Value, extra: Value) -> Value {
    let (Value::Object(mut a), Value::Object(b)) = (base, extra) else {
        unreachable!("merge called with non-objects");
    };
    a.extend(b);
    Value::Object(a)
}

/// Decode the BSTriShape vertex-desc attribute bits into human-readable flags.
fn decode_vertex_desc(desc: u64) -> Value {
    let attrs = (desc >> 44) & 0xFFF;
    json!({
        "hex": format!("0x{desc:016X}"),
        "strideDwords": desc & 0xF,
        "vertex": (attrs & 0x1) != 0,
        "uvs": (attrs & 0x2) != 0,
        "normals": (attrs & 0x8) != 0,
        "tangents": (attrs & 0x10) != 0,
        "colors": (attrs & 0x20) != 0,
        "skinned": (attrs & 0x40) != 0,
        "eyeData": (attrs & 0x100) != 0,
        "fullPrecision": (attrs & 0x400) != 0,
    })
}

/// `names[value]`, or the number itself when it is not a known value.
fn label(names: &[&str], value: u32) -> Value {
    match names.get(value as usize) {
        Some(name) => json!(name),
        None => json!(value),
    }
}

const TEXTURE_OPERATIONS: [&str; 5] = [
    "translateU",
    "translateV",
    "rotate",
    "scaleU",
    "scaleV",
];
const KEY_INTERPOLATIONS: [&str; 6] = ["none", "linear", "quadratic", "tbc", "xyzRotation", "constant"];
const MOTION_SYSTEMS: [&str; 10] = [
    "invalid",
    "dynamic",
    "sphereInertia",
    "sphereStabilized",
    "boxInertia",
    "boxStabilized",
    "keyframed",
    "fixed",
    "thinBox",
    "character",
];

fn texture_map_fields(map: &TextureMap) -> Value {
    json!({
        "slot": map.slot,
        "sourceRef": map.source,
        "flags": map.flags,
        "transform": map.transform.as_ref().map(|t| json!({
            "translation": t.translation,
            "scale": t.scale,
            "rotation": t.rotation,
            "method": t.method,
            "center": t.center,
        })),
    })
}

fn key_group_fields(group: &KeyGroup) -> Value {
    let keys: Vec<Value> = group
        .keys
        .iter()
        .map(|key| {
            let mut fields = json!({ "time": key.time, "value": key.value });
            if let Some([forward, backward]) = key.tangents {
                fields["forward"] = json!(forward);
                fields["backward"] = json!(backward);
            }
            if let Some(tbc) = key.tbc {
                fields["tensionBiasContinuity"] = json!(tbc);
            }
            fields
        })
        .collect();
    json!({
        "interpolation": label(&KEY_INTERPOLATIONS, group.interpolation),
        "numKeys": keys.len(),
        "keys": keys,
    })
}

fn rigid_body_fields(body: &RigidBody) -> Value {
    json!({
        "shapeRef": body.shape,
        "layer": body.layer,
        "filterFlags": body.filter_flags,
        "group": body.group,
        "collisionResponse": body.collision_response,
        "translation": body.translation,
        "rotation": body.rotation,
        "linearVelocity": body.linear_velocity,
        "angularVelocity": body.angular_velocity,
        "inertia": body.inertia,
        "center": body.center,
        "mass": body.mass,
        "linearDamping": body.linear_damping,
        "angularDamping": body.angular_damping,
        "friction": body.friction,
        "restitution": body.restitution,
        "maxLinearVelocity": body.max_linear_velocity,
        "maxAngularVelocity": body.max_angular_velocity,
        "penetrationDepth": body.penetration_depth,
        "motionSystem": label(&MOTION_SYSTEMS, body.motion_system.into()),
        "deactivator": body.deactivator,
        "solverDeactivation": body.solver_deactivation,
        "quality": body.quality,
        "constraintRefs": body.constraints,
        "bodyFlags": body.body_flags,
    })
}

/// Per-block (name, fields, children).
fn block_details(block: &Block) -> (Option<&str>, Value, Vec<i32>) {
    match block {
        Block::Node {
            av,
            children,
            shown_child,
        } => {
            let mut refs = av_children(av);
            push_refs(&mut refs, children);
            let mut fields = json!({ "childRefs": children });
            if let Some(index) = shown_child {
                fields["shownChild"] = json!(index);
            }
            (Some(av.name()), merge(av_fields(av), fields), refs)
        }
        Block::TriShape {
            av,
            skin,
            shader,
            alpha,
            vertex_desc,
            num_triangles,
            num_vertices,
            ..
        } => {
            let mut refs = av_children(av);
            push_refs(&mut refs, &[*skin, *shader, *alpha]);
            (
                Some(av.name()),
                merge(
                    av_fields(av),
                    json!({
                        "skinRef": skin,
                        "shaderRef": shader,
                        "alphaRef": alpha,
                        "vertexDesc": decode_vertex_desc(*vertex_desc),
                        "numTriangles": num_triangles,
                        "numVertices": num_vertices,
                    }),
                ),
                refs,
            )
        }
        Block::TriGeometry {
            av,
            data,
            skin,
            shader,
            alpha,
            segments,
        } => {
            let mut refs = av_children(av);
            push_refs(&mut refs, &[*data, *skin, *shader, *alpha]);
            let mut fields = merge(
                av_fields(av),
                json!({
                    "dataRef": data,
                    "skinRef": skin,
                    "shaderRef": shader,
                    "alphaRef": alpha,
                }),
            );
            if !segments.is_empty() {
                let segments = segments.iter().map(|s| {
                    json!({
                        "flags": s.flags,
                        "startIndex": s.start_index,
                        "numTriangles": s.num_triangles,
                    })
                });
                fields["segments"] = segments.collect();
            }
            (Some(av.name()), fields, refs)
        }
        Block::TriGeometryData {
            keep_flags,
            compress_flags,
            vertices,
            normals,
            vertex_colors,
            uv_sets,
            indices,
        } => {
            let mut fields = json!({
                "keepFlags": keep_flags.bits(),
                "compressFlags": compress_flags,
                "numVertices": vertices.len(),
                "numNormals": normals.len(),
                "numVertexColors": vertex_colors.len(),
                "numUvSets": uv_sets.len(),
            });
            match indices {
                TriIndices::Strips(strips) => fields["numStrips"] = json!(strips.len()),
                TriIndices::Triangles(triangles) => {
                    fields["numTriangles"] = json!(triangles.len());
                }
            }
            (None, fields, Vec::new())
        }
        Block::Geometry {
            av,
            skin,
            shader,
            alpha,
            lods,
            geo,
        } => {
            let mut refs = av_children(av);
            push_refs(&mut refs, &[*skin, *shader, *alpha]);
            let lods: Vec<Value> = lods
                .iter()
                .map(|l| {
                    json!({
                        "indicesSize": l.indices_count,
                        "numVerts": l.num_verts,
                        "flags": l.flags,
                        "meshPath": l.path,
                        "embedded": l.path.is_none(),
                    })
                })
                .collect();
            let geo_kind = match geo {
                GeoSource::Embedded(_) => "embedded",
                GeoSource::External { .. } => "external",
                GeoSource::None => "none",
            };
            (
                Some(av.name()),
                merge(
                    av_fields(av),
                    json!({
                        "skinRef": skin,
                        "shaderRef": shader,
                        "alphaRef": alpha,
                        "lods": lods,
                        "geometrySource": geo_kind,
                    }),
                ),
                refs,
            )
        }
        Block::SkinInstance { data, partition } => {
            let mut refs = Vec::new();
            push_refs(&mut refs, &[*data, *partition]);
            (
                None,
                json!({ "dataRef": data, "partitionRef": partition }),
                refs,
            )
        }
        Block::SkinPartition {
            num_partitions,
            mesh,
        } => (
            None,
            json!({
                "numPartitions": num_partitions,
                "numVertices": mesh.positions.len(),
                "numTriangles": mesh.indices.len() / 3,
            }),
            Vec::new(),
        ),
        Block::Shader {
            net,
            texture_set,
            flags,
            clamp_mode,
            effect,
        } => {
            let mut refs = net_children(net);
            push_refs(&mut refs, &[*texture_set]);
            let mut fields = json!({
                "name": net.name,
                "textureSetRef": texture_set,
                "controllerRef": net.controller,
                "extraDataRefs": net.extra_data,
            });
            if let Some([flags1, flags2]) = flags {
                fields["shaderFlags1"] = json!(flags1);
                fields["shaderFlags2"] = json!(flags2);
            }
            if let Some(clamp_mode) = clamp_mode {
                fields["textureClampMode"] = json!(clamp_mode);
            }
            if let Some(effect) = effect {
                fields["texture"] = json!(effect.texture);
                if let Some((color, scale)) = effect.base {
                    fields["baseColor"] = json!(color);
                    fields["baseColorScale"] = json!(scale);
                }
                if let Some(falloff) = effect.falloff {
                    fields["falloff"] = json!({
                        "start": falloff.start,
                        "stop": falloff.stop,
                        "startOpacity": falloff.start_opacity,
                        "stopOpacity": falloff.stop_opacity,
                    });
                }
            }
            (Some(net.name.as_str()), fields, refs)
        }
        Block::TextureSet { textures } => (None, json!({ "textures": textures }), Vec::new()),
        Block::Alpha {
            net,
            flags,
            threshold,
        } => (
            Some(net.name.as_str()),
            json!({
                "name": net.name,
                "flags": flags,
                "threshold": threshold,
                "alphaBlend": (flags & 0x1) != 0,
                "srcBlend": (flags >> 1) & 0xF,
                "dstBlend": (flags >> 5) & 0xF,
                "alphaTest": (flags & 0x200) != 0,
                "testFunc": (flags >> 10) & 0x7,
                "noSorter": (flags & 0x2000) != 0,
            }),
            net_children(net),
        ),
        Block::IntExtra { name, value } => (
            Some(name.as_str()),
            json!({ "name": name, "value": value }),
            Vec::new(),
        ),
        Block::Material(material) => {
            let mut fields = json!({
                "name": material.net.name,
                "specularColor": material.specular,
                "emissiveColor": material.emissive,
                "emissiveMult": material.emissive_mult,
                "glossiness": material.glossiness,
                "alpha": material.alpha,
            });
            if let Some([ambient, diffuse]) = material.ambient_diffuse {
                fields["ambientColor"] = json!(ambient);
                fields["diffuseColor"] = json!(diffuse);
            }
            (
                Some(material.net.name.as_str()),
                fields,
                net_children(&material.net),
            )
        }
        Block::Texturing(texturing) => {
            let mut refs = net_children(&texturing.net);
            for map in &texturing.textures {
                push_refs(&mut refs, &[map.source]);
            }
            let textures: Vec<Value> = texturing.textures.iter().map(texture_map_fields).collect();
            (
                Some(texturing.net.name.as_str()),
                json!({
                    "name": texturing.net.name,
                    "flags": texturing.flags,
                    "controllerRef": texturing.net.controller,
                    "textures": textures,
                }),
                refs,
            )
        }
        Block::SourceTexture(texture) => {
            let mut refs = net_children(&texture.net);
            push_refs(&mut refs, &[texture.pixel_data]);
            (
                Some(texture.file_name.as_str()),
                json!({
                    "name": texture.net.name,
                    "external": texture.external,
                    "fileName": texture.file_name,
                    "pixelDataRef": texture.pixel_data,
                    "pixelLayout": texture.pixel_layout,
                    "useMipmaps": texture.use_mipmaps,
                    "alphaFormat": texture.alpha_format,
                    "isStatic": texture.is_static,
                }),
                refs,
            )
        }
        Block::Controller(controller) => {
            let mut refs = Vec::new();
            push_refs(&mut refs, &[controller.interpolator, controller.next]);
            let mut fields = json!({
                "nextControllerRef": controller.next,
                "flags": controller.flags,
                "active": (controller.flags & 0x8) != 0,
                "frequency": controller.frequency,
                "phase": controller.phase,
                "startTime": controller.start_time,
                "stopTime": controller.stop_time,
                "targetRef": controller.target,
                "interpolatorRef": controller.interpolator,
            });
            if let Some(target) = &controller.texture_transform {
                fields["shaderMap"] = json!(target.shader_map);
                fields["textureSlot"] = label(&TEXTURE_SLOTS, target.slot);
                fields["operation"] = label(&TEXTURE_OPERATIONS, target.operation);
            }
            (None, fields, refs)
        }
        Block::Interpolator { value, data } => {
            let mut refs = Vec::new();
            push_refs(&mut refs, &[*data]);
            let value = match value {
                // 2 means "no value": only the keys apply.
                InterpolatorValue::Bool(value @ 0..=1) => json!(*value != 0),
                InterpolatorValue::Bool(value) => json!(value),
                InterpolatorValue::Float(value) => json!(value),
            };
            (None, json!({ "value": value, "dataRef": data }), refs)
        }
        Block::Keys(group) => (None, key_group_fields(group), Vec::new()),
        Block::Collision(collision) => {
            let mut refs = Vec::new();
            push_refs(&mut refs, &[collision.body]);
            (
                None,
                json!({
                    "targetRef": collision.target,
                    "flags": collision.flags,
                    "bodyRef": collision.body,
                }),
                refs,
            )
        }
        Block::RigidBody(body) => {
            let mut refs = Vec::new();
            push_refs(&mut refs, &[body.shape]);
            push_refs(&mut refs, &body.constraints);
            (None, rigid_body_fields(body), refs)
        }
        Block::ConvexVertices(shape) => (
            None,
            json!({
                "material": shape.material,
                "radius": shape.radius,
                "numVertices": shape.vertices.len(),
                "vertices": shape.vertices,
                "numPlanes": shape.planes.len(),
                "planes": shape.planes,
            }),
            Vec::new(),
        ),
        Block::Unknown => (None, json!({ "skipped": true }), Vec::new()),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::nif_structure;

    #[test]
    #[ignore = "requires NIF_STARFIELD_DATA_ROOT (extracted Starfield data folder)"]
    fn structure_of_sample_nif() {
        let path = crate::starfield_data_root().join("meshes/weapons/ar99/ar99.nif");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {}", path.display(), e));
        let v = nif_structure(&bytes).expect("nif_structure");

        let num_blocks = v["numBlocks"].as_u64().unwrap() as usize;
        let blocks = v["blocks"].as_array().unwrap();
        assert_eq!(num_blocks, blocks.len());

        // Root exists and is a valid block index.
        let roots = v["roots"].as_array().unwrap();
        assert!(!roots.is_empty());
        let root = roots[0].as_i64().unwrap();
        assert!(root >= 0 && (root as usize) < num_blocks);

        // At least one BSGeometry with an external meshPath.
        let has_geo_path = blocks.iter().any(|b| {
            b["type"] == "BSGeometry"
                && b["fields"]["lods"]
                    .as_array()
                    .is_some_and(|l| l.iter().any(|lod| lod["meshPath"].is_string()))
        });
        assert!(has_geo_path, "no BSGeometry block with a meshPath");

        // Skipped blocks still carry type + size.
        let skipped: Vec<_> = blocks
            .iter()
            .filter(|b| b["fields"]["skipped"] == true)
            .collect();
        assert!(!skipped.is_empty(), "expected some unparsed blocks");
        for b in skipped {
            assert!(b["type"].as_str().is_some_and(|t| !t.is_empty()));
            assert!(b["size"].as_u64().unwrap() > 0);
        }
    }
}
