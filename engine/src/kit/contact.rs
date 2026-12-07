//! Prepare terrain bindings once: conform contact bands, or match lighting
//! normals while preserving the geometry of colour-only surface masks.
use bevy::{mesh::VertexAttributeValues, prelude::*};
use openmars_scene::geometry::{BoardPoint, BodyProjection};

pub struct ContactWork {
    entity: Entity,
    mesh: Mesh,
    finished: bool,
    tag: u32,
    conform_geometry: bool,
    affine: bevy::math::Affine3A,
    inverse: bevy::math::Affine3A,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    weights: Vec<f32>,
    conformed: Vec<[f32; 3]>,
    cursor: usize,
}
impl ContactWork {
    pub fn begin(
        world: &World,
        entity: Entity,
        root: Entity,
        conform_geometry: bool,
    ) -> Result<Self, String> {
        let mut chain = vec![];
        let mut cursor = entity;
        loop {
            chain.push(
                *world
                    .get::<Transform>(cursor)
                    .ok_or("Contact node lacks transform")?,
            );
            if cursor == root {
                break;
            }
            let Some(parent) = world.get::<ChildOf>(cursor) else {
                return Err("Detached contact node".into());
            };
            cursor = parent.parent();
        }
        // Include the tile and body transforms above the instance root.
        let mut cursor = root;
        while let Some(parent) = world.get::<ChildOf>(cursor) {
            cursor = parent.parent();
            if let Some(transform) = world.get::<Transform>(cursor) {
                chain.push(*transform);
            }
        }
        let affine = chain
            .iter()
            .rev()
            .fold(bevy::math::Affine3A::IDENTITY, |m, t| {
                m * t.compute_affine()
            });
        let inverse = affine.inverse();
        let source = &world
            .get::<Mesh3d>(entity)
            .ok_or("Contact node lacks mesh")?
            .0;
        let mut mesh = world
            .resource::<Assets<Mesh>>()
            .get(source)
            .ok_or("Contact mesh not loaded")?
            .clone();
        tessellate(&mut mesh)?;
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            return Err("Contact positions are invalid".into());
        };
        let positions = positions.clone();
        let Some(VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            return Err("Contact normals are invalid".into());
        };
        let normals = normals.clone();
        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            return Err("Contact mask is invalid".into());
        };
        let weights: Vec<_> = colors.iter().map(|c| c[3].clamp(0., 1.)).collect();
        Ok(Self {
            entity,
            mesh,
            tag: (world
                .get::<bevy::mesh::MeshTag>(entity)
                .map_or(0, |t| t.value)
                & !255)
                | if !conform_geometry {
                    9
                } else if world
                    .get::<bevy::mesh::MeshTag>(entity)
                    .is_some_and(|tag| tag.value & 255 == 9)
                {
                    10
                } else {
                    8
                },
            finished: false,
            conform_geometry,
            affine,
            inverse,
            conformed: Vec::with_capacity(positions.len()),
            positions,
            normals,
            weights,
            cursor: 0,
        })
    }
    pub fn advance(&mut self, world: &mut World) -> Result<Option<Handle<Mesh>>, String> {
        if self.finished {
            return Err("Contact work was already published".into());
        }
        let started = bevy::platform::time::Instant::now();
        let terrain = world.resource::<crate::terrain::TerrainState>();
        let Self {
            entity,
            mesh,
            affine,
            inverse,
            positions,
            normals,
            weights,
            conformed,
            cursor,
            finished,
            tag,
            conform_geometry,
        } = self;
        let projection = BodyProjection::MARS;
        let ground = |point: BoardPoint| -> Result<Vec3, String> {
            projection
                .project_content(point, terrain.target_height(point))
                .map(|p| Vec3::from_array(p.map(|v| v as f32)))
                .map_err(|e| e.to_string())
        };
        while *cursor < positions.len() {
            if started.elapsed().as_secs_f64() >= 0.0004 {
                return Ok(None);
            }
            let index = *cursor;
            let p = &positions[index];
            *cursor += 1;
            // A band in both lists has a geometry mask but a full terrain
            // material match, including its lighting normal at the rigid join.
            let normal_weight = if *tag & 255 == 10 { 1. } else { weights[index] };
            if weights[index] == 0. && normal_weight == 0. {
                conformed.push(*p);
                continue;
            }
            let local = Vec3::from_array(*p);
            let world_position = affine.transform_point3(local);
            let direction = world_position.normalize();
            let angle = direction.z.clamp(-1., 1.).acos();
            let xy = Vec2::new(direction.x, direction.y).normalize_or_zero()
                * angle
                * projection.radius() as f32;
            let point = BoardPoint {
                x: xy.x as f64,
                y: xy.y as f64,
            };
            let target = inverse.transform_point3(ground(point)?);
            // Replace local height, rather than adding the elevation twice.
            let blended = p[1] + (target.y + 0.00008 - p[1]) * weights[index];
            conformed.push([
                p[0],
                if *conform_geometry && weights[index] > 0. {
                    blended.max(target.y + 0.00008)
                } else {
                    p[1]
                },
                p[2],
            ]);
            let e = 0.0001;
            let tangent_x = ground(BoardPoint {
                x: point.x + e,
                y: point.y,
            })? - ground(BoardPoint {
                x: point.x - e,
                y: point.y,
            })?;
            let tangent_y = ground(BoardPoint {
                x: point.x,
                y: point.y + e,
            })? - ground(BoardPoint {
                x: point.x,
                y: point.y - e,
            })?;
            let normal = inverse
                .transform_vector3(
                    terrain.contact_normal(point, tangent_x.cross(tangent_y).normalize()),
                )
                .normalize();
            normals[index] = Vec3::from_array(normals[index])
                .lerp(normal, normal_weight)
                .normalize()
                .to_array();
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, std::mem::take(conformed));
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, std::mem::take(normals));
        if mesh.contains_attribute(Mesh::ATTRIBUTE_UV_0) {
            mesh.generate_tangents().map_err(|e| e.to_string())?;
        }
        *finished = true;
        let published = std::mem::replace(
            mesh,
            Mesh::new(
                bevy::mesh::PrimitiveTopology::TriangleList,
                bevy::asset::RenderAssetUsages::default(),
            ),
        );
        let handle = world.resource_mut::<Assets<Mesh>>().add(published);
        world
            .entity_mut(*entity)
            .insert((Mesh3d(handle.clone()), bevy::mesh::MeshTag::new(*tag)));
        Ok(Some(handle))
    }
}

