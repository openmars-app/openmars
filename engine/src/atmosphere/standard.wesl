import openmars_engine::kit::{lod_forward_io,lod::keep_lod};
import openmars_engine::terrain::weather::sample_weather;
import openmars_engine::terrain::shaders::highlight::apply_tile_highlight;
import openmars_engine::terrain::shaders::regolith::regolith_detail;
import bevy_pbr::render::mesh_view_bindings::view;
import openmars_engine::atmosphere::common::{source_pbr,source_finish,atmosphere};
import bevy_pbr::render::{mesh_functions,pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT};
import openmars_engine::atmosphere::surface_input::pbr_input_from_standard_material;
import bevy_pbr::render::{forward_io::FragmentOutput,pbr_functions::{alpha_discard,apply_pbr_lighting}};
@group(3) @binding(34) var contact_mars:texture_2d<f32>;
@group(3) @binding(35) var contact_mars_sampler:sampler;
@group(3) @binding(36) var contact_albedo:texture_2d<f32>;
@group(3) @binding(37) var contact_surface:texture_2d<f32>;
@group(3) @binding(38) var contact_sampler:sampler;

fn flow_noise(p:vec2<f32>)->f32 {
 let cell=floor(p);let f=fract(p);let s=f*f*(3.0-2.0*f);
 let a=fract(sin(dot(cell,vec2<f32>(127.1,311.7)))*43758.5453);
 let b=fract(sin(dot(cell+vec2<f32>(1.0,0.0),vec2<f32>(127.1,311.7)))*43758.5453);
 let c=fract(sin(dot(cell+vec2<f32>(0.0,1.0),vec2<f32>(127.1,311.7)))*43758.5453);
 let d=fract(sin(dot(cell+vec2<f32>(1.0,1.0),vec2<f32>(127.1,311.7)))*43758.5453);
 return mix(mix(a,b,s.x),mix(c,d,s.x),s.y);
}

