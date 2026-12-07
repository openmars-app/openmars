// Four adjacent lattice corners on one XY face, in bilinear interpolation order.
fn face_noise(cell:vec3<i32>, fraction:vec2<f32>)->f32 {
    let c=vec3<u32>(cell);
    let x_stride=0x9e3779b9u;
    let y_stride=0x85ebca6bu;
    let origin=c.x*x_stride+c.y*y_stride+c.z*0xc2b2ae35u;
    let columns=vec4<u32>(origin)+vec4<u32>(0u,x_stride,0u,x_stride);
    var h=columns+vec4<u32>(0u,0u,y_stride,y_stride);
    h=(h^(h>>vec4<u32>(16u)))*0x7feb352du;
    h=(h^(h>>vec4<u32>(15u)))*0x846ca68bu;
    let values=vec4<f32>((h^(h>>vec4<u32>(16u)))>>vec4<u32>(8u))/16777216.0;
    let rows=mix(values.xz,values.yw,vec2<f32>(fraction.x));
    return mix(rows.x,rows.y,fraction.y);
}

fn soil_noise(position:vec3<f32>)->f32 {
    let cell=vec3<i32>(floor(position));
    let f=fract(position);
    let t=f*f*(3.0-2.0*f);
    return mix(face_noise(cell,t.xy),face_noise(cell+vec3<i32>(0,0,1),t.xy),t.z)-0.5;
}

// Sample in radial coordinates so a terrain-contact mesh and the globe agree at
// the same longitude/latitude, including the map seam. Fade out unresolved grain.
fn regolith_detail(world:vec3<f32>, dx:vec3<f32>, dy:vec3<f32>, eye:vec3<f32>)->f32 {
    let close=1.0-smoothstep(0.65,1.8,distance(eye,world));
    if close<=0.0 {return 1.0;}
    let radius=length(world);
    let radial=world/radius;
    let pixel=max(length(dx-radial*dot(radial,dx)),length(dy-radial*dot(radial,dy)))/radius;
    let coarse=1.0-smoothstep(0.3,1.0,pixel*420.0);
    let fine=1.0-smoothstep(0.3,1.0,pixel*1800.0);
    var grain=0.0;
    if coarse>0.0 {grain+=0.52*coarse*soil_noise(radial*420.0);}
    if fine>0.0 {grain+=0.40*fine*soil_noise(radial*1800.0);}
    return 1.0+close*grain;
}
