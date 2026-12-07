//! Authored geometry metadata shared by preparation and deterministic layout.
//! Coordinates are glTF Y-up engine units; footprint points are [x, z].
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetCatalog {
    pub version: u32,
    pub units: AssetUnits,
    pub metres_per_unit: f64,
    pub assets: BTreeMap<String, CatalogAsset>,
    #[serde(default)]
    pub atlases: BTreeMap<String, EffectAtlas>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogAsset {
    pub file: String,
    #[serde(default)]
    pub weather: WeatherRegions,
    #[serde(default)]
    pub contact: Vec<String>,
    #[serde(default)]
    pub terrain_match: Vec<String>,
    #[serde(default)]
    pub effects: Vec<AssetEffect>,
    pub category: AssetCategory,
    pub tags: Vec<String>,
    pub footprint: Footprint,
    pub height: f64,
    pub depth: f64,
    /// Authored clear interior cross sections for reusable sealed enclosures.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interior: Vec<InteriorSection>,
    pub grid: Option<AssetGrid>,
    pub sockets: Vec<Socket>,
    pub cutout: Option<Cutout>,
    pub materials: BTreeMap<String, MaterialRole>,
    pub clips: Vec<Clip>,
    pub lods: Vec<Lod>,
    pub triangles: u32,
    pub material_count: u32,
}
/// Node subtrees protected from outdoor frost; validated against every model LOD.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeatherRegions {
    #[serde(default, rename = "heatRegions")]
    pub heat_regions: Vec<HeatRegion>,
    #[serde(default)]
    pub sheltered: Vec<String>,
    #[serde(default)]
    pub heated: Vec<String>,
}
/// A frost-free local X/Z footprint with a smooth exterior heat falloff.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatRegion {
    pub polygon: Vec<[f64; 2]>,
    pub falloff: f64,
}
impl HeatRegion {
    pub fn influence(&self, point: [f64; 2]) -> f64 {
        let t = (self.outside_distance(point) / self.falloff).clamp(0., 1.);
        1. - t * t * (3. - 2. * t)
    }
    pub(crate) fn outside_distance(&self, point: [f64; 2]) -> f64 {
        let mut sign = 0.;
        let mut inside = true;
        let mut distance = f64::INFINITY;
        for (a, b) in self.polygon.iter().zip(self.polygon.iter().cycle().skip(1)) {
            let edge = [b[0] - a[0], b[1] - a[1]];
            let delta = [point[0] - a[0], point[1] - a[1]];
            let cross = edge[0] * delta[1] - edge[1] * delta[0];
            if cross.abs() > 1e-12 {
                if sign != 0. && sign != cross.signum() {
                    inside = false;
                }
                sign = cross.signum();
            }
            let t = ((delta[0] * edge[0] + delta[1] * edge[1])
                / (edge[0] * edge[0] + edge[1] * edge[1]))
                .clamp(0., 1.);
            let dx = delta[0] - t * edge[0];
            let dy = delta[1] - t * edge[1];
            distance = distance.min(dx * dx + dy * dy);
        }
        if inside {
            return 0.;
        }
        distance.sqrt()
    }
}
macro_rules! vocabulary {
    ($name:ident {$($variant:ident),* $(,)?}) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($variant),* }
    };
}
vocabulary!(AssetUnits { Engine });
vocabulary!(AssetCategory {
    Building,
    Part,
    Prop,
    Landmark,
    Site,
    Dome,
    Wall,
    Fence,
    Vegetation,
    Rock,
    Ship,
    Port,
    Bird,
    Asteroid
});
vocabulary!(MaterialRole {
    Facade,
    Structure,
    Roof,
    Glass,
    Light,
    Beacon,
    Lava,
    Foliage,
    Bark,
    Rock,
    Ground,
    Sign,
    Flame,
    Solar
});
vocabulary!(SocketKind {
    Entry,
    StackTop,
    StackBottom,
    Bridge,
    Snap,
    ShipStand,
    EmitterSmoke,
    EmitterVapor,
    Emitter
});
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InteriorSection {
    pub height: f64,
    pub radius: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Footprint {
    pub polygon: Vec<[f64; 2]>,
    pub radius: f64,
    pub swept: Option<Vec<[f64; 2]>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetGrid {
    pub bay: f64,
    pub floor: f64,
    pub bays_x: u32,
    pub bays_z: u32,
    pub floors: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Socket {
    pub name: String,
    pub kind: SocketKind,
    pub position: [f64; 3],
    pub forward: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cutout {
    pub polygon: Vec<[f64; 2]>,
    pub depth: f64,
    #[serde(default)]
    pub opening: Option<Opening>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub purpose: ClipPurpose,
    pub name: String,
    pub duration: f64,
    pub r#loop: bool,
    pub nodes: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lod {
    pub file: String,
    pub triangles: u32,
}

vocabulary!(ClipPurpose {
    Idle,
    Placement,
    Flight
});
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    pub clip: String,
    pub keys: Vec<[f64; 2]>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectAtlas {
    pub file: String,
    pub columns: u32,
    pub rows: u32,
    pub frames: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetEffect {
    pub name: String,
    pub socket: String,
    pub atlas: String,
    pub blend: String,
    pub frame_rate: f64,
    pub frame_mode: String,
    pub rate: f64,
    pub burst: u32,
    pub lifetime: [f64; 2],
    pub speed: [f64; 2],
    pub spread: f64,
    #[serde(default)]
    pub spawn_radius: f64,
    pub gravity: f64,
    pub drag: f64,
    pub size: [f64; 2],
    pub rotation: [f64; 2],
    pub colour: [[f64; 4]; 2],
    pub emissive: f64,
    pub wind: f64,
    pub when: EffectWhen,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum EffectWhen {
    Always { always: bool },
    Clip { clip: String, from: f64, to: f64 },
}
fn valid_file(file: &str) -> bool {
    file.ends_with(".glb")
        && file.len() <= 128
        && !file.contains("..")
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.
}
pub(crate) fn polygon_valid(points: &[[f64; 2]]) -> bool {
    if !(3..=256).contains(&points.len()) || !points.iter().flatten().all(|x| x.is_finite()) {
        return false;
    }
    // Catalog footprints are convex hulls. Reject degeneracy and concave or
    // self-intersecting input before any containment or packing operation.
    let mut orientation = 0.;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let c = points[(i + 2) % points.len()];
        if (b[0] - a[0]).hypot(b[1] - a[1]) <= 1e-10 {
            return false;
        }
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if cross.abs() > 1e-12 {
            if orientation != 0. && cross.signum() != orientation {
                return false;
            }
            orientation = cross.signum();
        }
    }
    if orientation == 0. {
        return false;
    }
    // Every vertex must lie in every directed edge's interior half-plane.
    points.iter().enumerate().all(|(i, a)| {
        let b = points[(i + 1) % points.len()];
        points.iter().all(|p| {
            ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) * orientation >= -1e-12
        })
    })
}
impl AssetCatalog {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1
            || !self.metres_per_unit.is_finite()
            || (self.metres_per_unit - 318.18).abs() > 1e-6
            || self.assets.is_empty()
            || self.assets.len() > 4096
        {
            return Err("Invalid asset catalog header".into());
        }
        let mut atlas_files = BTreeSet::new();
        if self.atlases.len() > 64
            || self.atlases.iter().any(|(id, a)| {
                id.is_empty()
                    || !atlas_files.insert(&a.file)
                    || !a.file.starts_with("fx/")
                    || !a.file.ends_with(".png")
                    || a.file.contains("..")
                    || a.columns == 0
                    || a.rows == 0
                    || a.columns > 16
                    || a.rows > 16
                    || a.frames == 0
                    || a.frames > 256
                    || a.frames > a.columns * a.rows
            })
        {
            return Err("Invalid effect atlas".into());
        }
        let mut files = BTreeSet::new();
        for (id, asset) in &self.assets {
            if id.is_empty()
                || id.len() > 128
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b))
            {
                return Err(format!("Invalid catalog asset ID: {id}"));
            }
            asset.validate().map_err(|e| format!("{id}: {e}"))?;
            if asset
                .effects
                .iter()
                .any(|e| !self.atlases.contains_key(&e.atlas))
            {
                return Err(format!("{id}: unknown effect atlas"));
            }
            for lod in &asset.lods {
                if !files.insert(&lod.file) {
                    return Err(format!("Duplicate catalog geometry: {}", lod.file));
                }
            }
        }
        Ok(())
    }
}
impl CatalogAsset {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !valid_file(&self.file)
            || !positive(self.height)
            || !self.depth.is_finite()
            || self.depth < 0.
            || self.triangles == 0
            || self.material_count == 0
        {
            return Err("Invalid geometry metadata");
        }
        if !polygon_valid(&self.footprint.polygon)
            || !positive(self.footprint.radius)
            || self
                .footprint
                .swept
                .as_ref()
                .is_some_and(|p| !polygon_valid(p))
        {
            return Err("Invalid footprint");
        }
        if self
            .footprint
            .polygon
            .iter()
            .chain(self.footprint.swept.iter().flatten())
            .any(|p| p[0].hypot(p[1]) > self.footprint.radius + 1e-6)
        {
            return Err("Footprint radius excludes geometry");
        }
        if !self.interior.is_empty()
            && (self.interior.len() < 2
                || self.interior.len() > 128
                || self.interior[0].height != 0.
                || self.interior.iter().any(|p| {
                    !p.height.is_finite()
                        || p.height < 0.
                        || p.height > self.height
                        || !p.radius.is_finite()
                        || p.radius < 0.
                        || p.radius > self.footprint.radius
                })
                || self
                    .interior
                    .windows(2)
                    .any(|p| p[1].height <= p[0].height || p[1].radius > p[0].radius))
        {
            return Err("Invalid enclosure interior profile");
        }
        if self.tags.len() > 64
            || self.tags.iter().any(|t| t.is_empty() || t.len() > 64)
            || self.tags.iter().collect::<BTreeSet<_>>().len() != self.tags.len()
        {
            return Err("Invalid or duplicate tags");
        }
        if self.materials.len() != self.material_count as usize
            || self.materials.keys().any(|n| n.is_empty() || n.len() > 128)
        {
            return Err("Invalid material roles");
        }
        if self.grid.as_ref().is_some_and(|g| {
            !positive(g.bay)
                || !positive(g.floor)
                || g.bays_x == 0
                || g.bays_z == 0
                || g.floors == 0
        }) {
            return Err("Invalid assembly grid");
        }
        if self.cutout.as_ref().is_some_and(|c| {
            !polygon_valid(&c.polygon) || !positive(c.depth) || c.depth > self.depth + 1e-6
        }) {
            return Err("Invalid terrain cutout");
        }
        if self.weather.heat_regions.len() > 16
            || self.weather.heat_regions.iter().any(|region| {
                !polygon_valid(&region.polygon)
                    || !positive(region.falloff)
                    || region.falloff > self.footprint.radius * 2.
                    || region
                        .polygon
                        .iter()
                        .any(|p| p[0].hypot(p[1]) > self.footprint.radius + 1e-6)
            })
        {
            return Err("Invalid weather heat region");
        }
        for nodes in [
            &self.contact,
            &self.terrain_match,
            &self.weather.sheltered,
            &self.weather.heated,
        ] {
            if nodes.len() > 16
                || nodes.iter().any(|n| n.is_empty() || n.len() > 128)
                || nodes.iter().collect::<BTreeSet<_>>().len() != nodes.len()
            {
                return Err("Invalid terrain contact nodes");
            }
        }
        if self.clips.len() > 3 {
            return Err("Too many clip purposes");
        }
        let mut purposes = BTreeSet::new();
        for clip in &self.clips {
            let key = match clip.purpose {
                ClipPurpose::Idle => 0,
                ClipPurpose::Placement => 1,
                ClipPurpose::Flight => 2,
            };
            if !purposes.insert(key) || clip.r#loop != (key == 0) {
                return Err("Invalid clip purpose or looping");
            }
        }
        if let Some(opening) = self.cutout.as_ref().and_then(|c| c.opening.as_ref()) {
            let clip = self
                .clips
                .iter()
                .find(|c| c.name == opening.clip && c.purpose == ClipPurpose::Placement)
                .ok_or("Missing opening placement clip")?;
            if opening.keys.len() < 2
                || opening.keys.len() > 32
                || opening.keys.first() != Some(&[0., 0.])
                || opening.keys.last() != Some(&[clip.duration, 1.])
                || opening.keys.iter().any(|k| {
                    !k.iter().all(|v| v.is_finite())
                        || k[0] < 0.
                        || k[0] > clip.duration
                        || !(0. ..=1.).contains(&k[1])
                })
                || opening
                    .keys
                    .windows(2)
                    .any(|w| w[1][0] <= w[0][0] || w[1][1] < w[0][1])
            {
                return Err("Invalid opening keys");
            }
        }
        if self.effects.len() > 16 {
            return Err("Too many effects");
        }
        let mut effect_names = BTreeSet::new();
        for e in &self.effects {
            let range = |r: [f64; 2]| r.iter().all(|v| v.is_finite()) && r[0] <= r[1];
            if e.name.is_empty()
                || !effect_names.insert(&e.name)
                || !self.sockets.iter().any(|s| s.name == e.socket)
                || !matches!(e.blend.as_str(), "alpha" | "additive")
                || !matches!(e.frame_mode.as_str(), "random-start" | "over-life" | "loop")
                || !e.frame_rate.is_finite()
                || e.frame_rate <= 0.
                || e.frame_rate > 60.
                || !e.rate.is_finite()
                || !(0. ..=64.).contains(&e.rate)
                || e.burst > 128
                || !range(e.lifetime)
                || e.lifetime[0] < 0.05
                || e.lifetime[1] > 10.
                || !range(e.speed)
                || e.speed[0] < 0.
                || !range(e.rotation)
                || !e.size.iter().all(|v| v.is_finite() && *v >= 0.)
                || !e.spawn_radius.is_finite()
                || !(0. ..=1.).contains(&e.spawn_radius)
                || ![e.spread, e.gravity, e.drag, e.emissive, e.wind]
                    .iter()
                    .all(|v| v.is_finite())
                || !(0. ..=std::f64::consts::PI).contains(&e.spread)
                || e.drag < 0.
                || e.emissive < 0.
                || !(0. ..=1.).contains(&e.wind)
                || e.colour.iter().flatten().any(|v| !v.is_finite() || *v < 0.)
                || e.colour.iter().any(|c| c[3] > 1.)
            {
                return Err("Invalid effect parameters");
            }
            match &e.when {
                EffectWhen::Always { always } if *always => {}
                EffectWhen::Clip { clip, from, to }
                    if from.is_finite()
                        && to.is_finite()
                        && *from >= 0.
                        && to > from
                        && self.clips.iter().any(|c| {
                            c.purpose == ClipPurpose::Placement
                                && c.name == *clip
                                && *to <= c.duration
                        }) => {}
                _ => return Err("Invalid effect activation"),
            }
        }
        let mut names = BTreeSet::new();
        if self.sockets.len() > 256
            || self.sockets.iter().any(|s| {
                s.name.is_empty()
                    || s.name.len() > 128
                    || !names.insert(&s.name)
                    || !s.position.iter().chain(&s.forward).all(|v| v.is_finite())
                    || (s.forward.iter().map(|v| v * v).sum::<f64>() - 1.).abs() > 1e-6
            })
        {
            return Err("Invalid assembly sockets");
        }
        names.clear();
        if self.clips.len() > 256
            || self.clips.iter().any(|c| {
                c.name.is_empty()
                    || !names.insert(&c.name)
                    || !positive(c.duration)
                    || c.nodes.is_empty()
                    || c.nodes.len() > 256
                    || c.nodes.iter().any(|n| n.is_empty() || n.len() > 128)
            })
        {
            return Err("Invalid animation clips");
        }
        if self.lods.is_empty()
            || self.lods.len() > 8
            || self.lods[0].file != self.file
            || self.lods[0].triangles != self.triangles
            || self
                .lods
                .iter()
                .any(|l| !valid_file(&l.file) || l.triangles == 0)
            || self
                .lods
                .windows(2)
                .any(|pair| pair[1].triangles > pair[0].triangles)
        {
            return Err("Invalid geometry LODs");
        }
        Ok(())
    }
    /// Exact half-plane check against the board hex; includes animation sweep.
    /// Ordinary assets are never rescaled to make this test pass.
    pub fn fits_hex(&self, center: [f64; 2], rotation: f64, inradius: f64) -> bool {
        self.fits_hex_scaled(center, rotation, [1.; 2], inradius)
    }
    pub fn fits_hex_scaled(
        &self,
        center: [f64; 2],
        rotation: f64,
        scale: [f64; 2],
        inradius: f64,
    ) -> bool {
        if !positive(inradius)
            || !rotation.is_finite()
            || !center.iter().all(|v| v.is_finite())
            || !scale.iter().all(|v| positive(*v))
        {
            return false;
        }
        let (sin, cos) = rotation.sin_cos();
        self.footprint
            .polygon
            .iter()
            .chain(self.footprint.swept.iter().flatten())
            .all(|p| {
                let x = center[0] + cos * p[0] * scale[0] - sin * p[1] * scale[1];
                let z = center[1] + sin * p[0] * scale[0] + cos * p[1] * scale[1];
                x.abs()
                    .max((0.5 * x + 0.8660254037844386 * z).abs())
                    .max((-0.5 * x + 0.8660254037844386 * z).abs())
                    <= inradius + 1e-10
            })
    }
}
