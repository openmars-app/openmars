//! Scene instances built from catalog layouts, with shared immutable geometry.
use super::instance::ModelInstance;
use super::library::KitLibrary;
use bevy::prelude::*;
use openmars_scene::{SceneTile, tile_layout::TileLayout};
use std::collections::{BTreeMap, BTreeSet};

const PREPARATION_SECONDS: f64 = 0.00075;
const ADMISSION_NODES: usize = 48;

#[derive(Resource, Default)]
pub struct KitRuntime {
    pub plots: BTreeMap<String, Plot>,
    waiting: bool,
    last_lod: Option<(Vec3, i32, Vec2)>,
    camera_sample: Option<(Vec3, bevy::platform::time::Instant)>,
    camera_velocity: Vec3,
    fading: Vec<(ModelInstance, f32, Entity)>,
    retired_lod_owners: Vec<u32>,
    lod_visible: Vec<Entity>,
    batch: Option<super::batch::Batch>,
    retained_batches: Vec<super::batch::Batch>,
    batch_root: Option<Entity>,
    batch_signature: Vec<(Entity, usize)>,
    rebatching: bool,
    batch_defer_until: f32,
    merge_start: usize,
}
pub struct Plot {
    visual: openmars_scene::SceneTileVisual,
    coordinate: (i32, i32, i32),
    layout: std::sync::Arc<TileLayout>,
    root: Entity,
    instances: Vec<ModelInstance>,
    ready: bool,
    retiring: bool,
    pending_lods: BTreeMap<usize, ModelInstance>,
    born: Option<f64>,
    rest: Vec<Transform>,
    to_spawn: std::collections::VecDeque<(String, Transform, usize)>,
    rise: Vec<f64>,
    paths: Option<super::paths::PathAssets>,
    cutouts: Vec<(Handle<Mesh>, Handle<super::cutout::CutoutMaterial>)>,
    vegetation_climate: Option<(i32, u32, u32, u32)>,
    species_temperature: Option<i32>,
    desired_assets: Vec<String>,
    sight_radius: f32,
    settle_seconds: f64,
    animated_after_placement: Vec<usize>,
    placement_sampled: bool,
}
fn projected_lod(pixels: f32, current: usize, levels: usize) -> usize {
    let far = levels.saturating_sub(1);
    let desired = if pixels > 96. {
        0
    } else if pixels > 32. {
        1.min(far)
    } else {
        far
    };
    if desired < current {
        let threshold = if desired == 0 { 96. } else { 32. };
        if pixels < threshold * 1.2 {
            return current.min(far);
        }
    } else if desired > current {
        let threshold = if current == 0 { 96. } else { 32. };
        if pixels > threshold * 0.8 {
            return current.min(far);
        }
    }
    desired
}
fn projected_pixels(radius: f32, center: Vec3, eye: Vec3, css_height: f32, fov: f32) -> f32 {
    radius * css_height / (fov * 0.5).tan() / (center.distance(eye) - radius).max(0.01)
}
pub(super) fn lod_radius(asset: &openmars_scene::asset_catalog::CatalogAsset, scale: Vec3) -> f32 {
    let horizontal = asset.footprint.radius as f32 * scale.x.abs().max(scale.z.abs());
    horizontal.max((asset.height + asset.depth) as f32 * scale.y.abs() * 0.5)
}
fn model_radius(asset: &openmars_scene::asset_catalog::CatalogAsset, pose: &Transform) -> f32 {
    let scale = pose.scale.abs();
    let horizontal = asset.footprint.radius as f32 * scale.x.max(scale.z);
    let vertical = asset.height.max(asset.depth) as f32 * scale.y;
    pose.translation.length() + horizontal.hypot(vertical) + 0.03
}
fn admission_cost(world: &World, asset: &str, lod: usize) -> Result<usize, String> {
    let handle = world.resource::<KitLibrary>().model(asset, lod)?;
    let model = world
        .resource::<Assets<bevy::gltf::Gltf>>()
        .get(&handle)
        .ok_or("Missing model")?;
    Ok(model.nodes.len()
        + model
            .meshes
            .iter()
            .filter_map(|handle| world.resource::<Assets<bevy::gltf::GltfMesh>>().get(handle))
            .map(|mesh| mesh.primitives.len())
            .sum::<usize>())
}
fn placement_height(
    world: &World,
    point: openmars_scene::geometry::BoardPoint,
    sampler: Option<&openmars_scene::landscape::LandscapeSampler>,
) -> Result<f64, String> {
    match sampler {
        Some(sampler) => sampler.placement_height(point).map_err(|e| e.to_string()),
        None => Ok(world
            .resource::<crate::terrain::TerrainState>()
            .target_height(point)),
    }
}
fn root_transform(
    tile: &SceneTile,
    world: &World,
    sampler: Option<&openmars_scene::landscape::LandscapeSampler>,
) -> Result<Transform, String> {
    use bevy::math::{DQuat, DVec3};
    use openmars_scene::geometry::{AxialPoint, BodyProjection};
    let body =
        openmars_scene::view::BodyId::from_location(&tile.location).ok_or("Unknown tile body")?;
    let projection = if body == openmars_scene::view::BodyId::Mars {
        BodyProjection::MARS
    } else {
        crate::space::picking::projection(body, Some(crate::space::config::config(body).radius))
            .ok_or("Missing body projection")?
    };
    let point = projection.hex_center(AxialPoint {
        q: tile.q,
        r: tile.r,
    });
    let height = if body == openmars_scene::view::BodyId::Mars {
        placement_height(world, point, sampler)?
    } else {
        0.
    };
    let origin = DVec3::from_array(
        projection
            .project_content(point, height)
            .map_err(|e| e.to_string())?,
    );
    // Preserve board azimuth: glTF X is board X and glTF -Z is board Y.
    let rotation = DQuat::from_rotation_arc(DVec3::Z, origin.normalize())
        * DQuat::from_rotation_x(std::f64::consts::FRAC_PI_2);
    if body == openmars_scene::view::BodyId::Mars {
        Ok(Transform::from_translation(origin.as_vec3()).with_rotation(rotation.as_quat()))
    } else {
        let seconds = world
            .resource::<crate::terrain::surface::SurfaceRuntime>()
            .motion_step() as f64
            / 60.;
        let pose = crate::space::config::in_mars_frame(
            crate::space::config::body_pose(body, seconds)?,
            seconds,
        )?;
        Ok(
            Transform::from_translation(pose.local_to_world(origin).as_vec3())
                .with_rotation((pose.rotation * rotation).as_quat()),
        )
    }
}
pub fn update(world: &mut World) -> Result<(), String> {
    let _profile = crate::profiling::span(world, "kit.update");
    let Some(scene) = world.resource::<crate::scene::SceneState>().0.clone() else {
        reset(world);
        return Ok(());
    };
    let Some(catalog) = world.resource::<KitLibrary>().catalog.clone() else {
        return Ok(());
    };
    let mut runtime = world.remove_resource::<KitRuntime>().unwrap_or_default();
    let (css_size, fov) = {
        let view = world.resource::<crate::world::WorldView>();
        (
            view.size,
            crate::world::framed_camera(view).map_or(42f32.to_radians(), |(_, _, fov)| fov),
        )
    };
    let outcome = (|| {
        let wanted: BTreeMap<_, _> = scene
            .tiles
            .iter()
            .filter(|t| {
                t.visual.as_ref().is_some_and(|v| {
                    v.request.kind != openmars_scene::tile_appearance::TileKind::Terrain
                })
            })
            .map(|t| (t.id.clone(), t))
            .collect();
        let removed: Vec<_> = runtime
            .plots
            .iter()
            .filter(|(id, p)| {
                wanted
                    .get(*id)
                    .is_none_or(|t| t.visual.as_ref() != Some(&p.visual))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in removed {
            let retire = runtime.plots.get(&id).is_some_and(|plot| {
                world
                    .resource::<crate::nuclear::timeline::Timeline>()
                    .live(plot.coordinate)
                    && !world.resource::<crate::scene::PresentationState>().settling
            });
            if retire {
                runtime.clear_batches(world);
                runtime.plots.get_mut(&id).unwrap().retiring = true;
                continue;
            }
            if let Some(plot) = runtime.plots.remove(&id) {
                runtime.clear_batches(world);
                world.despawn(plot.root);
                if let Some((mesh, material)) = plot.paths {
                    world.resource_mut::<Assets<Mesh>>().remove(mesh.id());
                    world
                        .resource_mut::<Assets<crate::atmosphere::standard::HazeMaterial>>()
                        .remove(material.id());
                }
                for (mesh, material) in plot.cutouts {
                    world.resource_mut::<Assets<Mesh>>().remove(mesh.id());
                    world
                        .resource_mut::<Assets<super::cutout::CutoutMaterial>>()
                        .remove(material.id());
                }
                for (_, instance) in plot.pending_lods {
                    super::lod::release(world, instance.lod_owner);
                    instance.remove(world);
                }
                for instance in plot.instances {
                    super::lod::release(world, instance.lod_owner);
                    instance.remove(world);
                }
            }
        }
        runtime.waiting = false;
        for (id, tile) in &wanted {
            if runtime.plots.contains_key(id) && tile.location == "mars" {
                continue;
            }
            if let Some(plot) = runtime.plots.get_mut(id) {
                let transform = root_transform(tile, world, None)?;
                if world.get::<Transform>(plot.root) != Some(&transform) {
                    world.entity_mut(plot.root).insert(transform);
                }
                continue;
            }
            let visual = tile.visual.as_ref().unwrap();
            let Some(layout) = super::preparation::get(world, visual) else {
                runtime.waiting = true;
                continue;
            };
            let surface = world.resource::<crate::terrain::surface::SurfaceRuntime>();
            let sampler = if tile.location == "mars"
                && !surface.prepared_for(&scene, [tile.q, tile.r, tile.s])
            {
                // Contact skirts conform many vertices to the published surface.
                // Other models only need their destination height at each anchor.
                let Some(sampler) = surface.placement_sampler(&scene).filter(|_| {
                    layout.instances.iter().all(|i| {
                        let asset = &catalog.assets[&i.asset];
                        asset.contact.is_empty() && asset.terrain_match.is_empty()
                    })
                }) else {
                    runtime.waiting = true;
                    continue;
                };
                Some(sampler)
            } else {
                None
            };
            let transform = root_transform(tile, world, sampler)?;
            let body = openmars_scene::view::BodyId::from_location(&tile.location)
                .ok_or("Unknown tile body")?;
            let mut to_spawn = std::collections::VecDeque::new();
            let inverse = transform.compute_affine().inverse();
            let eye = world.resource::<crate::world::WorldView>().eye();
            for instance in &layout.instances {
                let metadata = &catalog.assets[&instance.asset];
                let radius =
                    lod_radius(metadata, Vec3::from_array(instance.scale.map(|v| v as f32)));
                let center = transform
                    .transform_point(Vec3::from_array(instance.position.map(|v| v as f32)));
                let pixels = projected_pixels(radius, center, eye, css_size.y, fov);
                let lod = projected_lod(
                    pixels,
                    if pixels > 96. {
                        0
                    } else if pixels > 32. {
                        1
                    } else {
                        metadata.lods.len().saturating_sub(1)
                    },
                    metadata.lods.len(),
                );
                to_spawn.push_back((
                    instance.asset.clone(),
                    {
                        let mut position = Vec3::from_array(instance.position.map(|v| v as f32));
                        if tile.location == "mars" {
                            let projection = openmars_scene::geometry::BodyProjection::MARS;
                            let center =
                                projection.hex_center(openmars_scene::geometry::AxialPoint {
                                    q: tile.q,
                                    r: tile.r,
                                });
                            let point = openmars_scene::geometry::BoardPoint {
                                x: center.x + instance.position[0],
                                y: center.y - instance.position[2],
                            };
                            let height = placement_height(world, point, sampler)?;
                            let projected = projection
                                .project_content(point, height)
                                .map_err(|e| e.to_string())?;
                            let local = inverse
                                .transform_point3(Vec3::from_array(projected.map(|v| v as f32)));
                            position.y += local.y;
                        }
                        Transform::from_translation(position)
                    }
                    .with_rotation(Quat::from_rotation_y(-instance.rotation as f32))
                    .with_scale(Vec3::from_array(instance.scale.map(|v| v as f32))),
                    lod,
                ));
            }
            let root = world
                .spawn((
                    transform,
                    Visibility::Hidden,
                    super::instance::HighlightBody(body),
                    super::instance::WeatherShelter(matches!(
                        visual.request.cover,
                        Some(openmars_scene::tile_appearance::Cover::Dome)
                    )),
                ))
                .id();
            let paths = super::paths::spawn(world, root, &layout.paths)?;
            let cutouts = layout
                .openings
                .iter()
                .map(|opening| super::cutout::spawn(world, root, &opening.polygon))
                .collect();
            let instances = vec![];
            let rise = layout
                .instances
                .iter()
                .enumerate()
                .map(|(index, instance)| {
                    let p = &instance.position;
                    layout
                        .instances
                        .iter()
                        .enumerate()
                        .filter(|(_, other)| {
                            (other.position[0] - p[0]).abs() < 1e-8
                                && (other.position[2] - p[2]).abs() < 1e-8
                        })
                        .map(|(_, other)| {
                            other.position[1] + catalog.assets[&other.asset].height * other.scale[1]
                        })
                        .fold(
                            catalog.assets[&layout.instances[index].asset].height
                                * layout.instances[index].scale[1],
                            f64::max,
                        )
                })
                .collect();
            let sight_radius = to_spawn
                .iter()
                .map(|(asset, pose, _)| {
                    let metadata = &catalog.assets[asset];
                    if metadata.tags.iter().any(|tag| tag == "tree") {
                        // Runtime climate can replace a tree with any authored species.
                        catalog
                            .assets
                            .values()
                            .filter(|asset| asset.tags.iter().any(|tag| tag == "tree"))
                            .map(|asset| model_radius(asset, pose))
                            .fold(0.03, f32::max)
                    } else {
                        model_radius(metadata, pose)
                    }
                })
                .fold(0.03, f32::max);
            let rest = to_spawn.iter().map(|(_, pose, _)| *pose).collect();
            let settle_seconds = layout
                .instances
                .iter()
                .flat_map(|i| catalog.assets[&i.asset].clips.iter())
                .filter(|c| c.purpose == openmars_scene::asset_catalog::ClipPurpose::Placement)
                .map(|c| c.duration)
                .fold(2., f64::max);
            let animated_after_placement = layout
                .instances
                .iter()
                .enumerate()
                .filter_map(|(index, instance)| {
                    let asset = &catalog.assets[&instance.asset];
                    (!asset.effects.is_empty()
                        || asset.clips.iter().any(|clip| {
                            clip.purpose != openmars_scene::asset_catalog::ClipPurpose::Placement
                        }))
                    .then_some(index)
                })
                .collect();
            runtime.plots.insert(
                id.clone(),
                Plot {
                    visual: visual.clone(),
                    coordinate: (tile.q, tile.r, tile.s),
                    layout,
                    root,
                    instances,
                    ready: false,
                    cutouts,
                    retiring: false,
                    pending_lods: BTreeMap::new(),
                    born: None,
                    rest,
                    to_spawn,
                    rise,
                    paths,
                    vegetation_climate: None,
                    species_temperature: None,
                    desired_assets: Vec::new(),
                    sight_radius,
                    settle_seconds,
                    animated_after_placement,
                    placement_sampled: false,
                },
            );
        }
        let tree_pool = |conifer: bool| -> Vec<String> {
            catalog
                .assets
                .iter()
                .filter(|(id, a)| {
                    a.tags.iter().any(|t| t == "tree")
                        && matches!(id.as_str(), "tree_pine" | "tree_spruce" | "tree_fir")
                            == conifer
                })
                .map(|(id, _)| id.clone())
                .collect()
        };
        if runtime
            .plots
            .values()
            .any(|plot| plot.species_temperature != Some(scene.temperature))
        {
            let conifers = tree_pool(true);
            let broadleaf = tree_pool(false);
            let warm = ((f64::from(scene.temperature) + 6.) / 8.).clamp(0., 1.);
            for plot in runtime
                .plots
                .values_mut()
                .filter(|plot| plot.species_temperature != Some(scene.temperature))
            {
                let sheltered = matches!(
                    plot.visual.request.cover,
                    Some(openmars_scene::tile_appearance::Cover::Dome)
                );
                let seed = plot.visual.seed;
                plot.desired_assets = plot
                    .layout
                    .instances
                    .iter()
                    .enumerate()
                    .map(|(index, source)| {
                        if !sheltered
                            && catalog.assets[&source.asset]
                                .tags
                                .iter()
                                .any(|tag| tag == "tree")
                        {
                            let rank = ((u64::from(seed) ^ (index as u64).wrapping_mul(0x9e3779b9))
                                .wrapping_mul(0x85ebca6b)
                                % 10000) as f64
                                / 10000.;
                            let pool = if rank >= warm * 0.8 {
                                &conifers
                            } else {
                                &broadleaf
                            };
                            if !pool.is_empty() {
                                return pool[(seed as usize + index) % pool.len()].clone();
                            }
                        }
                        source.asset.clone()
                    })
                    .collect();
                plot.species_temperature = Some(scene.temperature);
            }
        }
        // Bound scene-spawner work by actual hierarchy size. Repeated small
        // models can share a frame; a large site remains one admission.
        let mut admission_budget = ADMISSION_NODES;
        for plot in runtime.plots.values_mut() {
            while let Some((_, _, lod)) = plot.to_spawn.front() {
                let asset = &plot.desired_assets[plot.instances.len()];
                let cost = admission_cost(world, asset, *lod)?;
                if cost > admission_budget && admission_budget < ADMISSION_NODES {
                    break;
                }
                admission_budget = admission_budget.saturating_sub(cost.max(1));
                let (_, transform, lod) = plot.to_spawn.pop_front().unwrap();
                let mut instance =
                    ModelInstance::spawn_lod(world, plot.root, asset, transform, lod)?;
                instance.lod_owner = super::lod::allocate(world)?;
                plot.instances.push(instance);
                if admission_budget == 0 {
                    break;
                }
            }
            if admission_budget == 0 {
                break;
            }
        }
        let eye = world.resource::<crate::world::WorldView>().eye();
        let frustum = world
            .query_filtered::<&bevy::camera::primitives::Frustum, With<crate::assets::AssetCamera>>(
            )
            .iter(world)
            .next()
            .copied();
        let visible: Vec<_> = runtime
            .plots
            .values()
            .filter(|plot| {
                frustum.is_none_or(|frustum| {
                    frustum.intersects_sphere(
                        &bevy::camera::primitives::Sphere {
                            center: world
                                .get::<Transform>(plot.root)
                                .unwrap()
                                .translation
                                .into(),
                            radius: plot.sight_radius,
                        },
                        false,
                    )
                })
            })
            .map(|plot| plot.root)
            .collect();
        let now = bevy::platform::time::Instant::now();
        if let Some((previous, time)) = runtime.camera_sample {
            let dt = now.duration_since(time).as_secs_f32().clamp(0.001, 0.1);
            let velocity = (eye - previous) / dt;
            runtime.camera_velocity = runtime
                .camera_velocity
                .lerp(velocity, 1. - (-dt / 0.07).exp());
        }
        runtime.camera_sample = Some((eye, now));
        let predicted = eye + (runtime.camera_velocity * 0.2).clamp_length_max(0.75);
        let refresh_lods = runtime.lod_visible != visible
            || runtime.last_lod.is_none_or(|(last, temperature, size)| {
                last.distance_squared(eye) > 0.000004
                    || temperature != scene.temperature
                    || size != css_size
            });
        runtime.lod_visible = visible;
        if refresh_lods {
            runtime.last_lod = Some((eye, scene.temperature, css_size));
        }
        let mut lod_order: Vec<_> = runtime
            .plots
            .iter()
            .filter(|(_, p)| {
                p.ready
                    && !p.retiring
                    && (runtime.lod_visible.contains(&p.root) || !p.pending_lods.is_empty())
                    && (refresh_lods || !p.pending_lods.is_empty())
            })
            .map(|(id, p)| {
                (
                    id.clone(),
                    world
                        .get::<Transform>(p.root)
                        .unwrap()
                        .translation
                        .distance_squared(eye),
                )
            })
            .collect();
        lod_order.sort_by(|a, b| a.1.total_cmp(&b.1));
        // Only the same model must finish fading before another replacement.
        // Independent buildings and trees can prepare together under the global
        // admission and fade limits, instead of serializing the entire tile.
        let fading_roots: BTreeSet<_> = runtime
            .fading
            .iter()
            .map(|(_, _, replacement)| *replacement)
            .collect();
        for (id, _) in lod_order {
            let plot = runtime.plots.get_mut(&id).unwrap();
            let root = *world.get::<Transform>(plot.root).unwrap();
            for (index, instance) in plot.instances.iter_mut().enumerate() {
                let levels = instance.lod_levels;
                let center = root.transform_point(plot.rest[index].translation);
                let radius = instance.lod_radius;
                let pixels = projected_pixels(radius, center, eye, css_size.y, fov);
                let predicted_pixels = projected_pixels(radius, center, predicted, css_size.y, fov);
                // Prepare the detail needed along the camera's next 200ms. Keep
                // current detail when moving away until its actual hysteresis edge.
                let target = projected_lod(pixels.max(predicted_pixels), instance.lod(), levels);
                let species = plot.desired_assets[index].as_str();
                if plot
                    .pending_lods
                    .get(&index)
                    .is_some_and(|pending| pending.lod() != target || pending.asset != species)
                {
                    let obsolete = plot.pending_lods.remove(&index).unwrap();
                    super::lod::release(world, obsolete.lod_owner);
                    obsolete.remove(world);
                }
                if plot.pending_lods.contains_key(&index) || fading_roots.contains(&instance.root) {
                    continue;
                }
                if (target != instance.lod() || instance.asset != species)
                    && plot.pending_lods.len() < 4
                    && admission_budget > 0
                {
                    let cost = admission_cost(world, species, target)?;
                    if cost > admission_budget && admission_budget < ADMISSION_NODES {
                        continue;
                    }
                    admission_budget = admission_budget.saturating_sub(cost.max(1));
                    let transform = plot.rest[index];
                    let mut replacement =
                        ModelInstance::spawn_lod(world, plot.root, species, transform, target)?;
                    replacement.lod_owner = super::lod::allocate(world)?;
                    replacement.lod_generation = instance.lod_generation ^ 1;
                    super::lod::begin(world, replacement.lod_owner, 1, 0., true);
                    plot.pending_lods.insert(index, replacement);
                }
            }
        }
        // Admission is bounded by hierarchy size above. Give binding its own
        // slice; planning visible LODs must not consume that entire allowance.
        let preparation_started = bevy::platform::time::Instant::now();
        let mut prepared_any = false;
        let mut pending_order: Vec<_> = runtime
            .plots
            .iter()
            .filter(|(_, p)| !p.pending_lods.is_empty())
            .map(|(id, p)| {
                (
                    id.clone(),
                    world
                        .get::<Transform>(p.root)
                        .unwrap()
                        .translation
                        .distance_squared(eye),
                )
            })
            .collect();
        pending_order.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (id, _) in pending_order {
            let plot = runtime.plots.get_mut(&id).unwrap();
            let mut ready = vec![];
            for (index, pending) in &mut plot.pending_lods {
                if prepared_any
                    && preparation_started.elapsed().as_secs_f64() >= PREPARATION_SECONDS
                {
                    break;
                }
                prepared_any = true;
                let prepared = pending.prepare(world)?;
                // Known pipelines can prepare while hidden. Do not submit
                // staging geometry to the main view just to discard every
                // fragment through its LOD mask before publication.
                if world.get::<Visibility>(pending.root) != Some(&Visibility::Hidden) {
                    world.entity_mut(pending.root).insert(Visibility::Hidden);
                }
                if prepared {
                    ready.push(*index);
                }
            }
            if !ready.is_empty() {
                runtime.last_lod = None;
            }
            for index in ready {
                // Finish publishing the current batch before another handoff
                // changes its source entities. Repeatedly cancelling partial
                // batches leaves hundreds of replacement draws unbatched for
                // the whole zoom transition.
                if runtime.fading.len() >= 24
                    || runtime.batch.as_ref().is_some_and(|batch| !batch.ready())
                {
                    break;
                }
                let next = plot.pending_lods.remove(&index).unwrap();
                // Resolve the logical site's current pose before deciding which
                // replacement nodes are rigid. Placement-only nodes initially
                // carry AnimatedMesh, even for an already settled site; staging
                // them earlier exposes a second body over the retained batch.
                let seconds = world
                    .resource::<crate::terrain::surface::SurfaceRuntime>()
                    .motion_step() as f32
                    / 60.;
                let reduced = world.resource::<crate::scene::MotionPreference>().0;
                next.sample_at(
                    world,
                    seconds,
                    reduced,
                    plot.born.map(|born| seconds - born as f32),
                    None,
                );
                world.entity_mut(next.root).insert(Visibility::Inherited);
                if let Some(batch) = runtime.batch.take() {
                    if batch.ready() {
                        runtime.retained_batches.push(batch);
                    } else {
                        batch.clear(world);
                    }
                    // Collect a bounded cohort rather than copying the settled
                    // board again for every first-ready replacement.
                    runtime.batch_defer_until = seconds + 0.05;
                }
                runtime.rebatching = true;
                runtime.batch_signature.clear();
                let old = std::mem::replace(&mut plot.instances[index], next);
                super::effects::remove(world, old.root);
                super::lod::begin(world, old.lod_owner, 1, seconds, reduced);
                super::lod::begin(world, plot.instances[index].lod_owner, 0, seconds, reduced);
                runtime.retired_lod_owners.push(old.lod_owner);
                runtime
                    .fading
                    .push((old, seconds, plot.instances[index].root));
                plot.vegetation_climate = None;
            }
        }
        for plot in runtime.plots.values_mut().filter(|p| !p.ready) {
            let mut ready = true;
            for instance in &mut plot.instances {
                if prepared_any
                    && preparation_started.elapsed().as_secs_f64() >= PREPARATION_SECONDS
                    && !instance.ready
                {
                    ready = false;
                    break;
                }
                prepared_any |= !instance.ready;
                ready &= instance.prepare(world)?;
            }
            if ready && plot.to_spawn.is_empty() {
                plot.ready = true;
                if !world.resource::<crate::scene::PresentationState>().settling {
                    plot.born = Some(
                        world
                            .resource::<crate::terrain::surface::SurfaceRuntime>()
                            .motion_step() as f64
                            / 60.,
                    );
                }
                world.entity_mut(plot.root).insert(Visibility::Inherited);
            }
        }
        let seconds = world
            .resource::<crate::terrain::surface::SurfaceRuntime>()
            .motion_step() as f32
            / 60.;
        let reduced = world.resource::<crate::scene::MotionPreference>().0;
        let mut remaining_fades = Vec::new();
        let mut completed_fade = false;
        for (old, start, replacement) in runtime.fading.drain(..) {
            if reduced || seconds - start >= 0.15 || world.get_entity(old.root).is_err() {
                old.remove(world);
                completed_fade = true;
            } else {
                let age = world
                    .get::<ChildOf>(old.root)
                    .and_then(|parent| {
                        runtime
                            .plots
                            .values()
                            .find(|plot| plot.root == parent.parent())
                    })
                    .and_then(|plot| plot.born)
                    .map(|born| seconds - born as f32);
                old.sample_at(world, seconds, reduced, age, None);
                // Effects were removed at handoff; the retiring geometry samples
                // the same logical animation clock without a second emitter.
                remaining_fades.push((old, start, replacement));
            }
        }
        runtime.fading = remaining_fades;
        if completed_fade {
            // Revisit models whose next replacement was deferred by a fade,
            // even if the camera has stopped.
            runtime.last_lod = None;
        }
        let entry = world.resource::<crate::scene::WorldEntryState>().0.tiles;
        let vegetation_climate = (
            scene.temperature,
            scene.oxygen,
            scene.oceans,
            scene.max_oceans,
        );
        let climate =
            openmars_scene::climate::from_parameters(openmars_scene::climate::ClimateParameters {
                temperature: scene.temperature as f64,
                oxygen: scene.oxygen as f64,
                oceans: scene.oceans as f64,
                max_oceans: scene.max_oceans as f64,
            })
            .map_err(|e| e.to_string())?;
        let mut vegetation_changed = false;
        for plot in runtime.plots.values_mut() {
            if let Some(born) = plot.born {
                for (opening, (mesh, _)) in plot.layout.openings.iter().zip(&plot.cutouts) {
                    let age = if reduced {
                        f64::MAX
                    } else {
                        f64::from(seconds) - born
                    };
                    let value = opening.opening.as_ref().map_or(1., |motion| {
                        motion
                            .keys
                            .windows(2)
                            .find_map(|keys| {
                                (age < keys[1][0]).then(|| {
                                    let t = ((age - keys[0][0]) / (keys[1][0] - keys[0][0]))
                                        .clamp(0., 1.);
                                    keys[0][1] + t * (keys[1][1] - keys[0][1])
                                })
                            })
                            .unwrap_or(1.)
                    });
                    if opening
                        .opening
                        .as_ref()
                        .is_some_and(|motion| age <= motion.keys.last().unwrap()[0] + 0.05)
                    {
                        super::cutout::animate(world, mesh, &opening.polygon, value);
                    }
                }
            }
            if plot.ready {
                let visibility = if entry == openmars_scene::view::TileEntry::Hidden {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                };
                if world.get::<Visibility>(plot.root) != Some(&visibility) {
                    world.entity_mut(plot.root).insert(visibility);
                }
            }
            if plot.retiring {
                let timeline = world.resource::<crate::nuclear::timeline::Timeline>();
                let start = timeline.start(plot.coordinate);
                let age = start.map(|s| {
                    world
                        .resource::<crate::terrain::surface::SurfaceRuntime>()
                        .step()
                        .saturating_sub(s.step) as f64
                        / 60.
                        * 0.8
                        - 0.8
                });
                for (index, instance) in plot.instances.iter().enumerate() {
                    let params = openmars_scene::geometry::collapse::CollapseParameters::new(
                        plot.visual.seed as u64 + index as u64,
                    );
                    let t = if reduced {
                        1.
                    } else {
                        age.map_or(0., |age| params.progress(age))
                    };
                    let source = &plot.layout.instances[index];
                    let asset = &catalog.assets[&source.asset];
                    let mut transform = plot.rest[index];
                    transform.translation.y -=
                        ((asset.height + asset.depth + 0.03) * source.scale[1] * t) as f32;
                    transform.rotation *= Quat::from_axis_angle(
                        Vec3::new(
                            params.direction.cos() as f32,
                            0.,
                            params.direction.sin() as f32,
                        ),
                        (params.tilt * t) as f32,
                    );
                    world.entity_mut(instance.root).insert(transform);
                }
            }
            if !plot.retiring
                && plot
                    .born
                    .is_some_and(|born| f64::from(seconds) - born <= 1.2)
            {
                for (index, instance) in plot.instances.iter().enumerate() {
                    let source = &plot.layout.instances[index];
                    let age = plot.born.map_or(10., |born| f64::from(seconds) - born);
                    let delay = ((source.position[0] + source.position[2]).abs() * 2.).min(0.35);
                    let t = if reduced {
                        1.
                    } else {
                        ((age - delay) / 0.8).clamp(0., 1.)
                    };
                    let eased = t * t * (3. - 2. * t);
                    if plot.born.is_some()
                        && age <= 1.2
                        && !catalog.assets[&instance.asset].clips.iter().any(|clip| {
                            clip.purpose == openmars_scene::asset_catalog::ClipPurpose::Placement
                        })
                    {
                        let mut pose = plot.rest[index];
                        pose.translation.y -= ((1. - eased) * plot.rise[index]) as f32;
                        world.entity_mut(instance.root).insert(pose);
                    }
                }
            }
            let refresh_vegetation = plot.vegetation_climate != Some(vegetation_climate);
            let age = plot.born.map(|born| seconds - born as f32);
            if plot.ready {
                if plot.placement_sampled {
                    for &index in &plot.animated_after_placement {
                        plot.instances[index].sample_at(world, seconds, reduced, age, None);
                    }
                } else {
                    for instance in &plot.instances {
                        instance.sample_at(world, seconds, reduced, age, None);
                    }
                    plot.placement_sampled = age.is_none_or(|t| t >= plot.settle_seconds as f32);
                }
            }
            if !refresh_vegetation {
                continue;
            }
            for (index, instance) in plot.instances.iter().enumerate() {
                let asset = &catalog.assets[&instance.asset];
                if instance.ready
                    && asset.category == openmars_scene::asset_catalog::AssetCategory::Vegetation
                    && !matches!(
                        plot.visual.request.cover,
                        Some(openmars_scene::tile_appearance::Cover::Dome)
                    )
                    && !asset.tags.iter().any(|tag| tag == "world-tree")
                {
                    let density = if asset.tags.iter().any(|t| t == "tree") {
                        // Cold greenery is a conifer stand; warming replaces
                        // species, rather than making three quarters of it vanish.
                        1.
                    } else if asset.tags.iter().any(|t| t == "bush") {
                        climate.bush
                    } else if asset.tags.iter().any(|t| t == "flower") {
                        climate.flower
                    } else {
                        climate.grass
                    };
                    let rank = ((plot.visual.seed as u64 ^ (index as u64).wrapping_mul(0x9e3779b9))
                        .wrapping_mul(0x85ebca6b)
                        % 10000) as f64
                        / 10000.;
                    let visibility = if rank < density {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    };
                    if world.get::<Visibility>(instance.root) != Some(&visibility) {
                        // Newly admitted plots have not joined a batch yet.
                        // Existing geometry only needs rebuilding when its
                        // actual seasonal visibility changes.
                        vegetation_changed |= plot.vegetation_climate.is_some();
                        super::lod::begin(
                            world,
                            instance.lod_owner,
                            u32::from(visibility == Visibility::Hidden),
                            seconds,
                            reduced,
                        );
                        world.entity_mut(instance.root).insert(visibility);
                    }
                }
            }
            if plot.ready {
                plot.vegetation_climate = Some(vegetation_climate);
            }
        }
        let signature: Vec<_> = runtime
            .plots
            .values()
            .map(|plot| (plot.root, plot.instances.len()))
            .collect();
        if vegetation_changed {
            if let Some(batch) = runtime.batch.take() {
                if batch.ready() {
                    runtime.retained_batches.push(batch);
                } else {
                    batch.clear(world);
                }
            }
            runtime.rebatching = true;
            runtime.batch_signature.clear();
        }
        if seconds >= runtime.batch_defer_until
            && runtime.plots.values().all(|plot| {
                plot.ready
                    && !plot.retiring
                    && plot
                        .born
                        .is_none_or(|born| seconds - born as f32 > plot.settle_seconds as f32)
            })
        {
            let root = *runtime.batch_root.get_or_insert_with(|| {
                world
                    .spawn((Transform::IDENTITY, Visibility::Inherited))
                    .id()
            });
            if runtime.batch_signature != signature {
                // A newly placed plot joins the board without reactivating
                // thousands of already batched meshes for the duration of its
                // emergence. Existing batches remain resident and visible.
                if let Some(batch) = runtime.batch.take() {
                    if batch.ready() {
                        runtime.retained_batches.push(batch);
                    } else {
                        batch.clear(world);
                    }
                }
                runtime.batch_signature = signature;
            }
            let lod_in_flight = runtime.last_lod.is_none()
                || !runtime.fading.is_empty()
                || runtime
                    .plots
                    .values()
                    .any(|plot| !plot.pending_lods.is_empty());
            if runtime.batch.is_none() {
                runtime.batch = Some(if runtime.retained_batches.len() >= 4 {
                    runtime.combine_batches(world, lod_in_flight)
                } else {
                    super::batch::Batch::new(runtime.plots.values().flat_map(|plot| {
                        plot.instances.iter().filter(|instance| {
                            instance
                                .nodes
                                .iter()
                                .any(|entity| world.get::<Mesh3d>(*entity).is_some())
                        })
                    }))
                });
            }
            if !runtime.retained_batches.is_empty()
                && (runtime.retained_batches.len() >= 3 || !lod_in_flight)
                && runtime.batch.as_ref().is_some_and(|batch| {
                    batch.ready() && !batch.compacting() && !batch.rebuilding()
                })
            {
                // Merge replacement cohorts while the settled board stays
                // resident. Rebuild the full board at the end of the transition
                // or when the replacement geometry reaches its byte limit.
                runtime.retained_batches.push(runtime.batch.take().unwrap());
                runtime.batch = Some(runtime.combine_batches(world, lod_in_flight));
            }
            // Bookkeeping may already consume the soft slice on a full board.
            // Always admit one bounded operation so preparation cannot starve.
            runtime.batch.as_mut().unwrap().prepare(world, root)?;
            if runtime
                .batch
                .as_ref()
                .is_some_and(|batch| batch.ready() && (batch.compacting() || batch.rebuilding()))
            {
                for batch in runtime.retained_batches.drain(runtime.merge_start..) {
                    batch.retire_replaced(world, runtime.batch.as_ref().unwrap());
                }
                runtime.merge_start = 0;
                runtime.batch.as_mut().unwrap().finish_merge();
                runtime.rebatching = !runtime.retained_batches.is_empty();
            } else if runtime.retained_batches.is_empty()
                && runtime.batch.as_ref().is_some_and(|batch| batch.ready())
            {
                runtime.rebatching = false;
            }
            let visibility = if entry == openmars_scene::view::TileEntry::Hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            if world.get::<Visibility>(root) != Some(&visibility) {
                world.entity_mut(root).insert(visibility);
            }
        }
        if runtime.retained_batches.is_empty()
            && runtime.batch.as_ref().is_some_and(|batch| batch.ready())
        {
            let fading: BTreeSet<_> = runtime
                .fading
                .iter()
                .map(|(old, ..)| old.lod_owner)
                .collect();
            runtime.retired_lod_owners.retain(|id| {
                if fading.contains(id) {
                    true
                } else {
                    super::lod::release(world, *id);
                    false
                }
            });
        }
        Ok(())
    })();
    world.insert_resource(runtime);
    outcome
}
pub fn reset(world: &mut World) {
    super::preparation::reset(world);
    super::effects::reset(world);
    let mut runtime = world.remove_resource::<KitRuntime>().unwrap_or_default();
    runtime.clear_batches(world);
    if let Some(root) = runtime.batch_root {
        world.despawn(root);
    }
    for (instance, _, _) in runtime.fading.drain(..) {
        instance.remove(world);
    }
    for id in runtime.retired_lod_owners.drain(..) {
        super::lod::release(world, id);
    }
    for (_, plot) in runtime.plots {
        world.despawn(plot.root);
        if let Some((mesh, material)) = &plot.paths {
            world.resource_mut::<Assets<Mesh>>().remove(mesh.id());
            world
                .resource_mut::<Assets<crate::atmosphere::standard::HazeMaterial>>()
                .remove(material.id());
        }
        for (mesh, material) in &plot.cutouts {
            world.resource_mut::<Assets<Mesh>>().remove(mesh.id());
            world
                .resource_mut::<Assets<super::cutout::CutoutMaterial>>()
                .remove(material.id());
        }
        for (_, instance) in plot.pending_lods {
            super::lod::release(world, instance.lod_owner);
            instance.remove(world);
        }
        for instance in plot.instances {
            super::lod::release(world, instance.lod_owner);
            instance.remove(world);
        }
    }
    world.insert_resource(KitRuntime::default());
}

impl KitRuntime {
    fn combine_batches(&mut self, world: &World, lod_in_flight: bool) -> super::batch::Batch {
        let replacement_bytes: usize = self
            .retained_batches
            .iter()
            .skip(1)
            .map(|batch| batch.geometry_bytes(world))
            .sum();
        let instances: usize = self.plots.values().map(|plot| plot.instances.len()).sum();
        let keep_board = self.rebatching
            && lod_in_flight
            && self.retired_lod_owners.len() <= (instances * 2).max(64)
            && self.retained_batches.first().is_some_and(|board| {
                replacement_bytes <= board.geometry_bytes(world).max(1024 * 1024)
            });
        self.merge_start = usize::from(keep_board);
        let instances = self.plots.values().flat_map(|plot| plot.instances.iter());
        if self.rebatching && !keep_board {
            super::batch::Batch::rebuild(instances, &self.retained_batches)
        } else {
            let mut combined = super::batch::Batch::new(instances.filter(|instance| {
                instance
                    .nodes
                    .iter()
                    .any(|entity| world.get::<Mesh3d>(*entity).is_some())
            }));
            combined.include_batches(world, &self.retained_batches[self.merge_start..]);
            combined
        }
    }
    fn clear_batches(&mut self, world: &mut World) {
        if let Some(batch) = self.batch.take() {
            batch.clear(world);
        }
        for batch in self.retained_batches.drain(..) {
            batch.clear(world);
        }
        self.batch_signature.clear();
        self.rebatching = false;
        self.batch_defer_until = 0.;
        self.merge_start = 0;
    }
    pub fn ready(&self) -> bool {
        !self.waiting && self.plots.values().all(|p| p.ready)
    }
    pub fn covers(&self, coordinate: (i32, i32, i32)) -> bool {
        self.plots
            .values()
            .any(|p| p.coordinate == coordinate && p.ready)
    }
    pub fn diagnostics(&self) -> serde_json::Value {
        let batched = self.last_lod.is_some()
            && self.fading.is_empty()
            && self.batch.as_ref().is_some_and(|batch| batch.ready())
            && self.retained_batches.is_empty()
            && !self.rebatching
            && self.batch_signature.len() == self.plots.len()
            && self
                .batch_signature
                .iter()
                .zip(self.plots.values())
                .all(|(signature, plot)| {
                    signature.0 == plot.root
                        && signature.1 == plot.instances.len()
                        && plot.ready
                        && !plot.retiring
                        && plot.pending_lods.is_empty()
                });
        serde_json::json!({"batched":batched,"lodFading":self.fading.len(),"retainedBatches":self.retained_batches.len(),"batchDraws":self.batch.as_ref().map_or(0,|b|b.draws()) + self.retained_batches.iter().map(|b|b.draws()).sum::<usize>(),"ready":self.ready(),"tiles":self.plots.len(),"instances":self.plots.values().map(|p|p.instances.len()).sum::<usize>(),"pending":self.plots.values().map(|p|p.pending_lods.len() + usize::from(!p.ready)).sum::<usize>(),"sample":self.plots.values().map(|p|serde_json::json!({"coordinate":p.coordinate,"seed":p.visual.seed,"ready":p.ready,"retiring":p.retiring,"unmet":p.layout.unmet,"lods":p.instances.iter().map(|i|i.lod()).collect::<Vec<_>>(),"assets":p.instances.iter().map(|i|&i.asset).collect::<Vec<_>>()})).collect::<Vec<_>>()})
    }
}

#[cfg(test)]
mod visibility_tests {
    use super::*;
    #[test]
    fn projected_detail_uses_twenty_percent_hysteresis_and_all_available_levels() {
        assert_eq!(projected_lod(110., 1, 3), 1);
        assert_eq!(projected_lod(116., 1, 3), 0);
        assert_eq!(projected_lod(80., 0, 3), 0);
        assert_eq!(projected_lod(76., 0, 3), 1);
        assert_eq!(projected_lod(37., 2, 3), 2);
        assert_eq!(projected_lod(39., 2, 3), 1);
        assert_eq!(projected_lod(26., 1, 3), 1);
        assert_eq!(projected_lod(25., 1, 3), 2);
        assert_eq!(projected_lod(1., 0, 1), 0);
        assert_eq!(projected_lod(1., 0, 2), 1);
    }
    #[test]
    fn projected_detail_tracks_object_size_and_css_viewport_without_dpr_bias() {
        let center = Vec3::ZERO;
        let eye = Vec3::Z * 4.;
        let fov = 42f32.to_radians();
        let small = projected_pixels(0.02, center, eye, 1000., fov);
        let large = projected_pixels(0.2, center, eye, 1000., fov);
        assert!(large > small * 10.);
        assert_eq!(projected_pixels(0.02, center, eye, 500., fov), small * 0.5);
        assert!(projected_pixels(0.02, center, eye * 0.5, 1000., fov) > small * 2.);
    }

    #[test]
    fn lod_spheres_cover_authored_bounds_with_stretched_scaled_and_offset_instances() {
        let catalog: openmars_scene::asset_catalog::AssetCatalog = serde_json::from_slice(
            &std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../assets/original/catalog/kit.json"),
            )
            .unwrap(),
        )
        .unwrap();
        for asset in catalog.assets.values() {
            for scale in [Vec3::ONE, Vec3::new(1.22, 0.65, 0.65), Vec3::splat(0.7)] {
                let pose = Transform::from_xyz(0.11, -0.02, -0.09)
                    .with_rotation(Quat::from_rotation_y(1.3))
                    .with_scale(scale);
                let radius = model_radius(asset, &pose);
                for point in &asset.footprint.polygon {
                    for y in [-asset.depth, asset.height] {
                        let transformed = pose.transform_point(Vec3::new(
                            point[0] as f32,
                            y as f32,
                            point[1] as f32,
                        ));
                        assert!(transformed.length() < radius);
                    }
                }
            }
        }
    }
}