@fragment fn fragment(incoming:lod_forward_io::VertexOutput,@builtin(front_facing) front:bool)->FragmentOutput {
 let in=lod_forward_io::standard(incoming);
 var pbr=pbr_input_from_standard_material(in,front);
 let world_dx=dpdx(in.world_position.xyz);let world_dy=dpdy(in.world_position.xyz);
 let tag=mesh_functions::get_tag(in.instance_index);
 let role=tag & 255u;
 var weather_weight=1.0;
 let radial=normalize(in.world_position.xyz);
 let distance=length(radial.xy);
 let board=radial.xy*(acos(clamp(radial.z,-1.0,1.0))*2.02/max(distance,0.0000001));
 let board_dx=dpdx(board);let board_dy=dpdy(board);
 // The skirt sits over real terrain. Its outer edge reveals that same
 // terrain, including live shorelines while a new view cache is being baked.
 @if(VERTEX_COLORS) {
  if role==8u {
   pbr.material.base_color.a=1.0-clamp(in.color.a,0.0,1.0);
  }
 }
 if role==9u || role==10u {
  let mars_uv=vec2<f32>(atan2(radial.z,-radial.x)/6.28318530718,acos(clamp(radial.y,-1.0,1.0))/3.14159265359);
  let mars_color=textureSampleLevel(contact_mars,contact_mars_sampler,mars_uv,0.0).rgb*regolith_detail(in.world_position.xyz,world_dx,world_dy,view.world_position);
  // The bare globe uses this same climate tint outside the terrain bake.
  var ground=mix(mars_color,mars_color*vec3<f32>(0.9,0.96,1.08),atmosphere.display.z*0.6);
  var roughness=1.0;var ground_ao=1.0;var slope=vec2<f32>(0.0);
  let uv=(board-atmosphere.contact_bounds.xy)/max(atmosphere.contact_bounds.zw,vec2<f32>(0.000001));
  if atmosphere.contact_bounds.z>0.0 && all(uv>vec2<f32>(0.0005)) && all(uv<vec2<f32>(0.9995)) {
   let albedo=textureSampleLevel(contact_albedo,contact_sampler,uv,0.0);
   let surface=textureSampleLevel(contact_surface,contact_sampler,uv,0.0);
   ground=mix(ground,albedo.rgb/max(albedo.a,0.0001),albedo.a);
   roughness=mix(roughness,surface.z/max(albedo.a,0.0001),albedo.a);
   slope=(surface.xy/max(albedo.a,0.0001)*2.0-1.0)*albedo.a;
   ground_ao=mix(1.0,surface.w/max(albedo.a,0.0001),albedo.a);
  }
  @if(VERTEX_COLORS) {
   let weight=select(clamp(in.color.a,0.0,1.0),1.0,role==10u);
   // The sampled terrain already includes weather; never frost it twice.
   weather_weight=1.0-weight;
   pbr.material.base_color=vec4<f32>(mix(pbr.material.base_color.rgb,ground,weight),1.0);
   pbr.material.perceptual_roughness=mix(pbr.material.perceptual_roughness,roughness,weight);
   pbr.material.metallic*=1.0-weight;
   pbr.material.emissive=vec4<f32>(pbr.material.emissive.rgb*(1.0-weight),pbr.material.emissive.a);
   let normal=normalize(in.world_normal);
   let px=cross(world_dy,normal);let py=cross(normal,world_dx);
   let tangent=px*board_dx.x+py*board_dy.x;let bitangent=px*board_dx.y+py*board_dy.y;
   let scale=inverseSqrt(max(max(dot(tangent,tangent),dot(bitangent,bitangent)),1e-20));
   let footprint=length(abs(board_dx*18.0)+abs(board_dy*18.0));
   let detail=slope*mix(0.55,0.3,smoothstep(0.15,0.6,footprint));
   let ground_normal=normalize(normal*sqrt(max(0.0,1.0-dot(detail,detail)))+(tangent*detail.x+bitangent*detail.y)*scale);
   pbr.N=normalize(mix(pbr.N,ground_normal,weight));
   pbr.diffuse_occlusion=mix(pbr.diffuse_occlusion,vec3<f32>(ground_ao),weight);
   let nv=clamp(dot(ground_normal,pbr.V),0.0,1.0);
   let occlusion=clamp(pow(nv+ground_ao,exp2(-16.0*roughness-1.0))-1.0+ground_ao,0.0,1.0);
   pbr.specular_occlusion=mix(pbr.specular_occlusion,occlusion,weight);
   let micro=clamp(dot(ground_normal,normalize(atmosphere.sun.xyz-in.world_position.xyz))+2.0*ground_ao*ground_ao-1.0,0.0,1.0);
   pbr.directional_shadow_factor=mix(pbr.directional_shadow_factor,mix(1.0,micro,0.75),weight);
  }
 }
 @if(VERTEX_UVS_A) {
  if role==1u || role==5u {
   // Advect heat and cooler crust inside the authored channel mask. Moving
   // the mask itself would spill the channels over the surrounding rock.
   let uv=in.uv-vec2<f32>(0.5);
   var flow=vec2<f32>(in.uv.x*6.0,in.uv.y*18.0-atmosphere.lighting.w*0.55);
   if role==5u {flow=vec2<f32>(atan2(uv.y,uv.x)*5.0,length(uv)*36.0-atmosphere.lighting.w*0.55);}
   let crust=flow_noise(flow)+flow_noise(flow*2.3+vec2<f32>(3.7,1.2))*0.35;
   let heat=mix(0.38,1.12,smoothstep(0.22,0.95,crust));
   pbr.material.emissive=vec4<f32>(pbr.material.emissive.rgb*vec3<f32>(heat,heat*heat,heat*heat*heat),pbr.material.emissive.a);
  }
 }
 if role==2u {pbr.material.emissive=vec4<f32>(pbr.material.emissive.rgb*(0.7+0.3*sin(atmosphere.lighting.w*2.0)),pbr.material.emissive.a);}
 if role==3u {
  let daylight=dot(normalize(in.world_position.xyz),normalize(atmosphere.sun.xyz-in.world_position.xyz));
  pbr.material.emissive=vec4<f32>(pbr.material.emissive.rgb*(1.0-smoothstep(-0.1,0.35,daylight)),pbr.material.emissive.a);
 }
 let climate_frost=select(atmosphere.display.z,atmosphere.display.y,role==4u);
 if (tag & 256u)!=0u && climate_frost*weather_weight>0.0 {
  let up=normalize(in.world_position.xyz);
  let exposure=smoothstep(0.15,0.8,dot(normalize(in.world_normal),up));
  let grain_position=in.world_position.xy*260.0+in.world_position.z*53.0;
  let grain_turn=mat2x2<f32>(0.8,-0.6,0.6,0.8);
  let grain=flow_noise(grain_turn*grain_position)*0.6+flow_noise(grain_turn*grain_turn*grain_position*1.93+vec2<f32>(7.3,13.1))*0.4;
  let hot=clamp(max(pbr.material.emissive.r,max(pbr.material.emissive.g,pbr.material.emissive.b))*0.8,0.0,1.0);
  let weather=sample_weather(board);
  let frost_pattern=smoothstep(0.5,0.8,grain*0.8+flow_noise(grain_turn*board*36.0)*0.2);
  let frost=climate_frost*weather_weight*exposure*frost_pattern*0.35*weather.x*(1.0-max(hot,weather.y));
  pbr.material.base_color=vec4<f32>(mix(pbr.material.base_color.rgb,vec3<f32>(0.72,0.80,0.9),frost),pbr.material.base_color.a);
  pbr.material.perceptual_roughness=mix(pbr.material.perceptual_roughness,0.93,frost);
  pbr.material.metallic*=1.0-frost;
 }

 pbr.material.base_color=vec4<f32>(apply_tile_highlight(pbr.material.base_color.rgb,pbr.world_position.xyz),pbr.material.base_color.a);
 pbr.material.base_color=alpha_discard(pbr.material.flags,pbr.material.alpha_cutoff,pbr.material.base_color);
 @if(SOURCE_NO_ENVIRONMENT)
 let lit=vec4<f32>(pbr.material.emissive.rgb,pbr.material.base_color.a);
 @else
 let lit=apply_pbr_lighting(pbr);
 var out:FragmentOutput;
 if (pbr.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT)!=0u {
  out.color=source_finish(pbr,pbr.material.base_color);
 }else {out.color=source_pbr(pbr,lit);}
 // Evaluate texture gradients before the screen-varying discard. This keeps
 // material mip selection stable through the colour/depth/shadow crossfade.
 keep_lod(incoming.owner,incoming.position.xy);
 return out;
}
