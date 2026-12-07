//! Preserve authored GLB PBR properties while binding the shared scene haze.
use bevy::{
    ecs::system::{SystemParamItem, lifetimeless::SRes},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    prelude::*,
    render::{
        render_asset::RenderAssets,
        render_resource::*,
        renderer::{RenderDevice, RenderQueue},
        texture::GpuImage,
    },
    shader::ShaderRef,
};

#[derive(Asset, TypePath, Clone, Debug)]
pub struct HazeExtension {
    pub atmosphere: Buffer,
    pub no_environment: bool,
    pub highlights: Buffer,
    #[dependency]
    pub highlight_data: Handle<Image>,
    #[dependency]
    pub mars: Handle<Image>,
    #[dependency]
    pub contact_albedo: Handle<Image>,
    #[dependency]
    pub contact_surface: Handle<Image>,
    #[dependency]
    pub weather: Handle<Image>,
}
pub type HazeMaterial = ExtendedMaterial<super::surface_pbr::SurfacePbr, HazeExtension>;
impl AsBindGroup for HazeExtension {
    type Data = bool;
    type Param = SRes<RenderAssets<GpuImage>>;
    fn label() -> &'static str {
        "HazeExtension"
    }
    fn bind_group_data(&self) -> bool {
        self.no_environment
    }
    fn build_bind_group(
        &self,
        _: &BindGroupLayout,
        _: &RenderDevice,
        images: &mut SystemParamItem<'_, '_, Self::Param>,
        _: bool,
        out: &mut BindGroupBuilder,
    ) -> Result<(), AsBindGroupError> {
        let image = images
            .get(self.highlight_data.id())
            .ok_or(AsBindGroupError::RetryNextUpdate)?;
        super::material::bind_haze(&self.atmosphere, out);
        out.push((
            32,
            UnpreparedBindingResource::Buffer(self.highlights.clone()),
        ));
        out.push((
            33,
            UnpreparedBindingResource::TextureView(
                TextureViewDimension::D2,
                image.texture_view.clone(),
            ),
        ));
        for (binding, handle) in [
            (34, &self.mars),
            (36, &self.contact_albedo),
            (37, &self.contact_surface),
            (39, &self.weather),
        ] {
            let image = images
                .get(handle.id())
                .ok_or(AsBindGroupError::RetryNextUpdate)?;
            out.push((
                binding,
                UnpreparedBindingResource::TextureView(
                    TextureViewDimension::D2,
                    image.texture_view.clone(),
                ),
            ));
        }
        let image = images
            .get(self.mars.id())
            .ok_or(AsBindGroupError::RetryNextUpdate)?;
        out.push((
            35,
            UnpreparedBindingResource::Sampler(
                SamplerBindingType::Filtering,
                image.sampler.clone(),
            ),
        ));
        let image = images
            .get(self.contact_albedo.id())
            .ok_or(AsBindGroupError::RetryNextUpdate)?;
        out.push((
            38,
            UnpreparedBindingResource::Sampler(
                SamplerBindingType::Filtering,
                image.sampler.clone(),
            ),
        ));
        let weather = images
            .get(self.weather.id())
            .ok_or(AsBindGroupError::RetryNextUpdate)?;
        out.push((
            40,
            UnpreparedBindingResource::Sampler(
                SamplerBindingType::Filtering,
                weather.sampler.clone(),
            ),
        ));
        Ok(())
    }
    fn bind_group_layout_entries(_: &RenderDevice, _: bool) -> Vec<BindGroupLayoutEntry> {
        let mut entries = vec![
            super::material::haze_layout(),
            BindGroupLayoutEntry {
                binding: 32,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(crate::terrain::materials::HighlightUniform::min_size()),
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 33,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ];
        use bevy::render::render_resource::binding_types::*;
        entries.extend(
            BindGroupLayoutEntries::with_indices(
                ShaderStages::FRAGMENT,
                (
                    (
                        34,
                        texture_2d(TextureSampleType::Float { filterable: true }),
                    ),
                    (35, sampler(SamplerBindingType::Filtering)),
                    (
                        36,
                        texture_2d(TextureSampleType::Float { filterable: true }),
                    ),
                    (
                        37,
                        texture_2d(TextureSampleType::Float { filterable: true }),
                    ),
                    (38, sampler(SamplerBindingType::Filtering)),
                    (
                        39,
                        texture_2d(TextureSampleType::Float { filterable: true }),
                    ),
                    (40, sampler(SamplerBindingType::Filtering)),
                ),
            )
            .to_vec(),
        );
        entries
    }
}
impl MaterialExtension for HazeExtension {
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if layout.0.contains(crate::kit::lod::OWNER.id) {
            let attribute = layout
                .0
                .get_layout(&[crate::kit::lod::OWNER.at_shader_location(8)])?
                .attributes[0];
            descriptor.vertex.buffers[0].attributes.push(attribute);
            descriptor
                .vertex
                .shader_defs
                .push(bevy::shader::ShaderDefVal::Bool(
                    "KIT_LOD_ATTRIBUTE".into(),
                    true,
                ));
        }
        descriptor
            .vertex
            .shader_defs
            .push(bevy::shader::ShaderDefVal::Bool(
                "VERTEX_OUTPUT_INSTANCE_INDEX".into(),
                true,
            ));
        if descriptor.fragment.is_none() {
            // Bevy omits the fragment stage for opaque depth/shadow passes.
            // These surfaces still discard renderer-owned LOD fragments; an
            // unmasked pending model must never occlude the published model.
            descriptor.fragment = Some(FragmentState {
                shader: crate::kit::lod::DEPTH_FRAGMENT,
                shader_defs: descriptor.vertex.shader_defs.clone(),
                targets: vec![],
                ..default()
            });
        }
        if let Some(fragment) = &mut descriptor.fragment {
            fragment.shader_defs.push(bevy::shader::ShaderDefVal::Bool(
                "VERTEX_OUTPUT_INSTANCE_INDEX".into(),
                true,
            ));
            fragment.shader_defs.push(bevy::shader::ShaderDefVal::Bool(
                "STANDARD_HIGHLIGHTS".into(),
                true,
            ));
        }
        if key.bind_group_data
            && let Some(fragment) = &mut descriptor.fragment
        {
            fragment.shader_defs.push(bevy::shader::ShaderDefVal::Bool(
                "SOURCE_NO_ENVIRONMENT".into(),
                true,
            ));
        }
        Ok(())
    }
    fn vertex_shader() -> ShaderRef {
        "embedded://openmars_engine/kit/lod_vertex.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "embedded://openmars_engine/kit/lod_prepass_vertex.wesl".into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        crate::kit::lod::DEPTH_FRAGMENT.into()
    }
    fn fragment_shader() -> ShaderRef {
        "embedded://openmars_engine/atmosphere/standard.wesl".into()
    }
}
#[derive(Resource)]
pub struct DisabledHighlights {
    buffer: Buffer,
    data: Handle<Image>,
    empty_surface: Handle<Image>,
}
/// Allocate before the first ready frame, so every audience shares a bounded
/// disabled binding and the idle resource baseline includes this renderer cache.
pub fn initialize_highlights(world: &mut World) {
    if world.contains_resource::<DisabledHighlights>() {
        return;
    }
    let mut uniform: UniformBuffer<crate::terrain::materials::HighlightUniform> =
        crate::terrain::materials::HighlightUniform::default().into();
    uniform.set_label(Some("disabled planet tile highlights"));
    uniform.write_buffer(
        world.resource::<RenderDevice>(),
        world.resource::<RenderQueue>(),
    );
    let image = Image::new(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0; 16],
        TextureFormat::Rgba32Float,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    let data = world.resource_mut::<Assets<Image>>().add(image);
    let empty_surface = world.resource_mut::<Assets<Image>>().add(Image::default());
    world.insert_resource(DisabledHighlights {
        buffer: uniform.buffer().unwrap().clone(),
        data,
        empty_surface,
    });
}
pub fn disabled_highlights(world: &World) -> (Buffer, Handle<Image>) {
    let defaults = world.resource::<DisabledHighlights>();
    (defaults.buffer.clone(), defaults.data.clone())
}
type ContactBinding = (
    &'static bevy::mesh::MeshTag,
    &'static MeshMaterial3d<HazeMaterial>,
);
type BindingChanged = Or<(
    Changed<bevy::mesh::MeshTag>,
    Changed<MeshMaterial3d<HazeMaterial>>,
)>;

