//! Authored animated flocks using the same shared hierarchy renderer as tiles.
mod flight;
use crate::kit::{instance::ModelInstance, library::KitLibrary};
use bevy::{math::DVec3, prelude::*};
use openmars_scene::geometry::{AxialPoint, BodyProjection};
use std::collections::{BTreeMap, BTreeSet};
type Coordinate = (i32, i32, i32);
pub struct Input {
    pub flocks: BTreeSet<Coordinate>,
    pub projection: BodyProjection,
    pub step: u64,
    pub density: f64,
    pub warm: Handle<Image>,
}
struct Bird {
    model: ModelInstance,
    flight: flight::Flight,
    center: DVec3,
    index: usize,
    count: usize,
    coordinate: Coordinate,
}
#[derive(Resource, Default)]
pub struct FaunaRuntime {
    root: Option<Entity>,
    birds: BTreeMap<(Coordinate, usize), Bird>,
    ready: bool,
    pub spawns: u64,
    noise: Option<(std::sync::Arc<[u8]>, u32, u32)>,
}
pub fn is_bird_tile(kind: &str) -> bool {
    matches!(kind, "ecological-zone-tile" | "natural-preserve-tile")
}
impl FaunaRuntime {
    pub fn ready(&self) -> bool {
        self.ready
    }
    pub fn progress(&self) -> Option<String> {
        (!self.ready).then(|| format!("Preparing authored birds ({})", self.birds.len()))
    }
    pub fn diagnostics(&self, world: &World, _render: &World) -> serde_json::Value {
        serde_json::json!({"ready":self.ready,"birds":self.birds.len(),"spawns":self.spawns,
            "graphs":world.resource::<Assets<AnimationGraph>>().len(),
            "sample":self.birds.values().take(32).map(|b|serde_json::json!({"tile":b.coordinate,"index":b.index,"root":b.model.root.to_string(),"position":world.get::<Transform>(b.model.root).map(|t|t.translation.to_array())})).collect::<Vec<_>>()})
    }
    fn update(&mut self, world: &mut World, input: Input) -> Result<(), String> {
        let _warm = input.warm;
        if input.flocks.len() > 512 {
            return Err("Bird flock limit exceeded".into());
        }
        let removed: Vec<_> = self
            .birds
            .keys()
            .filter(|(c, _)| !input.flocks.contains(c))
            .copied()
            .collect();
        for key in removed {
            self.birds.remove(&key).unwrap().model.remove(world);
        }
        if input.flocks.is_empty() {
            self.ready = true;
            return Ok(());
        }
        if !crate::kit::library::prepare_materials(world)? {
            self.ready = false;
            return Ok(());
        }
        let library = world.resource::<KitLibrary>();
        let catalog = library.catalog.as_ref().unwrap();
        let (id, metadata) = catalog
            .assets
            .iter()
            .find(|(_, a)| a.category == openmars_scene::asset_catalog::AssetCategory::Bird)
            .ok_or("Catalog lacks bird")?;
        let id = id.clone();
        let duration = metadata
            .clips
            .first()
            .ok_or("Bird lacks wing animation")?
            .duration;
        let root = *self.root.get_or_insert_with(|| {
            world
                .spawn((Transform::default(), Visibility::Inherited))
                .id()
        });
        if self.noise.is_none() {
            let noise = crate::assets::texture(world, "textures/terrain/noise-mid")
                .ok_or("Missing flight noise")?;
            let image = world
                .resource::<Assets<Image>>()
                .get(&noise)
                .ok_or("Flight noise not decoded")?;
            self.noise = Some((
                std::sync::Arc::from(image.data.as_deref().ok_or("Missing noise pixels")?),
                image.width(),
                image.height(),
            ));
        }
        let (pixels, width, height) = self.noise.as_ref().unwrap();
        let (width, height) = (*width, *height);
        let reduced = world.resource::<crate::scene::MotionPreference>().0;
        let seconds = if reduced { 0. } else { input.step as f64 / 60. };
        for &coordinate in &input.flocks {
            if self.birds.contains_key(&(coordinate, 0)) {
                continue;
            }
            let flights = flight::flights(coordinate, duration);
            let count = flights.len();
            for (index, flight) in flights.into_iter().enumerate() {
                if self.birds.contains_key(&(coordinate, index)) {
                    continue;
                }
                let center = DVec3::from_array(
                    input
                        .projection
                        .project_content(
                            input.projection.hex_center(AxialPoint {
                                q: coordinate.0,
                                r: coordinate.1,
                            }),
                            0.,
                        )
                        .map_err(|e| e.to_string())?,
                );
                let model = ModelInstance::spawn(
                    world,
                    root,
                    &id,
                    Transform::from_translation(center.as_vec3()),
                )?;
                self.birds.insert(
                    (coordinate, index),
                    Bird {
                        model,
                        flight,
                        center,
                        index,
                        count,
                        coordinate,
                    },
                );
                self.spawns += 1;
            }
        }
        self.ready = true;
        for bird in self.birds.values_mut() {
            self.ready &= bird.model.prepare(world)?;
            let pose = flight::flight_transform(bird.flight, bird.center, seconds, |u, v| {
                flight::sample_noise(pixels, width, height, u, v)
            });
            bird.model.sample(
                world,
                seconds as f32 * bird.flight.animation_speed as f32
                    + bird.flight.animation_start as f32,
                reduced,
                None,
            );
            world.entity_mut(bird.model.root).insert(pose);
            if bird.model.ready {
                world.entity_mut(bird.model.root).insert(
                    if bird.index < (bird.count as f64 * input.density).round() as usize {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                );
            }
        }
        Ok(())
    }
}
pub fn prepare_queued(app: &mut App, input: Option<Input>) -> Result<(), String> {
    let mut runtime = app
        .world_mut()
        .remove_resource::<FaunaRuntime>()
        .unwrap_or_default();
    let result = if let Some(input) = input {
        runtime.update(app.world_mut(), input)
    } else {
        Ok(())
    };
    app.world_mut().insert_resource(runtime);
    result
}
pub fn reset(world: &mut World) {
    let runtime = world.remove_resource::<FaunaRuntime>().unwrap_or_default();
    for (_, bird) in runtime.birds {
        bird.model.remove(world);
    }
    if let Some(root) = runtime.root {
        world.despawn(root);
    }
    world.insert_resource(FaunaRuntime {
        spawns: runtime.spawns,
        ..default()
    });
}
