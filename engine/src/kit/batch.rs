//! Settled rigid geometry grouped across the board by material and vertex layout.
use super::instance::ModelInstance;
use bevy::{math::Affine3A, prelude::*};
use std::collections::BTreeMap;
mod geometry;
const PREPARATION_SECONDS: f64 = 0.001;
const CLASSIFY_INSTANCES: usize = 128;
#[cfg(test)]
use geometry::transform_mesh;
type MaterialHandle = Handle<crate::atmosphere::standard::HazeMaterial>;
struct Group {
    material: MaterialHandle,
    tag: u32,
    meshes: Vec<(Entity, Handle<Mesh>, Affine3A)>,
}
fn group_key(mesh: &Mesh, material: &MaterialHandle, tag: u32) -> String {
    let layout = mesh
        .attributes()
        .filter(|(attribute, _)| attribute.id != super::lod::OWNER.id)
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
        "{:?}:{tag}:{:?}:{layout}",
        material.id(),
        mesh.primitive_topology()
    )
}

struct ClassifyInstance {
    root: Entity,
    asset: String,
    nodes: Vec<Entity>,
}
#[derive(Default)]
struct Classification {
    instances: std::collections::VecDeque<ClassifyInstance>,
    groups: BTreeMap<String, Group>,
    keys: BTreeMap<
        (
            bevy::asset::AssetId<Mesh>,
            bevy::asset::AssetId<crate::atmosphere::standard::HazeMaterial>,
            u32,
        ),
        String,
    >,
    source_meshes: BTreeMap<Entity, Handle<Mesh>>,
    static_instances: Vec<(Entity, Vec<Entity>)>,
}
#[derive(Default)]
pub struct Batch {
    groups: Vec<Group>,
    cursor: usize,
    sources: Vec<(Entity, Handle<Mesh>, Option<Transform>)>,
    nodes: Vec<Entity>,
    meshes: Vec<Handle<Mesh>>,
    ready: bool,
    merging: Option<geometry::Merge>,
    source_cursor: usize,
    static_nodes: Vec<Entity>,
    dormant_transforms: Vec<(Entity, Transform)>,
    compacting: bool,
    compacted_nodes: std::collections::BTreeSet<Entity>,
    inherited_sources: Vec<(Entity, Handle<Mesh>, Option<Transform>)>,
    inherited_transforms: Vec<(Entity, Transform)>,
    adopted: Vec<(Entity, Handle<Mesh>)>,
    restore: BTreeMap<Entity, Transform>,
    classification: Option<Classification>,
    rebuilding: bool,
}
impl Batch {
    pub fn new<'a>(instances: impl Iterator<Item = &'a ModelInstance>) -> Self {
        Self {
            rebuilding: false,
            ..Self::rebuild(instances, &[])
        }
    }
    /// Read dormant originals without reactivating their thousands of draws.
    /// The prior batches remain visible until the replacement is GPU-ready.
    pub fn rebuild<'a>(instances: impl Iterator<Item = &'a ModelInstance>, prior: &[Self]) -> Self {
        let mut source_meshes = BTreeMap::new();
        let mut restore = BTreeMap::new();
        for batch in prior {
            for (entity, mesh, transform) in &batch.sources {
                source_meshes.insert(*entity, mesh.clone());
                if let Some(transform) = transform {
                    restore.insert(*entity, *transform);
                }
            }
            restore.extend(batch.dormant_transforms.iter().copied());
        }
        let instances = instances
            .map(|instance| ClassifyInstance {
                root: instance.root,
                asset: instance.asset.clone(),
                nodes: instance.nodes.clone(),
            })
            .collect();
        Self {
            restore,
            rebuilding: true,
            classification: Some(Classification {
                instances,
                source_meshes,
                ..default()
            }),
            ..default()
        }
    }
    fn classify(&mut self, world: &World, instance: ClassifyInstance) {
        let work = self.classification.as_mut().unwrap();
        let groups = &mut work.groups;
        let keys = &mut work.keys;
        let source_meshes = &work.source_meshes;
        let static_instances = &mut work.static_instances;
        let restore = &self.restore;
        // Published batches already own these primitives and transforms.
        // Only instances with remaining draws need classification again.
        if instance.nodes.iter().all(|entity| {
            world.get::<Mesh3d>(*entity).is_none() && !source_meshes.contains_key(entity)
        }) {
            return;
        }
        // Other bodies move in the Mars frame; their rigid nodes must
        // remain attached to their body root instead of a fixed world batch.
        let mut owner = Some(instance.root);
        let mut moving_body = false;
        while let Some(entity) = owner {
            if let Some(body) = world.get::<super::instance::HighlightBody>(entity) {
                moving_body = body.0 != openmars_scene::view::BodyId::Mars;
                break;
            }
            owner = world.get::<ChildOf>(entity).map(|parent| parent.parent());
        }
        if moving_body {
            return;
        }
        if world.get::<Visibility>(instance.root) == Some(&Visibility::Hidden) {
            return;
        }
        let catalog = world
            .resource::<super::library::KitLibrary>()
            .catalog
            .as_ref()
            .unwrap();
        if catalog.assets[&instance.asset]
            .clips
            .iter()
            .all(|c| c.purpose == openmars_scene::asset_catalog::ClipPurpose::Placement)
            && catalog.assets[&instance.asset].effects.is_empty()
        {
            static_instances.push((instance.root, instance.nodes.clone()));
        }
        for &entity in &instance.nodes {
            // Binding already classified the authored animation ancestry.
            // Tree canopies must not retraverse it for every new tile batch.
            if world.get::<super::instance::AnimatedMesh>(entity).is_some() {
                continue;
            }
            let (Some(mesh), Some(material)) = (
                world
                    .get::<Mesh3d>(entity)
                    .map(|mesh| &mesh.0)
                    .or_else(|| source_meshes.get(&entity)),
                world.get::<MeshMaterial3d<crate::atmosphere::standard::HazeMaterial>>(entity),
            ) else {
                continue;
            };
            let Some(source) = world.resource::<Assets<Mesh>>().get(mesh) else {
                continue;
            };
            let Some(mat) = world
                .resource::<Assets<crate::atmosphere::standard::HazeMaterial>>()
                .get(&material.0)
            else {
                continue;
            };
            // Closed transparent shells need per-object depth sorting.
            // Small fixed panes share batches; moving panes remain with
            // their animated nodes through the guard below.
            if catalog.assets[&instance.asset].category
                == openmars_scene::asset_catalog::AssetCategory::Dome
                && mat.base.alpha_mode != AlphaMode::Opaque
            {
                continue;
            }
            let tag = world
                .get::<bevy::mesh::MeshTag>(entity)
                .map_or(0, |tag| tag.value & 511);
            if matches!(tag & 255, 8..=10) {
                continue;
            }
            let mut transforms = vec![];
            let mut cursor = entity;
            loop {
                if let Some(t) = world
                    .get::<Transform>(cursor)
                    .or_else(|| restore.get(&cursor))
                {
                    transforms.push(*t);
                }
                // Batch into the world frame so materials share a single
                // draw across adjacent plots as well as within each plot.
                let Some(parent) = world.get::<ChildOf>(cursor) else {
                    break;
                };
                cursor = parent.parent();
            }
            let affine = transforms
                .iter()
                .rev()
                .fold(bevy::math::Affine3A::IDENTITY, |m, t| {
                    m * t.compute_affine()
                });
            let key = keys
                .entry((mesh.id(), material.0.id(), tag))
                .or_insert_with(|| group_key(source, &material.0, tag))
                .clone();
            groups
                .entry(key)
                .or_insert_with(|| Group {
                    material: material.0.clone(),
                    tag,
                    meshes: vec![],
                })
                .meshes
                .push((entity, mesh.clone(), affine));
        }
    }
    fn finish_classification(&mut self, world: &World) {
        let work = self.classification.take().unwrap();
        self.groups = work
            .groups
            .into_values()
            .filter_map(|group| {
                if group.meshes.len() == 1 && self.compacted_nodes.contains(&group.meshes[0].0) {
                    let (entity, mesh, _) = &group.meshes[0];
                    self.adopted.push((*entity, mesh.clone()));
                    None
                } else if group.meshes.len() > 1
                    || group
                        .meshes
                        .iter()
                        .any(|(entity, ..)| work.source_meshes.contains_key(entity))
                {
                    Some(group)
                } else {
                    None
                }
            })
            .collect();
        let batched: std::collections::HashSet<_> = self
            .groups
            .iter()
            .flat_map(|group| group.meshes.iter().map(|(entity, ..)| *entity))
            .collect();
        self.static_nodes = work
            .static_instances
            .into_iter()
            .filter(|(_, nodes)| {
                nodes.iter().all(|entity| {
                    world.get::<Mesh3d>(*entity).is_none() || batched.contains(entity)
                })
            })
            .flat_map(|(root, nodes)| nodes.into_iter().filter(move |entity| *entity != root))
            .collect();
    }
    /// Merge already visible batches without restoring their thousands of
    /// original mesh entities. Ownership only transfers after GPU readiness.
    pub fn include_batches(&mut self, world: &World, batches: &[Self]) {
        assert_eq!(self.cursor, 0);
        assert!(!self.compacting);
        self.compacting = !batches.is_empty();
        if self.classification.is_none() {
            let groups: BTreeMap<_, _> = std::mem::take(&mut self.groups)
                .into_iter()
                .map(|group| {
                    let mesh = world
                        .resource::<Assets<Mesh>>()
                        .get(&group.meshes[0].1)
                        .unwrap();
                    (group_key(mesh, &group.material, group.tag), group)
                })
                .collect();
            self.classification = Some(Classification {
                groups,
                ..default()
            });
        }
        let groups = &mut self.classification.as_mut().unwrap().groups;
        for batch in batches {
            assert!(batch.ready);
            self.inherited_sources.extend(batch.sources.iter().cloned());
            self.inherited_transforms
                .extend(batch.dormant_transforms.iter().copied());
            for &entity in &batch.nodes {
                let mesh = world.get::<Mesh3d>(entity).unwrap();
                let material = &world
                    .get::<MeshMaterial3d<crate::atmosphere::standard::HazeMaterial>>(entity)
                    .unwrap()
                    .0;
                let tag = world
                    .get::<bevy::mesh::MeshTag>(entity)
                    .map_or(0, |tag| tag.value & 511);
                let source = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
                let key = group_key(source, material, tag);
                groups
                    .entry(key)
                    .or_insert_with(|| Group {
                        material: material.clone(),
                        tag,
                        meshes: vec![],
                    })
                    .meshes
                    .insert(0, (entity, mesh.0.clone(), Affine3A::IDENTITY));
                self.compacted_nodes.insert(entity);
            }
        }
    }
    pub fn compacting(&self) -> bool {
        self.compacting
    }
    pub fn rebuilding(&self) -> bool {
        self.rebuilding
    }
    pub fn finish_merge(&mut self) {
        self.compacting = false;
        self.rebuilding = false;
    }
    pub fn geometry_bytes(&self, world: &World) -> usize {
        let meshes = world.resource::<Assets<Mesh>>();
        self.meshes
            .iter()
            .filter_map(|handle| meshes.get(handle))
            .map(|mesh| {
                mesh.get_vertex_buffer_size() + mesh.get_index_buffer_bytes().map_or(0, <[_]>::len)
            })
            .sum()
    }
    pub fn prepare(&mut self, world: &mut World, parent: Entity) -> Result<(), String> {
        let _profile = crate::profiling::span(world, "kit.batch.prepare");
        let started = bevy::platform::time::Instant::now();
        let classifying = self.classification.is_some();
        loop {
            let cursor = self.cursor;
            self.prepare_group(world, parent)?;
            // A small material group need not consume an entire update. Keep
            // the same time slice and stop when a large copy yields or uploads
            // are waiting for the render world.
            if classifying
                || self.ready
                || self.cursor == cursor
                || started.elapsed().as_secs_f64() >= PREPARATION_SECONDS
            {
                return Ok(());
            }
        }
    }
    fn prepare_group(&mut self, world: &mut World, parent: Entity) -> Result<(), String> {
        if self.ready {
            return Ok(());
        }
        if self.classification.is_some() {
            let started = bevy::platform::time::Instant::now();
            for _ in 0..CLASSIFY_INSTANCES {
                let Some(instance) = self.classification.as_mut().unwrap().instances.pop_front()
                else {
                    break;
                };
                self.classify(world, instance);
                if started.elapsed().as_secs_f64() >= PREPARATION_SECONDS {
                    break;
                }
            }
            if !self.classification.as_ref().unwrap().instances.is_empty() {
                return Ok(());
            }
            self.finish_classification(world);
        }
        if let Some(group) = self.groups.get(self.cursor) {
            let started = bevy::platform::time::Instant::now();
            if self.merging.is_none() {
                let assets = world.resource::<Assets<Mesh>>();
                let mut vertices = 0;
                let mut indices = 0;
                for (_, handle, _) in &group.meshes {
                    let mesh = assets.get(handle).ok_or("Missing rigid batch source")?;
                    vertices += mesh.count_vertices();
                    indices += mesh.indices().map_or(mesh.count_vertices(), |i| i.len());
                }
                self.merging = Some(geometry::Merge::new(
                    assets.get(&group.meshes[0].1).unwrap(),
                    vertices,
                    indices,
                )?);
            }
            while self.source_cursor < group.meshes.len() {
                let (entity, handle, transform) = &group.meshes[self.source_cursor];
                let source = world
                    .resource::<Assets<Mesh>>()
                    .get(handle)
                    .ok_or("Missing rigid batch source")?;
                if self.merging.as_mut().unwrap().append_owned(
                    source,
                    *transform,
                    world
                        .get::<bevy::mesh::MeshTag>(*entity)
                        .map_or(0, |tag| tag.value >> 9),
                )? {
                    self.source_cursor += 1;
                }
                if started.elapsed().as_secs_f64() >= PREPARATION_SECONDS {
                    return Ok(());
                }
            }
            self.source_cursor = 0;
            let prefix = group.meshes.first().and_then(|(entity, mesh, _)| {
                self.compacted_nodes.contains(entity).then_some(mesh)
            });
            let (mesh, bounds) = self.merging.take().unwrap().finish();
            let handle = super::mesh_upload::add_with_prefix(
                world,
                mesh,
                prefix,
                Some(bounds.center.into()),
            )?;
            let node = world
                .spawn((
                    Mesh3d(handle.clone()),
                    bounds,
                    MeshMaterial3d(group.material.clone()),
                    bevy::mesh::MeshTag::new(group.tag),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                    ChildOf(parent),
                ))
                .id();
            super::warm::stage(world, &[node]);
            self.nodes.push(node);
            self.meshes.push(handle);
            self.sources.extend(
                group
                    .meshes
                    .iter()
                    .filter(|(entity, ..)| !self.compacted_nodes.contains(entity))
                    .map(|(entity, mesh, _)| {
                        (
                            *entity,
                            mesh.clone(),
                            world
                                .get::<Transform>(*entity)
                                .copied()
                                .or_else(|| self.restore.get(entity).copied()),
                        )
                    }),
            );
            self.cursor += 1;
        }
        if self.cursor == self.groups.len() && super::warm::ready(world, &self.nodes) {
            self.publish(world);
        }
        Ok(())
    }
    fn publish(&mut self, world: &mut World) {
        for (node, _, _) in &self.sources {
            if world.get::<Mesh3d>(*node).is_none() {
                // Retained batches already hid these originals. Rewriting
                // their visibility dirties thousands of dormant descendants.
                continue;
            }
            let leaf = world
                .get::<Children>(*node)
                .is_none_or(|children| children.is_empty());
            let mut entity = world.entity_mut(*node);
            entity.remove::<Mesh3d>().insert(Visibility::Hidden);
            if leaf {
                entity.remove::<Transform>().remove::<GlobalTransform>();
            }
        }
        for &node in &self.static_nodes {
            let current = world.get::<Transform>(node).copied();
            if let Some(transform) = current.or_else(|| self.restore.get(&node).copied()) {
                self.dormant_transforms.push((node, transform));
                if current.is_some() {
                    world
                        .entity_mut(node)
                        .remove::<Transform>()
                        .remove::<GlobalTransform>();
                }
            }
        }
        // Prior sources are already hidden and dormant. Transfer their restore
        // records without revisiting every authored node on the publication frame.
        self.sources.append(&mut self.inherited_sources);
        self.dormant_transforms
            .append(&mut self.inherited_transforms);
        super::warm::activate(world, &self.nodes);
        for (entity, mesh) in self.adopted.drain(..) {
            self.nodes.push(entity);
            self.meshes.push(mesh);
        }
        self.restore.clear();
        self.ready = true;
        self.groups.clear();
    }
    pub fn ready(&self) -> bool {
        self.ready
    }
    pub fn draws(&self) -> usize {
        self.nodes.len()
    }
    /// Published successors may adopt unchanged groups without any new upload.
    pub fn retire_replaced(mut self, world: &mut World, successor: &Self) {
        let covered: std::collections::BTreeSet<_> = successor
            .sources
            .iter()
            .map(|(entity, ..)| *entity)
            .collect();
        let dormant: std::collections::BTreeSet<_> = successor
            .dormant_transforms
            .iter()
            .map(|(entity, _)| *entity)
            .chain(covered.iter().copied())
            .collect();
        // A cold-climate rebuild excludes hidden bushes and flowers. Keep their
        // originals usable so warming can reveal them again without respawning.
        for (node, transform) in &self.dormant_transforms {
            if !dormant.contains(node)
                && let Ok(mut entity) = world.get_entity_mut(*node)
            {
                entity.insert(*transform);
            }
        }
        for (node, mesh, transform) in &self.sources {
            if !covered.contains(node)
                && let Ok(mut entity) = world.get_entity_mut(*node)
            {
                entity.insert((Mesh3d(mesh.clone()), Visibility::Inherited));
                if let Some(transform) = transform {
                    entity.insert(*transform);
                }
            }
        }
        self.nodes.retain(|node| !successor.nodes.contains(node));
        self.meshes.retain(|mesh| !successor.meshes.contains(mesh));
        self.retire(world);
    }
    pub fn retire(self, world: &mut World) {
        super::warm::forget(world, &self.nodes);
        for node in self.nodes {
            world.despawn(node);
        }
        for mesh in self.meshes {
            super::mesh_upload::retire(world, mesh);
        }
    }
    pub fn clear(mut self, world: &mut World) {
        // Unpublished work never hid its originals. In particular a cancelled
        // rebuild must not restore sources still covered by a retained batch.
        if !self.ready {
            self.retire(world);
            return;
        }
        let dormant = std::mem::take(&mut self.dormant_transforms);
        let sources = std::mem::take(&mut self.sources);
        self.retire(world);
        for (node, transform) in dormant {
            if let Ok(mut entity) = world.get_entity_mut(node) {
                entity.insert(transform);
            }
        }
        for (node, mesh, transform) in sources {
            if let Ok(mut entity) = world.get_entity_mut(node) {
                entity.insert((Mesh3d(mesh), Visibility::Inherited));
                if let Some(transform) = transform {
                    entity.insert(transform);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_world() -> (World, Entity, Handle<Mesh>) {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<crate::atmosphere::standard::HazeMaterial>>();
        world.init_resource::<super::super::warm::KitWarm>();
        let parent = world
            .spawn((Transform::IDENTITY, Visibility::Inherited))
            .id();
        let mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Mesh::from(Cuboid::new(1., 1., 1.)));
        (world, parent, mesh)
    }
    fn test_batch(world: &mut World, mesh: &Handle<Mesh>, x: f32) -> (Batch, Entity) {
        let entity = world
            .spawn((
                Mesh3d(mesh.clone()),
                Transform::from_xyz(x, 0., 0.),
                Visibility::Inherited,
            ))
            .id();
        let batch = Batch {
            groups: vec![Group {
                material: Handle::default(),
                tag: 0,
                meshes: vec![(
                    entity,
                    mesh.clone(),
                    Transform::from_xyz(x, 0., 0.).compute_affine(),
                )],
            }],
            ..default()
        };
        (batch, entity)
    }
    fn finish_geometry(batch: &mut Batch, world: &mut World, parent: Entity) {
        // Tests exercise CPU ownership independently of the real GPU-ready gate.
        for _ in 0..100 {
            if batch.classification.is_none() && batch.cursor == batch.groups.len() {
                return;
            }
            batch.prepare(world, parent).unwrap();
        }
        panic!("batch geometry made no progress");
    }
    #[test]
    fn compaction_keeps_the_old_batches_visible_until_atomic_publication_and_restores_originals() {
        let (mut world, parent, mesh) = test_world();
        let mut prior: Vec<Batch> = vec![];
        let mut originals = vec![];
        for x in [-4., 4.] {
            let (mut batch, entity) = test_batch(&mut world, &mesh, x);
            finish_geometry(&mut batch, &mut world, parent);
            batch.publish(&mut world);
            // An addition is already drawn on its own before board compaction.
            assert_eq!(
                world
                    .resource::<Assets<Mesh>>()
                    .get(&batch.meshes[0])
                    .unwrap()
                    .count_vertices(),
                24
            );
            for visible in &prior {
                for &node in &visible.nodes {
                    assert_eq!(world.get::<Visibility>(node), Some(&Visibility::Inherited));
                }
            }
            originals.push(entity);
            prior.push(batch);
        }
        let old_nodes: Vec<_> = prior.iter().flat_map(|b| b.nodes.iter().copied()).collect();
        let old_meshes: Vec<_> = prior
            .iter()
            .flat_map(|b| b.meshes.iter().cloned())
            .collect();
        let mut combined = Batch::default();
        combined.include_batches(&world, &prior);
        assert!(combined.compacting());
        finish_geometry(&mut combined, &mut world, parent);
        for &entity in &originals {
            assert!(world.get::<Mesh3d>(entity).is_none());
        }
        for &entity in &old_nodes {
            assert_eq!(
                world.get::<Visibility>(entity),
                Some(&Visibility::Inherited)
            );
        }
        assert_eq!(
            world.get::<bevy::camera::visibility::RenderLayers>(combined.nodes[0]),
            Some(&bevy::camera::visibility::RenderLayers::layer(4))
        );
        let merged = world
            .resource::<Assets<Mesh>>()
            .get(&combined.meshes[0])
            .unwrap();
        assert_eq!(merged.count_vertices(), 48);
        combined.publish(&mut world);
        for batch in prior {
            batch.retire(&mut world);
        }
        for &entity in &old_nodes {
            assert!(!world.entities().contains(entity));
        }
        for handle in &old_meshes {
            assert!(world.resource::<Assets<Mesh>>().get(handle).is_none());
        }
        assert_eq!(
            world.get::<Visibility>(combined.nodes[0]),
            Some(&Visibility::Inherited)
        );
        for &entity in &originals {
            assert!(world.get::<Mesh3d>(entity).is_none());
        }
        combined.clear(&mut world);
        for (entity, x) in originals.into_iter().zip([-4., 4.]) {
            assert_eq!(world.get::<Mesh3d>(entity).unwrap().0, mesh);
            assert_eq!(world.get::<Transform>(entity).unwrap().translation.x, x);
            assert_eq!(
                world.get::<Visibility>(entity),
                Some(&Visibility::Inherited)
            );
        }
    }
    #[test]
    fn cancelling_compaction_does_not_reactivate_sources_covered_by_visible_batches() {
        let (mut world, parent, mesh) = test_world();
        let (mut old, original) = test_batch(&mut world, &mesh, 2.);
        finish_geometry(&mut old, &mut world, parent);
        old.publish(&mut world);
        let mut next = Batch::default();
        next.include_batches(&world, std::slice::from_ref(&old));
        next.clear(&mut world);
        assert!(world.get::<Mesh3d>(original).is_none());
        assert_eq!(
            world.get::<Visibility>(old.nodes[0]),
            Some(&Visibility::Inherited)
        );
        old.clear(&mut world);
        assert_eq!(world.get::<Mesh3d>(original).unwrap().0, mesh);
        assert_eq!(world.get::<Transform>(original).unwrap().translation.x, 2.);
    }

    #[test]
    fn large_classifications_yield_without_blocking_a_frame_or_publishing_partial_geometry() {
        let (mut world, parent, _) = test_world();
        let mut batch = Batch {
            classification: Some(Classification {
                instances: (0..4096)
                    .map(|_| ClassifyInstance {
                        root: parent,
                        asset: String::new(),
                        nodes: vec![],
                    })
                    .collect(),
                ..default()
            }),
            ..default()
        };
        batch.prepare(&mut world, parent).unwrap();
        assert!(!batch.ready());
        assert!(!batch.classification.as_ref().unwrap().instances.is_empty());
        assert!(batch.nodes.is_empty());
        finish_geometry(&mut batch, &mut world, parent);
        assert!(batch.ready());
    }

    #[test]
    fn cancelled_lod_rebuild_keeps_dormant_sources_covered_by_the_old_batch() {
        let (mut world, parent, mesh) = test_world();
        let (mut old, original) = test_batch(&mut world, &mesh, 2.);
        finish_geometry(&mut old, &mut world, parent);
        old.publish(&mut world);
        let (mut next, temporary) = test_batch(&mut world, &mesh, 4.);
        // A rebuild can contain unchanged dormant sources alongside a new LOD.
        next.groups[0].meshes.push((
            original,
            mesh.clone(),
            Transform::from_xyz(2., 0., 0.).compute_affine(),
        ));
        next.restore
            .insert(original, Transform::from_xyz(2., 0., 0.));
        finish_geometry(&mut next, &mut world, parent);
        assert!(next.sources.iter().any(|(entity, ..)| *entity == original));
        next.clear(&mut world);
        assert!(world.get::<Mesh3d>(original).is_none());
        assert!(world.get::<Transform>(original).is_none());
        assert_eq!(
            world.get::<Visibility>(old.nodes[0]),
            Some(&Visibility::Inherited)
        );
        assert!(world.get::<Mesh3d>(temporary).is_some());
        old.clear(&mut world);
        assert_eq!(world.get::<Mesh3d>(original).unwrap().0, mesh);
        assert_eq!(world.get::<Transform>(original).unwrap().translation.x, 2.);
    }

    #[test]
    fn publishing_a_rebuild_does_not_dirty_already_dormant_originals() {
        let (mut world, parent, mesh) = test_world();
        let (mut old, original) = test_batch(&mut world, &mesh, 2.);
        finish_geometry(&mut old, &mut world, parent);
        old.publish(&mut world);
        let (mut next, _) = test_batch(&mut world, &mesh, 4.);
        next.groups[0].meshes.push((
            original,
            mesh.clone(),
            Transform::from_xyz(2., 0., 0.).compute_affine(),
        ));
        next.restore
            .insert(original, Transform::from_xyz(2., 0., 0.));
        finish_geometry(&mut next, &mut world, parent);
        world.clear_trackers();
        next.publish(&mut world);
        assert!(
            !world
                .query_filtered::<Entity, Changed<Visibility>>()
                .iter(&world)
                .any(|e| e == original)
        );
        assert!(world.get::<Mesh3d>(original).is_none());
        assert!(world.get::<Transform>(original).is_none());
        next.clear(&mut world);
        assert_eq!(world.get::<Transform>(original).unwrap().translation.x, 2.);
    }

    #[test]
    fn replacing_a_batch_restores_excluded_flora_under_its_hidden_parent() {
        let (mut world, parent, mesh) = test_world();
        let plant = world.spawn((Transform::IDENTITY, Visibility::Hidden)).id();
        let (mut old, original) = test_batch(&mut world, &mesh, 2.);
        world.entity_mut(original).insert(ChildOf(plant));
        finish_geometry(&mut old, &mut world, parent);
        old.publish(&mut world);
        assert!(world.get::<Mesh3d>(original).is_none());
        old.retire_replaced(&mut world, &Batch::default());
        assert_eq!(world.get::<Visibility>(plant), Some(&Visibility::Hidden));
        assert_eq!(world.get::<Mesh3d>(original).unwrap().0, mesh);
        assert_eq!(world.get::<Transform>(original).unwrap().translation.x, 2.);
        assert_eq!(
            world.get::<Visibility>(original),
            Some(&Visibility::Inherited)
        );
        world.entity_mut(plant).insert(Visibility::Inherited);
        assert!(world.get::<Mesh3d>(original).is_some());
    }

    #[test]
    fn unchanged_groups_transfer_ownership_without_uploading_or_reactivating_sources() {
        let (mut world, parent, mesh) = test_world();
        let (mut old, original) = test_batch(&mut world, &mesh, 2.);
        finish_geometry(&mut old, &mut world, parent);
        old.publish(&mut world);
        let node = old.nodes[0];
        let asset = old.meshes[0].clone();
        let mut next = Batch::default();
        next.include_batches(&world, std::slice::from_ref(&old));
        finish_geometry(&mut next, &mut world, parent);
        assert!(next.groups.is_empty());
        assert!(next.ready());
        assert_eq!(next.nodes, vec![node]);
        assert_eq!(next.meshes, vec![asset.clone()]);
        old.retire_replaced(&mut world, &next);
        assert!(world.get::<Mesh3d>(original).is_none());
        assert_eq!(world.get::<Mesh3d>(node).unwrap().0, asset);
        assert!(world.resource::<Assets<Mesh>>().contains(asset.id()));
        next.clear(&mut world);
        assert!(world.get_entity(node).is_err());
        assert!(!world.resource::<Assets<Mesh>>().contains(asset.id()));
        assert_eq!(world.get::<Mesh3d>(original).unwrap().0, mesh);
    }

    #[test]
    fn combines_world_transforms_and_restores_source_geometry() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<crate::atmosphere::standard::HazeMaterial>>();
        world.init_resource::<super::super::warm::KitWarm>();
        let mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Mesh::from(Cuboid::new(1., 1., 1.)));
        let source = world
            .spawn((Mesh3d(mesh.clone()), Visibility::Inherited))
            .id();
        let parent = world
            .spawn((Transform::IDENTITY, Visibility::Inherited))
            .id();
        let mut batch = Batch {
            groups: vec![Group {
                material: Handle::default(),
                tag: 0,
                meshes: vec![
                    (
                        source,
                        mesh.clone(),
                        Transform::from_xyz(4., 0., 0.).compute_affine(),
                    ),
                    (
                        source,
                        mesh.clone(),
                        Transform::from_xyz(-4., 0., 0.).compute_affine(),
                    ),
                ],
            }],
            ..default()
        };
        // Material is irrelevant to the pure geometry half of preparation.
        batch.prepare(&mut world, parent).unwrap();
        let combined = world
            .resource::<Assets<Mesh>>()
            .get(&batch.meshes[0])
            .unwrap();
        assert_eq!(combined.count_vertices(), 48);
        let bevy::mesh::VertexAttributeValues::Float32x3(positions) =
            combined.attribute(Mesh::ATTRIBUTE_POSITION).unwrap()
        else {
            panic!()
        };
        assert!(positions.iter().any(|p| p[0] > 4.));
        assert!(positions.iter().any(|p| p[0] < -4.));
        batch.clear(&mut world);
        assert_eq!(world.get::<Mesh3d>(source).unwrap().0, mesh);
    }
}

