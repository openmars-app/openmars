//! Authored ships and modular ports driven by live fleet capacity.
use super::{
    fleet::{self, Fleet},
    flight,
};
use crate::kit::{instance::ModelInstance, library::KitLibrary};
use bevy::{math::DVec3, prelude::*};
use openmars_scene::{
    asset_catalog::AssetCategory,
    spaceport::SpaceportLayout,
    view::{AssetView, BodyId},
};
use std::collections::BTreeMap;
type ModuleKey = (BodyId, String, [u64; 2]);
#[derive(Resource, Default)]
pub struct OffworldRuntime {
    root: Option<Entity>,
    hosts: BTreeMap<BodyId, Entity>,
    modules: BTreeMap<ModuleKey, ModelInstance>,
    hulls: BTreeMap<fleet::Key, ModelInstance>,
    fleet: Fleet,
    ready: bool,
    last_scene: Option<std::sync::Arc<openmars_scene::SceneSnapshot>>,
    berths: BTreeMap<fleet::Key, flight::Parking>,
    docks: BTreeMap<BodyId, fleet::Landing>,
}
fn select(world: &World, category: AssetCategory, tag: Option<&str>) -> Result<String, String> {
    world
        .resource::<KitLibrary>()
        .catalog
        .as_ref()
        .ok_or("Missing authored catalog")?
        .assets
        .iter()
        .find(|(_, a)| {
            a.category == category && tag.is_none_or(|tag| a.tags.iter().any(|t| t == tag))
        })
        .map(|(id, _)| id.clone())
        .ok_or_else(|| format!("Missing authored {category:?} {tag:?}"))
}
impl OffworldRuntime {
    pub fn ready(&self) -> bool {
        self.ready
    }
    pub fn diagnostics(&self, _: &World) -> serde_json::Value {
        serde_json::json!({"ready":self.ready,"ships":self.hulls.len(),"modules":self.modules.len(),"ports":self.hosts.keys().collect::<Vec<_>>(),
            "fleet":self.fleet.order.iter().filter_map(|key|self.fleet.ships.get(key).map(|ship|serde_json::json!({
                "owner":key.owner,"ordinal":key.ordinal,"error":ship.error,"status":format!("{:?}",ship.status),"position":ship.pose.position.to_array(),
                "rotation":ship.pose.rotation.to_array(),"destination":ship.landing.as_ref().map(|l|l.body).or_else(||ship.journey.as_ref().map(|j|j.landing.body))}))).collect::<Vec<_>>()})
    }
    fn clear(&mut self, world: &mut World) {
        for (_, instance) in std::mem::take(&mut self.modules) {
            instance.remove(world);
        }
        for (_, instance) in std::mem::take(&mut self.hulls) {
            instance.remove(world);
        }
        if let Some(root) = self.root.take() {
            world.despawn(root);
        }
        *self = Self::default();
    }
    fn place_ports(
        &mut self,
        world: &mut World,
        scene: &openmars_scene::SceneSnapshot,
    ) -> Result<(), String> {
        use openmars_scene::spaceport::{COLONY_PORT_SCALE, MARS_PORT_SCALE};
        use std::collections::BTreeSet;
        let catalog = world
            .resource::<KitLibrary>()
            .catalog
            .as_ref()
            .unwrap()
            .clone();
        let relief = world
            .resource::<crate::terrain::TerrainState>()
            .relief
            .clone()
            .ok_or("Missing Mars relief")?;
        let root = *self.root.get_or_insert_with(|| {
            world
                .spawn((Transform::IDENTITY, Visibility::Inherited))
                .id()
        });
        let mut bodies: BTreeSet<_> = scene
            .offworld
            .colonies
            .iter()
            .filter_map(|c| c.destination_body)
            .collect();
        let mut home_keys = BTreeMap::new();
        let mut home = Vec::new();
        if scene.offworld.fleets_enabled {
            for (seat, p) in scene.players.iter().enumerate() {
                let total = scene
                    .offworld
                    .fleets
                    .iter()
                    .find(|f| f.player_id == p.id)
                    .map_or(1, |f| f.total);
                for ordinal in 0..total {
                    let key = fleet::Key {
                        owner: p.id.clone(),
                        ordinal,
                    };
                    let name = format!("{}:{}", p.id, ordinal);
                    home_keys.insert(name.clone(), key);
                    home.push((ordinal as usize * scene.players.len() + seat, name));
                }
            }
        }
        if !home.is_empty() {
            bodies.insert(BodyId::Mars);
        }
        let mut wanted = BTreeSet::new();
        self.berths.clear();
        self.docks.clear();
        for &body in &bodies {
            let destination = [(0, "visitor".to_string())];
            let (slots, scale) = if body == BodyId::Mars {
                (home.as_slice(), MARS_PORT_SCALE)
            } else {
                (destination.as_slice(), COLONY_PORT_SCALE)
            };
            let layout = SpaceportLayout::new(&catalog, slots, scale)?;
            let surface = if body == BodyId::Mars {
                super::port::Surface::mars(scene, &relief, layout.inward_extent(&catalog))?
            } else {
                super::port::Surface::colony(body)
            };
            let parent = *self.hosts.entry(body).or_insert_with(|| {
                world
                    .spawn((Transform::IDENTITY, Visibility::Inherited, ChildOf(root)))
                    .id()
            });
            let mut poses = Vec::with_capacity(layout.instances.len());
            for module in &layout.instances {
                let pose = surface.module(module.position, module.rotation);
                let transform = pose.transform().with_scale(Vec3::splat(scale as f32));
                let key = (
                    body,
                    module.asset.clone(),
                    [module.position[0].to_bits(), module.position[2].to_bits()],
                );
                wanted.insert(key.clone());
                match self.modules.entry(key) {
                    std::collections::btree_map::Entry::Vacant(e) => {
                        e.insert(ModelInstance::spawn(
                            world,
                            parent,
                            &module.asset,
                            transform,
                        )?);
                    }
                    std::collections::btree_map::Entry::Occupied(e) => {
                        world.entity_mut(e.get().root).insert(transform);
                    }
                }
                poses.push(pose);
            }
            for berth in layout.berths {
                let module = poses[berth.module];
                let ship = flight::Pose {
                    position: module.position
                        + module.rotation * DVec3::from_array(berth.stand.position) * scale,
                    rotation: (module.rotation * flight::stand_rotation(berth.stand.forward)?)
                        .normalize(),
                };
                if body == BodyId::Mars {
                    self.berths.insert(
                        home_keys[&berth.key].clone(),
                        flight::Parking {
                            ship,
                            pad: module,
                            normal: module.rotation * DVec3::Y,
                        },
                    );
                } else {
                    self.docks.insert(
                        body,
                        fleet::Landing {
                            body,
                            position: ship.position,
                            rotation: ship.rotation,
                        },
                    );
                }
            }
        }
        for key in self
            .modules
            .keys()
            .filter(|k| !wanted.contains(*k))
            .cloned()
            .collect::<Vec<_>>()
        {
            self.modules.remove(&key).unwrap().remove(world);
        }
        self.hosts.retain(|body, entity| {
            if bodies.contains(body) {
                true
            } else {
                world.despawn(*entity);
                false
            }
        });
        Ok(())
    }
    fn update(&mut self, world: &mut World) -> Result<(), String> {
        if crate::assets::view(world) != AssetView::Game {
            self.clear(world);
            return Ok(());
        }
        if !crate::kit::library::prepare_materials(world)? {
            self.ready = false;
            return Ok(());
        }
        let Some(scene) = world.resource::<crate::scene::SceneState>().0.clone() else {
            return Ok(());
        };
        let step = world
            .resource::<crate::terrain::surface::SurfaceRuntime>()
            .motion_step();
        let reduced = world.resource::<crate::scene::MotionPreference>().0;
        let quiet = world.resource::<crate::scene::PresentationState>().settling || reduced;
        if world
            .resource::<crate::terrain::TerrainState>()
            .relief
            .is_none()
        {
            self.ready = false;
            return Ok(());
        }
        if self
            .last_scene
            .as_ref()
            .is_none_or(|old| !std::sync::Arc::ptr_eq(old, &scene))
        {
            if self.last_scene.as_ref().is_none_or(|old| {
                old.map_id != scene.map_id
                    || old.players != scene.players
                    || old.offworld.fleets_enabled != scene.offworld.fleets_enabled
                    || !old
                        .offworld
                        .fleets
                        .iter()
                        .map(|f| (&f.player_id, f.total))
                        .eq(scene
                            .offworld
                            .fleets
                            .iter()
                            .map(|f| (&f.player_id, f.total)))
                    || !old
                        .offworld
                        .colonies
                        .iter()
                        .map(|c| c.destination_body)
                        .eq(scene.offworld.colonies.iter().map(|c| c.destination_body))
            }) {
                self.place_ports(world, &scene)?;
            }
            self.last_scene = Some(scene.clone());
        }
        let root = self.root.expect("prepared port root");
        self.fleet
            .reconcile(&scene, quiet, step, &self.berths, &self.docks)?;
        let removed: Vec<_> = self
            .hulls
            .keys()
            .filter(|key| !self.fleet.ships.contains_key(*key))
            .cloned()
            .collect();
        for key in removed {
            self.hulls.remove(&key).unwrap().remove(world);
        }
        let id = select(world, AssetCategory::Ship, None)?;
        for key in &self.fleet.order {
            if !self.hulls.contains_key(key) {
                self.hulls.insert(
                    key.clone(),
                    ModelInstance::spawn(world, root, &id, self.fleet.ships[key].pose.transform())?,
                );
            }
        }
        let mut ready = true;
        for instance in self.modules.values_mut().chain(self.hulls.values_mut()) {
            ready &= instance.prepare(world)?;
        }
        self.ready = ready;
        self.fleet.advance(step)?;
        for (&body, &entity) in &self.hosts {
            if body != BodyId::Mars {
                let seconds = step as f64 / 60.;
                let pose = crate::space::config::in_mars_frame(
                    crate::space::config::body_pose(body, seconds)?,
                    seconds,
                )?;
                let transform = Transform::from_translation(pose.center.as_vec3())
                    .with_rotation(pose.rotation.as_quat());
                if world.get::<Transform>(entity) != Some(&transform) {
                    world.entity_mut(entity).insert(transform);
                }
            }
        }
        let visible = world.resource::<crate::scene::WorldEntryState>().0.tiles
            != openmars_scene::view::TileEntry::Hidden;
        let visibility = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if world.get::<Visibility>(root) != Some(&visibility) {
            world.entity_mut(root).insert(visibility);
        }
        for instance in self.modules.values() {
            if instance.ready {
                instance.sample(world, step as f32 / 60., reduced, None);
                if world.get::<Visibility>(instance.root) != Some(&Visibility::Inherited) {
                    world
                        .entity_mut(instance.root)
                        .insert(Visibility::Inherited);
                }
            }
        }
        for (key, instance) in &self.hulls {
            if !instance.ready {
                continue;
            }
            let ship = &self.fleet.ships[key];
            let transition = match ship.status {
                fleet::Status::Flying => ship.journey.as_ref().map(|journey| {
                    let age = step.saturating_sub(journey.start.unwrap_or(step));
                    if age < flight::LIFTOFF {
                        age as f32 / flight::LIFTOFF as f32
                    } else if age > flight::CRUISE_END {
                        1. - (age - flight::CRUISE_END) as f32
                            / (flight::COMPLETE - flight::CRUISE_END) as f32
                    } else {
                        1.
                    }
                }),
                fleet::Status::Departing => Some(
                    step.saturating_sub(ship.departure_start.unwrap_or(step)) as f32
                        / flight::LIFTOFF as f32,
                ),
                _ => Some(0.),
            };
            instance.sample(world, step as f32 / 60., reduced, transition);
            let transform = ship
                .pose
                .transform()
                .with_scale(Vec3::splat(ship.scale(step) as f32));
            let visibility = if ship.status == fleet::Status::Unavailable {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            if world.get::<Transform>(instance.root) != Some(&transform) {
                world.entity_mut(instance.root).insert(transform);
            }
            if world.get::<Visibility>(instance.root) != Some(&visibility) {
                world.entity_mut(instance.root).insert(visibility);
            }
        }
        Ok(())
    }
}
pub fn reset(world: &mut World) {
    if let Some(mut runtime) = world.remove_resource::<OffworldRuntime>() {
        runtime.clear(world);
        world.insert_resource(runtime);
    }
}
pub fn prepare(app: &mut App) -> Result<(), String> {
    let mut runtime = app
        .world_mut()
        .remove_resource::<OffworldRuntime>()
        .unwrap_or_default();
    let result = runtime.update(app.world_mut());
    app.world_mut().insert_resource(runtime);
    result
}
