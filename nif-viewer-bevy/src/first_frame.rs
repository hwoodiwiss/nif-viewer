//! Reports when a frame containing the current model was really drawn. Bevy
//! prepares assets and compiles pipelines over several frames, skipping
//! anything that is not ready.

use bevy::pbr::PreparedMaterial;
use bevy::prelude::*;
use bevy::render::erased_render_asset::ErasedRenderAssets;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::mesh::RenderMesh;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{Render, RenderApp, RenderSystems};
use nif_scene::{BethesdaMaterial, SpawnedNif};

use crate::handle::{LoadTicket, ViewerEvent, ViewerHandle, ViewerState};

/// The model whose first complete frame should be reported.
#[derive(Resource, ExtractResource, Clone, Default)]
#[extract_app(RenderApp)]
pub(crate) struct AwaitedModel {
    ticket: LoadTicket,
    meshes: Vec<AssetId<Mesh>>,
    materials: Vec<AssetId<BethesdaMaterial>>,
}

impl AwaitedModel {
    pub fn new(ticket: LoadTicket, model: &SpawnedNif) -> Self {
        Self {
            ticket,
            meshes: model.meshes.clone(),
            materials: model.materials.clone(),
        }
    }
}

pub(crate) struct FirstFramePlugin;

impl Plugin for FirstFramePlugin {
    fn build(&self, app: &mut App) {
        let handle = app.world().resource::<ViewerHandle>().clone();
        app.init_resource::<AwaitedModel>()
            .add_plugins(ExtractResourcePlugin::<AwaitedModel>::default());
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .insert_resource(handle)
                .add_systems(Render, report_first_frame.in_set(RenderSystems::Cleanup));
        }
    }
}

fn report_first_frame(
    awaited: Option<Res<AwaitedModel>>,
    handle: Res<ViewerHandle>,
    meshes: Res<RenderAssets<RenderMesh>>,
    materials: Res<ErasedRenderAssets<PreparedMaterial>>,
    pipelines: Res<PipelineCache>,
    mut reported: Local<LoadTicket>,
    mut complete_frames: Local<u32>,
) {
    let Some(awaited) = awaited else {
        return;
    };
    if awaited.ticket == *reported {
        return;
    }
    let complete = handle.state() == ViewerState::Ready
        && awaited.meshes.iter().all(|&id| meshes.get(id).is_some())
        && awaited
            .materials
            .iter()
            .all(|&id| materials.get(id).is_some())
        && pipelines.waiting_pipelines().next().is_none();
    *complete_frames = if complete { *complete_frames + 1 } else { 0 };
    // Meshes can be queued for drawing one frame after they are prepared.
    if *complete_frames >= 2 {
        *complete_frames = 0;
        *reported = awaited.ticket;
        handle.emit(ViewerEvent::FirstFrameSubmitted {
            ticket: awaited.ticket,
        });
    }
}