#[cfg(test)]
mod affine_tests {
    use super::*;
    #[test]
    fn stretched_connector_normals_remain_perpendicular_to_the_surface() {
        use bevy::{
            asset::RenderAssetUsages,
            mesh::{PrimitiveTopology, VertexAttributeValues},
        };
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0., 0., 0.], [1., 0., -1.], [0., 1., 0.]],
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            vec![
                [
                    std::f32::consts::FRAC_1_SQRT_2,
                    0.,
                    std::f32::consts::FRAC_1_SQRT_2
                ];
                3
            ],
        );
        let transform = Transform::from_scale(Vec3::new(1.1, 0.65, 0.65)).compute_affine()
            * Transform::from_rotation(Quat::from_rotation_y(0.6)).compute_affine();
        let mut stretched = mesh;
        transform_mesh(&mut stretched, transform);
        let Some(VertexAttributeValues::Float32x3(points)) =
            stretched.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("positions");
        };
        let Some(VertexAttributeValues::Float32x3(normals)) =
            stretched.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("normals");
        };
        assert!(
            (Vec3::from_array(points[1]) - transform.transform_point3(Vec3::new(1., 0., -1.)))
                .length()
                < 1e-6
        );
        let normal = Vec3::from_array(normals[0]).normalize();
        for point in &points[1..] {
            assert!(
                normal
                    .dot(Vec3::from_array(*point) - Vec3::from_array(points[0]))
                    .abs()
                    < 1e-6
            );
        }
    }
}
