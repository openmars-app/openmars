//! Rendering policy shared by the main and preparation cameras. Applied before
//! initial preparation; changing resident quality creates a fresh renderer.
use bevy::{
    anti_alias::fxaa::Fxaa,
    camera::{Hdr, visibility::RenderLayers},
    core_pipeline::prepass::DepthPrepass,
    pbr::ScreenSpaceTransmission,
    prelude::*,
};
use openmars_scene::view::{GraphicsSettings, Quality};

#[derive(Resource, Default)]
pub struct GraphicsState(pub GraphicsSettings);

type MainCameraQuality<'w, 's> = Query<
    'w,
    's,
    (
        &'static ScreenSpaceTransmission,
        Has<Hdr>,
        Has<DepthPrepass>,
    ),
    With<crate::assets::AssetCamera>,
>;
type PreparationCameraQuality<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static RenderLayers,
        Option<&'static ScreenSpaceTransmission>,
        Has<Hdr>,
        Has<DepthPrepass>,
    ),
    With<Camera3d>,
>;

/// Warm color views must specialize the same PBR pipelines as the game view.
/// Transmission quality, depth prepass and HDR target are part of Bevy's view
/// key even when a material does not use their shader branches.
pub fn prepare_views(
    main: MainCameraQuality,
    views: PreparationCameraQuality,
    mut commands: Commands,
) {
    let Ok((transmission, hdr, depth)) = main.single() else {
        return;
    };
    for (entity, layers, old, view_hdr, view_depth) in &views {
        if *layers != RenderLayers::layer(2) && *layers != RenderLayers::layer(4) {
            continue;
        }
        if view_hdr == hdr
            && view_depth == depth
            && old.is_some_and(|old| {
                old.quality == transmission.quality && old.steps == transmission.steps
            })
        {
            continue;
        }
        let mut view = commands.entity(entity);
        view.insert(transmission.clone());
        if hdr {
            view.insert(Hdr);
        } else {
            view.remove::<Hdr>();
        }
        if depth {
            view.insert(DepthPrepass);
        } else {
            view.remove::<DepthPrepass>();
        }
    }
}

pub fn antialiasing(settings: Res<GraphicsState>, mut cameras: Query<&mut Fxaa>) {
    for mut fxaa in &mut cameras {
        if fxaa.enabled != settings.0.antialiasing {
            fxaa.enabled = settings.0.antialiasing;
        }
    }
}

pub fn effect_count(world: &World, full: usize) -> usize {
    count(world.resource::<GraphicsState>().0.effects, full)
}
fn count(quality: Quality, full: usize) -> usize {
    let divisor = match quality {
        Quality::Low => 3,
        Quality::Medium => 2,
        Quality::High => 1,
    };
    full.div_ceil(divisor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    #[test]
    fn color_preparation_uses_the_game_view_quality_without_touching_masks() {
        use bevy::{
            camera::visibility::RenderLayers,
            pbr::{ScreenSpaceTransmission, ScreenSpaceTransmissionQuality},
        };
        let mut world = World::new();
        let main = world
            .spawn((
                crate::assets::AssetCamera,
                bevy::camera::Hdr,
                bevy::core_pipeline::prepass::DepthPrepass,
                ScreenSpaceTransmission {
                    steps: 2,
                    quality: ScreenSpaceTransmissionQuality::High,
                },
            ))
            .id();
        let warm = world
            .spawn((Camera3d::default(), RenderLayers::layer(2)))
            .id();
        let mask = world
            .spawn((Camera3d::default(), RenderLayers::layer(1)))
            .id();
        world.run_system_once(prepare_views).unwrap();
        let prepared = world.get::<ScreenSpaceTransmission>(warm).unwrap();
        assert_eq!(prepared.quality, ScreenSpaceTransmissionQuality::High);
        assert_eq!(prepared.steps, 2);
        assert!(world.get::<bevy::camera::Hdr>(warm).is_some());
        assert!(
            world
                .get::<bevy::core_pipeline::prepass::DepthPrepass>(warm)
                .is_some()
        );
        assert!(world.get::<ScreenSpaceTransmission>(mask).is_none());
        assert!(world.get::<bevy::camera::Hdr>(mask).is_none());
        assert!(
            world
                .get::<bevy::core_pipeline::prepass::DepthPrepass>(mask)
                .is_none()
        );
        world
            .entity_mut(main)
            .remove::<bevy::core_pipeline::prepass::DepthPrepass>();
        world.run_system_once(prepare_views).unwrap();
        assert!(
            world
                .get::<bevy::core_pipeline::prepass::DepthPrepass>(warm)
                .is_none()
        );
    }
    #[test]
    fn quality_reduces_real_pool_counts_without_losing_small_effects() {
        assert_eq!(
            [
                count(Quality::Low, 45),
                count(Quality::Medium, 45),
                count(Quality::High, 45)
            ],
            [15, 23, 45]
        );
        assert_eq!(count(Quality::Low, 1), 1);
        assert_eq!(count(Quality::Low, 0), 0);
    }
}
