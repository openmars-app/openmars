import bevy_pbr::render::{mesh_functions,view_transformations::position_world_to_clip};
@group(3) @binding(0) var atlas:texture_2d<f32>;
@group(3) @binding(1) var atlas_sampler:sampler;
struct Vertex {@builtin(instance_index) instance:u32,@location(0) position:vec3<f32>,@location(1) uv:vec2<f32>,@location(2) color:vec4<f32>}
struct Output {@builtin(position) position:vec4<f32>,@location(0) uv:vec2<f32>,@location(1) color:vec4<f32>}
@vertex fn vertex(in:Vertex)->Output {
 var out:Output;
 let world=mesh_functions::mesh_position_local_to_world(mesh_functions::get_world_from_local(in.instance),vec4<f32>(in.position,1.0));
 out.position=position_world_to_clip(world.xyz);out.uv=in.uv;out.color=in.color;return out;
}
@fragment fn fragment(in:Output)->@location(0) vec4<f32> {return textureSample(atlas,atlas_sampler,in.uv)*in.color;}
