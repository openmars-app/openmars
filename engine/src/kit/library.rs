//! Runtime ownership of the prepared catalog and its shared PBR resources.
use super::material;
use bevy::prelude::*;
use openmars_scene::{asset_catalog::AssetCatalog, asset_material::MaterialDocument};
use std::collections::BTreeMap;

#[derive(Resource, Default)]
pub struct KitLibrary {
    pub catalog: Option<std::sync::Arc<AssetCatalog>>,
    pub installed: bool,
    pub materials: BTreeMap<String, Handle<crate::atmosphere::standard::HazeMaterial>>,
    pub textures: BTreeMap<String, Handle<Image>>,
    pub images: BTreeMap<String, String>,
    pub models: BTreeMap<String, Handle<bevy::gltf::Gltf>>,
    pub descriptors: BTreeMap<String, MaterialDocument>,
    pub body_materials: BTreeMap<
        (String, openmars_scene::view::BodyId, bool),
        Handle<crate::atmosphere::standard::HazeMaterial>,
    >,
    bytes: usize,
    geometry_prepared: bool,
    materials_ready: bool,
    pipelines_started: bool,
    warm_nodes: Vec<Entity>,
    warm_meshes: Vec<Handle<Mesh>>,
    warm_mask: Option<(Entity, Handle<Mesh>, Handle<super::cutout::CutoutMaterial>)>,
}
impl KitLibrary {
    pub fn model(&self, asset: &str, lod: usize) -> Result<Handle<bevy::gltf::Gltf>, String> {
        let catalog = self.catalog.as_ref().ok_or("Kit catalog is missing")?;
        let metadata = catalog
            .assets
            .get(asset)
            .ok_or_else(|| format!("Unknown kit asset {asset}"))?;
        let file = &metadata.lods.get(lod).ok_or("Unknown asset LOD")?.file;
        let key = file.trim_end_matches(".glb").replace('_', "-");
        self.models
            .get(&key)
            .cloned()
            .ok_or_else(|| format!("Missing prepared geometry {file}"))
    }
    pub fn finish(&mut self) -> Result<(), String> {
        let catalog = self.catalog.as_ref().ok_or("Kit catalog is missing")?;
        for (id, asset) in &catalog.assets {
            for index in 0..asset.lods.len() {
                self.model(id, index)?;
            }
        }
        if self.descriptors.is_empty() {
            return Err("Kit materials are missing".into());
        }
        for descriptor in self.descriptors.values() {
            for (binding, _) in descriptor.textures() {
                if !self.images.contains_key(&binding.texture.image) {
                    return Err(format!("Missing kit image {}", binding.texture.image));
                }
            }
        }
        for atlas in catalog.atlases.values() {
            let id = format!(
                "textures/kit-fx/{}",
                atlas
                    .file
                    .trim_start_matches("fx/")
                    .trim_end_matches(".png")
                    .replace('_', "-")
            );
            if !self.images.contains_key(&id) {
                return Err(format!("Missing effect atlas {id}"));
            }
        }
        self.installed = true;
        Ok(())
    }
    pub fn set_catalog(&mut self, json: &str) -> Result<(), String> {
        let catalog: AssetCatalog = serde_json::from_str(json).map_err(|e| e.to_string())?;
        catalog.validate()?;
        self.catalog = Some(std::sync::Arc::new(catalog));
        Ok(())
    }
    pub fn set_material(&mut self, id: String, json: &str) -> Result<(), String> {
        let descriptor: MaterialDocument = serde_json::from_str(json).map_err(|e| e.to_string())?;
        descriptor.validate()?;
        self.descriptors.insert(id, descriptor);
        Ok(())
    }
}
pub fn prepare_materials(world: &mut World) -> Result<bool, String> {
    if world.resource::<KitLibrary>().materials_ready {
        return Ok(true);
    }
    let mut library = world.remove_resource::<KitLibrary>().unwrap_or_default();
    let outcome = (|| {
        if library.catalog.is_none() || !library.installed {
            return Ok(false);
        }
        for descriptor in library.descriptors.values() {
            for (binding, srgb) in descriptor.textures() {
                let key = binding.texture.key(srgb);
                if !library.textures.contains_key(&key) {
                    let filename = library
                        .images
                        .get(&binding.texture.image)
                        .ok_or_else(|| format!("Missing image {}", binding.texture.image))?;
                    let handle =
                        crate::assets::kit_texture(world, filename, &binding.texture.sampler, srgb);
                    library.textures.insert(key, handle);
                }
            }
        }
        for atlas in library.catalog.as_ref().unwrap().atlases.values() {
            let id = format!(
                "textures/kit-fx/{}",
                atlas
                    .file
                    .trim_start_matches("fx/")
                    .trim_end_matches(".png")
                    .replace('_', "-")
            );
            if !library.textures.contains_key(&id) {
                let filename = library
                    .images
                    .get(&id)
                    .ok_or("Missing declared effect atlas")?;
                let sampler = openmars_scene::asset_material::TextureSampler {
                    wrap_s: Some(33071),
                    wrap_t: Some(33071),
                    ..Default::default()
                };
                library.textures.insert(
                    id,
                    crate::assets::kit_texture(world, filename, &sampler, true),
                );
            }
        }
        let server = world.resource::<AssetServer>();
        for handle in library
            .models
            .values()
            .map(|h| h.id().untyped())
            .chain(library.textures.values().map(|h| h.id().untyped()))
        {
            if let Some(bevy::asset::LoadState::Failed(error)) = server.get_load_state(handle) {
                return Err(format!("Could not load kit resource: {error}"));
            }
        }
        if library.models.is_empty()
            || library
                .models
                .values()
                .any(|h| !server.is_loaded_with_dependencies(h.id()))
            || library
                .textures
                .values()
                .any(|h| !server.is_loaded_with_dependencies(h.id()))
        {
            return Ok(false);
        }
        if !library.geometry_prepared {
            let gltfs = world.resource::<Assets<bevy::gltf::Gltf>>();
            let meshes = world.resource::<Assets<bevy::gltf::GltfMesh>>();
            let handles: Vec<_> = library
                .models
                .values()
                .filter_map(|h| gltfs.get(h))
                .flat_map(|g| g.meshes.iter())
                .filter_map(|h| meshes.get(h))
                .flat_map(|m| m.primitives.iter())
                .map(|p| p.mesh.clone())
                .collect();
            let mut assets = world.resource_mut::<Assets<Mesh>>();
            for handle in handles {
                let mut mesh = assets.get_mut(&handle).ok_or("Missing decoded kit mesh")?;
                if !mesh.contains_attribute(Mesh::ATTRIBUTE_TANGENT)
                    && mesh.contains_attribute(Mesh::ATTRIBUTE_UV_0)
                    && mesh.contains_attribute(Mesh::ATTRIBUTE_NORMAL)
                {
                    mesh.generate_tangents()
                        .map_err(|e| format!("Could not prepare kit tangents: {e}"))?;
                }
            }
            library.geometry_prepared = true;
        }
        if crate::assets::texture(world, "textures/planets/mars/surface").is_none() {
            return Ok(false);
        }
        if world
            .resource::<crate::atmosphere::AtmosphereRuntime>()
            .binding()
            .is_err()
        {
            return Ok(false);
        }
        for (id, descriptor) in &library.descriptors {
            if library.materials.contains_key(id) {
                continue;
            }
            let base = material::build(descriptor, &library.textures)?;
            let handle = crate::atmosphere::standard::material(world, base)?;
            library.materials.insert(id.clone(), handle);
        }
        library.materials_ready = true;
        Ok(true)
    })();
    let prepare_effects = outcome.as_ref().is_ok_and(|ready| *ready);
    world.insert_resource(library);
    if prepare_effects {
        crate::assets::release_kit_encoded(world);
        super::effects::prepare(world)?;
        return warm_library(world);
    }
    outcome
}

