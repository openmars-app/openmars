//! One bounded visual-weather map shared by authored surfaces and terrain.
use bevy::platform::time::Instant;
use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::{
        RenderApp, render_asset::RenderAssets, render_resource::*, renderer::RenderQueue,
        texture::GpuImage,
    },
};
use openmars_scene::weather::WeatherField;
use std::sync::Arc;
const SIZE: u32 = 512;
#[derive(Resource)]
pub struct WeatherMap {
    image: Handle<Image>,
    current: Option<WeatherField>,
    pending: Option<WeatherField>,
    pixels: Vec<u8>,
    cursor: usize,
    revision: u64,
    snapshot: Option<Arc<openmars_scene::SceneSnapshot>>,
}
impl WeatherMap {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn ready(&self) -> bool {
        self.pending.is_none()
    }
}
pub fn image(world: &mut World) -> Handle<Image> {
    if let Some(map) = world.get_resource::<WeatherMap>() {
        return map.image.clone();
    }
    let mut pixels = vec![0; (SIZE * SIZE * 8) as usize];
    for row in 0..SIZE as usize {
        for pixel in pixels
            [(row * SIZE as usize * 2 + SIZE as usize) * 4..((row + 1) * SIZE as usize * 2) * 4]
            .as_chunks_mut::<4>()
            .0
        {
            pixel.copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: SIZE * 2,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |= TextureUsages::COPY_DST;
    image.sampler = ImageSampler::linear();
    let image = world.resource_mut::<Assets<Image>>().add(image);
    world.insert_resource(WeatherMap {
        image: image.clone(),
        current: None,
        pending: None,
        pixels: vec![0; (SIZE * SIZE * 4) as usize],
        cursor: 0,
        revision: 0,
        snapshot: None,
    });
    image
}
/// Fixed pixel and time budgets; climate/camera changes do not regenerate this map.
pub fn prepare(app: &mut App) {
    image(app.world_mut());
    let scene = app.world().resource::<crate::scene::SceneState>().0.clone();
    let catalog = app
        .world()
        .resource::<crate::kit::library::KitLibrary>()
        .catalog
        .clone();
    let mut map = app.world_mut().remove_resource::<WeatherMap>().unwrap();
    let changed = match (&map.snapshot, &scene) {
        (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
        (None, None) => false,
        _ => true,
    };
    if (changed || (map.current.is_none() && map.pending.is_none() && catalog.is_some()))
        && (scene.is_none() || catalog.is_some())
    {
        let next = scene
            .as_ref()
            .zip(catalog.as_ref())
            .map_or_else(WeatherField::default, |(scene, catalog)| {
                WeatherField::new(scene, catalog)
            });
        if map.pending.as_ref().or(map.current.as_ref()) != Some(&next) {
            map.pending = Some(next);
            map.cursor = 0;
        }
        map.snapshot = scene;
    }
    if let Some(field) = &map.pending {
        let start = Instant::now();
        let end = (map.cursor + 2048).min((SIZE * SIZE) as usize);
        while map.cursor < end {
            let i = map.cursor;
            let point = [
                -2. + 4. * ((i % SIZE as usize) as f64 + 0.5) / f64::from(SIZE),
                -2. + 4. * ((i / SIZE as usize) as f64 + 0.5) / f64::from(SIZE),
            ];
            let [wet, heat] = field.sample(point);
            map.pixels[i * 4..i * 4 + 4].copy_from_slice(&[
                (wet * 255.).round() as u8,
                (heat * 255.).round() as u8,
                0,
                255,
            ]);
            map.cursor += 1;
            if map.cursor.is_multiple_of(64) && start.elapsed().as_secs_f64() > 0.00035 {
                break;
            }
        }
        if map.cursor == (SIZE * SIZE) as usize {
            let images = app
                .sub_app(RenderApp)
                .world()
                .resource::<RenderAssets<GpuImage>>();
            if let Some(gpu) = images.get(map.image.id()) {
                app.world().resource::<RenderQueue>().write_texture(
                    gpu.texture.as_image_copy(),
                    &map.pixels,
                    TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(SIZE * 4),
                        rows_per_image: Some(SIZE),
                    },
                    Extent3d {
                        width: SIZE,
                        height: SIZE,
                        depth_or_array_layers: 1,
                    },
                );
                map.current = map.pending.take();
                map.revision += 1;
            }
        }
    }
    app.world_mut().insert_resource(map);
}
