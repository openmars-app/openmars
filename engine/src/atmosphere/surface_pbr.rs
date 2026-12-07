//! The glTF surface contract uses PBR textures, never parallax height maps.
//! Omit Bevy's unused height-map slot to leave room for shared visual weather
//! within the portable sixteen-texture fragment-stage limit.
use bevy::{
    ecs::system::SystemParamItem,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::{render_resource::*, renderer::RenderDevice},
    shader::ShaderRef,
};

#[derive(Asset, TypePath, Clone, Debug, Deref, DerefMut)]
pub struct SurfacePbr(#[dependency] pub StandardMaterial);

impl AsBindGroup for SurfacePbr {
    type Data = <StandardMaterial as AsBindGroup>::Data;
    type Param = <StandardMaterial as AsBindGroup>::Param;
    fn label() -> &'static str {
        "SurfacePbr"
    }
    fn bind_group_data(&self) -> Self::Data {
        self.0.bind_group_data()
    }
    fn build_bind_group(
        &self,
        layout: &BindGroupLayout,
        device: &RenderDevice,
        param: &mut SystemParamItem<'_, '_, Self::Param>,
        _: bool,
        output: &mut BindGroupBuilder,
    ) -> Result<(), AsBindGroupError> {
        self.0
            .build_bind_group(layout, device, param, true, output)?;
        output
            .binding_resources
            .retain(|(binding, _)| !matches!(binding, 11 | 12));
        Ok(())
    }
    fn bind_group_layout_entries(device: &RenderDevice, _: bool) -> Vec<BindGroupLayoutEntry> {
        let mut entries = StandardMaterial::bind_group_layout_entries(device, true);
        entries.retain(|entry| !matches!(entry.binding, 11 | 12));
        entries
    }
}

impl Material for SurfacePbr {
    fn fragment_shader() -> ShaderRef {
        StandardMaterial::fragment_shader()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        StandardMaterial::prepass_fragment_shader()
    }
    fn alpha_mode(&self) -> AlphaMode {
        self.0.alpha_mode()
    }
    fn opaque_render_method(&self) -> bevy::material::OpaqueRendererMethod {
        self.0.opaque_render_method()
    }
    fn depth_bias(&self) -> f32 {
        self.0.depth_bias()
    }
    fn reads_view_transmission_texture(&self) -> bool {
        self.0.reads_view_transmission_texture()
    }
    fn specialize(
        pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        StandardMaterial::specialize(
            pipeline,
            descriptor,
            layout,
            MaterialPipelineKey {
                mesh_key: key.mesh_key,
                bind_group_data: key.bind_group_data,
            },
        )
    }
}
