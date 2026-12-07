//! Warm real authored mesh/material pipelines before making an instance visible.
use bevy::{
    camera::{
        RenderTarget,
        visibility::{NoFrustumCulling, RenderLayers},
    },
    core_pipeline::{prepass::DepthPrepass, tonemapping::Tonemapping},
    pbr::{PreparedMaterial, ScreenSpaceTransmission},
    prelude::*,
    render::{
        RenderApp, erased_render_asset::ErasedRenderAssets, mesh::RenderMesh,
        render_asset::RenderAssets, render_resource::PipelineCache,
    },
};
#[derive(Resource, Default)]
pub struct KitWarm {
    camera: Option<Entity>,
    counts: std::collections::BTreeMap<Entity, Request>,
    ready: std::collections::BTreeSet<Entity>,
    pipelines: std::collections::BTreeSet<String>,
}
#[derive(Default)]
struct Request {
    frames: u8,
    draw: bool,
}

fn layout_key(mesh: &Mesh) -> String {
    let attributes = mesh
        .attributes()
        .map(|(attribute, values)| {
            format!(
                "{:?}:{:?}",
                attribute.id,
                bevy::render::render_resource::VertexFormat::from(values)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{:?}:{}:{attributes}",
        mesh.primitive_topology(),
        mesh.has_morph_targets()
    )
}

// Material handles and transformed vertex positions do not specialize a shader.
// Share the same key between library prewarming and live instance preparation.
pub(super) fn haze_key(mesh: &Mesh, base: &StandardMaterial, no_environment: bool) -> String {
    format!(
        "haze:{}:{:?}:{no_environment}:{}",
        bevy::pbr::StandardMaterialKey::from(base).bits(),
        base.alpha_mode,
        layout_key(mesh)
    )
}
/// Three vertices suffice to warm the merged layout. Never clone an entire
/// authored model merely to add its renderer-owned identity attribute.
pub(super) fn batch_probe(source: &Mesh) -> Option<Mesh> {
    use bevy::mesh::{PrimitiveTopology, VertexAttributeValues};
    if source.primitive_topology() != PrimitiveTopology::TriangleList
        || source.has_morph_targets()
        || source.contains_attribute(Mesh::ATTRIBUTE_JOINT_INDEX)
    {
        return None;
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::all(),
    );
    for (attribute, values) in source.attributes() {
        let values = match values {
            VertexAttributeValues::Float32(v) => {
                VertexAttributeValues::Float32(v.get(..3)?.to_vec())
            }
            VertexAttributeValues::Float32x2(v) => {
                VertexAttributeValues::Float32x2(v.get(..3)?.to_vec())
            }
            VertexAttributeValues::Float32x3(v) => {
                VertexAttributeValues::Float32x3(v.get(..3)?.to_vec())
            }
            VertexAttributeValues::Float32x4(v) => {
                VertexAttributeValues::Float32x4(v.get(..3)?.to_vec())
            }
            _ => return None,
        };
        mesh.insert_attribute(*attribute, values);
    }
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-0.01, 0., 0.], [0.01, 0., 0.], [0., 0.01, 0.]],
    );
    mesh.insert_attribute(super::lod::OWNER, vec![[0.; 2]; 3]);
    Some(mesh)
}
fn pipeline_key(world: &World, entity: Entity) -> Option<String> {
    let mesh = world
        .resource::<Assets<Mesh>>()
        .get(&world.get::<Mesh3d>(entity)?.0)?;
    if let Some(handle) =
        world.get::<MeshMaterial3d<crate::atmosphere::standard::HazeMaterial>>(entity)
    {
        let material = world
            .resource::<Assets<crate::atmosphere::standard::HazeMaterial>>()
            .get(&handle.0)?;
        return Some(haze_key(
            mesh,
            &material.base,
            material.extension.no_environment,
        ));
    }
    if let Some(handle) = world.get::<MeshMaterial3d<super::effects::EffectMaterial>>(entity) {
        let material = world
            .resource::<Assets<super::effects::EffectMaterial>>()
            .get(&handle.0)?;
        return Some(format!("effect:{}:{}", material.additive, layout_key(mesh)));
    }
    None
}
fn material_id(world: &World, entity: Entity) -> Option<bevy::asset::UntypedAssetId> {
    world
        .get::<MeshMaterial3d<crate::atmosphere::standard::HazeMaterial>>(entity)
        .map(|m| m.id().untyped())
        .or_else(|| {
            world
                .get::<MeshMaterial3d<super::effects::EffectMaterial>>(entity)
                .map(|m| m.id().untyped())
        })
        .or_else(|| {
            world
                .get::<MeshMaterial3d<super::cutout::CutoutMaterial>>(entity)
                .map(|m| m.id().untyped())
        })
        .or_else(|| {
            world
                .get::<MeshMaterial3d<crate::nuclear::material::NuclearMaterial>>(entity)
                .map(|m| m.id().untyped())
        })
        .or_else(|| {
            world
                .get::<MeshMaterial3d<crate::nuclear::material::NuclearMaskMaterial>>(entity)
                .map(|m| m.id().untyped())
        })
        .or_else(|| {
            world
                .get::<MeshMaterial3d<crate::nuclear::debris_material::DebrisMaterial>>(entity)
                .map(|m| m.id().untyped())
        })
        .or_else(|| {
            world
                .get::<MeshMaterial3d<crate::nuclear::blast_material::WaveMaterial>>(entity)
                .map(|m| m.id().untyped())
        })
}
pub fn stage_mask(world: &mut World, entity: Entity) {
    world
        .entity_mut(entity)
        .insert((NoFrustumCulling, Visibility::Visible));
    world.resource_mut::<KitWarm>().counts.insert(
        entity,
        Request {
            frames: 0,
            draw: true,
        },
    );
}
pub fn stage(world: &mut World, nodes: &[Entity]) {
    for &entity in nodes {
        if world.get::<Mesh3d>(entity).is_none() || material_id(world, entity).is_none() {
            continue;
        }
        let draw = pipeline_key(world, entity)
            .is_none_or(|key| !world.resource::<KitWarm>().pipelines.contains(&key));
        if draw {
            world.entity_mut(entity).insert((
                RenderLayers::layer(4),
                NoFrustumCulling,
                Visibility::Visible,
            ));
        }
        // Even a known specialization must wait for its new geometry and bind
        // group to upload. Hidden assets can prepare without an extra view.
        world
            .resource_mut::<KitWarm>()
            .counts
            .insert(entity, Request { frames: 0, draw });
    }
}
pub fn ready(world: &World, nodes: &[Entity]) -> bool {
    nodes
        .iter()
        .filter(|&&e| world.get::<Mesh3d>(e).is_some())
        .all(|e| world.resource::<KitWarm>().ready.contains(e))
}
pub fn forget(world: &mut World, nodes: &[Entity]) {
    let mut warm = world.resource_mut::<KitWarm>();
    for e in nodes {
        warm.counts.remove(e);
        warm.ready.remove(e);
    }
}
pub fn prepare(app: &mut App) {
    let mut warm = app
        .world_mut()
        .remove_resource::<KitWarm>()
        .unwrap_or_default();
    let needs_camera = warm.counts.values().any(|request| request.draw);
    if !needs_camera {
        if let Some(camera) = warm.camera.take() {
            app.world_mut().despawn(camera);
        }
        if warm.counts.is_empty() {
            app.world_mut().insert_resource(warm);
            return;
        }
    }
    if needs_camera
        && warm.camera.is_none()
        && let Some(target) = app
            .world()
            .resource::<crate::terrain::surface::SurfaceRuntime>()
            .warm_target()
    {
        warm.camera = Some(
            app.world_mut()
                .spawn((
                    Camera3d::default(),
                    Camera {
                        order: -25,
                        ..default()
                    },
                    ScreenSpaceTransmission::default(),
                    DepthPrepass,
                    RenderTarget::Image(target.into()),
                    Msaa::Off,
                    Tonemapping::None,
                    RenderLayers::layer(4),
                    Transform::from_xyz(0., 0., 6.8).looking_at(Vec3::ZERO, Vec3::Y),
                ))
                .id(),
        );
    }
    let render = app.sub_app(RenderApp).world();
    let pipelines = render
        .resource::<PipelineCache>()
        .waiting_pipelines()
        .next()
        .is_none();
    let meshes = render.resource::<RenderAssets<RenderMesh>>();
    let materials = render.resource::<ErasedRenderAssets<PreparedMaterial>>();
    for (&entity, request) in &mut warm.counts {
        let Some(mesh) = app.world().get::<Mesh3d>(entity) else {
            continue;
        };
        let Some(material) = material_id(app.world(), entity) else {
            continue;
        };
        if pipelines
            && (!request.draw
                || warm.camera.is_some_and(|e| {
                    app.world()
                        .get::<bevy::light::EnvironmentMapLight>(e)
                        .is_some()
                }))
            && meshes.get(mesh.id()).is_some()
            && materials.get(material).is_some()
        {
            request.frames = request.frames.saturating_add(1);
        } else {
            request.frames = 0;
        }
    }
    let ready: Vec<_> = warm
        .counts
        .iter()
        .filter(|(_, request)| request.frames >= 2)
        .map(|(&e, _)| e)
        .collect();
    for entity in ready {
        if let Some(key) = pipeline_key(app.world(), entity) {
            warm.pipelines.insert(key);
        }
        warm.counts.remove(&entity);
        warm.ready.insert(entity);
    }
    app.world_mut().insert_resource(warm);
}

