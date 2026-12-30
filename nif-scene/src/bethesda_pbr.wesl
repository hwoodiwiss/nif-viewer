// Bethesda-style metal/rough Cook-Torrance GGX with the first directional
// light, constant ambient, a packed ORM texture and a Reinhard tone map.
//
// Lights are read unexposed: illuminance and ambient brightness are plain
// radiance multipliers. Inputs are interpolated per sample, so MSAA also
// anti-aliases shading.

import bevy_pbr::render::{
    forward_io::{Vertex, decompress_vertex},
    mesh_functions,
    mesh_view_bindings::{view, lights},
    view_transformations::position_world_to_clip,
};

struct BethesdaMaterial {
    base_color_factor: vec4<f32>,
    // Cosines of the start and stop angles, then the opacity at each.
    falloff: vec4<f32>,
    // 1.0 multiplies albedo by the vertex colour.
    vertex_color_weight: f32,
    // 1.0 multiplies opacity by the vertex colour alpha.
    vertex_alpha_weight: f32,
    // Draw only above this opacity; negative draws everywhere.
    alpha_threshold: f32,
    // 1.0 ignores lights and tone mapping.
    unlit: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: BethesdaMaterial;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var t_diffuse: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var s_diffuse: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var t_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var s_normal: sampler;
// R = ambient occlusion, G = roughness, B = metalness.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var t_orm: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var s_orm: sampler;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(perspective, sample) uv: vec2<f32>,
    @location(1) @interpolate(perspective, sample) color: vec4<f32>,
    @location(2) @interpolate(perspective, sample) world_tangent: vec3<f32>,
    @location(3) @interpolate(perspective, sample) world_bitangent: vec3<f32>,
    @location(4) @interpolate(perspective, sample) world_normal: vec3<f32>,
    // Vector to the camera, in tangent space.
    @location(5) @interpolate(perspective, sample) tangent_view: vec3<f32>,
}

@vertex
fn vertex(in: Vertex) -> Varyings {
    let v = decompress_vertex(in, in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(in.instance_index);
    let world_position =
        mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(v.position, 1.0));
    let normal = mesh_functions::mesh_normal_local_to_world(v.normal, in.instance_index);
    let tangent =
        mesh_functions::mesh_tangent_local_to_world(world_from_local, v.tangent, in.instance_index);
    let bitangent = cross(normal, tangent.xyz) * tangent.w;
    let to_camera = view.world_position - world_position.xyz;

    var out: Varyings;
    out.position = position_world_to_clip(world_position.xyz);
    out.uv = v.uv;
    out.color = v.color;
    out.world_tangent = tangent.xyz;
    out.world_bitangent = bitangent;
    out.world_normal = normal;
    out.tangent_view = vec3<f32>(
        dot(tangent.xyz, to_camera),
        dot(bitangent, to_camera),
        dot(normal, to_camera),
    );
    return out;
}

const PI: f32 = 3.14159265359;

// Trowbridge-Reitz GGX normal distribution.
fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / max(PI * d * d, 1e-6);
}

// Smith-Schlick geometry term.
fn geometry_smith(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    let g_v = n_dot_v / (n_dot_v * (1.0 - k) + k);
    let g_l = n_dot_l / (n_dot_l * (1.0 - k) + k);
    return g_v * g_l;
}

// Schlick Fresnel.
fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

// Opacity by the cosine of the viewing angle.
fn falloff_opacity(cos_view: f32) -> f32 {
    let f = material.falloff;
    let range = f.x - f.y;
    let t = clamp((cos_view - f.y) / select(range, 1e-4, abs(range) < 1e-4), 0.0, 1.0);
    return mix(f.w, f.z, t * t * (3.0 - 2.0 * t));
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4<f32> {
    let vertex_color = mix(
        vec4<f32>(1.0),
        in.color,
        vec4<f32>(vec3<f32>(material.vertex_color_weight), material.vertex_alpha_weight),
    );
    let diffuse = textureSample(t_diffuse, s_diffuse, in.uv);
    let albedo_sample = diffuse * material.base_color_factor * vertex_color;
    var normal_sample = textureSample(t_normal, s_normal, in.uv).xyz;
    // Two-channel normal maps have no blue. In others, zero would point
    // straight into the surface.
    if (normal_sample.z == 0.0) {
        let xy = normal_sample.xy * 2.0 - 1.0;
        normal_sample.z = sqrt(max(1.0 - dot(xy, xy), 0.0)) * 0.5 + 0.5;
    }
    let orm = textureSample(t_orm, s_orm, in.uv);

    var alpha = albedo_sample.a;
    if (material.unlit > 0.5) {
        alpha *= falloff_opacity(abs(in.tangent_view.z) / max(length(in.tangent_view), 1e-6));
    }
    if (alpha <= material.alpha_threshold) {
        discard;
    }
    // Texture alpha of a mesh that is not blended must not reach the canvas.
    @if(!BLENDED) {
        alpha = 1.0;
    }
    if (material.unlit > 0.5) {
        // The games multiply sRGB values, so the vertex colour is converted.
        let tint = pow(max(vertex_color.rgb, vec3<f32>(0.0)), vec3<f32>(2.2));
        return vec4<f32>(diffuse.rgb * material.base_color_factor.rgb * tint, alpha);
    }

    let albedo = albedo_sample.rgb;
    let ao = orm.r;
    let roughness = clamp(orm.g, 0.04, 1.0);
    let metalness = orm.b;

    var direct = vec3<f32>(0.0);
    if (lights.n_directional_lights > 0u) {
        let to_light = lights.directional_lights[0].direction_to_light;
        let radiance = lights.directional_lights[0].color.rgb;

        // Normal maps are tangent space, +Y, encoded as n * 0.5 + 0.5.
        let n = normalize(normal_sample * 2.0 - 1.0);
        let l = normalize(vec3<f32>(
            dot(in.world_tangent, to_light),
            dot(in.world_bitangent, to_light),
            dot(in.world_normal, to_light),
        ));
        let v = normalize(in.tangent_view);
        let h = normalize(v + l);

        let n_dot_l = max(dot(n, l), 0.0);
        let n_dot_v = max(dot(n, v), 1e-4);
        let n_dot_h = max(dot(n, h), 0.0);
        let h_dot_v = max(dot(h, v), 0.0);

        let f0 = mix(vec3<f32>(0.04), albedo, metalness);
        let d = distribution_ggx(n_dot_h, roughness);
        let g = geometry_smith(n_dot_v, n_dot_l, roughness);
        let f = fresnel_schlick(h_dot_v, f0);
        let specular = (d * g * f) / max(4.0 * n_dot_v * n_dot_l, 1e-4);

        // Lambert diffuse, energy-conserved against specular and metalness.
        let k_d = (vec3<f32>(1.0) - f) * (1.0 - metalness);
        direct = (k_d * albedo / PI + specular) * radiance * n_dot_l;
    }

    let color = direct + lights.ambient_color.rgb * albedo * ao;
    return vec4<f32>(color / (color + vec3<f32>(1.0)), alpha);
}
