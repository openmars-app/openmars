//! Authored effects, bounded and batched by atlas and blend mode.
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::*,
    shader::ShaderRef,
};
use openmars_scene::asset_catalog::{AssetEffect, EffectAtlas, EffectWhen};
use std::collections::BTreeMap;

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct EffectMaterial {
    #[texture(0)]
    #[sampler(1)]
    pub image: Handle<Image>,
    pub additive: bool,
}
impl Material for EffectMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://openmars_engine/kit/effects.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        Self::vertex_shader()
    }
    fn alpha_mode(&self) -> AlphaMode {
        if self.additive {
            AlphaMode::Add
        } else {
            AlphaMode::Blend
        }
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(2),
        ])?];
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}
pub struct EffectPlugin;
impl Plugin for EffectPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "effects.wesl");
        app.add_plugins(MaterialPlugin::<EffectMaterial>::default())
            .init_resource::<Effects>();
    }
}
struct Particle {
    position: Vec3,
    velocity: Vec3,
    age: f32,
    lifetime: f32,
    rotation: f32,
    frame: u32,
}
#[derive(Component, PartialEq)]
struct EffectClock(Option<f32>);
struct Emitter {
    root: Entity,
    socket: Entity,
    frame: Entity,
    effect: AssetEffect,
    atlas: EffectAtlas,
    key: (String, bool),
    particles: Vec<Particle>,
    credit: f32,
    emitted: u32,
    active: bool,
    random: u32,
    forward: Vec3,
    placement: f32,
}
struct Batch {
    entity: Entity,
    mesh: Handle<Mesh>,
    material: Handle<EffectMaterial>,
    occupied: bool,
}
#[derive(Resource, Default)]
pub struct Effects {
    emitters: Vec<Emitter>,
    batches: BTreeMap<(String, bool), Batch>,
    last: Option<f32>,
    prepared: bool,
    resident_mesh: Option<Handle<Mesh>>,
}
impl Effects {
    pub fn diagnostics(&self) -> serde_json::Value {
        serde_json::json!({"emitters":self.emitters.len(),"batches":self.batches.len(),"sprites":self.emitters.iter().map(|e|e.particles.len()).sum::<usize>()})
    }
}
fn affine(world: &World, mut entity: Entity) -> bevy::math::Affine3A {
    let mut transform = bevy::math::Affine3A::IDENTITY;
    loop {
        if let Some(local) = world.get::<Transform>(entity) {
            transform = local.compute_affine() * transform;
        }
        let Some(parent) = world.get::<ChildOf>(entity) else {
            break;
        };
        entity = parent.parent();
    }
    transform
}
fn random(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    (*seed >> 8) as f32 / 16777216.
}
fn range(seed: &mut u32, values: [f64; 2]) -> f32 {
    values[0] as f32 + random(seed) * (values[1] - values[0]) as f32
}
pub fn register(
    world: &mut World,
    root: Entity,
    nodes: &[Entity],
    asset: &str,
) -> Result<(), String> {
    let catalog = world
        .resource::<super::library::KitLibrary>()
        .catalog
        .clone()
        .unwrap();
    let metadata = &catalog.assets[asset];
    if metadata.effects.is_empty() {
        return Ok(());
    }
    let frame = world
        .get::<ChildOf>(root)
        .map_or(root, |parent| parent.parent());
    let mut additions = vec![];
    for effect in &metadata.effects {
        let socket = *nodes
            .iter()
            .find(|&&entity| {
                world
                    .get::<Name>(entity)
                    .is_some_and(|name| name.as_str() == effect.socket)
            })
            .ok_or("Missing authored emitter node")?;
        let atlas = catalog.atlases[&effect.atlas].clone();
        let scale = f64::from(world.get::<Transform>(root).map_or(1., |t| t.scale.y));
        let mut composed = effect.clone();
        composed.spawn_radius *= scale;
        composed.speed.iter_mut().for_each(|v| *v *= scale);
        composed.size.iter_mut().for_each(|v| *v *= scale);
        composed.gravity *= scale;
        additions.push(Emitter {
            root,
            socket,
            frame,
            effect: composed,
            atlas,
            key: (effect.atlas.clone(), effect.blend == "additive"),
            particles: vec![],
            credit: 0.,
            emitted: 0,
            active: false,
            random: {
                let position = affine(world, root).translation;
                asset
                    .bytes()
                    .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619))
                    ^ position.x.to_bits()
                    ^ position.y.to_bits().rotate_left(11)
                    ^ position.z.to_bits().rotate_left(22)
                    ^ additions.len() as u32
            },
            forward: {
                let definition = metadata
                    .sockets
                    .iter()
                    .find(|s| s.name == effect.socket)
                    .unwrap();
                affine(world, socket)
                    .inverse()
                    .transform_vector3(
                        affine(world, root).transform_vector3(Vec3::from_array(
                            definition.forward.map(|v| v as f32),
                        )),
                    )
                    .normalize_or_zero()
            },

            placement: metadata
                .clips
                .iter()
                .find(|c| c.purpose == openmars_scene::asset_catalog::ClipPurpose::Placement)
                .map_or(0., |c| c.duration as f32),
        });
    }
    world.resource_mut::<Effects>().emitters.extend(additions);
    Ok(())
}
pub fn clock(world: &mut World, root: Entity, age: Option<f32>) {
    let clock = EffectClock(age);
    if world.get::<EffectClock>(root) != Some(&clock) {
        world.entity_mut(root).insert(clock);
    }
}
pub fn remove(world: &mut World, root: Entity) {
    world
        .resource_mut::<Effects>()
        .emitters
        .retain(|e| e.root != root);
}
/// Compile every authored atlas/blend pipeline during initial world preparation.
/// Live placement only fills these already resident buffers.
fn empty_geometry() -> Mesh {
    let mut geometry = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    geometry.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[0., 0., 0.], [0.001, 0., 0.], [0., 0.001, 0.]],
    );
    geometry.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0., 0.], [1., 0.], [0., 1.]]);
    geometry.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1., 1., 1., 0.]; 3]);
    geometry.insert_indices(Indices::U32(vec![0, 1, 2]));
    geometry
}
pub fn prepare(world: &mut World) -> Result<(), String> {
    if world.resource::<Effects>().prepared {
        return Ok(());
    }
    let catalog = world
        .resource::<super::library::KitLibrary>()
        .catalog
        .clone()
        .unwrap();
    let keys: std::collections::BTreeSet<_> = catalog
        .assets
        .values()
        .flat_map(|asset| {
            asset
                .effects
                .iter()
                .map(|effect| (effect.atlas.clone(), effect.blend == "additive"))
        })
        .collect();
    for key in keys {
        if world.resource::<Effects>().batches.contains_key(&key) {
            continue;
        }
        let atlas = &catalog.atlases[&key.0];
        let id = format!(
            "textures/kit-fx/{}",
            atlas
                .file
                .trim_start_matches("fx/")
                .trim_end_matches(".png")
                .replace('_', "-")
        );
        let image = world
            .resource::<super::library::KitLibrary>()
            .textures
            .get(&id)
            .ok_or("Effect atlas is not prepared")?
            .clone();
        let material = world
            .resource_mut::<Assets<EffectMaterial>>()
            .add(EffectMaterial {
                image,
                additive: key.1,
            });
        // Keep this vertex layout resident while the animated batches are replaced.
        // Otherwise freeing the last batch discards its allocator slab every frame;
        // WebGPU then retains those buffers until JavaScript garbage collection.
        if world.resource::<Effects>().resident_mesh.is_none() {
            let mesh = world.resource_mut::<Assets<Mesh>>().add(empty_geometry());
            world.resource_mut::<Effects>().resident_mesh = Some(mesh);
        }
        let geometry = empty_geometry();
        let mesh = world.resource_mut::<Assets<Mesh>>().add(geometry);
        let entity = world
            .spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::IDENTITY,
                Visibility::Hidden,
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
            ))
            .id();
        super::warm::stage(world, &[entity]);
        world.resource_mut::<Effects>().batches.insert(
            key,
            Batch {
                entity,
                mesh,
                material,
                occupied: true,
            },
        );
    }
    world.resource_mut::<Effects>().prepared = true;
    Ok(())
}
pub fn update(world: &mut World) -> Result<(), String> {
    let seconds = world
        .resource::<crate::terrain::surface::SurfaceRuntime>()
        .motion_step() as f32
        / 60.;
    let reduced = world.resource::<crate::scene::MotionPreference>().0;
    let mut runtime = world.remove_resource::<Effects>().unwrap_or_default();
    let result = (|| {
        let nodes: Vec<_> = runtime.batches.values().map(|batch| batch.entity).collect();
        if !super::warm::ready(world, &nodes) {
            return Ok(());
        }
        {
            for node in nodes {
                if world
                    .get::<bevy::camera::visibility::RenderLayers>(node)
                    .is_some_and(|layers| {
                        *layers != bevy::camera::visibility::RenderLayers::default()
                    })
                {
                    super::warm::activate(world, &[node]);
                }
            }
        }
        let dt = runtime
            .last
            .map_or(0., |last| (seconds - last).clamp(0., 0.1));
        runtime.last = Some(seconds);
        if dt == 0. {
            return Ok(());
        }
        let eye = world.resource::<crate::world::WorldView>().eye();
        let mut output = BTreeMap::<
            (String, bool),
            (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<[f32; 4]>, Vec<u32>),
        >::new();
        let mut remaining = crate::graphics::effect_count(world, 8192);
        let density = crate::graphics::effect_count(world, 600) as f32 / 600.;
        for emitter in &mut runtime.emitters {
            if world.get_entity(emitter.root).is_err() {
                continue;
            }
            let e = &emitter.effect;
            let active = !reduced
                && world
                    .get::<EffectClock>(emitter.root)
                    .is_some_and(|clock| match &e.when {
                        EffectWhen::Always { always } => {
                            *always && clock.0.is_none_or(|age| age >= emitter.placement)
                        }
                        EffectWhen::Clip { from, to, .. } => clock
                            .0
                            .is_some_and(|age| age >= *from as f32 && age < *to as f32),
                    });
            if !active && emitter.particles.is_empty() {
                emitter.active = false;
                continue;
            }
            let frame = affine(world, emitter.frame);
            if active {
                emitter.credit += e.rate as f32 * dt * density;
                let mut count = emitter.credit.floor() as usize;
                emitter.credit -= count as f32;
                if !emitter.active {
                    count += (e.burst as f32 * density).round() as usize;
                }
                count = count
                    .min(256usize.saturating_sub(emitter.particles.len()))
                    .min(remaining);
                if count > 0 {
                    let inverse = frame.inverse();
                    let socket = affine(world, emitter.socket);
                    let origin = inverse.transform_point3(socket.translation.into());
                    let forward = inverse
                        .transform_vector3(socket.transform_vector3(emitter.forward))
                        .normalize_or_zero();
                    let rotation = Quat::from_rotation_arc(Vec3::Y, forward);
                    for _ in 0..count {
                        let cos = 1. - random(&mut emitter.random) * (1. - (e.spread as f32).cos());
                        let sin = (1. - cos * cos).sqrt();
                        let azimuth = random(&mut emitter.random) * std::f32::consts::TAU;
                        let direction =
                            rotation * Vec3::new(sin * azimuth.cos(), cos, sin * azimuth.sin());
                        emitter.particles.push(Particle {
                            position: origin + {
                                // Low-discrepancy area coverage avoids randomly clustered puffs.
                                emitter.emitted = emitter.emitted.wrapping_add(1);
                                let n = emitter.emitted as f32;
                                let radius = e.spawn_radius as f32 * (n * 0.7548777).fract().sqrt();
                                let angle = n * 2.3999631;
                                rotation * Vec3::new(radius * angle.cos(), 0., radius * angle.sin())
                            },
                            velocity: direction * range(&mut emitter.random, e.speed),
                            age: 0.,
                            lifetime: range(&mut emitter.random, e.lifetime),
                            rotation: range(&mut emitter.random, e.rotation),
                            frame: (random(&mut emitter.random) * emitter.atlas.frames as f32)
                                as u32,
                        });
                    }
                }
            }
            emitter.active = active;
            emitter.particles.retain_mut(|p| {
                p.age += dt;
                if p.age >= p.lifetime {
                    return false;
                }
                p.velocity *= (-e.drag as f32 * dt).exp();
                p.velocity += Vec3::new(e.wind as f32 * 0.0006, e.gravity as f32, 0.) * dt;
                p.position += p.velocity * dt;
                true
            });
            emitter.particles.truncate(remaining);
            remaining = remaining.saturating_sub(emitter.particles.len());
            if emitter.particles.is_empty() {
                continue;
            }
            let out = output.entry(emitter.key.clone()).or_default();
            // Alpha cards are ordered within each emitter from far to near.
            emitter.particles.sort_by(|a, b| {
                frame
                    .transform_point3(b.position)
                    .distance_squared(eye)
                    .total_cmp(&frame.transform_point3(a.position).distance_squared(eye))
            });
            for p in &emitter.particles {
                let t = p.age / p.lifetime;
                let size = (e.size[0] + (e.size[1] - e.size[0]) * t as f64) as f32;
                let center = frame.transform_point3(p.position);
                let facing = (eye - center).normalize_or_zero();
                let right = Vec3::Y.cross(facing).normalize_or_zero();
                let up = facing.cross(right);
                let (sin, cos) = p.rotation.sin_cos();
                let basis_right = right;
                let right = (basis_right * cos + up * sin) * size * 0.5;
                let up = (-basis_right * sin + up * cos) * size * 0.5;
                let frame_index = match e.frame_mode.as_str() {
                    "over-life" => (t * emitter.atlas.frames as f32) as u32,
                    "loop" => (p.age * e.frame_rate as f32) as u32 + p.frame,
                    _ => p.frame,
                } % emitter.atlas.frames;
                let col = frame_index % emitter.atlas.columns;
                let row = frame_index / emitter.atlas.columns;
                let mut color = [0.; 4];
                for (i, v) in color.iter_mut().enumerate() {
                    *v = (e.colour[0][i] + (e.colour[1][i] - e.colour[0][i]) * t as f64) as f32;
                    if i < 3 {
                        *v *= 1. + e.emissive as f32;
                    }
                }
                let offset = out.0.len() as u32;
                for (position, uv) in [
                    (center - right + up, [0., 0.]),
                    (center - right - up, [0., 1.]),
                    (center + right - up, [1., 1.]),
                    (center + right + up, [1., 0.]),
                ] {
                    out.0.push(position.to_array());
                    out.1.push([
                        (col as f32 + uv[0]) / emitter.atlas.columns as f32,
                        (row as f32 + uv[1]) / emitter.atlas.rows as f32,
                    ]);
                    out.2.push(color);
                }
                out.3.extend([
                    offset,
                    offset + 1,
                    offset + 2,
                    offset,
                    offset + 2,
                    offset + 3,
                ]);
            }
        }
        for (key, batch) in &mut runtime.batches {
            if !output.contains_key(key) && batch.occupied {
                // Keep the warmed mesh resident, but submit no empty draws.
                world.entity_mut(batch.entity).insert(Visibility::Hidden);
                batch.occupied = false;
            }
        }
        for (key, (positions, uv, colors, indices)) in output {
            let batch = runtime.batches.get_mut(&key).unwrap();
            if !batch.occupied {
                world.entity_mut(batch.entity).insert(Visibility::Inherited);
            }
            batch.occupied = !indices.is_empty();
            let mut meshes = world.resource_mut::<Assets<Mesh>>();
            let mut mesh = meshes.get_mut(&batch.mesh).unwrap();
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
            mesh.insert_indices(Indices::U32(indices));
        }
        Ok(())
    })();
    world.insert_resource(runtime);
    result
}
pub fn reset(world: &mut World) {
    let runtime = world.remove_resource::<Effects>().unwrap_or_default();
    if let Some(mesh) = runtime.resident_mesh {
        world.resource_mut::<Assets<Mesh>>().remove(mesh.id());
    }
    for (_, batch) in runtime.batches {
        super::warm::forget(world, &[batch.entity]);
        world.despawn(batch.entity);
        world.resource_mut::<Assets<Mesh>>().remove(batch.mesh.id());
        world
            .resource_mut::<Assets<EffectMaterial>>()
            .remove(batch.material.id());
    }
    world.insert_resource(Effects::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn composed_emitters_scale_physical_units_without_changing_timing_or_colour() {
        let catalog: openmars_scene::asset_catalog::AssetCatalog = serde_json::from_slice(
            &std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../assets/original/catalog/kit.json"),
            )
            .unwrap(),
        )
        .unwrap();
        let metadata = catalog.assets["mine"].clone();
        assert!(!metadata.effects.is_empty());
        let mut library = super::super::library::KitLibrary::default();
        library.catalog = Some(std::sync::Arc::new(catalog));
        let mut world = World::new();
        world.insert_resource(library);
        world.insert_resource(Effects::default());
        let frame = world.spawn(Transform::IDENTITY).id();
        let root = world
            .spawn((Transform::from_scale(Vec3::splat(0.5)), ChildOf(frame)))
            .id();
        let mut nodes = vec![root];
        for socket in &metadata.sockets {
            nodes.push(
                world
                    .spawn((
                        Name::new(socket.name.clone()),
                        Transform::from_translation(Vec3::from_array(
                            socket.position.map(|v| v as f32),
                        )),
                        ChildOf(root),
                    ))
                    .id(),
            );
        }
        register(&mut world, root, &nodes, "mine").unwrap();
        let effects = world.resource::<Effects>();
        assert_eq!(effects.emitters.len(), metadata.effects.len());
        for emitter in &effects.emitters {
            let original = metadata
                .effects
                .iter()
                .find(|e| e.name == emitter.effect.name)
                .unwrap();
            assert_eq!(emitter.effect.size, original.size.map(|v| v * 0.5));
            assert_eq!(emitter.effect.speed, original.speed.map(|v| v * 0.5));
            assert_eq!(emitter.effect.spawn_radius, original.spawn_radius * 0.5);
            assert_eq!(emitter.effect.gravity, original.gravity * 0.5);
            assert_eq!(emitter.effect.lifetime, original.lifetime);
            assert_eq!(emitter.effect.drag, original.drag);
            assert_eq!(emitter.effect.rate, original.rate);
            assert_eq!(emitter.effect.when, original.when);
            assert_eq!(emitter.effect.colour, original.colour);
        }
    }
}
