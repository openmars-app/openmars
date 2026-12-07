import bevy_pbr::prepass::io as standard_io;
// Bevy 0.20 IO extended with renderer-owned LOD identity.
struct VertexOutput {
    /// This is `clip position` when the struct is used as a vertex stage output
    /// and `frag coord` when used as a fragment stage input
    @builtin(position) position: vec4<f32>,

    @if(VERTEX_UVS_A)
    @location(0) uv: vec2<f32>,

    @if(VERTEX_UVS_B)
    @location(1) uv_b: vec2<f32>,

    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    @location(2) world_normal: vec3<f32>,
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_TANGENTS)
    @location(3) world_tangent: vec4<f32>,

    @location(4) world_position: vec4<f32>,
    @if(MOTION_VECTOR_PREPASS)
    @location(5) previous_world_position: vec4<f32>,

    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    @location(6) unclipped_depth: f32,
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    @location(7) @interpolate(flat) instance_index: u32,

    @if(VERTEX_COLORS)
    @location(8) color: vec4<f32>,

    @if(VISIBILITY_RANGE_DITHER)
    @location(9) @interpolate(flat) visibility_range_dither: i32,
    @location(10) @interpolate(flat) owner:vec2<f32>,
}
fn standard(in:VertexOutput)->standard_io::VertexOutput {
 var out:standard_io::VertexOutput;
 out.position=in.position;
 out.world_position=in.world_position;
 @if(VERTEX_UVS_A)
 out.uv=in.uv;
 @if(VERTEX_UVS_B)
 out.uv_b=in.uv_b;
 @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS)
 out.world_normal=in.world_normal;
 @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_TANGENTS)
 out.world_tangent=in.world_tangent;
 @if(MOTION_VECTOR_PREPASS)
 out.previous_world_position=in.previous_world_position;
 @if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
 out.unclipped_depth=in.unclipped_depth;
 @if(VERTEX_OUTPUT_INSTANCE_INDEX)
 out.instance_index=in.instance_index;
 @if(VERTEX_COLORS)
 out.color=in.color;
 @if(VISIBILITY_RANGE_DITHER)
 out.visibility_range_dither=in.visibility_range_dither;
 return out;
}
