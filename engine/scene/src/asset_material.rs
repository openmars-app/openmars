//! Prepared PBR descriptions emitted by the shared GLB pipeline.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MaterialDocument {
    pub version: u32,
    pub material: PbrMaterial,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct PbrMaterial {
    pub pbr_metallic_roughness: MetallicRoughness,
    pub normal_texture: Option<TextureBinding>,
    pub occlusion_texture: Option<TextureBinding>,
    pub emissive_texture: Option<TextureBinding>,
    pub emissive_factor: [f32; 3],
    pub alpha_mode: String,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub extensions: BTreeMap<String, serde_json::Value>,
}
impl Default for PbrMaterial {
    fn default() -> Self {
        Self {
            pbr_metallic_roughness: MetallicRoughness::default(),
            normal_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
            emissive_factor: [0.; 3],
            alpha_mode: "OPAQUE".into(),
            alpha_cutoff: 0.5,
            double_sided: false,
            extensions: BTreeMap::new(),
        }
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct MetallicRoughness {
    pub base_color_factor: [f32; 4],
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub base_color_texture: Option<TextureBinding>,
    pub metallic_roughness_texture: Option<TextureBinding>,
}
impl Default for MetallicRoughness {
    fn default() -> Self {
        Self {
            base_color_factor: [1.; 4],
            metallic_factor: 1.,
            roughness_factor: 1.,
            base_color_texture: None,
            metallic_roughness_texture: None,
        }
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct TextureBinding {
    pub texture: TextureSource,
    pub tex_coord: u32,
    pub scale: f32,
    pub strength: f32,
    pub extensions: BTreeMap<String, serde_json::Value>,
}
impl Default for TextureBinding {
    fn default() -> Self {
        Self {
            texture: TextureSource {
                image: String::new(),
                sampler: Default::default(),
            },
            tex_coord: 0,
            scale: 1.,
            strength: 1.,
            extensions: BTreeMap::new(),
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextureSource {
    pub image: String,
    pub sampler: TextureSampler,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextureSampler {
    pub wrap_s: Option<u32>,
    pub wrap_t: Option<u32>,
    pub mag_filter: Option<u32>,
    pub min_filter: Option<u32>,
}
impl MaterialDocument {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("Unknown prepared material version".into());
        }
        let p = &self.material;
        if !matches!(p.alpha_mode.as_str(), "OPAQUE" | "MASK" | "BLEND")
            || !p.alpha_cutoff.is_finite()
            || !p
                .pbr_metallic_roughness
                .base_color_factor
                .iter()
                .chain(p.emissive_factor.iter())
                .all(|v| v.is_finite())
            || !p.pbr_metallic_roughness.metallic_factor.is_finite()
            || !p.pbr_metallic_roughness.roughness_factor.is_finite()
        {
            return Err("Invalid PBR material factors".into());
        }
        for (name, extension) in &p.extensions {
            if extension.as_object().is_none() {
                return Err(format!("Invalid material extension {name}"));
            }
            // The prepared contract only accepts extensions rendered faithfully.
            // Unsupported texture slots must fail import rather than disappear.
            if extension
                .as_object()
                .unwrap()
                .keys()
                .any(|key| key.ends_with("Texture"))
            {
                return Err(format!("Unsupported texture slot in {name}"));
            }
        }
        for extension in p.extensions.keys() {
            if !matches!(
                extension.as_str(),
                "KHR_materials_emissive_strength"
                    | "KHR_materials_ior"
                    | "KHR_materials_transmission"
                    | "KHR_materials_volume"
                    | "KHR_materials_unlit"
            ) {
                return Err(format!(
                    "Unsupported prepared material extension {extension}"
                ));
            }
        }
        let mut transform = None;
        for texture in [
            &p.normal_texture,
            &p.occlusion_texture,
            &p.emissive_texture,
            &p.pbr_metallic_roughness.base_color_texture,
            &p.pbr_metallic_roughness.metallic_roughness_texture,
        ]
        .into_iter()
        .flatten()
        {
            let current = texture.uv_transform()?;
            if transform.is_some_and(|previous| previous != current) {
                return Err("Material requires different transforms per texture slot".into());
            }
            transform = Some(current);
            if !texture.texture.image.starts_with("textures/kit/")
                || texture.tex_coord > 1
                || !texture.scale.is_finite()
                || !texture.strength.is_finite()
                || texture
                    .texture
                    .sampler
                    .wrap_s
                    .is_some_and(|v| !matches!(v, 33071 | 33648 | 10497))
                || texture
                    .texture
                    .sampler
                    .wrap_t
                    .is_some_and(|v| !matches!(v, 33071 | 33648 | 10497))
                || texture
                    .texture
                    .sampler
                    .mag_filter
                    .is_some_and(|v| !matches!(v, 9728 | 9729))
                || texture
                    .texture
                    .sampler
                    .min_filter
                    .is_some_and(|v| !matches!(v, 9728 | 9729 | 9984 | 9985 | 9986 | 9987))
            {
                return Err("Invalid material texture binding".into());
            }
        }
        Ok(())
    }
}

impl TextureSource {
    pub fn key(&self, srgb: bool) -> String {
        format!(
            "{}:{srgb}",
            serde_json::to_string(self).expect("serializable texture source")
        )
    }
}
impl MaterialDocument {
    pub fn textures(&self) -> Vec<(&TextureBinding, bool)> {
        let m = &self.material;
        let mut result = Vec::new();
        for (binding, srgb) in [
            (&m.pbr_metallic_roughness.base_color_texture, true),
            (&m.emissive_texture, true),
            (&m.normal_texture, false),
            (&m.occlusion_texture, false),
            (&m.pbr_metallic_roughness.metallic_roughness_texture, false),
        ] {
            if let Some(binding) = binding {
                result.push((binding, srgb));
            }
        }
        result
    }
}

impl TextureBinding {
    /// Common glTF UV transform supported by the shared StandardMaterial.
    /// [scale X, scale Y, rotation, offset X, offset Y].
    pub fn uv_transform(&self) -> Result<[f32; 5], String> {
        if self
            .extensions
            .keys()
            .any(|key| key != "KHR_texture_transform")
        {
            return Err("Unsupported texture binding extension".into());
        }
        let Some(value) = self.extensions.get("KHR_texture_transform") else {
            return Ok([1., 1., 0., 0., 0.]);
        };
        let object = value.as_object().ok_or("Invalid texture transform")?;
        if object
            .keys()
            .any(|key| !matches!(key.as_str(), "scale" | "rotation" | "offset" | "texCoord"))
        {
            return Err("Invalid texture transform field".into());
        }
        let pair = |key: &str, default: [f32; 2]| -> Result<[f32; 2], String> {
            let Some(value) = object.get(key) else {
                return Ok(default);
            };
            let array = value
                .as_array()
                .filter(|a| a.len() == 2)
                .ok_or("Invalid texture transform vector")?;
            Ok([
                array[0]
                    .as_f64()
                    .ok_or("Invalid texture transform number")? as f32,
                array[1]
                    .as_f64()
                    .ok_or("Invalid texture transform number")? as f32,
            ])
        };
        let scale = pair("scale", [1., 1.])?;
        let offset = pair("offset", [0., 0.])?;
        let rotation = object
            .get("rotation")
            .map(|v| v.as_f64().ok_or("Invalid texture rotation"))
            .transpose()?
            .unwrap_or(0.) as f32;
        let result = [scale[0], scale[1], rotation, offset[0], offset[1]];
        if !result.iter().all(|v| v.is_finite())
            || object
                .get("texCoord")
                .is_some_and(|v| v.as_u64().is_none_or(|c| c > 1))
        {
            return Err("Invalid texture transform".into());
        }
        Ok(result)
    }
    pub fn channel(&self) -> u32 {
        self.extensions
            .get("KHR_texture_transform")
            .and_then(|v| v["texCoord"].as_u64())
            .map_or(self.tex_coord, |v| v as u32)
    }
}
