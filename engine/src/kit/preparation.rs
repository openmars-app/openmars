//! Dedicated layout jobs. No layout search runs on the render thread.
use bevy::prelude::*;
use openmars_scene::{SceneTileVisual, tile_layout::TileLayout};
use std::{collections::BTreeMap, sync::Arc};
#[derive(Resource, Default)]
pub struct LayoutPreparation {
    pending: BTreeMap<String, SceneTileVisual>,
    in_flight: std::collections::BTreeSet<String>,
    ready: BTreeMap<String, Arc<TileLayout>>,
}
pub fn key(visual: &SceneTileVisual) -> String {
    serde_json::to_string(visual).expect("validated visual")
}
pub fn get(world: &mut World, visual: &SceneTileVisual) -> Option<Arc<TileLayout>> {
    let id = key(visual);
    let mut state = world.get_resource_or_insert_with(LayoutPreparation::default);
    if let Some(layout) = state.ready.get(&id) {
        return Some(layout.clone());
    }
    if !state.in_flight.contains(&id) {
        state.pending.entry(id).or_insert_with(|| visual.clone());
    }
    None
}
pub fn request(world: &mut World) -> String {
    let mut state = world.get_resource_or_insert_with(LayoutPreparation::default);
    let pending = std::mem::take(&mut state.pending);
    state.in_flight.extend(pending.keys().cloned());
    serde_json::to_string(&pending).unwrap()
}
pub fn accept(world: &mut World, json: &str) -> Result<(), String> {
    if json.len() > 16 * 1024 * 1024 {
        return Err("Layout response exceeds budget".into());
    }
    let ready: BTreeMap<String, (SceneTileVisual, TileLayout)> =
        serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut state = world.get_resource_or_insert_with(LayoutPreparation::default);
    for (id, (visual, layout)) in &ready {
        if !state.in_flight.contains(id) {
            continue;
        }
        if id != &key(visual) || layout.seed != visual.seed || layout.instances.len() > 1024 {
            return Err("Layout result identity or size mismatch".into());
        }
    }
    for (id, (_, layout)) in ready {
        if !state.in_flight.remove(&id) {
            continue;
        }
        if state.ready.len() >= 256
            && let Some(old) = state.ready.keys().next().cloned()
        {
            state.ready.remove(&old);
        }
        state.ready.insert(id, Arc::new(layout));
    }
    Ok(())
}

/// Drop queued and completed layouts across scene ownership changes. Replies
/// from the previous scene cannot publish because their keys are no longer live.
pub fn reset(world: &mut World) {
    world.insert_resource(LayoutPreparation::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_request_does_not_create_work() {
        let mut world = World::new();
        assert_eq!(request(&mut world), "{}");
        assert!(accept(&mut world, "invalid").is_err());
    }
    #[test]
    fn one_request_per_identity_and_reset_rejects_old_results() {
        let visual: SceneTileVisual =
            serde_json::from_str(r#"{"seed":7,"request":{"kind":"site","site":"volcano"}}"#)
                .unwrap();
        let mut world = World::new();
        assert!(get(&mut world, &visual).is_none());
        let sent = request(&mut world);
        assert_ne!(sent, "{}");
        assert!(get(&mut world, &visual).is_none());
        assert_eq!(request(&mut world), "{}");
        let layout = TileLayout {
            seed: 7,
            instances: vec![],
            openings: vec![],
            unmet: vec![],
            paths: vec![],
        };
        let result =
            serde_json::to_string(&BTreeMap::from([(key(&visual), (visual.clone(), layout))]))
                .unwrap();
        reset(&mut world);
        accept(&mut world, &result).unwrap();
        assert!(get(&mut world, &visual).is_none());
    }
}
