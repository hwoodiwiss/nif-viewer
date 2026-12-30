//! [`BethesdaMaterial`], the Bevy material used for all NIF meshes.

use bevy::asset::{embedded_asset, uuid_handle, RenderAssetUsages};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, Extent3d,
    RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

use crate::textures::{BlockImage, Rgba8Image, DEFAULT_ORM};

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
/// camera exposure is ignored. Draws both faces. Blended meshes are drawn after
/// the others, farthest first by the centre of their bounds. Meshes need
/// positions, normals, UVs, tangents and colours, as produced by
/// [`crate::nif_model::build_model`].
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
#[bind_group_data(BethesdaMaterialKey)]
pub struct BethesdaMaterial {
    #[uniform(0)]
    pub base_color_factor: LinearRgba,
    /// Opacity of unlit materials by viewing angle: cosines of the start and
    /// stop angles, then the opacities at each.
    #[uniform(0)]
    pub falloff: Vec4,
    /// 1.0 multiplies albedo by the vertex colour, 0.0 ignores it.
    #[uniform(0)]
    pub vertex_color_weight: f32,
    /// 1.0 multiplies opacity by the vertex colour alpha, 0.0 ignores it.
    #[uniform(0)]
    pub vertex_alpha_weight: f32,
    /// Only draw where opacity is above this. Negative draws everywhere.
    #[uniform(0)]
    pub alpha_threshold: f32,
    /// 1.0 shows the texture, factor and vertex colour as they are, without
    /// lights or tone mapping. 0.0 is lit.
    #[uniform(0)]
    pub unlit: f32,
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
    /// How to mix with what is behind. `None` is opaque.
    pub blend: Option<Blend>,
    /// Draw in front of a surface at the same depth.
    pub decal: bool,
}

/// Colour blending of a transparent [`BethesdaMaterial`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Blend {
    pub src: BlendFactor,
    pub dst: BlendFactor,
    pub depth_write: bool,
}

/// The parts of [`BethesdaMaterial`] that need their own render pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BethesdaMaterialKey {
    blend: Option<Blend>,
    decal: bool,
}

impl From<&BethesdaMaterial> for BethesdaMaterialKey {
    fn from(material: &BethesdaMaterial) -> Self {
        Self {
            blend: material.blend,
            decal: material.decal,
        }
    }
}

/// Smallest depth steps a decal is moved towards the camera.
const DECAL_DEPTH_BIAS: i32 = 16;

impl Default for BethesdaMaterial {
    fn default() -> Self {
        Self {
            base_color_factor: LinearRgba::WHITE,
            falloff: Vec4::new(1.0, 0.0, 1.0, 1.0),
            vertex_color_weight: 0.0,
            vertex_alpha_weight: 0.0,
            alpha_threshold: -1.0,
            unlit: 0.0,
            diffuse: DEFAULT_DIFFUSE_TEXTURE,
            normal: DEFAULT_NORMAL_TEXTURE,
            orm: DEFAULT_ORM_TEXTURE,
            blend: None,
            decal: false,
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

    fn alpha_mode(&self) -> AlphaMode {
        if self.blend.is_some() {
            AlphaMode::Blend
        } else if self.alpha_threshold >= 0.0 {
            AlphaMode::Mask(self.alpha_threshold)
        } else {
            AlphaMode::Opaque
        }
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
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // NIF two-sidedness flags are not yet interpreted; draw both faces.
        descriptor.primitive.cull_mode = None;
        let BethesdaMaterialKey { blend, decal } = key.bind_group_data;
        if let Some(depth_stencil) = descriptor.depth_stencil.as_mut() {
            if let Some(blend) = blend {
                depth_stencil.depth_write_enabled = Some(blend.depth_write);
            }
            if decal {
                depth_stencil.bias.constant = DECAL_DEPTH_BIAS;
            }
        }
        if let (Some(blend), Some(fragment)) = (blend, descriptor.fragment.as_mut()) {
            fragment.shader_defs.push("BLENDED".into());
            for target in fragment.targets.iter_mut().flatten() {
                target.blend = Some(BlendState {
                    color: BlendComponent {
                        src_factor: blend.src,
                        dst_factor: blend.dst,
                        operation: BlendOperation::Add,
                    },
                    // Keep the canvas opaque.
                    alpha: BlendComponent {
                        src_factor: BlendFactor::Zero,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Add,
                    },
                });
            }
        }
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
                .insert(&handle, texture(texel, format, [false; 2]))
                .expect("fallback texture handles are always valid");
        }
    }
}

fn sampler(wrap: [bool; 2]) -> ImageSamplerDescriptor {
    let [address_mode_u, address_mode_v] = wrap.map(|wrap| {
        if wrap {
            ImageAddressMode::Repeat
        } else {
            ImageAddressMode::ClampToEdge
        }
    });
    ImageSamplerDescriptor {
        address_mode_u,
        address_mode_v,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Nearest,
        ..Default::default()
    }
}

/// A single-mip Bevy image with the sampling NIF textures use. `wrap` repeats
/// it across U and V.
pub(crate) fn texture(image: Rgba8Image, format: TextureFormat, wrap: [bool; 2]) -> Image {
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
    texture.sampler = ImageSampler::Descriptor(sampler(wrap));
    texture
}

/// Like [`texture`], for compressed data. Blends between mip levels if there
/// are any.
pub(crate) fn block_texture(image: BlockImage, wrap: [bool; 2]) -> Image {
    let mut texture = Image::new_uninit(
        Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        image.format,
        RenderAssetUsages::RENDER_WORLD,
    );
    texture.data = Some(image.data);
    texture.texture_descriptor.mip_level_count = image.mips;
    let mut sampler = sampler(wrap);
    if image.mips > 1 {
        sampler.min_filter = ImageFilterMode::Linear;
        sampler.mipmap_filter = ImageFilterMode::Linear;
    }
    texture.sampler = ImageSampler::Descriptor(sampler);
    texture
}
