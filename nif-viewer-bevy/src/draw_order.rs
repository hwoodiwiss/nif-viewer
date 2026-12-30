//! Draws the meshes of a model in the order of its file.
//!
//! Surfaces in the same place are common in game files, and the last one drawn
//! shows. Bevy sorts solid meshes by asset ids, which it reuses, so the same
//! model could look different depending on what was displayed before it.

use bevy::core_pipeline::core_3d::{AlphaMask3d, Opaque3d, Transparent3d};
use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;
use bevy::render::batching::{sort_binned_render_phase, NoAutomaticBatching};
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_phase::{
    sort_phase_system, BinnedPhaseItem, ViewBinnedRenderPhases, ViewSortedRenderPhases,
};
use bevy::render::{Render, RenderApp, RenderSystems};
use nif_scene::SpawnedNif;

/// Meshes need this to be sorted: Bevy hides the order within a batch.
pub(crate) const OWN_DRAW_CALL: NoAutomaticBatching = NoAutomaticBatching;

/// Position in the file of each mesh of the current model.
#[derive(Resource, ExtractResource, Clone, Default)]
#[extract_app(RenderApp)]
pub(crate) struct DrawOrder(EntityHashMap<usize>);

impl DrawOrder {
    pub fn new(model: &SpawnedNif) -> Self {
        let positions = model.entities.iter().enumerate();
        Self(positions.map(|(index, &entity)| (entity, index)).collect())
    }
}

pub(crate) struct DrawOrderPlugin;

impl Plugin for DrawOrderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DrawOrder>()
            .add_plugins(ExtractResourcePlugin::<DrawOrder>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.init_resource::<DrawOrder>().add_systems(
            Render,
            (
                order_solid::<Opaque3d>.after(sort_binned_render_phase::<Opaque3d>),
                order_solid::<AlphaMask3d>.after(sort_binned_render_phase::<AlphaMask3d>),
                order_blended.before(sort_phase_system::<Transparent3d>),
            )
                .in_set(RenderSystems::PhaseSort),
        );
    }
}

fn order_solid<I: BinnedPhaseItem>(
    order: Res<DrawOrder>,
    mut phases: ResMut<ViewBinnedRenderPhases<I>>,
) {
    for phase in phases.values_mut() {
        phase.unbatchable_meshes.sort_by_cached_key(|_, meshes| {
            let mesh = meshes.entities.keys().next();
            mesh.and_then(|entity| order.0.get(&**entity).copied())
        });
    }
}

/// Bevy then sorts them by distance, keeping this order for equal ones.
fn order_blended(order: Res<DrawOrder>, mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>) {
    for phase in phases.values_mut() {
        phase
            .items
            .sort_by_cached_key(|(_, entity), _| order.0.get(&**entity).copied());
    }
}
