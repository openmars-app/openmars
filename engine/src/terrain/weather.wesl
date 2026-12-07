@group(3) @binding(39) var weather_map:texture_2d<f32>;
@group(3) @binding(40) var weather_sampler:sampler;
// Board coordinates, glTF X/Z mapped into the Mars tangent plane. One map,
// independent of camera/LOD, keeps ground and authored surfaces in agreement.
fn sample_weather(board:vec2<f32>)->vec2<f32> {
 let uv=(board+vec2<f32>(2.0))*0.25;
 let value=textureSampleLevel(weather_map,weather_sampler,vec2<f32>(uv.x*0.5,uv.y),0.0).rg;
 return select(vec2<f32>(0.0),value,all(uv>=vec2<f32>(0.0))&&all(uv<=vec2<f32>(1.0)));
}
