//! Exercise nuclear draw specializations during loading, without a game event.
use super::{
    blast_compositor::{NuclearView, Probe, Volume},
    blast_material::{WaveMaterial, WaveUniform},
    debris_material::DebrisMaterial,
    material::{NuclearMaskMaterial, NuclearMaterial, NuclearPass, NuclearUniform, Textures},
};
use bevy::{
    camera::{
        RenderTarget,
        visibility::{NoFrustumCulling, RenderLayers},
    },
    core_pipeline::{prepass::DepthPrepass, tonemapping::Tonemapping},
    prelude::*,
    render::{
        render_resource::*,
        renderer::{RenderAdapter, RenderDevice, RenderQueue},
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[derive(Resource, Default)]
struct Warmup {
    done: bool,
    camera: Option<Entity>,
    nodes: Vec<Entity>,
    meshes: Vec<Handle<Mesh>>,
    nuclear: Vec<Handle<NuclearMaterial>>,
    mask: Option<Handle<NuclearMaskMaterial>>,
    wave: Option<Handle<WaveMaterial>>,
    missile: Option<Handle<crate::atmosphere::standard::HazeMaterial>>,
    debris: Vec<Handle<DebrisMaterial>>,
    target: Option<Handle<Image>>,
    mask_target: Option<Handle<Image>>,
    buffers: Vec<Buffer>,
    encoded: Arc<AtomicBool>,
}
pub fn prepare(world: &mut World) -> Result<bool, String> {
    let mut warm = world.remove_resource::<Warmup>().unwrap_or_default();
    let outcome = (|| {
        if warm.done {
            return Ok(true);
        }
        if warm.camera.is_none() {
            let Some(target) = world
                .resource::<crate::terrain::surface::SurfaceRuntime>()
                .warm_target()
            else {
                return Ok(false);
            };
            let Some(mars) = crate::assets::texture(world, "textures/planets/mars/surface") else {
                return Ok(false);
            };
            let Some(debris) = super::debris_scene::prepare(world) else {
                return Ok(false);
            };
            let device = world.resource::<RenderDevice>().clone();
            let queue = world.resource::<RenderQueue>().clone();
            let mut parameters = UniformBuffer::from(NuclearUniform {
                surface: Vec4::new(123., 0., 1., 0.),
                gouges: [Vec4::ZERO; 5],
                entrance: Vec4::new(0., 0., 0., 1.),
            });
            parameters.set_label(Some("nuclear warm parameters"));
            parameters.write_buffer(&device, &queue);
            let mut highlights =
                UniformBuffer::from(crate::terrain::materials::HighlightUniform::default());
            highlights.set_label(Some("nuclear warm highlights"));
            highlights.write_buffer(&device, &queue);
            let atmosphere = world
                .resource::<crate::atmosphere::AtmosphereRuntime>()
                .binding()?;
            warm.buffers = vec![
                parameters.buffer().unwrap().clone(),
                highlights.buffer().unwrap().clone(),
            ];
            let mesh = Mesh::new(
                bevy::mesh::PrimitiveTopology::TriangleList,
                bevy::asset::RenderAssetUsages::RENDER_WORLD,
            )
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![[-0.1, -0.1, 0.], [0.1, -0.1, 0.], [0., 0.1, 0.]],
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 0., 1.]; 3])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0., 0.], [1., 0.], [0.5, 1.]])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0., 0.], [1., 0.], [0.5, 1.]])
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1., 0., 0., 1.]; 3])
            .with_inserted_attribute(super::material::DIRECTION, vec![[0., 0., 1.]; 3])
            .with_inserted_indices(bevy::mesh::Indices::U32(vec![0, 1, 2]));
            let mesh = world.resource_mut::<Assets<Mesh>>().add(mesh);
            warm.meshes.push(mesh.clone());
            for pass in [NuclearPass::Bowl, NuclearPass::Scorch] {
                let material =
                    world
                        .resource_mut::<Assets<NuclearMaterial>>()
                        .add(NuclearMaterial {
                            atmosphere: atmosphere.clone(),
                            parameters: parameters.buffer().unwrap().clone(),
                            highlights: highlights.buffer().unwrap().clone(),
                            textures: Textures {
                                pass,
                                mars: mars.clone(),
                                highlight_data: None,
                            },
                        });
                warm.nodes.push(
                    world
                        .spawn((
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(material.clone()),
                            Transform::IDENTITY,
                            Visibility::Visible,
                            RenderLayers::layer(4),
                            NoFrustumCulling,
                        ))
                        .id(),
                );
                warm.nuclear.push(material);
            }
            let mask =
                world
                    .resource_mut::<Assets<NuclearMaskMaterial>>()
                    .add(NuclearMaskMaterial {
                        parameters: parameters.buffer().unwrap().clone(),
                    });
            warm.nodes.push(
                world
                    .spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(mask.clone()),
                        Transform::IDENTITY,
                        Visibility::Visible,
                        RenderLayers::layer(4),
                        NoFrustumCulling,
                    ))
                    .id(),
            );
            warm.mask = Some(mask);
            let missile_mesh = world
                .resource_mut::<Assets<Mesh>>()
                .add(super::blast_geometry::missile());
            let wave_mesh = world
                .resource_mut::<Assets<Mesh>>()
                .add(super::blast_geometry::wave());
            warm.meshes
                .extend([missile_mesh.clone(), wave_mesh.clone()]);
            let missile = crate::atmosphere::standard::material(
                world,
                StandardMaterial {
                    base_color: Color::srgb_u8(0x59, 0x63, 0x3d),
                    perceptual_roughness: 0.85,
                    ..default()
                },
            )?;
            warm.nodes.push(
                world
                    .spawn((
                        Mesh3d(missile_mesh),
                        MeshMaterial3d(missile.clone()),
                        Transform::IDENTITY,
                        Visibility::Visible,
                        RenderLayers::layer(4),
                        NoFrustumCulling,
                    ))
                    .id(),
            );
            warm.missile = Some(missile);
            let wave = world
                .resource_mut::<Assets<WaveMaterial>>()
                .add(WaveMaterial {
                    parameters: WaveUniform {
                        center_radius: Vec4::new(0., 0., -2.03, 2.02),
                    },
                });
            warm.nodes.push(
                world
                    .spawn((
                        Mesh3d(wave_mesh),
                        MeshMaterial3d(wave.clone()),
                        Transform::IDENTITY,
                        Visibility::Visible,
                        RenderLayers::layer(4),
                        NoFrustumCulling,
                    ))
                    .id(),
            );
            warm.wave = Some(wave);
            for (mesh, material, transform) in &debris.parts {
                warm.nodes.push(
                    world
                        .spawn((
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(material.clone()),
                            *transform,
                            Visibility::Visible,
                            RenderLayers::layer(4),
                            NoFrustumCulling,
                        ))
                        .id(),
                );
                warm.debris.push(material.clone());
            }
            crate::kit::warm::stage(world, &warm.nodes);
            let mask_node = warm
                .nodes
                .iter()
                .copied()
                .find(|&node| {
                    world
                        .get::<MeshMaterial3d<NuclearMaskMaterial>>(node)
                        .is_some()
                })
                .unwrap();
            world.entity_mut(mask_node).insert(RenderLayers::layer(3));
            crate::kit::warm::stage_mask(world, mask_node);
            let mask_target = world
                .resource_mut::<Assets<Image>>()
                .add(Image::new_target_texture(
                    32,
                    32,
                    // Match the terrain mask targets. Their binary values are
                    // exact in sRGB, and WebGL2 cannot use alternate-format views.
                    TextureFormat::Rgba8UnormSrgb,
                    None,
                ));
            warm.mask_target = Some(mask_target.clone());
            warm.nodes.push(
                world
                    .spawn((
                        Camera3d::default(),
                        Camera {
                            order: -27,
                            ..default()
                        },
                        bevy::camera::CompositingSpace::Linear,
                        RenderTarget::Image(mask_target.into()),
                        Msaa::Off,
                        Tonemapping::None,
                        RenderLayers::layer(3),
                        Transform::from_xyz(0., 0., 6.8).looking_at(Vec3::ZERO, Vec3::Y),
                    ))
                    .id(),
            );

            let format = super::blast_compositor::cloud_format(
                world
                    .resource::<RenderAdapter>()
                    .get_texture_format_features(TextureFormat::Rgba16Float),
            );
            let cloud = world
                .resource_mut::<Assets<Image>>()
                .add(Image::new_target_texture(32, 32, format, None));
            warm.target = Some(cloud.clone());
            warm.camera = Some(
                world
                    .spawn((
                        Camera3d {
                            depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT
                                | TextureUsages::TEXTURE_BINDING)
                                .into(),
                            ..default()
                        },
                        Camera {
                            order: -26,
                            ..default()
                        },
                        RenderTarget::Image(target.into()),
                        DepthPrepass,
                        Msaa::Off,
                        Tonemapping::None,
                        RenderLayers::layer(4),
                        Transform::from_xyz(0., 0., 6.8).looking_at(Vec3::ZERO, Vec3::Y),
                        NuclearView {
                            target: cloud,
                            extent: [32, 32],
                            world_from_board: Mat4::IDENTITY,
                            volumes: vec![Volume {
                                local: Mat4::IDENTITY,
                                age: 1.,
                                seed: 123,
                            }],
                            encoded: warm.encoded.clone(),
                            probe: Arc::new(Probe::default()),
                        },
                    ))
                    .id(),
            );
            return Ok(false);
        }
        if !warm.encoded.load(Ordering::Acquire) || !crate::kit::warm::ready(world, &warm.nodes) {
            return Ok(false);
        }
        crate::kit::warm::forget(world, &warm.nodes);
        if let Some(camera) = warm.camera.take() {
            world.despawn(camera);
        }
        for node in warm.nodes.drain(..) {
            world.despawn(node);
        }
        for mesh in warm.meshes.drain(..) {
            world.resource_mut::<Assets<Mesh>>().remove(mesh.id());
        }
        for material in warm.nuclear.drain(..) {
            world
                .resource_mut::<Assets<NuclearMaterial>>()
                .remove(material.id());
        }
        for material in warm.debris.drain(..) {
            world
                .resource_mut::<Assets<DebrisMaterial>>()
                .remove(material.id());
        }
        if let Some(material) = warm.mask.take() {
            world
                .resource_mut::<Assets<NuclearMaskMaterial>>()
                .remove(material.id());
        }
        if let Some(material) = warm.wave.take() {
            world
                .resource_mut::<Assets<WaveMaterial>>()
                .remove(material.id());
        }
        if let Some(material) = warm.missile.take() {
            world
                .resource_mut::<Assets<crate::atmosphere::standard::HazeMaterial>>()
                .remove(material.id());
        }
        if let Some(target) = warm.target.take() {
            world.resource_mut::<Assets<Image>>().remove(target.id());
        }
        if let Some(target) = warm.mask_target.take() {
            world.resource_mut::<Assets<Image>>().remove(target.id());
        }
        for buffer in warm.buffers.drain(..) {
            buffer.destroy();
        }
        warm.done = true;
        Ok(true)
    })();
    world.insert_resource(warm);
    outcome
}
