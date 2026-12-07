//! One preserved GLB hierarchy. Meshes, images and materials remain library-owned.
use super::library::KitLibrary;
use bevy::{gltf::GltfMaterialExtras, prelude::*, world_serialization::WorldInstance};
use openmars_scene::{asset_catalog::ClipPurpose, view::BodyId};

#[derive(Component, Clone, Copy)]
pub struct HighlightBody(pub openmars_scene::view::BodyId);
#[derive(Component)]
pub(super) struct AnimatedMesh;
#[derive(Component)]
pub(super) struct PersistentMesh;
#[derive(Component)]
pub(super) struct WeatherShelter(pub bool);

pub struct ModelInstance {
    pub root: Entity,
    pub lod_owner: u32,
    pub lod_generation: u32,
    pub asset: String,
    pub ready: bool,
    pub nodes: Vec<Entity>,
    animations: Vec<(Entity, AnimationNodeIndex, f32, ClipPurpose)>,
    graph: Option<Handle<AnimationGraph>>,
    bound: bool,
    lod: usize,
    binding_nodes: Vec<Entity>,
    binding_cursor: usize,
    contact_meshes: Vec<Handle<Mesh>>,
    contact_work: Option<super::contact::ContactWork>,
    rest_nodes: Vec<(Entity, Transform)>,
    placed: std::sync::atomic::AtomicBool,
    has_effects: bool,
    pub(super) lod_levels: usize,
    pub(super) lod_radius: f32,
}
impl ModelInstance {
    pub fn spawn(
        world: &mut World,
        parent: Entity,
        asset: &str,
        transform: Transform,
    ) -> Result<Self, String> {
        Self::spawn_lod(world, parent, asset, transform, 0)
    }
    pub fn spawn_lod(
        world: &mut World,
        parent: Entity,
        asset: &str,
        transform: Transform,
        lod: usize,
    ) -> Result<Self, String> {
        let handle = world.resource::<KitLibrary>().model(asset, lod)?;
        let scene = world
            .resource::<Assets<bevy::gltf::Gltf>>()
            .get(&handle)
            .ok_or("Kit model not decoded")?
            .default_scene
            .clone()
            .ok_or("Kit model lacks a scene")?;
        let root = world
            .spawn((
                WorldAssetRoot(scene),
                transform,
                Visibility::Hidden,
                ChildOf(parent),
            ))
            .id();
        let metadata = &world
            .resource::<KitLibrary>()
            .catalog
            .as_ref()
            .unwrap()
            .assets[asset];
        Ok(Self {
            root,
            lod_owner: 0,
            lod_generation: 0,
            asset: asset.into(),
            ready: false,
            nodes: vec![],
            animations: vec![],
            graph: None,
            bound: false,
            lod,
            binding_nodes: vec![],
            binding_cursor: 0,
            contact_meshes: vec![],
            contact_work: None,
            rest_nodes: vec![],
            placed: std::sync::atomic::AtomicBool::new(false),
            has_effects: !metadata.effects.is_empty(),
            lod_levels: metadata.lods.len(),
            lod_radius: super::scene::lod_radius(metadata, transform.scale),
        })
    }
    pub fn lod(&self) -> usize {
        self.lod
    }
    pub fn prepare(&mut self, world: &mut World) -> Result<bool, String> {
        if self.ready {
            return Ok(true);
        }
        if self.bound {
            self.ready = super::warm::ready(world, &self.nodes);
            if self.ready {
                super::warm::activate(world, &self.nodes);
            }
            return Ok(self.ready);
        }
        let Some(instance) = world.get::<WorldInstance>(self.root) else {
            return Ok(false);
        };
        if !world
            .resource::<WorldInstanceSpawner>()
            .instance_is_ready(**instance)
        {
            return Ok(false);
        }
        if self.binding_nodes.is_empty() {
            self.binding_nodes.push(self.root);
        }
        let catalog = world.resource::<KitLibrary>().catalog.clone().unwrap();
        let metadata = &catalog.assets[&self.asset];
        if let Some(work) = &mut self.contact_work {
            let Some(mesh) = work.advance(world)? else {
                return Ok(false);
            };
            self.contact_meshes.push(mesh);
            self.contact_work = None;
        }
        let mut body = None;
        let mut outdoor = false;
        let mut parent = Some(self.root);
        while let Some(current) = parent {
            if let Some(shelter) = world.get::<WeatherShelter>(current) {
                outdoor = !shelter.0
                    || metadata.category == openmars_scene::asset_catalog::AssetCategory::Dome;
            }
            if let Some(highlight) = world.get::<HighlightBody>(current) {
                body = Some(highlight.0);
                outdoor &= highlight.0 == BodyId::Mars;
                break;
            }
            parent = world.get::<ChildOf>(current).map(ChildOf::parent);
        }
        let started = bevy::platform::time::Instant::now();
        while self.binding_cursor < self.binding_nodes.len() {
            if started.elapsed().as_secs_f64() >= 0.00025 {
                return Ok(false);
            }
            let entity = self.binding_nodes[self.binding_cursor];
            self.binding_cursor += 1;
            if self.binding_nodes.len() > 16384 {
                return Err("Kit hierarchy exceeds node budget".into());
            }
            if let Some(children) = world.get::<Children>(entity) {
                self.binding_nodes.extend(children.iter());
            }
            if world.get::<Mesh3d>(entity).is_some() {
                if let Some(name) = world.get::<bevy::gltf::GltfMaterialName>(entity) {
                    use openmars_scene::asset_catalog::MaterialRole;
                    if let Some(role) = metadata.materials.get(&name.0) {
                        let tag = match role {
                            MaterialRole::Lava
                                if metadata.tags.iter().any(|tag| tag == "volcano") =>
                            {
                                5
                            }
                            MaterialRole::Lava => 1,
                            MaterialRole::Beacon => 2,
                            MaterialRole::Light => 3,
                            MaterialRole::Foliage => 4,
                            _ => 0,
                        };
                        world
                            .entity_mut(entity)
                            .insert(bevy::mesh::MeshTag::new(tag));
                    }
                }
                let mut exposed = outdoor;
                let mut owner = Some(entity);
                let mut is_contact = false;
                let mut is_terrain_match = false;
                let mut animated = false;
                let mut persistent = false;
                while let Some(node) = owner {
                    if let Some(name) = world.get::<Name>(node) {
                        if metadata
                            .weather
                            .sheltered
                            .iter()
                            .chain(&metadata.weather.heated)
                            .any(|n| n == name.as_str())
                        {
                            exposed = false;
                        }
                        is_contact |= metadata.contact.iter().any(|c| c == name.as_str());
                        is_terrain_match |=
                            metadata.terrain_match.iter().any(|c| c == name.as_str());
                        persistent |= node != self.root
                            && metadata.clips.iter().any(|clip| {
                                clip.purpose != ClipPurpose::Placement
                                    && clip.nodes.iter().any(|n| n == name.as_str())
                            });
                        animated |= node != self.root
                            && metadata
                                .clips
                                .iter()
                                .any(|clip| clip.nodes.iter().any(|n| n == name.as_str()));
                    }
                    if node == self.root {
                        break;
                    }
                    owner = world.get::<ChildOf>(node).map(|p| p.parent());
                }
                bind_material(world, entity, body, is_contact && !is_terrain_match)?;
                if persistent {
                    world.entity_mut(entity).insert(PersistentMesh);
                }
                if animated {
                    world.entity_mut(entity).insert(AnimatedMesh);
                }
                if is_terrain_match {
                    world.entity_mut(entity).insert(bevy::mesh::MeshTag::new(9));
                }
                // Low eight tag bits select material animation/contact behavior;
                // bit eight independently enables outdoor weather.
                if exposed {
                    let role = world
                        .get::<bevy::mesh::MeshTag>(entity)
                        .map_or(0, |t| t.value);
                    world
                        .entity_mut(entity)
                        .insert(bevy::mesh::MeshTag::new(role | 256));
                }
                if is_contact || is_terrain_match {
                    self.contact_work = Some(super::contact::ContactWork::begin(
                        world, entity, self.root, is_contact,
                    )?);
                    return Ok(false);
                }
            }
        }
        let nodes = std::mem::take(&mut self.binding_nodes);
        let handle = world
            .resource::<KitLibrary>()
            .model(&self.asset, self.lod)?;
        let clips = world
            .resource::<Assets<bevy::gltf::Gltf>>()
            .get(&handle)
            .unwrap()
            .named_animations
            .clone();
        if !clips.is_empty() {
            let (graph, indices) = AnimationGraph::from_clips(clips.values().cloned());
            let graph = world.resource_mut::<Assets<AnimationGraph>>().add(graph);
            for &entity in &nodes {
                if world.get::<AnimationPlayer>(entity).is_none() {
                    continue;
                }
                world
                    .entity_mut(entity)
                    .insert(AnimationGraphHandle(graph.clone()));
                for ((name, clip), index) in clips.iter().zip(indices.iter()) {
                    let duration = world
                        .resource::<Assets<AnimationClip>>()
                        .get(clip)
                        .ok_or("Missing animation clip")?
                        .duration();
                    let purpose = metadata
                        .clips
                        .iter()
                        .find(|m| m.name.as_str() == name.as_ref())
                        .map(|m| m.purpose)
                        .ok_or("Animation lacks catalog purpose")?;
                    world
                        .get_mut::<AnimationPlayer>(entity)
                        .unwrap()
                        .play(*index)
                        .repeat()
                        .pause();
                    self.animations.push((entity, *index, duration, purpose));
                }
            }
            self.graph = Some(graph);
        }
        if self
            .animations
            .iter()
            .any(|a| a.3 == ClipPurpose::Placement)
        {
            self.rest_nodes = nodes
                .iter()
                .filter(|&&entity| entity != self.root)
                .filter_map(|&entity| world.get::<Transform>(entity).map(|t| (entity, *t)))
                .collect();
        }
        if self.lod_owner != 0 {
            let packed = ((self.lod_owner << 1) | self.lod_generation) << 9;
            for &node in &nodes {
                if world.get::<Mesh3d>(node).is_some() {
                    let tag = world
                        .get::<bevy::mesh::MeshTag>(node)
                        .map_or(0, |t| t.value)
                        & 511;
                    world
                        .entity_mut(node)
                        .insert(bevy::mesh::MeshTag::new(tag | packed));
                }
            }
        }
        super::effects::register(world, self.root, &nodes, &self.asset)?;
        super::warm::stage(world, &nodes);
        self.nodes = nodes;
        self.bound = true;
        world.entity_mut(self.root).insert(Visibility::Inherited);
        self.ready = super::warm::ready(world, &self.nodes);
        if self.ready {
            super::warm::activate(world, &self.nodes);
        }
        Ok(self.ready)
    }
    pub fn sample(&self, world: &mut World, seconds: f32, reduced: bool, transition: Option<f32>) {
        self.sample_at(world, seconds, reduced, None, transition);
    }
    /// Only one purpose is active at once, including when clips share a node.
    /// A missing placement age means a settled snapshot, never a replay.
    pub fn sample_at(
        &self,
        world: &mut World,
        seconds: f32,
        reduced: bool,
        age: Option<f32>,
        flight: Option<f32>,
    ) {
        if self.animations.is_empty() && !self.has_effects {
            return;
        }
        if self.has_effects {
            super::effects::clock(world, self.root, age);
        }
        let placement = self
            .animations
            .iter()
            .find(|a| a.3 == ClipPurpose::Placement)
            .map(|a| a.2);
        let placing = !reduced
            && age
                .zip(placement)
                .is_some_and(|(age, duration)| age < duration);
        let previously_placed = self.placed.load(std::sync::atomic::Ordering::Relaxed);
        let placement_only = self
            .animations
            .iter()
            .all(|a| a.3 == ClipPurpose::Placement);
        if !placing && previously_placed && placement_only && flight.is_none() {
            return;
        }
        if !placing
            && !self.placed.swap(true, std::sync::atomic::Ordering::Relaxed)
            && placement.is_some()
        {
            for &entity in &self.nodes {
                if world.get::<PersistentMesh>(entity).is_none() {
                    world.entity_mut(entity).remove::<AnimatedMesh>();
                }
            }
            for (entity, transform) in &self.rest_nodes {
                world.entity_mut(*entity).insert(*transform);
            }
        }
        for &(entity, index, duration, purpose) in &self.animations {
            let active = match purpose {
                ClipPurpose::Placement => placing,
                ClipPurpose::Idle => !placing && flight.is_none(),
                ClipPurpose::Flight => flight.is_some(),
            };
            let Some(mut player) = world.get_mut::<AnimationPlayer>(entity) else {
                continue;
            };
            if !active {
                player.stop(index);
                continue;
            }
            let time = match purpose {
                ClipPurpose::Placement => age.unwrap_or(duration).clamp(0., duration),
                ClipPurpose::Flight => flight.unwrap_or(0.).clamp(0., 1.) * duration,
                ClipPurpose::Idle if reduced => 0.,
                ClipPurpose::Idle => {
                    let start = age.map_or(seconds, |v| (v - placement.unwrap_or(0.)).max(0.));
                    start.rem_euclid(duration.max(0.001))
                }
            };
            player.play(index).repeat().pause().set_seek_time(time);
        }
    }
    pub fn remove(self, world: &mut World) {
        super::effects::remove(world, self.root);
        for mesh in self.contact_meshes {
            world.resource_mut::<Assets<Mesh>>().remove(mesh.id());
        }
        super::warm::forget(world, &self.nodes);
        world.despawn(self.root);
        if let Some(graph) = self.graph {
            world
                .resource_mut::<Assets<AnimationGraph>>()
                .remove(graph.id());
        }
    }
}

pub fn bind_material(
    world: &mut World,
    entity: Entity,
    body: Option<BodyId>,
    contact_band: bool,
) -> Result<(), String> {
    let extras = world
        .get::<GltfMaterialExtras>(entity)
        .ok_or("Kit mesh lacks material reference")?;
    let value: serde_json::Value =
        serde_json::from_str(&extras.value).map_err(|e| e.to_string())?;
    let id = value["openmarsMaterial"]
        .as_str()
        .ok_or("Kit mesh lacks prepared material")?;
    let material = if let Some(body) = body {
        super::library::body_material(world, id, body, contact_band)?
    } else {
        world
            .resource::<KitLibrary>()
            .materials
            .get(id)
            .cloned()
            .ok_or("Missing prepared material")?
    };
    world
        .entity_mut(entity)
        .insert(MeshMaterial3d(material))
        .insert_if_new(bevy::mesh::MeshTag::new(0));
    Ok(())
}
