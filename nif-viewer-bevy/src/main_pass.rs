//! Draws opaque, alpha-tested and blended meshes in one render pass.
//!
//! Bevy uses a second pass for blended meshes, which has to load the
//! multisampled image the first one stored. In Edge on a Qualcomm Adreno
//! X1-85, that load filled the canvas with repeated blocks. It only happens
//! with Direct3D 12 render passes, which Edge uses and native wgpu does not:
//! `--disable-dawn-features=use_d3d12_render_pass` also avoids it. One pass
//! needs no load, and saves the store and load on every tile-based GPU.

use bevy::camera::Viewport;
use bevy::core_pipeline::core_3d::{
    main_opaque_pass_3d, main_transparent_pass_3d, AlphaMask3d, Opaque3d, Transparent3d,
};
use bevy::core_pipeline::{Core3d, Core3dSystems};
use bevy::ecs::schedule::ScheduleCleanupPolicy;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_phase::{ViewBinnedRenderPhases, ViewSortedRenderPhases};
use bevy::render::render_resource::{RenderPassDescriptor, StoreOp};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::view::{ExtractedView, ViewDepthStencilTexture, ViewTarget};
use bevy::render::RenderApp;

/// Whether to draw solid and blended meshes in one render pass, for the whole
/// app. On by default; turn it off to compare with Bevy's two passes. A single
/// pass does not draw skyboxes, transmission or order-independent transparency.
#[derive(Resource, ExtractResource, Debug, Clone, Copy, PartialEq, Eq)]
#[extract_app(RenderApp)]
pub struct SinglePass(pub bool);

impl Default for SinglePass {
    fn default() -> Self {
        Self(true)
    }
}

pub(crate) struct SinglePassPlugin;

impl Plugin for SinglePassPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SinglePass>()
            .add_plugins(ExtractResourcePlugin::<SinglePass>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        // Bevy's passes are added back with a condition.
        let policy = ScheduleCleanupPolicy::RemoveSystemsOnly;
        render_app
            .remove_systems_in_set(Core3d, main_opaque_pass_3d, policy)
            .expect("Bevy's opaque pass exists");
        render_app
            .remove_systems_in_set(Core3d, main_transparent_pass_3d, policy)
            .expect("Bevy's transparent pass exists");
        render_app.init_resource::<SinglePass>().add_systems(
            Core3d,
            (
                main_pass.run_if(single_pass),
                (main_opaque_pass_3d, main_transparent_pass_3d)
                    .chain()
                    .run_if(not(single_pass)),
            )
                .chain()
                .in_set(Core3dSystems::MainPass),
        );
    }
}

fn single_pass(enabled: Res<SinglePass>) -> bool {
    enabled.0
}

fn main_pass(
    world: &World,
    view: ViewQuery<(
        &ExtractedCamera,
        &ExtractedView,
        &ViewTarget,
        &ViewDepthStencilTexture,
    )>,
    opaque: Res<ViewBinnedRenderPhases<Opaque3d>>,
    alpha_mask: Res<ViewBinnedRenderPhases<AlphaMask3d>>,
    transparent: Res<ViewSortedRenderPhases<Transparent3d>>,
    mut ctx: RenderContext,
) {
    let entity = view.entity();
    let (camera, view, target, depth) = view.into_inner();
    let id = &view.retained_view_entity;
    let (Some(opaque), Some(alpha_mask)) = (opaque.get(id), alpha_mask.get(id)) else {
        return;
    };

    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("nif_main_pass"),
        color_attachments: &[Some(target.get_color_attachment())],
        depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some(viewport) = Viewport::from_viewport_and_override(camera.viewport.as_ref(), None) {
        pass.set_camera_viewport(&viewport);
    }

    if !opaque.is_empty() {
        if let Err(e) = opaque.render(&mut pass, world, entity) {
            log::error!("drawing opaque meshes failed: {e:?}");
        }
    }
    if !alpha_mask.is_empty() {
        if let Err(e) = alpha_mask.render(&mut pass, world, entity) {
            log::error!("drawing alpha-tested meshes failed: {e:?}");
        }
    }
    if let Some(transparent) = transparent.get(id).filter(|phase| !phase.items.is_empty()) {
        if let Err(e) = transparent.render(&mut pass, world, entity) {
            log::error!("drawing blended meshes failed: {e:?}");
        }
    }
}