// Specialize representative vertex/material combinations before live play.
// Uploading a new site must not be the first use of its shader variant.
fn warm_library(world: &mut World) -> Result<bool, String> {
    if !crate::nuclear::warm::prepare(world)? {
        return Ok(false);
    }
    if !world.resource::<KitLibrary>().pipelines_started {
        let mut representatives = BTreeMap::new();
        let library = world.resource::<KitLibrary>();
        let gltfs = world.resource::<Assets<bevy::gltf::Gltf>>();
        let gltf_meshes = world.resource::<Assets<bevy::gltf::GltfMesh>>();
        let meshes = world.resource::<Assets<Mesh>>();
        let materials = world.resource::<Assets<crate::atmosphere::standard::HazeMaterial>>();
        for model in library
            .models
            .values()
            .filter_map(|handle| gltfs.get(handle))
        {
            for source in model
                .meshes
                .iter()
                .filter_map(|handle| gltf_meshes.get(handle))
            {
                for primitive in &source.primitives {
                    let Some(extras) = &primitive.material_extras else {
                        continue;
                    };
                    let value: serde_json::Value =
                        serde_json::from_str(&extras.value).map_err(|e| e.to_string())?;
                    let Some(id) = value["openmarsMaterial"].as_str() else {
                        continue;
                    };
                    let handle = &library.materials[id];
                    let material = materials.get(handle).ok_or("Missing warm material")?;
                    let mesh = meshes.get(&primitive.mesh).ok_or("Missing warm mesh")?;
                    let key = super::warm::haze_key(
                        mesh,
                        &material.base,
                        material.extension.no_environment,
                    );
                    representatives
                        .entry(key)
                        .or_insert_with(|| (primitive.mesh.clone(), handle.clone()));
                }
            }
        }
        let needs_mask = library
            .catalog
            .as_ref()
            .unwrap()
            .assets
            .values()
            .any(|asset| asset.cutout.is_some());
        let mut nodes = Vec::new();
        let mut warm_meshes = Vec::new();
        for (mesh, material) in representatives.into_values() {
            let probe = world
                .resource::<Assets<Mesh>>()
                .get(&mesh)
                .and_then(super::warm::batch_probe);
            nodes.push(
                world
                    .spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(material.clone()),
                        Transform::IDENTITY,
                        Visibility::Hidden,
                    ))
                    .id(),
            );
            if let Some(probe) = probe {
                let mesh = world.resource_mut::<Assets<Mesh>>().add(probe);
                warm_meshes.push(mesh.clone());
                nodes.push(
                    world
                        .spawn((
                            Mesh3d(mesh),
                            MeshMaterial3d(material),
                            Transform::IDENTITY,
                            Visibility::Hidden,
                        ))
                        .id(),
                );
            }
        }
        world.resource_mut::<KitLibrary>().warm_meshes = warm_meshes;
        super::warm::stage(world, &nodes);
        if needs_mask {
            let root = world
                .spawn((
                    Transform::from_xyz(1000., 1000., 1000.),
                    Visibility::Inherited,
                ))
                .id();
            let (mesh, material) =
                super::cutout::spawn(world, root, &[[0., 0.], [0.01, 0.], [0., 0.01]]);
            let child = world.get::<Children>(root).unwrap()[0];
            super::warm::stage_mask(world, child);
            nodes.push(child);
            world.resource_mut::<KitLibrary>().warm_mask = Some((root, mesh, material));
        }
        let mut library = world.resource_mut::<KitLibrary>();
        library.pipelines_started = true;
        library.warm_nodes = nodes;
    }
    if !super::warm::ready(world, &world.resource::<KitLibrary>().warm_nodes) {
        return Ok(false);
    }
    let nodes = std::mem::take(&mut world.resource_mut::<KitLibrary>().warm_nodes);
    super::warm::forget(world, &nodes);
    for node in nodes {
        world.despawn(node);
    }
    clear_warm_mask(world);
    clear_warm_meshes(world);
    Ok(true)
}

