//! Catalog-backed tile composition. Requests are semantic; physical filenames
//! are confined to the catalog. Seeded decisions do not depend on frame order.
use crate::{
    asset_assembly::{BuildingAssembly, assemble},
    asset_catalog::{
        AssetCatalog, AssetCategory, CatalogAsset, Cutout, Footprint, Lod, Socket, SocketKind,
    },
    asset_placement::{self, AssetRequest, PlacementArea},
    tile_appearance::{BuildingUse, Cover, PartKind, TileAppearanceRequest, TileKind},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TileAsset {
    pub asset: String,
    pub position: [f64; 3],
    pub rotation: f64,
    /// Local axis scales; connector length can vary without changing its cross-section.
    pub scale: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerrainOpening {
    pub polygon: Vec<[f64; 2]>,
    pub depth: f64,
    pub opening: Option<crate::asset_catalog::Opening>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TileLayout {
    pub seed: u32,
    pub instances: Vec<TileAsset>,
    pub openings: Vec<TerrainOpening>,
    pub unmet: Vec<String>,
    pub paths: Vec<crate::asset_connections::PathSegment>,
}
/// One deterministic primary-site selection shared by layout and terrain/weather.
pub fn primary_site(
    catalog: &AssetCatalog,
    site: crate::tile_appearance::SiteKind,
    seed: u32,
) -> Option<(&String, &CatalogAsset)> {
    let tag = word(site);
    let candidates: Vec<_> = catalog
        .assets
        .iter()
        .filter(|(_, a)| {
            a.tags.contains(&tag)
                && matches!(
                    a.category,
                    AssetCategory::Site | AssetCategory::Landmark | AssetCategory::Vegetation
                )
        })
        .collect();
    (!candidates.is_empty()).then(|| candidates[seed as usize % candidates.len()])
}

fn word<T: Serialize>(value: T) -> String {
    serde_json::to_value(value)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}
fn matches<'a>(
    catalog: &'a AssetCatalog,
    category: AssetCategory,
    tags: &[String],
) -> Vec<(&'a String, &'a CatalogAsset)> {
    catalog
        .assets
        .iter()
        .filter(|(_, a)| a.category == category && tags.iter().all(|t| a.tags.contains(t)))
        .collect()
}
fn add_opening(layout: &mut TileLayout, opening: &Cutout, position: [f64; 3], rotation: f64) {
    let (s, c) = rotation.sin_cos();
    layout.openings.push(TerrainOpening {
        polygon: opening
            .polygon
            .iter()
            .map(|p| {
                [
                    position[0] + c * p[0] - s * p[1],
                    position[2] + s * p[0] + c * p[1],
                ]
            })
            .collect(),
        depth: opening.depth,
        opening: opening.opening.clone(),
    });
}
impl TileLayout {
    /// Request resolution is deterministic and only falls short in quantity.
    /// A missing primary site is an asset error, never replaced with another look.
    pub fn generate(
        catalog: &AssetCatalog,
        request: &TileAppearanceRequest,
        seed: u32,
        area: PlacementArea,
    ) -> Result<Self, String> {
        catalog.validate()?;
        request.validate().map_err(str::to_owned)?;
        let mut result = Self {
            seed,
            instances: vec![],
            openings: vec![],
            unmet: vec![],
            paths: vec![],
        };
        if request.kind == TileKind::Terrain {
            return Ok(result);
        }
        let mut working = catalog.clone();
        if request.kind == TileKind::Nature {
            // Reserve every tree slot for the largest seasonal species.
            let trees: Vec<_> = catalog
                .assets
                .values()
                .filter(|a| {
                    a.category == AssetCategory::Vegetation && a.tags.iter().any(|t| t == "tree")
                })
                .collect();
            // Reserve trunks and lower foliage, allowing crowns to overlap as
            // they did in the original woodland scatter. A canopy-sized box
            // excluded almost every tree from a tile.
            let radius = 2.4 / catalog.metres_per_unit;
            let height = trees.iter().map(|a| a.height).fold(0., f64::max);
            for tree in working.assets.values_mut().filter(|a| {
                a.category == AssetCategory::Vegetation && a.tags.iter().any(|t| t == "tree")
            }) {
                tree.footprint = Footprint {
                    polygon: (0..8)
                        .map(|i| {
                            let angle = i as f64 * std::f64::consts::FRAC_PI_4;
                            [radius * angle.cos(), radius * angle.sin()]
                        })
                        .collect(),
                    radius,
                    swept: None,
                };
                tree.height = height;
            }
        }
        let mut assemblies = BTreeMap::<String, BuildingAssembly>::new();
        let needs_assemblies = request.kind == TileKind::Settlement;
        let mut podiums: Vec<_> = catalog
            .assets
            .iter()
            .filter(|(_, a)| {
                needs_assemblies
                    && request
                        .r#use
                        .is_none_or(|use_kind| a.tags.contains(&word(use_kind)))
                    && a.category == AssetCategory::Part
                    && a.tags.iter().any(|t| t == "podium")
            })
            .collect();
        let mut floors: Vec<_> = catalog
            .assets
            .iter()
            .filter(|(_, a)| {
                a.category == AssetCategory::Part
                    && a.tags.iter().any(|t| t == "floor")
                    && (request.connections
                        != Some(crate::tile_appearance::Connections::Skybridges)
                        || a.sockets.iter().any(|s| s.kind == SocketKind::Bridge))
            })
            .collect();
        let mut roofs: Vec<_> = catalog
            .assets
            .iter()
            .filter(|(_, a)| {
                a.category == AssetCategory::Part && a.tags.iter().any(|t| t == "roof")
            })
            .collect();
        // Rotate the bounded search so later catalog parts are reachable across
        // placement seeds, even when the full Cartesian product is very large.
        for (offset, candidates) in [(0usize, &mut podiums), (11, &mut floors), (29, &mut roofs)] {
            if !candidates.is_empty() {
                let length = candidates.len();
                candidates.rotate_left((seed as usize + offset) % length);
            }
        }
        let building_uses = [
            BuildingUse::Residential,
            BuildingUse::Office,
            BuildingUse::Industrial,
            BuildingUse::Commercial,
            BuildingUse::Research,
            BuildingUse::Habitat,
        ]
        .map(word);
        let same_grid = |a: &CatalogAsset, b: &CatalogAsset| {
            a.grid.as_ref().zip(b.grid.as_ref()).is_some_and(|(a, b)| {
                a.bays_x == b.bays_x
                    && a.bays_z == b.bays_z
                    && (a.bay - b.bay).abs() < 1e-8
                    && (a.floor - b.floor).abs() < 1e-8
            })
        };
        let mut attempts = 0usize;
        for (pi, (podium_id, podium)) in podiums.iter().enumerate() {
            for (fi, (floor_id, floor)) in floors.iter().enumerate() {
                // Untagged floor variants are the library's generic facade kit.
                let explicit_use = floor.tags.iter().any(|tag| building_uses.contains(tag));
                let same_use = building_uses
                    .iter()
                    .any(|tag| podium.tags.contains(tag) && floor.tags.contains(tag));
                if (explicit_use && !same_use) || !same_grid(podium, floor) {
                    continue;
                }
                for (ri, (roof_id, roof)) in roofs.iter().enumerate() {
                    if !same_grid(podium, roof) {
                        continue;
                    }
                    if attempts >= 16384 || assemblies.len() >= 256 {
                        break;
                    }
                    attempts += 1;
                    let levels = if request.heights == Some(crate::tile_appearance::Heights::Low) {
                        1
                    } else {
                        1 + (seed as usize + pi + fi + ri) % 4
                    };
                    let mut ids = vec![(*podium_id).clone()];
                    ids.extend(std::iter::repeat_n((*floor_id).clone(), levels));
                    ids.push((*roof_id).clone());
                    // Build in authored units; the requested height applies
                    // after the complete building has its composition scale.
                    let unscaled_bound = ids
                        .iter()
                        .map(|id| {
                            let a = &catalog.assets[id];
                            a.height
                                + a.depth
                                + a.sockets
                                    .iter()
                                    .filter(|s| {
                                        matches!(
                                            s.kind,
                                            SocketKind::StackTop | SocketKind::StackBottom
                                        )
                                    })
                                    .map(|s| s.position[1].abs())
                                    .sum::<f64>()
                        })
                        .sum();
                    let Ok(assembly) = assemble(catalog, &ids, unscaled_bound) else {
                        continue;
                    };
                    let id = format!("assembly_{}_{}_{}_{}", pi, fi, ri, levels);
                    let mut proxy = (*podium).clone();
                    proxy.category = AssetCategory::Building;
                    proxy.file = format!("{id}.glb");
                    proxy.tags.retain(|t| t != "podium");
                    proxy.tags.push("assembled".into());
                    proxy.footprint = Footprint {
                        radius: assembly
                            .footprint
                            .iter()
                            .map(|p| p[0].hypot(p[1]))
                            .fold(0., f64::max),
                        polygon: assembly.footprint.clone(),
                        swept: None,
                    };
                    proxy.height = assembly.height;
                    proxy.sockets.clear();
                    for kind in [SocketKind::Entry, SocketKind::Bridge] {
                        if let Some(socket) = assembly.pieces.iter().find_map(|piece| {
                            catalog.assets[&piece.asset]
                                .sockets
                                .iter()
                                .find(|socket| socket.kind == kind)
                                .map(|socket| {
                                    let (sin, cos) = piece.rotation.sin_cos();
                                    Socket {
                                        name: format!("assembly_{}", word(kind)),
                                        kind,
                                        position: [
                                            piece.position[0] + cos * socket.position[0]
                                                - sin * socket.position[2],
                                            piece.position[1] + socket.position[1],
                                            piece.position[2]
                                                + sin * socket.position[0]
                                                + cos * socket.position[2],
                                        ],
                                        forward: [
                                            cos * socket.forward[0] - sin * socket.forward[2],
                                            socket.forward[1],
                                            sin * socket.forward[0] + cos * socket.forward[2],
                                        ],
                                    }
                                })
                        }) {
                            proxy.sockets.push(socket);
                        }
                    }
                    proxy.clips.clear();
                    proxy.cutout = None;
                    proxy.lods = vec![Lod {
                        file: proxy.file.clone(),
                        triangles: proxy.triangles,
                    }];
                    working.assets.insert(id.clone(), proxy);
                    assemblies.insert(id, assembly);
                }
            }
        }
        for (id, asset) in &mut working.assets {
            if !assemblies.contains_key(id)
                && asset.category == AssetCategory::Building
                && !asset.tags.iter().any(|t| t == "whole")
            {
                asset.tags.push("whole".into());
            }
            if request.r#use == Some(BuildingUse::Industrial)
                && asset.category == AssetCategory::Building
                && asset.tags.iter().any(|tag| tag == "industrial")
                && !asset
                    .tags
                    .iter()
                    .any(|tag| tag == "hall" || tag == "factory")
                && !asset.tags.iter().any(|tag| tag == "service")
            {
                // Small complete industrial blocks and modular workshop stacks
                // form utility annexes alongside the dedicated service volumes.
                asset.tags.push("service".into());
            }
        }
        // Keep buildings, sockets and stacked floor offsets on one uniform
        // scale when fitting them into a street block.
        let tight_blocks = matches!(
            request.r#use,
            Some(BuildingUse::Commercial | BuildingUse::Office)
        );
        let bridge_blocks =
            request.connections == Some(crate::tile_appearance::Connections::Skybridges);
        let industrial =
            request.kind == TileKind::Settlement && request.r#use == Some(BuildingUse::Industrial);
        let plan = request.plan.unwrap_or(if industrial {
            crate::tile_appearance::Plan::Grid
        } else {
            crate::tile_appearance::Plan::Clustered
        });
        let street_pitch = if industrial { 22. } else { 28. } / catalog.metres_per_unit;
        let block_width = 12. / catalog.metres_per_unit;
        let compact_grid = request.kind == TileKind::Settlement
            && plan == crate::tile_appearance::Plan::Grid
            && request.r#use != Some(crate::tile_appearance::BuildingUse::Industrial);
        // One shared scale preserves bridge floor heights and cross-sections;
        // oversized street spacing must not turn a tower district into a display.
        let city_scale: f64 = if bridge_blocks {
            if request.cover == Some(Cover::Dome) {
                0.7
            } else {
                0.8
            }
        } else {
            1.
        };
        let mut composition_scales = BTreeMap::new();
        for (id, asset) in working
            .assets
            .iter_mut()
            .filter(|(_, a)| matches!(a.category, AssetCategory::Building | AssetCategory::Prop))
        {
            // Fit complete buildings and service equipment uniformly inside
            // their street block, including wide lobbies and shop podiums.
            let scale = if request.r#use == Some(BuildingUse::Industrial)
                && asset.tags.iter().any(|t| t == "factory")
            {
                0.85
            } else if industrial && asset.tags.iter().any(|tag| tag == "hall") {
                0.9
            } else if compact_grid {
                let span = asset
                    .footprint
                    .polygon
                    .iter()
                    .chain(asset.footprint.swept.iter().flatten())
                    .map(|p| p[0].abs().max(p[1].abs()) * 2.)
                    .fold(0., f64::max);
                let width = if asset
                    .tags
                    .iter()
                    .any(|tag| tag == "headquarters" || tag == "hall")
                {
                    street_pitch - 4. / catalog.metres_per_unit
                } else {
                    block_width
                };
                city_scale.min(width / span)
            } else {
                city_scale
            };
            composition_scales.insert(id.clone(), scale);
            for point in asset
                .footprint
                .polygon
                .iter_mut()
                .chain(asset.footprint.swept.iter_mut().flatten())
            {
                point.iter_mut().for_each(|v| *v *= scale);
            }
            for socket in &mut asset.sockets {
                socket.position.iter_mut().for_each(|v| *v *= scale);
            }
            asset.footprint.radius *= scale;
            asset.height *= scale;
            asset.depth *= scale;
        }
        // Unspecified perimeter permits seeded architectural variation. Explicit
        // card requests, including an open boundary, always win.
        let default_perimeter = if request.site == Some(crate::tile_appearance::SiteKind::LandClaim)
        {
            Some(crate::tile_appearance::PerimeterRequest {
                entrance_mode: None,
                kind: crate::tile_appearance::PerimeterKind::Fence,
                style: Some(crate::tile_appearance::PerimeterStyle::Chainlink),
                entrance_min: 1,
                entrance_max: 1,
            })
        } else {
            (request.kind == TileKind::Settlement
                && !matches!(
                    request.r#use,
                    Some(BuildingUse::Residential | BuildingUse::Industrial)
                )
                && seed.is_multiple_of(3)
                && catalog
                    .assets
                    .values()
                    .any(|a| matches!(a.category, AssetCategory::Wall | AssetCategory::Fence)))
            .then(|| {
                use crate::tile_appearance::{
                    PerimeterKind as K, PerimeterRequest, PerimeterStyle as S,
                };
                let (kind, style) = [
                    (K::Wall, S::Rampart),
                    (K::Wall, S::Armour),
                    (K::Wall, S::Berm),
                    (K::Wall, S::Pressure),
                    (K::Fence, S::Chainlink),
                    (K::Fence, S::PanelWall),
                    (K::Fence, S::Railing),
                    (K::Fence, S::CableBarrier),
                ][(seed as usize / 3) % 8];
                PerimeterRequest {
                    entrance_mode: None,
                    kind,
                    style: Some(style),
                    entrance_min: 1,
                    entrance_max: 1,
                }
            })
        };
        let boundary_request = request.perimeter.as_ref().or(default_perimeter.as_ref());
        let boundary = boundary_request
            .map(|perimeter| crate::asset_perimeter::perimeter(catalog, perimeter, area.inradius))
            .transpose()?
            .unwrap_or_default();
        let mut obstacles: Vec<_> = boundary
            .iter()
            .map(|instance| {
                let asset = &catalog.assets[&instance.asset];
                asset_placement::transformed(
                    &asset
                        .footprint
                        .swept
                        .as_deref()
                        .unwrap_or(&asset.footprint.polygon)
                        .iter()
                        .map(|p| [p[0] * instance.scale[0], p[1] * instance.scale[2]])
                        .collect::<Vec<_>>(),
                    [instance.position[0], instance.position[2]],
                    instance.rotation,
                )
            })
            .collect();
        let mut ring_paths = vec![];
        if request.perimeter_road == Some(crate::tile_appearance::PerimeterRoad::Ring) {
            let radius = area.inradius * 0.8;
            let width = 3. / catalog.metres_per_unit;
            for i in 0..6 {
                let a = i as f64 * std::f64::consts::PI / 3. + std::f64::consts::PI / 6.;
                let b = a + std::f64::consts::PI / 3.;
                let from = [radius * a.cos(), 0., radius * a.sin()];
                let to = [radius * b.cos(), 0., radius * b.sin()];
                let dx = to[0] - from[0];
                let dz = to[2] - from[2];
                let length = dx.hypot(dz);
                let side = [-dz / length * width / 2., dx / length * width / 2.];
                obstacles.push(vec![
                    [from[0] + side[0], from[2] + side[1]],
                    [from[0] - side[0], from[2] - side[1]],
                    [to[0] - side[0], to[2] - side[1]],
                    [to[0] + side[0], to[2] + side[1]],
                ]);
                ring_paths.push(crate::asset_connections::PathSegment { from, to, width });
            }
        }
        if request.kind == TileKind::Settlement && plan == crate::tile_appearance::Plan::Grid {
            let pitch = street_pitch;
            let width = if bridge_blocks { 4. } else { 2. } / catalog.metres_per_unit;
            let reach = (area.inradius / pitch).ceil() as i32;
            for i in -reach..reach {
                let fixed = (f64::from(i) + 0.5) * pitch;
                let reach = ((area.inradius - fixed.abs() * 0.5) / 0.8660254037844386)
                    .min(2. * (area.inradius - fixed.abs()))
                    .max(0.);
                for axis in 0..2 {
                    let (from, to) = if axis == 0 {
                        ([fixed, 0., -reach], [fixed, 0., reach])
                    } else {
                        ([-reach, 0., fixed], [reach, 0., fixed])
                    };
                    ring_paths.push(crate::asset_connections::PathSegment { from, to, width });
                }
            }
            if compact_grid {
                // Narrow cross streets separate the four buildings within a
                // block, using the same lattice as their quarter-block slots.
                for i in -reach..=reach {
                    let fixed = f64::from(i) * pitch;
                    let span = ((area.inradius - fixed.abs() * 0.5) / 0.8660254037844386)
                        .min(area.inradius);
                    if span <= 0. {
                        continue;
                    }
                    for axis in 0..2 {
                        let (from, to) = if axis == 0 {
                            ([fixed, 0., -span], [fixed, 0., span])
                        } else {
                            ([-span, 0., fixed], [span, 0., fixed])
                        };
                        ring_paths.push(crate::asset_connections::PathSegment {
                            from,
                            to,
                            width: 2. / catalog.metres_per_unit,
                        });
                    }
                }
            }
        }
        let mut parts = vec![];
        let mut fill = None;
        let mut groups = Vec::<usize>::new();
        if request.kind == TileKind::Site
            || request.site == Some(crate::tile_appearance::SiteKind::WorldTree)
        {
            let site = request.site.unwrap();
            let (id, asset) = primary_site(catalog, site, seed)
                .ok_or_else(|| format!("Catalog has no primary site for {}", word(site)))?;
            if !asset.fits_hex([0.; 2], 0., area.inradius) {
                return Err(format!("Primary site {id} exceeds tile envelope"));
            }
            result.instances.push(TileAsset {
                asset: id.clone(),
                position: [0.; 3],
                rotation: 0.,
                scale: [1.; 3],
            });
            groups.push(1);
            if request.site == Some(crate::tile_appearance::SiteKind::WorldTree) {
                let r = 10. / catalog.metres_per_unit;
                obstacles.push(vec![[-r, -r], [r, -r], [r, r], [-r, r]]);
            } else {
                obstacles.push(
                    asset
                        .footprint
                        .swept
                        .clone()
                        .unwrap_or_else(|| asset.footprint.polygon.clone()),
                );
            }
            if let Some(cutout) = &asset.cutout {
                add_opening(&mut result, cutout, [0.; 3], 0.);
            } else if site == crate::tile_appearance::SiteKind::RestrictedArea {
                // The opaque concrete slab has a 46.5 m inradius at every LOD.
                // Keep the mask just inside its lip, including beside the gate.
                let radius = 46.35 / (catalog.metres_per_unit * (std::f64::consts::PI / 6.).cos());
                result.openings.push(TerrainOpening {
                    polygon: (0..6)
                        .map(|i| {
                            let angle = f64::from(i) * std::f64::consts::TAU / 6.;
                            [radius * angle.sin(), radius * angle.cos()]
                        })
                        .collect(),
                    depth: 0.,
                    opening: None,
                });
            }
        } else if request.kind == TileKind::Settlement
            && !request.parts.iter().any(|p| p.kind == PartKind::Building)
        {
            fill = Some(AssetRequest {
                category: AssetCategory::Building,
                tags: request
                    .r#use
                    .map(word)
                    .into_iter()
                    .chain(industrial.then(|| "hall".into()))
                    .collect(),
                count: match request.density {
                    Some(crate::tile_appearance::Density::Sparse) => 3,
                    Some(crate::tile_appearance::Density::Dense)
                        if request.r#use
                            == Some(crate::tile_appearance::BuildingUse::Industrial) =>
                    {
                        7
                    }
                    Some(crate::tile_appearance::Density::Dense) if tight_blocks => 64,
                    Some(crate::tile_appearance::Density::Dense) => 64,
                    _ => 40,
                },
                max_height: height_limit(request, catalog.metres_per_unit),
            });
        } else if request.kind == TileKind::Nature && request.parts.is_empty() {
            parts.push(AssetRequest {
                category: AssetCategory::Vegetation,
                tags: vec!["tree".into()],
                count: 80,
                max_height: None,
            });
            parts.push(AssetRequest {
                category: AssetCategory::Rock,
                tags: vec![],
                count: 8,
                max_height: None,
            });
        }
        if request.kind == TileKind::Nature
            && request.site != Some(crate::tile_appearance::SiteKind::WorldTree)
            && request.parts.is_empty()
        {
            for (tag, count) in [("bush", 6), ("grass", 12), ("flower", 6)] {
                parts.push(AssetRequest {
                    category: AssetCategory::Vegetation,
                    tags: vec![tag.into()],
                    count,
                    max_height: None,
                });
            }
        }
        if request.site == Some(crate::tile_appearance::SiteKind::WorldTree) {
            for (tag, count) in [("tree", 80), ("bush", 6), ("grass", 12), ("flower", 6)] {
                parts.push(AssetRequest {
                    category: AssetCategory::Vegetation,
                    tags: vec![tag.into()],
                    count,
                    max_height: None,
                });
            }
        }
        for p in &request.parts {
            let (category, tag) = match p.kind {
                PartKind::Building => {
                    (AssetCategory::Building, p.r#use.or(request.r#use).map(word))
                }
                PartKind::Tree | PartKind::Bush | PartKind::Grass | PartKind::Flower => {
                    (AssetCategory::Vegetation, Some(word(p.kind)))
                }
                PartKind::Rock => (AssetCategory::Rock, None),
                PartKind::Capital => (AssetCategory::Landmark, Some("capital".into())),
                PartKind::Headquarters | PartKind::Hall | PartKind::Factory => {
                    (AssetCategory::Building, Some(word(p.kind)))
                }
                _ => (AssetCategory::Prop, Some(word(p.kind))),
            };
            let mut tags: Vec<_> = tag.into_iter().collect();
            if industrial && p.kind == PartKind::Hall {
                tags.push("industrial".into());
            }
            if industrial
                && p.kind == PartKind::Building
                && request.parts.iter().any(|part| part.kind == PartKind::Hall)
            {
                tags.push("service".into());
            }
            if p.kind == PartKind::Building {
                match p.construction {
                    Some(crate::tile_appearance::Construction::Whole) => tags.push("whole".into()),
                    Some(crate::tile_appearance::Construction::Assembled) => {
                        tags.push("assembled".into())
                    }
                    _ => {}
                }
            }
            parts.push(AssetRequest {
                category,
                tags,
                count: p.count,
                max_height: if category == AssetCategory::Building {
                    height_limit(request, catalog.metres_per_unit)
                } else {
                    None
                },
            });
        }
        if industrial && request.parts.is_empty() {
            parts.push(AssetRequest {
                category: AssetCategory::Building,
                tags: vec!["industrial".into(), "service".into()],
                count: 4,
                max_height: height_limit(request, catalog.metres_per_unit),
            });
        }
        if let Some(fill) = fill
            && parts.len() < 256
        {
            parts.push(fill);
        }
        if request.kind == TileKind::Settlement
            && request.parts.is_empty()
            && request.r#use != Some(crate::tile_appearance::BuildingUse::Residential)
        {
            // Unspecified furnishing draws from the complete authored prop pool.
            // Purpose-built card parts retain their explicit priorities.
            parts.push(AssetRequest {
                category: AssetCategory::Prop,
                tags: vec![],
                count: 3,
                max_height: None,
            });
        }
        if request.kind == TileKind::Settlement
            && request
                .landscaping
                .is_some_and(|v| v != crate::tile_appearance::Landscaping::None)
        {
            let count = match request.landscaping {
                Some(crate::tile_appearance::Landscaping::Sparse) => 2,
                Some(crate::tile_appearance::Landscaping::Lush) => 10,
                _ => 5,
            };
            for tag in ["tree", "bush", "flower"] {
                if parts.len() < 256 {
                    parts.push(AssetRequest {
                        category: AssetCategory::Vegetation,
                        tags: vec![tag.into()],
                        count,
                        max_height: None,
                    });
                }
            }
        }
        if request.lighting == Some(crate::tile_appearance::Lighting::Bright) && parts.len() < 256 {
            parts.push(AssetRequest {
                category: AssetCategory::Prop,
                tags: vec!["floodlight".into()],
                count: 4,
                max_height: None,
            });
        }

        let mut remaining = 1024u32;
        let parts: Vec<_> = parts
            .into_iter()
            .take(256)
            .filter_map(|mut part| {
                part.count = part.count.min(remaining);
                remaining -= part.count;
                (part.count > 0).then_some(part)
            })
            .collect();
        let mut shells: Vec<_> = catalog
            .assets
            .values()
            .filter(|a| a.category == AssetCategory::Dome && !a.interior.is_empty())
            .collect();
        let covered = request.cover == Some(Cover::Dome);
        if covered {
            // Pack against one physical interior. A union lets different
            // buildings fit different shells, then discards already accepted
            // content when no single shell can contain the complete city.
            shells.sort_by(|a, b| {
                (a.height / a.footprint.radius).total_cmp(&(b.height / b.footprint.radius))
            });
            if request.heights != Some(crate::tile_appearance::Heights::Low) {
                shells.reverse();
            }
            shells.truncate(1);
        }
        if covered {
            // A circular interior has its greatest clearance at the origin.
            // Reject impossible candidates once, rather than exhausting the
            // packing budget retrying them at every cell and orientation.
            working.assets.retain(|_, asset| {
                shells.iter().any(|shell| {
                    shell_contains(
                        shell,
                        area.inradius / shell.footprint.radius,
                        asset,
                        [0.; 3],
                        0.,
                        [1.; 3],
                        0.5 / catalog.metres_per_unit,
                    )
                })
            });
        }
        let packed = asset_placement::pack_where(
            &working,
            &parts,
            seed,
            area,
            &obstacles,
            asset_placement::PlacementPlan {
                grid_pitch: if industrial {
                    street_pitch * 0.5
                } else {
                    street_pitch
                },
                subdivide_blocks: compact_grid,
                joined_blocks: industrial && plan == crate::tile_appearance::Plan::Grid,
                plan,
                align_socket: match request.connections {
                    Some(crate::tile_appearance::Connections::Skybridges) => {
                        Some(SocketKind::Bridge)
                    }
                    Some(crate::tile_appearance::Connections::Enclosed) => Some(SocketKind::Entry),
                    _ => None,
                },
                connector_limits: request.connections.and_then(|connection| {
                    if connection == crate::tile_appearance::Connections::Paths {
                        return None;
                    }
                    let role = word(connection);
                    crate::asset_connections::ConnectorLimits::from_assets(
                        matches(catalog, AssetCategory::Part, &[role])
                            .into_iter()
                            .map(|(_, a)| a),
                    )
                }),
                scales: Some(&composition_scales),
            },
            &|asset, position, rotation| {
                !covered
                    || shells.iter().any(|shell| {
                        shell_contains(
                            shell,
                            area.inradius / shell.footprint.radius,
                            asset,
                            [position[0], 0., position[1]],
                            rotation,
                            [1.; 3],
                            0.5 / catalog.metres_per_unit,
                        )
                    })
            },
        )?;
        for instance in packed.instances {
            if let Some(assembly) = assemblies.get(&instance.asset) {
                if result.instances.len() + assembly.pieces.len() + boundary.len() > 1023 {
                    result.unmet.push("Composed instance budget reached".into());
                    continue;
                }
                groups.push(assembly.pieces.len());
                let (sin, cos) = instance.rotation.sin_cos();
                let scale = composition_scales[&instance.asset];
                for piece in &assembly.pieces {
                    result.instances.push(TileAsset {
                        asset: piece.asset.clone(),
                        position: [
                            instance.position[0]
                                + scale * (cos * piece.position[0] - sin * piece.position[2]),
                            piece.position[1] * scale,
                            instance.position[2]
                                + scale * (sin * piece.position[0] + cos * piece.position[2]),
                        ],
                        rotation: instance.rotation + piece.rotation,
                        scale: [scale; 3],
                    });
                }
                continue;
            }
            if result.instances.len() + boundary.len() >= 1023 {
                result.unmet.push("Composed instance budget reached".into());
                continue;
            }
            groups.push(1);
            if let Some(cutout) = &catalog.assets[&instance.asset].cutout {
                add_opening(&mut result, cutout, instance.position, instance.rotation);
            }
            result.instances.push(TileAsset {
                scale: if matches!(
                    working.assets[&instance.asset].category,
                    AssetCategory::Building | AssetCategory::Prop
                ) {
                    [composition_scales[&instance.asset]; 3]
                } else {
                    [1.; 3]
                },
                asset: instance.asset,
                position: instance.position,
                rotation: instance.rotation,
            });
        }
        for missing in packed.unfulfilled {
            result.unmet.push(format!(
                "{} instances of request {} did not fit",
                missing.missing, missing.request
            ));
        }
        if request.cover == Some(Cover::Dome) {
            // Optional content is best effort. Keep the earliest explicit requests
            // and trim the last packed item until a real shell clears the contents.
            loop {
                match result.enclose(catalog, area.inradius) {
                    Ok(()) => break,
                    Err(error) => {
                        if request.kind == TileKind::Site || result.instances.is_empty() {
                            return Err(error);
                        }
                        let count = groups.pop().unwrap_or(1).min(result.instances.len());
                        let removed = result.instances.split_off(result.instances.len() - count);
                        result.unmet.push(format!(
                            "{} composed parts did not fit inside the requested enclosure",
                            removed.len()
                        ));
                    }
                }
            }
        }
        if let Some(connection) = request.connections {
            let role = word(connection);
            let modules = if connection == crate::tile_appearance::Connections::Paths {
                vec![]
            } else {
                matches(catalog, AssetCategory::Part, std::slice::from_ref(&role))
            };
            let connector_limits = if modules.is_empty() {
                None
            } else {
                Some(
                    crate::asset_connections::ConnectorLimits::from_assets(
                        modules.iter().map(|(_, a)| *a),
                    )
                    .ok_or_else(|| {
                        format!("Invalid authored {role} connector bounds or snap pairs")
                    })?,
                )
            };
            let socket_kind = if connection == crate::tile_appearance::Connections::Skybridges {
                crate::asset_catalog::SocketKind::Bridge
            } else {
                crate::asset_catalog::SocketKind::Entry
            };
            if connection == crate::tile_appearance::Connections::Paths
                && plan == crate::tile_appearance::Plan::Grid
            {
                // Connect each door to its closest grid street, not diagonally
                // to another building across the reserved blocks.
                for instance in &result.instances {
                    if let Some(socket) = catalog.assets[&instance.asset]
                        .sockets
                        .iter()
                        .find(|socket| socket.kind == socket_kind)
                    {
                        let (sin, cos) = instance.rotation.sin_cos();
                        let from = [
                            instance.position[0] + cos * socket.position[0] * instance.scale[0]
                                - sin * socket.position[2] * instance.scale[2],
                            0.,
                            instance.position[2]
                                + sin * socket.position[0] * instance.scale[0]
                                + cos * socket.position[2] * instance.scale[2],
                        ];
                        let pitch = street_pitch;
                        let nearest = |value: f64| {
                            if compact_grid {
                                (value / (pitch * 0.5)).round() * (pitch * 0.5)
                            } else {
                                ((value / pitch - 0.5).round() + 0.5) * pitch
                            }
                        };
                        let to = if (nearest(from[0]) - from[0]).abs()
                            < (nearest(from[2]) - from[2]).abs()
                        {
                            [nearest(from[0]), 0., from[2]]
                        } else {
                            [from[0], 0., nearest(from[2])]
                        };
                        result.paths.push(crate::asset_connections::PathSegment {
                            from,
                            to,
                            width: 1.5 / catalog.metres_per_unit,
                        });
                    }
                }
            } else {
                result.paths.extend(crate::asset_connections::connections(
                    catalog,
                    &result.instances,
                    socket_kind,
                    connector_limits,
                ));
            }
            if connection != crate::tile_appearance::Connections::Paths {
                if modules.is_empty() {
                    result
                        .unmet
                        .push(format!("No authored {role} connection modules"));
                }
                let paths = vec![];
                for path in &result.paths {
                    let dx = path.to[0] - path.from[0];
                    let dz = path.to[2] - path.from[2];
                    let distance = dx.hypot(dz);
                    let choice =
                        modules
                            .iter()
                            .filter_map(|(id, asset)| {
                                let mut sockets: Vec<_> = asset
                                    .sockets
                                    .iter()
                                    .filter(|s| s.kind == crate::asset_catalog::SocketKind::Snap)
                                    .collect();
                                sockets.sort_by(|a, b| a.position[0].total_cmp(&b.position[0]));
                                let (Some(left), Some(right)) = (sockets.first(), sockets.last())
                                else {
                                    return None;
                                };
                                let span = right.position[0] - left.position[0];
                                let cross_section =
                                    path.width / (2. * connector_limits?.half_width);
                                let stretch = distance / (span * cross_section);
                                let scale = [cross_section * stretch, cross_section, cross_section];
                                if span <= 0.
                                    || !(0.8..=1.25).contains(&stretch)
                                    || (path.from[1]
                                        - path.to[1]
                                        - scale[1] * (left.position[1] - right.position[1]))
                                        .abs()
                                        > 0.05 / catalog.metres_per_unit
                                {
                                    return None;
                                }
                                let rotation = dz.atan2(dx);
                                let (sin, cos) = rotation.sin_cos();
                                let position = [
                                    path.from[0] - cos * left.position[0] * scale[0]
                                        + sin * left.position[2] * scale[2],
                                    path.from[1] - left.position[1] * scale[1],
                                    path.from[2]
                                        - sin * left.position[0] * scale[0]
                                        - cos * left.position[2] * scale[2],
                                ];
                                if !asset.fits_hex_scaled(
                                    [position[0], position[2]],
                                    rotation,
                                    [scale[0], scale[2]],
                                    area.inradius,
                                ) {
                                    return None;
                                }
                                if let Some(shell) = result.instances.iter().find(|i| {
                                    catalog.assets[&i.asset].category == AssetCategory::Dome
                                }) && !shell_contains(
                                    &catalog.assets[&shell.asset],
                                    shell.scale[0],
                                    asset,
                                    position,
                                    rotation,
                                    scale,
                                    0.5 / catalog.metres_per_unit,
                                ) {
                                    return None;
                                }
                                Some((*id, position, rotation, scale, stretch.ln().abs()))
                            })
                            .min_by(|a, b| a.4.total_cmp(&b.4).then(a.0.cmp(b.0)));
                    if let Some((id, position, rotation, scale, _)) = choice {
                        groups.push(1);
                        result.instances.push(TileAsset {
                            asset: id.clone(),
                            position,
                            rotation,
                            scale,
                        });
                    } else {
                        result
                            .unmet
                            .push(format!("No {role} module fits a connection"));
                    }
                }
                result.paths = paths;
            }
        }
        if industrial {
            ring_paths = industrial_streets(ring_paths, &result.instances, catalog);
        }
        result.paths.extend(ring_paths);
        result.instances.extend(boundary);
        Ok(result)
    }
    fn enclose(&mut self, catalog: &AssetCatalog, inradius: f64) -> Result<(), String> {
        let candidates = matches(catalog, AssetCategory::Dome, &[]);
        let mut choices = vec![];
        for (id, shell) in candidates {
            if shell.interior.is_empty() {
                continue;
            }
            let max_scale = inradius / shell.footprint.radius;
            let contains = |scale: f64| {
                self.instances.iter().all(|instance| {
                    shell_contains(
                        shell,
                        scale,
                        &catalog.assets[&instance.asset],
                        instance.position,
                        instance.rotation,
                        instance.scale,
                        0.5 / catalog.metres_per_unit,
                    )
                })
            };
            if !contains(max_scale) {
                continue;
            }
            let (mut low, mut high) = (0.001, max_scale);
            for _ in 0..48 {
                let middle = (low + high) * 0.5;
                if contains(middle) {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            choices.push((id, high, shell.footprint.radius * high, shell.height * high));
        }
        let Some((id, scale, _, _)) = choices.into_iter().min_by(|a, b| {
            let profile = |id: &String| {
                let shell = &catalog.assets[id];
                shell.height / shell.footprint.radius
            };
            profile(a.0)
                .total_cmp(&profile(b.0))
                .then(a.3.total_cmp(&b.3))
                .then(a.2.total_cmp(&b.2))
                .then(a.0.cmp(b.0))
        }) else {
            return Err("No authored enclosure interior contains the composed tile".into());
        };
        self.instances.push(TileAsset {
            asset: id.clone(),
            position: [0.; 3],
            rotation: 0.,
            scale: [scale; 3],
        });
        Ok(())
    }
}
fn height_limit(request: &TileAppearanceRequest, metres_per_unit: f64) -> Option<f64> {
    match request.heights {
        Some(crate::tile_appearance::Heights::Low)
            if request.r#use == Some(crate::tile_appearance::BuildingUse::Industrial) =>
        {
            Some(32. / metres_per_unit)
        }
        Some(crate::tile_appearance::Heights::Low) => Some(21. / metres_per_unit),
        Some(crate::tile_appearance::Heights::Tall) => Some(80. / metres_per_unit),
        _ => None,
    }
}

fn shell_contains(
    shell: &CatalogAsset,
    scale: f64,
    asset: &CatalogAsset,
    position: [f64; 3],
    rotation: f64,
    asset_scale: [f64; 3],
    clearance: f64,
) -> bool {
    let height = (position[1] + asset.height * asset_scale[1]) / scale;
    let radius = shell
        .interior
        .windows(2)
        .find_map(|p| {
            (height >= p[0].height && height <= p[1].height).then(|| {
                let t = (height - p[0].height) / (p[1].height - p[0].height);
                (p[0].radius + (p[1].radius - p[0].radius) * t) * scale
            })
        })
        .unwrap_or(-1.);
    let (sin, cos) = rotation.sin_cos();
    asset
        .footprint
        .polygon
        .iter()
        .chain(asset.footprint.swept.iter().flatten())
        .all(|p| {
            let x = position[0] + cos * p[0] * asset_scale[0] - sin * p[1] * asset_scale[2];
            let z = position[2] + sin * p[0] * asset_scale[0] + cos * p[1] * asset_scale[2];
            x.hypot(z) + clearance <= radius
        })
}

/// Join production parcels by ending a cross street at the hall occupying it.
fn industrial_streets(
    paths: Vec<crate::asset_connections::PathSegment>,
    instances: &[TileAsset],
    catalog: &AssetCatalog,
) -> Vec<crate::asset_connections::PathSegment> {
    let mut out = Vec::new();
    for path in paths {
        let axis =
            usize::from((path.to[2] - path.from[2]).abs() > (path.to[0] - path.from[0]).abs());
        let component = if axis == 0 { 0 } else { 2 };
        let other = if axis == 0 { 2 } else { 0 };
        let mut spans = vec![(
            path.from[component].min(path.to[component]),
            path.from[component].max(path.to[component]),
        )];
        for instance in instances {
            let asset = &catalog.assets[&instance.asset];
            if asset.category != AssetCategory::Building
                && !asset.tags.iter().any(|tag| tag == "podium")
            {
                continue;
            }
            let polygon = asset_placement::transformed(
                &asset
                    .footprint
                    .polygon
                    .iter()
                    .map(|p| [p[0] * instance.scale[0], p[1] * instance.scale[2]])
                    .collect::<Vec<_>>(),
                [instance.position[0], instance.position[2]],
                instance.rotation,
            );
            let min = polygon.iter().fold([f64::INFINITY; 2], |mut a, p| {
                for i in 0..2 {
                    a[i] = a[i].min(p[i]);
                }
                a
            });
            let max = polygon.iter().fold([f64::NEG_INFINITY; 2], |mut a, p| {
                for i in 0..2 {
                    a[i] = a[i].max(p[i]);
                }
                a
            });
            let cross = 1 - axis;
            let pad = path.width * 0.5 + 0.5 / catalog.metres_per_unit;
            if path.from[other] < min[cross] - pad || path.from[other] > max[cross] + pad {
                continue;
            }
            let mut next = Vec::new();
            for (a, b) in spans {
                if b <= min[axis] - pad || a >= max[axis] + pad {
                    next.push((a, b));
                    continue;
                }
                if a < min[axis] - pad {
                    next.push((a, min[axis] - pad));
                }
                if b > max[axis] + pad {
                    next.push((max[axis] + pad, b));
                }
            }
            spans = next;
        }
        for (a, b) in spans {
            if b - a < 2. / catalog.metres_per_unit {
                continue;
            }
            let mut from = path.from;
            let mut to = path.to;
            from[component] = a;
            to[component] = b;
            out.push(crate::asset_connections::PathSegment {
                from,
                to,
                width: path.width,
            });
        }
    }
    out
}
