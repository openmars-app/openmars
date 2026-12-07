//! Surface paths are infrastructure between authored entry points.
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use openmars_scene::asset_connections::PathSegment;
pub type PathAssets = (
    Handle<Mesh>,
    Handle<crate::atmosphere::standard::HazeMaterial>,
);
pub fn spawn(
    world: &mut World,
    parent: Entity,
    paths: &[PathSegment],
) -> Result<Option<PathAssets>, String> {
    if paths.is_empty() {
        return Ok(None);
    }
    let mut transforms = vec![];
    let mut node = Some(parent);
    while let Some(entity) = node {
        if let Some(transform) = world.get::<Transform>(entity) {
            transforms.push(*transform);
        }
        node = world.get::<ChildOf>(entity).map(|p| p.parent());
    }
    let affine = transforms
        .iter()
        .rev()
        .fold(bevy::math::Affine3A::IDENTITY, |m, t| {
            m * t.compute_affine()
        });
    let inverse = affine.inverse();
    let mut positions = vec![];
    let mut normals = vec![];
    let mut uv = vec![];
    let mut indices = vec![];
    // Short spans follow the curved/raised surface; one tile-wide quad can
    // disappear below the globe between its correctly projected endpoints.
    let segments: Vec<_> = paths
        .iter()
        .flat_map(|path| {
            let from = Vec3::from_array(path.from.map(|v| v as f32));
            let to = Vec3::from_array(path.to.map(|v| v as f32));
            let count = (from.distance(to) / (2. / 318.18)).ceil().max(1.) as usize;
            (0..count).map(move |index| PathSegment {
                from: from
                    .lerp(to, index as f32 / count as f32)
                    .to_array()
                    .map(f64::from),
                to: from
                    .lerp(to, (index + 1) as f32 / count as f32)
                    .to_array()
                    .map(f64::from),
                width: path.width,
            })
        })
        .collect();
    for path in &segments {
        let from = Vec3::from_array(path.from.map(|v| v as f32));
        let to = Vec3::from_array(path.to.map(|v| v as f32));
        let side = (to - from).cross(Vec3::Y).normalize_or_zero() * path.width as f32 * 0.5;
        let mut polygon = vec![from + side, from - side, to - side, to + side];
        let inradius = 49.91f32 / 318.18;
        for normal in [
            Vec2::X,
            Vec2::new(0.5, 0.8660254),
            Vec2::new(-0.5, 0.8660254),
        ]
        .into_iter()
        {
            for normal in [normal, -normal] {
                let mut clipped = vec![];
                for i in 0..polygon.len() {
                    let a = polygon[i];
                    let b = polygon[(i + 1) % polygon.len()];
                    let da = normal.dot(Vec2::new(a.x, a.z)) - inradius;
                    let db = normal.dot(Vec2::new(b.x, b.z)) - inradius;
                    if da <= 0. {
                        clipped.push(a);
                    }
                    if (da <= 0.) != (db <= 0.) {
                        clipped.push(a + (b - a) * (da / (da - db)));
                    }
                }
                polygon = clipped;
            }
        }
        let offset = positions.len() as u32;
        for p in &polygon {
            let point = {
                let position = affine.transform_point3(Vec3::new(p.x, 0., p.z)).normalize();
                let r = position.z.clamp(-1., 1.).acos() * 2.02;
                let xy = Vec2::new(position.x, position.y).normalize_or_zero() * r;
                openmars_scene::geometry::BoardPoint {
                    x: xy.x as f64,
                    y: xy.y as f64,
                }
            };
            let height = world
                .resource::<crate::terrain::TerrainState>()
                .target_height(point)
                + 0.00015;
            let projected = openmars_scene::geometry::BodyProjection::MARS
                .project_content(point, height)
                .map_err(|e| e.to_string())?;
            let position = Vec3::from_array(projected.map(|v| v as f32));
            positions.push(inverse.transform_point3(position).to_array());
            normals.push(
                inverse
                    .transform_vector3(position.normalize())
                    .normalize()
                    .to_array(),
            );
            uv.push([p.x, p.z]);
        }
        for i in 1..polygon.len().saturating_sub(1) {
            indices.extend([offset, offset + i as u32 + 1, offset + i as u32]);
        }
    }
    let mesh = world.resource_mut::<Assets<Mesh>>().add(
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(indices)),
    );
    let material = crate::atmosphere::standard::material(
        world,
        StandardMaterial {
            base_color: Color::srgb(0.23, 0.22, 0.21),
            perceptual_roughness: 0.9,
            ..default()
        },
    )?;
    let weather = if world
        .get::<super::instance::WeatherShelter>(parent)
        .is_some_and(|s| !s.0)
    {
        256
    } else {
        0
    };
    world.spawn((
        bevy::mesh::MeshTag::new(weather),
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        Transform::default(),
        Visibility::Inherited,
        ChildOf(parent),
    ));
    Ok(Some((mesh, material)))
}
