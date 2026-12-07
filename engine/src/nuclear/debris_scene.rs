//! Shared approved rock resources and stable per-fragment transforms.
use super::{debris::Fragment, debris_material::DebrisMaterial, timeline::Timeline};
use bevy::{
    camera::visibility::{NoFrustumCulling, RenderLayers},
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::MeshTag,
    pbr::ExtendedMaterial,
    prelude::*,
};
use std::sync::Arc;
pub(super) struct Shared {
    pub parts: Vec<(Handle<Mesh>, Handle<DebrisMaterial>, Transform)>,
}
pub(super) struct Instance {
    pub fragment: Fragment,
    pub root: Entity,
    pub children: Vec<Entity>,
}
pub(super) fn prepare(world: &mut World) -> Option<Arc<Shared>> {
    let library = world.resource::<crate::kit::library::KitLibrary>();
    let catalog = library.catalog.as_ref()?;
    let id = catalog
        .assets
        .iter()
        .find(|(_, a)| a.category == openmars_scene::asset_catalog::AssetCategory::Rock)?
        .0;
    let handle = library.model(id, 0).ok()?;
    let gltf = world.resource::<Assets<bevy::gltf::Gltf>>().get(&handle)?;
    let node_assets = world.resource::<Assets<bevy::gltf::GltfNode>>();
    let mesh_assets = world.resource::<Assets<bevy::gltf::GltfMesh>>();
    let mut children = std::collections::BTreeSet::new();
    for node in &gltf.nodes {
        for child in &node_assets.get(node)?.children {
            children.insert(child.id());
        }
    }
    let mut stack: Vec<_> = gltf
        .nodes
        .iter()
        .filter(|h| !children.contains(&h.id()))
        .map(|h| (h.clone(), Transform::IDENTITY))
        .collect();
    let mut sources = vec![];
    while let Some((handle, parent)) = stack.pop() {
        let node = node_assets.get(&handle)?;
        let transform = parent.mul_transform(node.transform);
        stack.extend(node.children.iter().map(|h| (h.clone(), transform)));
        if let Some(mesh) = &node.mesh {
            for primitive in &mesh_assets.get(mesh)?.primitives {
                let extras = primitive.material_extras.as_ref()?;
                let value: serde_json::Value = serde_json::from_str(&extras.value).ok()?;
                let id = value["openmarsMaterial"].as_str()?;
                let material = library.materials.get(id)?;
                let base = world
                    .resource::<Assets<crate::atmosphere::standard::HazeMaterial>>()
                    .get(material)?
                    .base
                    .0
                    .clone();
                sources.push((primitive.mesh.clone(), base, transform));
            }
        }
    }
    let atmosphere = world
        .resource::<crate::atmosphere::AtmosphereRuntime>()
        .binding()
        .ok()?;
    let mut parts = vec![];
    for (mesh, base, transform) in sources {
        let material = world
            .resource_mut::<Assets<DebrisMaterial>>()
            .add(ExtendedMaterial {
                base,
                extension: super::debris_material::DebrisExtension {
                    atmosphere: atmosphere.clone(),
                },
            });
        parts.push((mesh, material, transform));
    }
    Some(Arc::new(Shared { parts }))
}

pub(super) fn bytes(shared: &Shared, count: usize) -> usize {
    // Descriptor/vector storage plus conservative ECS transforms, bounds,
    // visibility and mesh/material/tag state for every actual source part.
    count
        * (std::mem::size_of::<Fragment>()
            + std::mem::size_of::<Instance>()
            + (1 + shared.parts.len()) * 512)
        + 4096
}
pub(super) fn spawn(
    world: &mut World,
    parent: Entity,
    fragments: Vec<Fragment>,
    shared: &Shared,
    parts: &mut Vec<(Entity, bool)>,
) -> Vec<Instance> {
    fragments
        .into_iter()
        .map(|fragment| {
            let root = world
                .spawn((Transform::IDENTITY, Visibility::Inherited, ChildOf(parent)))
                .id();
            let children = shared
                .parts
                .iter()
                .map(|(mesh, material, transform)| {
                    let entity = world
                        .spawn((
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(material.clone()),
                            MeshTag::new(fragment.tag(false)),
                            *transform,
                            Visibility::Inherited,
                            RenderLayers::layer(2),
                            NotShadowCaster,
                            NotShadowReceiver,
                            NoFrustumCulling,
                            ChildOf(root),
                        ))
                        .id();
                    parts.push((entity, false));
                    entity
                })
                .collect();
            Instance {
                fragment,
                root,
                children,
            }
        })
        .collect()
}
pub(super) fn update(
    world: &mut World,
    coordinate: (i32, i32, i32),
    instances: &[Instance],
    step: u64,
    reduced: bool,
    warm: bool,
) {
    let timeline = world.resource::<Timeline>();
    let live = timeline.live(coordinate);
    let start = timeline.start(coordinate);
    for instance in instances {
        let (pose, visible) = instance.fragment.pose(start.map(|s| s.step), step, reduced);
        let visible = warm && visible && (!live || start.is_some());
        let mut transform = world.get_mut::<Transform>(instance.root).unwrap();
        if *transform != pose {
            *transform = pose;
        }
        let tag = instance.fragment.tag(visible);
        for child in &instance.children {
            let mut value = world.get_mut::<MeshTag>(*child).unwrap();
            if value.value != tag {
                value.value = tag;
            }
        }
    }
}