// Contact strips must sample the terrain between authored ring vertices too.
// Preserve every vertex channel while splitting only edges longer than 3 m.
fn tessellate(mesh: &mut Mesh) -> Result<(), String> {
    for _ in 0..5 {
        let positions = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => v,
            _ => return Err("Contact positions are invalid".into()),
        };
        let indices: Vec<_> = mesh
            .indices()
            .map(|v| v.iter().collect())
            .unwrap_or_else(|| (0..positions.len()).collect());
        let mut edges = std::collections::BTreeMap::new();
        for triangle in indices.as_chunks::<3>().0 {
            for (a, b) in [
                (triangle[0], triangle[1]),
                (triangle[1], triangle[2]),
                (triangle[2], triangle[0]),
            ] {
                if Vec3::from_array(positions[a]).distance(Vec3::from_array(positions[b]))
                    > 3. / 318.18
                {
                    let key = (a.min(b), a.max(b));
                    let next = positions.len() + edges.len();
                    edges.entry(key).or_insert(next);
                }
            }
        }
        if edges.is_empty() {
            break;
        }
        if positions.len() + edges.len() > 100_000 {
            return Err("Contact subdivision exceeds vertex budget".into());
        }
        let mut ordered: Vec<_> = edges.iter().map(|(edge, index)| (*index, *edge)).collect();
        ordered.sort_unstable();
        for (_, values) in mesh.attributes_mut() {
            macro_rules! interpolate {
                ($values:expr, $n:expr) => {
                    for (_, (a, b)) in &ordered {
                        $values.push(std::array::from_fn::<_, $n, _>(|i| {
                            ($values[*a][i] + $values[*b][i]) * 0.5
                        }));
                    }
                };
            }
            match values {
                VertexAttributeValues::Float32(v) => {
                    for (_, (a, b)) in &ordered {
                        v.push((v[*a] + v[*b]) * 0.5)
                    }
                }
                VertexAttributeValues::Float32x2(v) => interpolate!(v, 2),
                VertexAttributeValues::Float32x3(v) => interpolate!(v, 3),
                VertexAttributeValues::Float32x4(v) => interpolate!(v, 4),
                _ => return Err("Unsupported contact vertex channel".into()),
            }
        }
        let mut result = vec![];
        for t in indices.as_chunks::<3>().0 {
            let [a, b, c] = [t[0], t[1], t[2]];
            let midpoint = |a: usize, b: usize| edges.get(&(a.min(b), a.max(b))).copied();
            match (midpoint(a, b), midpoint(b, c), midpoint(c, a)) {
                (None, None, None) => result.extend([a, b, c]),
                (Some(d), None, None) => result.extend([a, d, c, d, b, c]),
                (None, Some(e), None) => result.extend([b, e, a, e, c, a]),
                (None, None, Some(f)) => result.extend([c, f, b, f, a, b]),
                (Some(d), Some(e), None) => result.extend([d, b, e, a, d, c, d, e, c]),
                (None, Some(e), Some(f)) => result.extend([e, c, f, b, e, a, e, f, a]),
                (Some(d), None, Some(f)) => result.extend([f, a, d, c, f, b, f, d, b]),
                (Some(d), Some(e), Some(f)) => result.extend([a, d, f, d, b, e, f, e, c, d, e, f]),
            }
        }
        mesh.insert_indices(bevy::mesh::Indices::U32(
            result.into_iter().map(|i| i as u32).collect(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contact_work_conforms_to_the_sphere_and_preserves_the_mask() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<crate::terrain::TerrainState>();
        let mut mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::MAIN_WORLD,
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0., 0., 0.], [0.02, 0., 0.], [0., 0., 0.02]],
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 1., 0.]; 3]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1., 1., 1., 1.]; 3]);
        mesh.insert_indices(bevy::mesh::Indices::U32(vec![0, 2, 1]));
        let handle = world.resource_mut::<Assets<Mesh>>().add(mesh);
        let transform = Transform::from_xyz(0., 0., 2.02)
            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
        let root = world.spawn(transform).id();
        let node = world
            .spawn((Mesh3d(handle), Transform::IDENTITY, ChildOf(root)))
            .id();
        let mut work = ContactWork::begin(&world, node, root, true).unwrap();
        let result = loop {
            if let Some(handle) = work.advance(&mut world).unwrap() {
                break handle;
            }
        };
        let mesh = world.resource::<Assets<Mesh>>().get(&result).unwrap();
        let VertexAttributeValues::Float32x3(positions) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap()
        else {
            panic!()
        };
        for point in positions {
            let radius = transform
                .compute_affine()
                .transform_point3(Vec3::from_array(*point))
                .length();
            assert!(radius > 2.02 && radius < 2.021, "{radius}");
        }
        let VertexAttributeValues::Float32x4(colors) =
            mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap()
        else {
            panic!()
        };
        assert!(colors.iter().all(|c| *c == [1.; 4]));
        assert!(work.advance(&mut world).is_err());
    }
    #[test]
    fn material_matching_preserves_positions_and_only_changes_weighted_normals() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<crate::terrain::TerrainState>();
        let original = vec![[0., 0.007, 0.], [0.02, 0.007, 0.], [0., 0.007, 0.02]];
        let mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::MAIN_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, original.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[1., 0., 0.]; 3])
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[1., 1., 1., 0.], [1.; 4], [1.; 4]],
        )
        .with_inserted_indices(bevy::mesh::Indices::U32(vec![0, 2, 1]));
        let mesh = world.resource_mut::<Assets<Mesh>>().add(mesh);
        let root = world
            .spawn(
                Transform::from_xyz(0., 0., 2.02)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            )
            .id();
        let node = world
            .spawn((
                Mesh3d(mesh),
                Transform::IDENTITY,
                bevy::mesh::MeshTag::new(256),
                ChildOf(root),
            ))
            .id();
        let mut work = ContactWork::begin(&world, node, root, false).unwrap();
        let ready = loop {
            if let Some(mesh) = work.advance(&mut world).unwrap() {
                break mesh;
            }
        };
        let mesh = world.resource::<Assets<Mesh>>().get(&ready).unwrap();
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!()
        };
        let Some(VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!()
        };
        assert_eq!(&positions[..3], &original);
        assert!(positions.iter().all(|p| (p[1] - 0.007).abs() < 1e-8));
        assert_eq!(normals[0], [1., 0., 0.]);
        assert!(normals[1][1] > 0.99);
        assert_eq!(
            world.get::<bevy::mesh::MeshTag>(node).unwrap().value,
            9 | 256
        );
    }
    #[test]
    fn full_terrain_material_matches_normals_even_at_a_rigid_zero_weight_join() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<crate::terrain::TerrainState>();
        let original = vec![[0., 0.007, 0.], [0.003, 0.007, 0.], [0., 0.007, 0.003]];
        let mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::MAIN_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, original.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[1., 0., 0.]; 3])
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[1., 1., 1., 0.], [1., 1., 1., 0.5], [1.; 4]],
        )
        .with_inserted_indices(bevy::mesh::Indices::U32(vec![0, 2, 1]));
        let mesh = world.resource_mut::<Assets<Mesh>>().add(mesh);
        let root = world
            .spawn(
                Transform::from_xyz(0., 0., 2.02)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            )
            .id();
        let node = world
            .spawn((
                Mesh3d(mesh),
                Transform::IDENTITY,
                bevy::mesh::MeshTag::new(9 | 256),
                ChildOf(root),
            ))
            .id();
        let mut work = ContactWork::begin(&world, node, root, true).unwrap();
        let result = loop {
            if let Some(mesh) = work.advance(&mut world).unwrap() {
                break mesh;
            }
        };
        let mesh = world.resource::<Assets<Mesh>>().get(&result).unwrap();
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!()
        };
        let Some(VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!()
        };
        assert_eq!(
            positions[0], original[0],
            "the inner join must remain fixed"
        );
        assert!(positions[1][1] > positions[2][1] && positions[1][1] < original[1][1]);
        assert!(normals.iter().all(|normal| normal[1] > 0.99), "{normals:?}");
        assert_eq!(
            world.get::<bevy::mesh::MeshTag>(node).unwrap().value,
            10 | 256
        );
    }
    #[test]
    fn contact_subdivision_preserves_winding_and_mask_interpolation() {
        let mut mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::MAIN_WORLD,
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0., 0., 0.], [0.05, 0., 0.], [0., 0., 0.05]],
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 1., 0.]; 3]);
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[1., 1., 1., 0.], [1., 1., 1., 1.], [1., 1., 1., 1.]],
        );
        mesh.insert_indices(bevy::mesh::Indices::U32(vec![0, 2, 1]));
        tessellate(&mut mesh).unwrap();
        let VertexAttributeValues::Float32x3(positions) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap()
        else {
            panic!()
        };
        let VertexAttributeValues::Float32x4(colors) =
            mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap()
        else {
            panic!()
        };
        assert!(positions.len() > 3);
        assert_eq!(positions.len(), colors.len());
        assert!(colors.iter().any(|c| c[3] > 0. && c[3] < 1.));
        let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
        let mut area = 0.;
        for t in indices.as_chunks::<3>().0 {
            let p = t.map(|i| Vec3::from_array(positions[i]));
            let normal = (p[1] - p[0]).cross(p[2] - p[0]);
            assert!(normal.y > 0.);
            area += normal.y * 0.5;
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                assert!(p[a].distance(p[b]) <= 3. / 318.18 + 1e-6);
            }
        }
        assert!((area - 0.00125).abs() < 1e-7);
    }
}
