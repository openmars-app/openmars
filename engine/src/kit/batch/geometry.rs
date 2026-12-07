//! Incremental CPU assembly, including an already large settled prefix.
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    math::Affine3A,
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
};
const VERTICES_PER_STEP: usize = 512;
const INDICES_PER_STEP: usize = 4096;
// Keep the full matrix: a rotated child under a stretched connector has
// shear, which cannot be represented by decomposing back to Transform.
fn transform_range(mesh: &mut Mesh, transform: Affine3A, range: std::ops::Range<usize>) {
    if let Some(VertexAttributeValues::Float32x3(points)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        for point in &mut points[range.clone()] {
            *point = transform
                .transform_point3(Vec3::from_array(*point))
                .to_array();
        }
    }
    let normal_matrix = transform.matrix3.inverse().transpose();
    if let Some(VertexAttributeValues::Float32x3(normals)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
    {
        for normal in &mut normals[range.clone()] {
            *normal = (normal_matrix * Vec3::from_array(*normal))
                .normalize_or_zero()
                .to_array();
        }
    }
    if let Some(VertexAttributeValues::Float32x4(tangents)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_TANGENT)
    {
        for tangent in &mut tangents[range] {
            let direction = transform
                .transform_vector3(Vec3::new(tangent[0], tangent[1], tangent[2]))
                .normalize_or_zero();
            *tangent = direction
                .extend(tangent[3] * transform.matrix3.determinant().signum())
                .to_array();
        }
    }
}

#[cfg(test)]
pub(super) fn transform_mesh(mesh: &mut Mesh, transform: Affine3A) {
    let count = mesh.count_vertices();
    transform_range(mesh, transform, 0..count);
}
#[derive(Default)]
struct Cursor {
    vertex: usize,
    index: usize,
    base: usize,
    started: bool,
}
pub(super) struct Merge {
    mesh: Mesh,
    min: Vec3,
    max: Vec3,
    cursor: Cursor,
}
impl Merge {
    pub fn new(source: &Mesh, vertices: usize, indices: usize) -> Result<Self, String> {
        let mut mesh = Mesh::new(source.primitive_topology(), RenderAssetUsages::all());
        for (attribute, values) in source.attributes() {
            let empty = match values {
                VertexAttributeValues::Float32(_) => {
                    VertexAttributeValues::Float32(Vec::with_capacity(vertices))
                }
                VertexAttributeValues::Float32x2(_) => {
                    VertexAttributeValues::Float32x2(Vec::with_capacity(vertices))
                }
                VertexAttributeValues::Float32x3(_) => {
                    VertexAttributeValues::Float32x3(Vec::with_capacity(vertices))
                }
                VertexAttributeValues::Float32x4(_) => {
                    VertexAttributeValues::Float32x4(Vec::with_capacity(vertices))
                }
                _ => return Err("Unsupported rigid batch vertex format".into()),
            };
            mesh.insert_attribute(*attribute, empty);
        }
        if !mesh.contains_attribute(super::super::lod::OWNER) {
            mesh.insert_attribute(
                super::super::lod::OWNER,
                VertexAttributeValues::Float32x2(Vec::with_capacity(vertices)),
            );
        }
        mesh.insert_indices(Indices::U32(Vec::with_capacity(indices)));
        Ok(Self {
            mesh,
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
            cursor: Cursor::default(),
        })
    }
    /// Copies at most one bounded vertex or index range; true finishes a source.
    #[cfg(test)]
    pub fn append(&mut self, source: &Mesh, transform: Affine3A) -> Result<bool, String> {
        self.append_owned(source, transform, 0)
    }
    pub fn append_owned(
        &mut self,
        source: &Mesh,
        transform: Affine3A,
        packed: u32,
    ) -> Result<bool, String> {
        if !self.cursor.started {
            self.cursor.base = self.mesh.count_vertices();
            self.cursor.started = true;
        }
        let count = source.count_vertices();
        if self.cursor.vertex < count {
            let from = self.cursor.vertex;
            let to = (from + VERTICES_PER_STEP).min(count);
            let offset = self.mesh.count_vertices();
            for (attribute, values) in source.attributes() {
                let target = self
                    .mesh
                    .attribute_mut(attribute.id)
                    .ok_or("Missing batch attribute")?;
                match (target, values) {
                    (VertexAttributeValues::Float32(t), VertexAttributeValues::Float32(s)) => {
                        t.extend_from_slice(&s[from..to])
                    }
                    (VertexAttributeValues::Float32x2(t), VertexAttributeValues::Float32x2(s)) => {
                        t.extend_from_slice(&s[from..to])
                    }
                    (VertexAttributeValues::Float32x3(t), VertexAttributeValues::Float32x3(s)) => {
                        t.extend_from_slice(&s[from..to])
                    }
                    (VertexAttributeValues::Float32x4(t), VertexAttributeValues::Float32x4(s)) => {
                        t.extend_from_slice(&s[from..to])
                    }
                    _ => return Err("Incompatible batch attribute".into()),
                }
            }
            if !source.contains_attribute(super::super::lod::OWNER) {
                let Some(VertexAttributeValues::Float32x2(values)) =
                    self.mesh.attribute_mut(super::super::lod::OWNER)
                else {
                    unreachable!()
                };
                values.extend(std::iter::repeat_n(
                    [(packed >> 1) as f32, (packed & 1) as f32],
                    to - from,
                ));
            }
            let range = offset..offset + to - from;
            if transform != Affine3A::IDENTITY {
                transform_range(&mut self.mesh, transform, range.clone());
            }
            let Some(VertexAttributeValues::Float32x3(points)) =
                self.mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                return Err("Missing batch positions".into());
            };
            for point in &points[range] {
                let point = Vec3::from_array(*point);
                self.min = self.min.min(point);
                self.max = self.max.max(point);
            }
            self.cursor.vertex = to;
            return Ok(false);
        }
        let len = source.indices().map_or(count, |i| i.len());
        let to = (self.cursor.index + INDICES_PER_STEP).min(len);
        let Some(Indices::U32(target)) = self.mesh.indices_mut() else {
            unreachable!()
        };
        let base = self.cursor.base as u32;
        match source.indices() {
            Some(Indices::U16(values)) => target.extend(
                values[self.cursor.index..to]
                    .iter()
                    .map(|i| u32::from(*i) + base),
            ),
            Some(Indices::U32(values)) => {
                target.extend(values[self.cursor.index..to].iter().map(|i| *i + base))
            }
            None => target.extend((self.cursor.index..to).map(|i| i as u32 + base)),
        }
        self.cursor.index = to;
        if to == len {
            self.cursor = Cursor::default();
            return Ok(true);
        }
        Ok(false)
    }
    pub fn finish(self) -> (Mesh, Aabb) {
        (self.mesh, Aabb::from_min_max(self.min, self.max))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::primitives::MeshAabb;
    #[test]
    fn logical_generations_survive_merges_without_repurposing_authored_attributes() {
        let source = Mesh::from(Cuboid::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.2, 0.3, 0.4, 0.65]; 24]);
        let mut first = Merge::new(&source, 48, 72).unwrap();
        while !first.append_owned(&source, Affine3A::IDENTITY, 14).unwrap() {}
        while !first.append_owned(&source, Affine3A::IDENTITY, 19).unwrap() {}
        let (prefix, _) = first.finish();
        let mut compact = Merge::new(&prefix, 72, 108).unwrap();
        while !compact
            .append_owned(&prefix, Affine3A::IDENTITY, 0)
            .unwrap()
        {}
        while !compact
            .append_owned(&source, Affine3A::IDENTITY, 22)
            .unwrap()
        {}
        let (mesh, _) = compact.finish();
        let Some(VertexAttributeValues::Float32x2(owner)) =
            mesh.attribute(super::super::super::lod::OWNER)
        else {
            panic!("missing renderer identity")
        };
        assert_eq!(&owner[..24], &[[7., 0.]; 24]);
        assert_eq!(&owner[24..48], &[[9., 1.]; 24]);
        assert_eq!(&owner[48..], &[[11., 0.]; 24]);
        let Some(VertexAttributeValues::Float32x4(colour)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("authored mask lost")
        };
        assert!(colour.iter().all(|c| *c == [0.2, 0.3, 0.4, 0.65]));
        assert_eq!(mesh.attribute(Mesh::ATTRIBUTE_UV_0).unwrap().len(), 72);
    }
    #[test]
    fn ranges_preserve_attributes_indices_transforms_and_bounds_across_large_sources() {
        let mut source = Mesh::from(Cuboid::new(2., 3., 4.));
        source.insert_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[0.1, 0.2, 0.3, 0.4]; source.count_vertices()],
        );
        source.insert_attribute(
            Mesh::ATTRIBUTE_TANGENT,
            vec![[1., 0., 0., 1.]; source.count_vertices()],
        );
        // An already settled prefix is much larger than an authored primitive.
        let primitive = source.clone();
        for _ in 0..140 {
            source.merge(&primitive).unwrap();
        }
        let transform = Transform::from_xyz(4., -2., 1.)
            .with_scale(Vec3::new(1.22, 0.65, 0.65))
            .compute_affine()
            * Affine3A::from_quat(Quat::from_rotation_y(0.6));
        let mut expected = source.clone();
        let mut next = primitive.clone();
        transform_mesh(&mut next, transform);
        expected.merge(&next).unwrap();
        let mut merge = Merge::new(
            &source,
            expected.count_vertices(),
            expected.indices().unwrap().len(),
        )
        .unwrap();
        let mut steps = 0;
        for (mesh, pose) in [(&source, Affine3A::IDENTITY), (&primitive, transform)] {
            loop {
                let before_v = merge.mesh.count_vertices();
                let before_i = merge.mesh.indices().unwrap().len();
                let done = merge.append(mesh, pose).unwrap();
                assert!(merge.mesh.count_vertices() - before_v <= VERTICES_PER_STEP);
                assert!(merge.mesh.indices().unwrap().len() - before_i <= INDICES_PER_STEP);
                steps += 1;
                if done {
                    break;
                }
            }
        }
        assert!(steps > 6);
        let (actual, bounds) = merge.finish();
        for (attribute, values) in expected.attributes() {
            assert_eq!(
                actual.attribute(attribute.id).unwrap().get_bytes(),
                values.get_bytes()
            );
        }
        assert_eq!(
            actual.indices().unwrap().iter().collect::<Vec<_>>(),
            expected.indices().unwrap().iter().collect::<Vec<_>>()
        );
        let expected_bounds = expected.get_aabb().unwrap();
        assert_eq!(bounds.center, expected_bounds.center);
        assert_eq!(bounds.half_extents, expected_bounds.half_extents);
        assert_eq!(source.count_vertices(), primitive.count_vertices() * 141);
    }
    #[test]
    fn indexed_and_unindexed_sources_keep_every_triangle() {
        let source = Mesh::from(Cuboid::default());
        let mut unindexed = source.clone();
        unindexed.duplicate_vertices();
        let mut merge = Merge::new(
            &source,
            source.count_vertices() + unindexed.count_vertices(),
            72,
        )
        .unwrap();
        while !merge.append(&source, Affine3A::IDENTITY).unwrap() {}
        while !merge.append(&unindexed, Affine3A::IDENTITY).unwrap() {}
        let (mesh, _) = merge.finish();
        let indices = mesh.indices().unwrap().iter().collect::<Vec<_>>();
        assert_eq!(indices.len(), 72);
        assert_eq!(&indices[36..], &(24..60).collect::<Vec<_>>());
    }
}
