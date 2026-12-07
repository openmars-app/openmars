import bevy_pbr::render::{mesh_functions,view_transformations::position_world_to_clip};
struct Vertex { @builtin(instance_index) instance:u32, @location(0) position:vec3<f32> }
@vertex fn vertex(input:Vertex)->@builtin(position) vec4<f32> {
    let world=mesh_functions::mesh_position_local_to_world(mesh_functions::get_world_from_local(input.instance),vec4<f32>(input.position,1.0));
    return position_world_to_clip(world.xyz);
}
@fragment fn fragment()->@location(0) vec4<f32> { return vec4<f32>(1.0,0.0,0.0,1.0); }