pub fn update_contact_maps(
    bake: Res<crate::terrain::bake::BakeRuntime>,
    bindings: Query<ContactBinding>,
    changed: Query<ContactBinding, BindingChanged>,
    mut materials: ResMut<Assets<HazeMaterial>>,
    mut previous: Local<Option<[AssetId<Image>; 2]>>,
) {
    let Some((maps, _)) = bake.contact_maps() else {
        *previous = None;
        return;
    };
    let ids = maps.each_ref().map(Handle::id);
    let mut bind = |(tag, handle): (&bevy::mesh::MeshTag, &MeshMaterial3d<HazeMaterial>)| {
        if matches!(tag.value & 255, 8..=10)
            && materials.get(handle.id()).is_some_and(|m| {
                m.extension.contact_albedo.id() != ids[0]
                    || m.extension.contact_surface.id() != ids[1]
            })
        {
            let mut material = materials.get_mut(handle.id()).unwrap();
            material.extension.contact_albedo = maps[0].clone();
            material.extension.contact_surface = maps[1].clone();
        }
    };
    if *previous == Some(ids) {
        changed.iter().for_each(bind);
    } else {
        bindings.iter().for_each(&mut bind);
        *previous = Some(ids);
    }
}
pub fn material(world: &mut World, base: StandardMaterial) -> Result<Handle<HazeMaterial>, String> {
    if base.depth_map.is_some() {
        return Err("Authored surfaces do not support parallax height maps".into());
    }
    // Forward depth is sufficient for the terrain, particles and blast compositor.
    // Screen-space refraction additionally needs the opaque depth copy on WebGPU.
    if !cfg!(feature = "webgl2") && base.specular_transmission > 0. {
        let camera = world
            .query_filtered::<Entity, (
                With<crate::assets::AssetCamera>,
                Without<bevy::core_pipeline::prepass::DepthPrepass>,
            )>()
            .iter(world)
            .next();
        if let Some(camera) = camera {
            world
                .entity_mut(camera)
                .insert(bevy::core_pipeline::prepass::DepthPrepass);
        }
    }
    let atmosphere = world.resource::<super::AtmosphereRuntime>().binding()?;
    initialize_highlights(world);
    let (highlights, highlight_data) = disabled_highlights(world);
    let mars = crate::assets::texture(world, "textures/planets/mars/surface")
        .unwrap_or_else(|| world.resource::<DisabledHighlights>().empty_surface.clone());
    let contact_maps = world
        .resource::<crate::terrain::bake::BakeRuntime>()
        .contact_maps();
    let (contact_albedo, contact_surface) = contact_maps.map_or_else(
        || (mars.clone(), mars.clone()),
        |(maps, _)| (maps[0].clone(), maps[1].clone()),
    );
    let weather = crate::terrain::weather::image(world);
    Ok(world
        .resource_mut::<Assets<HazeMaterial>>()
        .add(HazeMaterial {
            base: super::surface_pbr::SurfacePbr(base),
            extension: HazeExtension {
                atmosphere,
                no_environment: false,
                highlights,
                highlight_data,
                mars,
                contact_albedo,
                contact_surface,
                weather,
            },
        }))
}
pub struct HazeMaterialPlugin;
impl Plugin for HazeMaterialPlugin {
    fn build(&self, app: &mut App) {
        bevy::shader::load_shader_library!(app, "surface_input.wesl");
        bevy::asset::embedded_asset!(app, "standard.wesl");
        crate::kit::lod::embed(app);
        app.add_plugins(MaterialPlugin::<HazeMaterial>::default());
    }
}
