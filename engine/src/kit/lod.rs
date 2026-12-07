//! Logical instance generations survive material batching; only active fades write GPU rows.
use bevy::{
    mesh::MeshVertexAttribute,
    prelude::*,
    render::{
        RenderApp, render_asset::RenderAssets, render_resource::*, renderer::RenderQueue,
        texture::GpuImage,
    },
};
use std::collections::{BTreeMap, BTreeSet};
pub const OWNER: MeshVertexAttribute =
    MeshVertexAttribute::new("KitLodOwner", 987655, VertexFormat::Float32x2);
pub const DEPTH_FRAGMENT: Handle<Shader> =
    bevy::asset::uuid_handle!("9eb0bc54-28b7-4e1c-a514-f00eb7547ad0");
const WIDTH: u32 = 512;
const HEIGHT: u32 = 512;
#[derive(Resource)]
pub struct LodState {
    image: Handle<Image>,
    pixels: Vec<u8>,
    next: u32,
    free: Vec<u32>,
    fades: BTreeMap<u32, (f32, u32)>,
    dirty: BTreeSet<u32>,
}
pub fn image(world: &mut World) -> Handle<Image> {
    if let Some(state) = world.get_resource::<LodState>() {
        return state.image.clone();
    }
    let pixels = [255, 0, 0, 255].repeat((WIDTH * HEIGHT) as usize);
    let image = crate::terrain::weather::image(world);
    world.insert_resource(LodState {
        image: image.clone(),
        pixels,
        next: 1,
        free: vec![],
        fades: BTreeMap::new(),
        dirty: BTreeSet::new(),
    });
    image
}
pub fn allocate(world: &mut World) -> Result<u32, String> {
    image(world);
    let mut state = world.resource_mut::<LodState>();
    let id = if let Some(id) = state.free.pop() {
        id
    } else {
        let id = state.next;
        if id >= WIDTH * HEIGHT {
            return Err("Logical kit instance limit exceeded".into());
        }
        state.next += 1;
        id
    };
    state.pixels[id as usize * 4..id as usize * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
    state.dirty.insert(id / WIDTH);
    Ok(id)
}
pub fn release(world: &mut World, id: u32) {
    if id == 0 {
        return;
    }
    let mut state = world.resource_mut::<LodState>();
    state.fades.remove(&id);
    state.free.push(id);
}
pub fn begin(world: &mut World, id: u32, generation: u32, seconds: f32, reduced: bool) {
    let mut state = world.resource_mut::<LodState>();
    state.fades.insert(id, (seconds, generation));
    state.pixels[id as usize * 4..id as usize * 4 + 4].copy_from_slice(&[
        if reduced { 255 } else { 0 },
        if generation == 0 { 0 } else { 255 },
        0,
        255,
    ]);
    state.dirty.insert(id / WIDTH);
}
pub fn prepare(app: &mut App) {
    image(app.world_mut());
    let state = app.world().resource::<LodState>();
    if state.fades.is_empty() && state.dirty.is_empty() {
        return;
    }
    let seconds = app
        .world()
        .resource::<crate::terrain::surface::SurfaceRuntime>()
        .motion_step() as f32
        / 60.;
    let reduced = app.world().resource::<crate::scene::MotionPreference>().0;
    let mut state = app.world_mut().remove_resource::<LodState>().unwrap();
    let active: Vec<_> = state
        .fades
        .iter()
        .map(|(&id, &(start, generation))| (id, start, generation))
        .collect();
    for (id, start, generation) in active {
        let progress = if reduced {
            1.
        } else {
            ((seconds - start) / 0.15).clamp(0., 1.)
        };
        let offset = id as usize * 4;
        let value = (progress * 255.).round() as u8;
        if state.pixels[offset] != value {
            state.pixels[offset] = value;
            state.pixels[offset + 1] = if generation == 0 { 0 } else { 255 };
            state.dirty.insert(id / WIDTH);
        }
        if progress >= 1. {
            state.fades.remove(&id);
        }
    }
    if let Some(gpu) = app
        .sub_app(RenderApp)
        .world()
        .resource::<RenderAssets<GpuImage>>()
        .get(state.image.id())
    {
        let queue = app.world().resource::<RenderQueue>();
        for row in &state.dirty {
            let start = (row * WIDTH * 4) as usize;
            queue.write_texture(
                TexelCopyTextureInfo {
                    texture: &gpu.texture,
                    mip_level: 0,
                    origin: Origin3d {
                        x: WIDTH,
                        y: *row,
                        z: 0,
                    },
                    aspect: TextureAspect::All,
                },
                &state.pixels[start..start + (WIDTH * 4) as usize],
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(WIDTH * 4),
                    rows_per_image: Some(1),
                },
                Extent3d {
                    width: WIDTH,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
        }
        state.dirty.clear();
    }
    app.world_mut().insert_resource(state);
}

pub fn embed(app: &mut App) {
    bevy::shader::load_shader_library!(app, "lod.wesl");
    bevy::shader::load_shader_library!(app, "lod_forward_io.wesl");
    bevy::asset::embedded_asset!(app, "lod_vertex.wesl");
    bevy::shader::load_shader_library!(app, "lod_prepass_io.wesl");
    bevy::asset::embedded_asset!(app, "lod_prepass_vertex.wesl");
    app.world_mut()
        .resource_mut::<Assets<Shader>>()
        .insert(
            DEPTH_FRAGMENT.id(),
            Shader::from_wesl(
                include_str!("lod_prepass_fragment.wesl"),
                "embedded://openmars_engine/kit/lod_prepass_fragment.wesl",
            ),
        )
        .expect("register kit depth shader");
}

#[cfg(test)]
mod shader_tests {
    #[test]
    fn lod_and_weather_shader_dependencies_are_parseable_before_gpu_startup() {
        for (path, source) in [
            ("kit/lod_vertex.wesl", include_str!("lod_vertex.wesl")),
            (
                "kit/lod_prepass_vertex.wesl",
                include_str!("lod_prepass_vertex.wesl"),
            ),
            (
                "kit/lod_prepass_fragment.wesl",
                include_str!("lod_prepass_fragment.wesl"),
            ),
            ("kit/lod.wesl", include_str!("lod.wesl")),
            (
                "kit/lod_forward_io.wesl",
                include_str!("lod_forward_io.wesl"),
            ),
            (
                "kit/lod_prepass_io.wesl",
                include_str!("lod_prepass_io.wesl"),
            ),
            (
                "atmosphere/standard.wesl",
                include_str!("../atmosphere/standard.wesl"),
            ),
            (
                "atmosphere/surface_input.wesl",
                include_str!("../atmosphere/surface_input.wesl"),
            ),
            (
                "terrain/shaders/ground.wesl",
                include_str!("../terrain/shaders/ground.wesl"),
            ),
        ] {
            let shader = bevy::shader::Shader::from_wesl(
                source,
                format!("embedded://openmars_engine/{path}"),
            );
            assert!(
                !shader.imports.is_empty(),
                "{path} failed to parse its dependency graph"
            );
        }
    }
}