fn clear_warm_meshes(world: &mut World) {
    for mesh in std::mem::take(&mut world.resource_mut::<KitLibrary>().warm_meshes) {
        world.resource_mut::<Assets<Mesh>>().remove(mesh.id());
    }
}
fn clear_warm_mask(world: &mut World) {
    if let Some((root, mesh, material)) = world.resource_mut::<KitLibrary>().warm_mask.take() {
        world.despawn(root);
        world.resource_mut::<Assets<Mesh>>().remove(mesh.id());
        world
            .resource_mut::<Assets<super::cutout::CutoutMaterial>>()
            .remove(material.id());
    }
}

/// Install a resource declared by the prepared kit manifest. JSON remains CPU
/// metadata; model and image bytes use the engine's owned memory asset source.
pub fn install(world: &mut World, id: &str, filename: &str, bytes: Vec<u8>) -> Result<(), String> {
    if world.resource::<KitLibrary>().installed {
        return Err("Kit resources are immutable after installation".into());
    }
    if world
        .resource::<KitLibrary>()
        .bytes
        .checked_add(bytes.len())
        .is_none_or(|n| n > 512 * 1024 * 1024)
    {
        return Err("Authored kit exceeds the encoded resource budget".into());
    }
    if bytes.is_empty() || bytes.len() > 64 * 1024 * 1024 {
        return Err("Invalid kit resource size".into());
    }
    world.resource_mut::<KitLibrary>().bytes += bytes.len();
    if id == "catalog/kit" {
        let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
        return world.resource_mut::<KitLibrary>().set_catalog(text);
    }
    if id.starts_with("materials/kit/") {
        let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
        return world
            .resource_mut::<KitLibrary>()
            .set_material(id.into(), text);
    }
    if id.starts_with("models/kit/") {
        let handle = crate::assets::install_kit_model(world, filename, bytes)?;
        world
            .resource_mut::<KitLibrary>()
            .models
            .insert(id.trim_start_matches("models/kit/").to_owned(), handle);
        return Ok(());
    }
    if id.starts_with("textures/kit/") || id.starts_with("textures/kit-fx/") {
        crate::assets::install_kit_bytes(world, filename, bytes)?;
        world
            .resource_mut::<KitLibrary>()
            .images
            .insert(id.into(), filename.into());
        return Ok(());
    }
    Err("Unknown kit resource".into())
}

