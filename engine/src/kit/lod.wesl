import bevy_pbr::render::mesh_functions;
import openmars_engine::terrain::weather::weather_map;
fn keep_lod(owner:vec2<f32>,pixel:vec2<f32>) {
 let id=u32(owner.x);if id==0u {return;}
 let state=textureLoad(weather_map,vec2<i32>(512+i32(id%512u),i32(id/512u)),0);
 let incoming=state.g<0.5;
 if state.r>=1.0 {if !incoming {discard;}return;}
 if state.r<=0.0 {if incoming {discard;}return;}
 // One screen-space pattern per pass: different LOD surface positions must
 // still choose complementary fragments at the same colour/depth/shadow pixel.
 let p=bitcast<vec2<u32>>(vec2<i32>(floor(pixel)));
 var hash=p.x*1664525u+p.y*1013904223u;
 hash=(hash^(hash>>16u))*2246822519u;hash=hash^(hash>>13u);
 let threshold=f32(hash&65535u)/65536.0;
 if incoming != (threshold<state.r) {discard;}
}
fn lod_identity(instance:u32)->vec2<f32> {
 let packed=mesh_functions::get_tag(instance)>>9u;
 return vec2<f32>(f32(packed>>1u),f32(packed&1u));
}
