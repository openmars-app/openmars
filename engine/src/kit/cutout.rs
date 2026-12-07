//! Authored terrain openings share the terrain's screen-space mask target.
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::RenderLayers,
    mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::*,
    shader::ShaderRef,
};
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct CutoutMaterial {}
impl Material for CutoutMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://openmars_engine/kit/cutout.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        Self::vertex_shader()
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
        descriptor.vertex.buffers = vec![
            layout
                .0
                .get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?,
        ];
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_compare = Some(CompareFunction::Always);
            depth.depth_write_enabled = Some(false);
        }
        if let Some(fragment) = &mut descriptor.fragment {
            for target in fragment.targets.iter_mut().flatten() {
                target.write_mask = ColorWrites::RED;
                target.blend = None;
            }
        }
        Ok(())
    }
}
pub struct CutoutPlugin;
impl Plugin for CutoutPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "cutout.wesl");
        app.add_plugins(MaterialPlugin::<CutoutMaterial>::default());
    }
}
pub fn spawn(
    world: &mut World,
    root: Entity,
    polygon: &[[f64; 2]],
) -> (Handle<Mesh>, Handle<CutoutMaterial>) {
    let positions: Vec<_> = polygon
        .iter()
        .map(|p| [p[0] as f32, 0.001, p[1] as f32])
        .collect();
    let indices: Vec<_> = (1..polygon.len() as u32 - 1)
        .flat_map(|i| [0, i, i + 1])
        .collect();
    let mesh = world.resource_mut::<Assets<Mesh>>().add(
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U32(indices)),
    );
    let material = world
        .resource_mut::<Assets<CutoutMaterial>>()
        .add(CutoutMaterial {});
    world.spawn((
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        Transform::default(),
        Visibility::Inherited,
        RenderLayers::layer(1),
        ChildOf(root),
    ));
    (mesh, material)
}

/// Animate polygon area, not radius, around its area centroid.
pub fn animate(world: &mut World, mesh: &Handle<Mesh>, polygon: &[[f64; 2]], progress: f64) {
    let mut cross_sum = 0.;
    let mut center = [0.; 2];
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        let cross = a[0] * b[1] - b[0] * a[1];
        cross_sum += cross;
        center[0] += (a[0] + b[0]) * cross;
        center[1] += (a[1] + b[1]) * cross;
    }
    center.iter_mut().for_each(|v| *v /= 3. * cross_sum);
    let radius = progress.clamp(0., 1.).sqrt();
    let positions: Vec<_> = polygon
        .iter()
        .map(|p| {
            [
                (center[0] + (p[0] - center[0]) * radius) as f32,
                0.001,
                (center[1] + (p[1] - center[1]) * radius) as f32,
            ]
        })
        .collect();
    if let Some(mut mesh) = world.resource_mut::<Assets<Mesh>>().get_mut(mesh) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    }
}