/// Atmosphere uniform storage is recreated with each world; retain immutable
/// geometry/images, then rebind materials to the new scene-owned buffer.
pub fn reset_bindings(world: &mut World) {
    let nodes = std::mem::take(&mut world.resource_mut::<KitLibrary>().warm_nodes);
    super::warm::forget(world, &nodes);
    for node in nodes {
        world.despawn(node);
    }
    clear_warm_mask(world);
    clear_warm_meshes(world);
    world.resource_mut::<KitLibrary>().pipelines_started = false;
    world.resource_mut::<KitLibrary>().materials_ready = false;
    let handles: Vec<_> = std::mem::take(&mut world.resource_mut::<KitLibrary>().materials)
        .into_values()
        .collect();
    let body_handles: Vec<_> =
        std::mem::take(&mut world.resource_mut::<KitLibrary>().body_materials)
            .into_values()
            .collect();
    for handle in handles.into_iter().chain(body_handles) {
        world
            .resource_mut::<Assets<crate::atmosphere::standard::HazeMaterial>>()
            .remove(handle.id());
    }
}

/// Share one material per prepared surface and board body, because highlights
/// use body-local grid coordinates while geometry can appear on several worlds.
pub fn body_material(
    world: &mut World,
    id: &str,
    body: openmars_scene::view::BodyId,
    contact_band: bool,
) -> Result<Handle<crate::atmosphere::standard::HazeMaterial>, String> {
    let key = (id.to_owned(), body, contact_band);
    if let Some(handle) = world.resource::<KitLibrary>().body_materials.get(&key) {
        return Ok(handle.clone());
    }
    let source = world
        .resource::<KitLibrary>()
        .materials
        .get(id)
        .cloned()
        .ok_or("Missing prepared material")?;
    let mut material = world
        .resource::<Assets<crate::atmosphere::standard::HazeMaterial>>()
        .get(&source)
        .ok_or("Missing shared material")?
        .clone();
    if contact_band {
        material.base.alpha_mode = AlphaMode::Blend;
    }
    let handle = world
        .resource_mut::<Assets<crate::atmosphere::standard::HazeMaterial>>()
        .add(material);
    world
        .resource_mut::<KitLibrary>()
        .body_materials
        .insert(key, handle.clone());
    Ok(handle)
}
pub fn update_highlights(world: &mut World) {
    let bindings: Vec<_> = world
        .resource::<KitLibrary>()
        .body_materials
        .iter()
        .map(|((_, body, _), handle)| (*body, handle.clone()))
        .collect();
    for (body, handle) in bindings {
        let binding = world
            .resource::<crate::terrain::grid::GridRuntime>()
            .material_binding(body)
            .unwrap_or_else(|| crate::atmosphere::standard::disabled_highlights(world));
        let mut materials =
            world.resource_mut::<Assets<crate::atmosphere::standard::HazeMaterial>>();
        if let Some(material) = materials.get(&handle)
            && (material.extension.highlights.id() != binding.0.id()
                || material.extension.highlight_data.id() != binding.1.id())
        {
            let mut material = materials.get_mut(&handle).unwrap();
            material.extension.highlights = binding.0;
            material.extension.highlight_data = binding.1;
        }
    }
}
