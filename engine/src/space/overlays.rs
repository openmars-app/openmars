//! Project native camera anchors without exposing the diagnostic scene census.
use bevy::prelude::*;
use openmars_scene::view::{BodyMarker, OverlayFrame};

pub fn frame(world: &mut World) -> OverlayFrame {
    let Some(scene) = world.resource::<crate::scene::SceneState>().0.as_ref() else {
        return OverlayFrame::default();
    };
    let game_id = Some(scene.game_id.clone());
    let centers = world
        .resource::<super::scene::CelestialRuntime>()
        .marker_centers();
    if centers.is_empty() {
        return OverlayFrame {
            game_id,
            bodies: vec![],
        };
    }
    let view = world.resource::<crate::world::WorldView>();
    let scale = view.size / view.physical.as_vec2();
    let size = view.size;
    let camera = world
        .query_filtered::<(&Camera, &GlobalTransform), With<crate::assets::AssetCamera>>()
        .single(world)
        .ok();
    let bodies = camera.map_or_else(Vec::new, |(camera, pose)| {
        centers
            .into_iter()
            .filter_map(|(body, center)| {
                let point = camera.world_to_viewport(pose, center).ok()? * scale;
                if !point.is_finite()
                    || point.x < 0.
                    || point.y < 0.
                    || point.x > size.x
                    || point.y > size.y
                {
                    return None;
                }
                let edge = camera
                    .world_to_viewport(pose, center + pose.right() * 15.)
                    .ok()?
                    * scale;
                Some(BodyMarker {
                    body,
                    point: point.to_array(),
                    hit_size: point.distance(edge) * 2.,
                })
            })
            .collect()
    });
    OverlayFrame { game_id, bodies }
}
