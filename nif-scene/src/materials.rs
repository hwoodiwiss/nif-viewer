//! [`BethesdaMaterial`], the Bevy material used for all NIF meshes.

use bevy::asset::{embedded_asset, uuid_handle, RenderAssetUsages};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

use crate::textures::{Rgba8Image, DEFAULT_ORM};

const SHADER_PATH: &str = "embedded://nif_scene/bethesda_pbr.wesl";

/// Fallback textures for materials that lack one, inserted by
/// [`BethesdaMaterialPlugin`].
pub const DEFAULT_DIFFUSE_TEXTURE: Handle<Image> =
    uuid_handle!("0b1f7c52-55ab-4b52-9a3c-6b7a4f0f3d01");
pub const DEFAULT_NORMAL_TEXTURE: Handle<Image> =
    uuid_handle!("0b1f7c52-55ab-4b52-9a3c-6b7a4f0f3d02");
pub const DEFAULT_ORM_TEXTURE: Handle<Image> = uuid_handle!("0b1f7c52-55ab-4b52-9a3c-6b7a4f0f3d03");

/// Bethesda-style roughness/metalness PBR lit by the first directional light
/// and the ambient light, tone-mapped in the shader. Use it with a camera
/// that has [`Tonemapping::None`](bevy::core_pipeline::tonemapping::Tonemapping).
///
/// Light illuminance and ambient brightness are plain radiance multipliers;
/// camera exposure is ignored. Always opaque, and draws both faces. Meshes
/// need positions, normals, UVs, tangents and colours, as produced by
/// [`crate::nif_model::build_model`].
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct BethesdaMaterial {
    #[uniform(0)]
    pub base_color_factor: LinearRgba,
    /// 1.0 multiplies albedo by the vertex colour, 0.0 ignores it.
    #[uniform(0)]
    pub vertex_color_weight: f32,
    #[texture(1)]
    #[sampler(2)]
    pub diffuse: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub normal: Handle<Image>,
    /// Linear: R = ambient occlusion, G = roughness, B = metalness.
    #[texture(5)]
    #[sampler(6)]
    pub orm: Handle<Image>,
}

impl Default for BethesdaMaterial {
    fn default() -> Self {
        Self {
            base_color_factor: LinearRgba::WHITE,
            vertex_color_weight: 0.0,
            diffuse: DEFAULT_DIFFUSE_TEXTURE,
            normal: DEFAULT_NORMAL_TEXTURE,
            orm: DEFAULT_ORM_TEXTURE,
        }
    }
}

impl Material for BethesdaMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // NIF two-sidedness flags are not yet interpreted; draw both faces.
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Registers [`BethesdaMaterial`], its shader and fallback textures. Add it
/// after Bevy's `DefaultPlugins`.
pub struct BethesdaMaterialPlugin;

impl Plugin for BethesdaMaterialPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "bethesda_pbr.wesl");
        app.add_plugins(MaterialPlugin::<BethesdaMaterial>::default());
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        for (handle, texel, format) in [
            (
                DEFAULT_DIFFUSE_TEXTURE,
                [255; 4],
                TextureFormat::Rgba8UnormSrgb,
            ),
            (
                DEFAULT_NORMAL_TEXTURE,
                [128, 128, 255, 255],
                TextureFormat::Rgba8Unorm,
            ),
            (DEFAULT_ORM_TEXTURE, DEFAULT_ORM, TextureFormat::Rgba8Unorm),
        ] {
            let texel = Rgba8Image {
                width: 1,
                height: 1,
                pixels: texel.to_vec(),
            };
            images
                .insert(&handle, texture(texel, format))
                .expect("fallback texture handles are always valid");
        }
    }
}

/// A single-mip Bevy image with the sampling NIF textures use.
pub(crate) fn texture(image: Rgba8Image, format: TextureFormat) -> Image {
    let mut texture = Image::new(
        Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        image.pixels,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    texture.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Nearest,
        ..Default::default()
    });
    texture
}
