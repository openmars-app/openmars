//! Resolve prepared material descriptors onto shared runtime texture handles.
use bevy::{mesh::UvChannel, prelude::*};
use openmars_scene::asset_material::{MaterialDocument, TextureBinding};
use std::collections::BTreeMap;

pub fn build(
    document: &MaterialDocument,
    textures: &BTreeMap<String, Handle<Image>>,
) -> Result<StandardMaterial, String> {
    document.validate()?;
    let source = &document.material;
    let p = &source.pbr_metallic_roughness;
    let texture =
        |binding: &Option<TextureBinding>, srgb: bool| -> Result<Option<Handle<Image>>, String> {
            binding
                .as_ref()
                .map(|b| {
                    textures
                        .get(&b.texture.key(srgb))
                        .cloned()
                        .ok_or_else(|| format!("Missing shared texture {}", b.texture.image))
                })
                .transpose()
        };
    let strength = source
        .extensions
        .get("KHR_materials_emissive_strength")
        .and_then(|v| v["emissiveStrength"].as_f64())
        .unwrap_or(1.) as f32;
    let emissive = source.emissive_factor;
    let color = p.base_color_factor;
    let channel = |binding: &Option<TextureBinding>| {
        if binding.as_ref().is_some_and(|t| t.channel() == 1) {
            UvChannel::Uv1
        } else {
            UvChannel::Uv0
        }
    };
    let uv = document
        .textures()
        .first()
        .map(|(binding, _)| binding.uv_transform())
        .transpose()?
        .unwrap_or([1., 1., 0., 0., 0.]);
    let mut result = StandardMaterial {
        uv_transform: bevy::math::Affine2::from_scale_angle_translation(
            Vec2::new(uv[0], uv[1]),
            uv[2],
            Vec2::new(uv[3], uv[4]),
        ),
        base_color: Color::linear_rgba(color[0], color[1], color[2], color[3]),
        base_color_texture: texture(&p.base_color_texture, true)?,
        base_color_channel: channel(&p.base_color_texture),
        metallic: p.metallic_factor,
        perceptual_roughness: p.roughness_factor,
        metallic_roughness_texture: texture(&p.metallic_roughness_texture, false)?,
        metallic_roughness_channel: channel(&p.metallic_roughness_texture),
        normal_map_texture: texture(&source.normal_texture, false)?,
        normal_map_channel: channel(&source.normal_texture),
        occlusion_texture: texture(&source.occlusion_texture, false)?,
        occlusion_channel: channel(&source.occlusion_texture),
        emissive: LinearRgba::rgb(
            emissive[0] * strength,
            emissive[1] * strength,
            emissive[2] * strength,
        ),
        emissive_texture: texture(&source.emissive_texture, true)?,
        emissive_channel: channel(&source.emissive_texture),
        alpha_mode: match source.alpha_mode.as_str() {
            "BLEND" => AlphaMode::Blend,
            "MASK" => AlphaMode::Mask(source.alpha_cutoff),
            _ => AlphaMode::Opaque,
        },
        unlit: source.extensions.contains_key("KHR_materials_unlit"),
        double_sided: source.double_sided,
        cull_mode: if source.double_sided {
            None
        } else {
            Some(bevy::render::render_resource::Face::Back)
        },
        ..default()
    };
    if let Some(extension) = source.extensions.get("KHR_materials_ior") {
        result.ior = extension["ior"].as_f64().unwrap_or(1.5) as f32;
    }
    if let Some(extension) = source.extensions.get("KHR_materials_transmission") {
        result.specular_transmission =
            extension["transmissionFactor"].as_f64().unwrap_or(0.) as f32;
    }
    if let Some(extension) = source.extensions.get("KHR_materials_volume") {
        result.thickness = extension["thicknessFactor"].as_f64().unwrap_or(0.) as f32;
        result.attenuation_distance = extension["attenuationDistance"]
            .as_f64()
            .unwrap_or(f64::INFINITY) as f32;
        if let Some(values) = extension["attenuationColor"].as_array()
            && values.len() == 3
        {
            result.attenuation_color = Color::linear_rgb(
                values[0].as_f64().unwrap_or(1.) as f32,
                values[1].as_f64().unwrap_or(1.) as f32,
                values[2].as_f64().unwrap_or(1.) as f32,
            );
        }
    }
    Ok(result)
}