/// Activation happens in the owning scene update, allowing a complete LOD or
/// plot to switch on the same frame as the old hierarchy is retired.
pub fn activate(world: &mut World, nodes: &[Entity]) {
    for &entity in nodes {
        if world.get::<Mesh3d>(entity).is_some() {
            world
                .entity_mut(entity)
                .insert((RenderLayers::default(), Visibility::Inherited))
                .remove::<NoFrustumCulling>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::PrimitiveTopology;

    #[test]
    fn known_shader_still_waits_for_upload_without_another_warm_view() {
        let mut world = World::new();
        world.init_resource::<KitWarm>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<super::super::effects::EffectMaterial>>();
        let mesh = world.resource_mut::<Assets<Mesh>>().add(Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::all(),
        ));
        let material = world
            .resource_mut::<Assets<super::super::effects::EffectMaterial>>()
            .add(super::super::effects::EffectMaterial {
                image: Handle::default(),
                additive: false,
            });
        let entity = world
            .spawn((Mesh3d(mesh), MeshMaterial3d(material), Visibility::Hidden))
            .id();
        stage(&mut world, &[entity]);
        assert!(world.resource::<KitWarm>().counts[&entity].draw);
        let key = pipeline_key(&world, entity).unwrap();
        world.resource_mut::<KitWarm>().pipelines.insert(key);
        forget(&mut world, &[entity]);
        world
            .entity_mut(entity)
            .insert(Visibility::Hidden)
            .remove::<NoFrustumCulling>();
        stage(&mut world, &[entity]);
        assert!(!world.resource::<KitWarm>().counts[&entity].draw);
        assert!(!ready(&world, &[entity]));
        assert_eq!(world.get::<Visibility>(entity), Some(&Visibility::Hidden));
        assert!(world.get::<NoFrustumCulling>(entity).is_none());
        stage_mask(&mut world, entity);
        assert!(world.resource::<KitWarm>().counts[&entity].draw);
    }

    #[test]
    fn merged_layout_warmup_is_bounded_independently_of_source_size() {
        let source = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::all())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0., 0., 0.]; 100000])
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 1., 0.]; 100000])
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.2, 0.3, 0.4, 0.65]; 100000]);
        let probe = batch_probe(&source).unwrap();
        assert_eq!(probe.count_vertices(), 3);
        assert!(probe.get_vertex_buffer_size() < 256);
        assert!(probe.contains_attribute(super::super::lod::OWNER));
        assert_eq!(source.count_vertices(), 100000);
        assert!(!source.contains_attribute(super::super::lod::OWNER));
        assert_ne!(
            haze_key(&probe, &StandardMaterial::default(), false),
            haze_key(&source, &StandardMaterial::default(), false)
        );
    }
    #[test]
    fn shader_warming_reuses_geometry_and_uniform_changes_only() {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::all());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0., 0., 0.]; 3]);
        let base = StandardMaterial::default();
        let key = haze_key(&mesh, &base, false);
        let mut transformed = mesh.clone();
        transformed.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[1., 2., 3.]; 6]);
        let mut recolored = base.clone();
        recolored.base_color = Color::srgb(0.2, 0.3, 0.4);
        assert_eq!(key, haze_key(&transformed, &recolored, false));
        assert_ne!(key, haze_key(&mesh, &base, true));
        recolored.alpha_mode = AlphaMode::Blend;
        assert_ne!(key, haze_key(&mesh, &recolored, false));
        transformed.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.; 4]; 6]);
        assert_ne!(key, haze_key(&transformed, &base, false));
        recolored = base.clone();
        recolored.normal_map_texture = Some(Handle::default());
        assert_ne!(key, haze_key(&mesh, &recolored, false));
    }
}
