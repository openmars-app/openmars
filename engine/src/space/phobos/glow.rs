//! Draw one continuous band around the apparent outline. Phobos is concave:
//! several silhouette edges can project onto the same pixel near a crater.
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use std::collections::BTreeMap;

const SAMPLES: usize = 256;
const STEP: f32 = std::f32::consts::TAU / SAMPLES as f32;

struct Edge {
    vertices: [u32; 2],
    faces: [usize; 2],
}

pub struct Silhouette {
    planes: Vec<Vec4>,
    front: Vec<bool>,
    edges: Vec<Edge>,
    directions: [Vec2; SAMPLES],
    previous_view: Option<(Vec3, f32)>,
}
impl Silhouette {
    pub fn new(points: &[Vec3], indices: &[u32]) -> Self {
        let mut planes = Vec::new();
        let mut edges = Vec::new();
        let mut unpaired = BTreeMap::new();
        // Weld only for edge matching. Source UVs may split a shared vertex.
        let keys: Vec<_> = points
            .iter()
            .map(|p| (p * 1e6).round().as_ivec3().to_array())
            .collect();
        for &vertices in indices.as_chunks::<3>().0 {
            let [a, b, c] = vertices.map(|i| points[i as usize]);
            let normal = (b - a).cross(c - a);
            if normal.length_squared() == 0. {
                continue;
            }
            let face = planes.len();
            planes.push(normal.extend(-normal.dot(a)));
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                let pair = [vertices[i], vertices[j]];
                let mut key = pair.map(|v| keys[v as usize]);
                key.sort_unstable();
                if let Some(other) = unpaired.remove(&key) {
                    edges.push(Edge {
                        vertices: pair,
                        faces: [other, face],
                    });
                } else {
                    unpaired.insert(key, face);
                }
            }
        }
        Self {
            front: vec![false; planes.len()],
            planes,
            edges,
            directions: std::array::from_fn(|i| Vec2::from_angle(i as f32 * STEP)),
            previous_view: None,
        }
    }
    pub fn mesh(&self) -> Mesh {
        let mut indices = Vec::with_capacity(SAMPLES * 6);
        for i in 0..SAMPLES as u32 {
            let a = 2 * i;
            let b = 2 * ((i + 1) % SAMPLES as u32);
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.; 3]; SAMPLES * 2])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 1., 0.]; SAMPLES * 2])
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_COLOR,
            (0..SAMPLES * 2)
                .map(|i| [1., 1., 1., (i % 2) as f32])
                .collect::<Vec<_>>(),
        )
        .with_inserted_indices(Indices::U32(indices))
    }
    pub fn update(
        &mut self,
        eye: Vec3,
        radius: f32,
        thickness: f32,
        points: &[Vec3],
        hull: &Handle<Mesh>,
        meshes: &mut Assets<Mesh>,
    ) {
        let distance = eye.length();
        if distance <= radius {
            return;
        }
        let toward_eye = eye / distance;
        let perspective = radius / distance;
        if self.previous_view.is_some_and(|(previous, p)| {
            previous.distance_squared(toward_eye) < 1e-6 && (p - perspective).abs() < 0.0005
        }) {
            return;
        }
        self.previous_view = Some((toward_eye, perspective));
        let x = toward_eye.any_orthonormal_vector();
        let y = toward_eye.cross(x);
        let project =
            |p: Vec3| Vec2::new(x.dot(p), y.dot(p)) * (distance / (distance - toward_eye.dot(p)));
        for (f, n) in self.front.iter_mut().zip(&self.planes) {
            *f = n.dot(eye.extend(1.)) >= 0.;
        }
        let mut outline = [0.0f32; SAMPLES];
        for edge in &self.edges {
            if self.front[edge.faces[0]] == self.front[edge.faces[1]] {
                continue;
            }
            let [a, b] = edge.vertices.map(|v| project(points[v as usize]));
            let start = a.y.atan2(a.x);
            let delta = a.perp_dot(b).atan2(a.dot(b));
            let end = start + delta;
            let segment = b - a;
            for k in (start.min(end) / STEP).ceil() as i32..=(start.max(end) / STEP).floor() as i32
            {
                let i = k.rem_euclid(SAMPLES as i32) as usize;
                let denominator = self.directions[i].perp_dot(segment);
                if denominator.abs() > 1e-10 {
                    outline[i] = outline[i].max(a.perp_dot(b) / denominator);
                }
            }
        }
        // Place the band behind the entire body. Foreground terrain and the
        // opaque moon obscure the inner half, including at a grazing angle.
        let depth_scale = (distance + radius) / distance;
        let mut positions = Vec::with_capacity(SAMPLES * 2);
        let mut normals = Vec::with_capacity(SAMPLES * 2);
        for (direction, r) in self.directions.iter().zip(outline) {
            let normal = x * direction.x + y * direction.y;
            let edge = normal * (depth_scale * r / radius);
            for band in [1. - thickness, 1. + thickness] {
                positions.push((edge * band - toward_eye).to_array());
                normals.push(normal.to_array());
            }
        }
        if let Some(mut mesh) = meshes.get_mut(hull) {
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn silhouette_at_axis_and_grazing_views_is_a_closed_band_behind_the_surface() {
        let points = [
            Vec3::X,
            Vec3::Y,
            Vec3::NEG_X,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ];
        let triangles = [
            4, 0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 5, 1, 0, 5, 2, 1, 5, 3, 2, 5, 0, 3,
        ];
        let mut glow = Silhouette::new(&points, &triangles);
        let mut meshes = Assets::default();
        let handle = meshes.add(glow.mesh());
        for eye in [
            Vec3::Z * 3.,
            Vec3::new(1.3, 0.2, 0.5),
            Vec3::new(-1., 1., 0.03),
        ] {
            glow.update(eye, 1., 0.075, &points, &handle, &mut meshes);
            let mesh = meshes.get(&handle).unwrap();
            let Some(VertexAttributeValues::Float32x3(vertices)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("Missing halo positions");
            };
            for &[inner, outer] in vertices.as_chunks::<2>().0 {
                let inner = Vec3::from_array(inner);
                let outer = Vec3::from_array(outer);
                assert!((outer.dot(eye.normalize()) + 1.).abs() < 1e-5);
                assert!(
                    inner.distance(outer) > 0.05,
                    "Every bearing must have glow coverage"
                );
            }
        }
    }
}
