//! Deterministic packing of authored footprints. This module never creates mesh
//! substitutes: a request either uses a compatible catalog asset or is reported
//! as unfulfilled. Rendering quality does not participate in selection.
use crate::asset_catalog::{AssetCatalog, AssetCategory};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_REQUESTS: usize = 256;
const MAX_INSTANCES: usize = 1024;
const MAX_CANDIDATE_TESTS: usize = 262144;

#[derive(Clone, Copy, Debug)]
pub struct PlacementPlan<'a> {
    pub plan: crate::tile_appearance::Plan,
    pub grid_pitch: f64,
    pub subdivide_blocks: bool,
    pub joined_blocks: bool,
    pub align_socket: Option<crate::asset_catalog::SocketKind>,
    pub connector_limits: Option<crate::asset_connections::ConnectorLimits>,
    pub scales: Option<&'a std::collections::BTreeMap<String, f64>>,
}

#[derive(Clone, Copy)]
struct PlacedSocket {
    position: [f64; 3],
    forward: [f64; 2],
    scale: f64,
    owner: usize,
}

fn corridor_polygon(from: [f64; 2], to: [f64; 2], half_width: f64) -> Vec<[f64; 2]> {
    let dx = to[0] - from[0];
    let dz = to[1] - from[1];
    let distance = dx.hypot(dz);
    let side = [-dz / distance * half_width, dx / distance * half_width];
    vec![
        [from[0] + side[0], from[1] + side[1]],
        [from[0] - side[0], from[1] - side[1]],
        [to[0] - side[0], to[1] - side[1]],
        [to[0] + side[0], to[1] + side[1]],
    ]
}

/// Aim from the rotated socket, including its lateral offset from the origin.
fn socket_yaw(
    socket: &crate::asset_catalog::Socket,
    origin: [f64; 2],
    target: [f64; 3],
) -> Option<f64> {
    let s = [socket.position[0], socket.position[2]];
    let length = socket.forward[0].hypot(socket.forward[2]);
    if length < 1e-8 {
        return None;
    }
    let f = [socket.forward[0] / length, socket.forward[2] / length];
    let v = [target[0] - origin[0], target[2] - origin[1]];
    let along = s[0] * f[0] + s[1] * f[1];
    let discriminant = along * along + v[0] * v[0] + v[1] * v[1] - s[0] * s[0] - s[1] * s[1];
    if discriminant < 0. {
        return None;
    }
    let gap = -along + discriminant.sqrt();
    if gap <= 0. {
        return None;
    }
    Some(v[1].atan2(v[0]) - (s[1] + gap * f[1]).atan2(s[0] + gap * f[0]))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetRequest {
    pub category: AssetCategory,
    pub tags: Vec<String>,
    pub count: u32,
    pub max_height: Option<f64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetInstance {
    pub asset: String,
    pub position: [f64; 3],
    pub rotation: f64,
    pub request: usize,
    pub ordinal: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnfulfilledRequest {
    pub request: usize,
    pub missing: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackedAssets {
    pub instances: Vec<AssetInstance>,
    pub unfulfilled: Vec<UnfulfilledRequest>,
}
#[derive(Clone, Copy, Debug)]
pub struct PlacementArea {
    pub inradius: f64,
    pub spacing: f64,
    pub clearance: f64,
}
fn hash(mut h: u64) -> u64 {
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d049bb133111eb);
    h ^ (h >> 31)
}
fn id_hash(id: &str) -> u64 {
    id.bytes().fold(0xcbf29ce484222325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}
pub(crate) fn transformed(points: &[[f64; 2]], position: [f64; 2], angle: f64) -> Vec<[f64; 2]> {
    let (s, c) = angle.sin_cos();
    points
        .iter()
        .map(|p| {
            [
                position[0] + c * p[0] - s * p[1],
                position[1] + s * p[0] + c * p[1],
            ]
        })
        .collect()
}
/// Most distant buildings separate on a street-aligned edge. Cache these
/// ranges when a building is placed so each new candidate can reject it cheaply.
struct FootprintBounds {
    min: [f64; 2],
    max: [f64; 2],
    axis: [bool; 2],
}
impl FootprintBounds {
    fn new(points: &[[f64; 2]]) -> Self {
        let mut min = points[0];
        let mut max = points[0];
        let mut axis = [false; 2];
        let mut previous = points[points.len() - 1];
        for &p in points {
            for i in 0..2 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
                axis[i] |= previous[i] == p[i];
            }
            previous = p;
        }
        Self { min, max, axis }
    }

    fn separates(&self, other: &Self, clearance: f64) -> bool {
        (0..2).any(|i| {
            (self.axis[i] || other.axis[i])
                && (self.max[i] + clearance < other.min[i]
                    || other.max[i] + clearance < self.min[i])
        })
    }
}
/// Separating-axis test on convex authored hulls, with clearance in engine units.
fn overlaps(a: &[[f64; 2]], b: &[[f64; 2]], clearance: f64) -> bool {
    for polygon in [a, b] {
        for i in 0..polygon.len() {
            let p = polygon[i];
            let q = polygon[(i + 1) % polygon.len()];
            let normal = [-(q[1] - p[1]), q[0] - p[0]];
            // Catalog coordinates are bounded. Scale the gap once per edge
            // instead of normalizing every vertex projection.
            let gap = clearance * (normal[0] * normal[0] + normal[1] * normal[1]).sqrt();
            let range = |points: &[[f64; 2]]| {
                points
                    .iter()
                    .fold([f64::INFINITY, f64::NEG_INFINITY], |r, p| {
                        let v = p[0] * normal[0] + p[1] * normal[1];
                        [r[0].min(v), r[1].max(v)]
                    })
            };
            let ar = range(a);
            let br = range(b);
            if ar[1] + gap <= br[0] || br[1] + gap <= ar[0] {
                return false;
            }
        }
    }
    true
}
/// Pack semantic requests in authored priority order. `obstacles` reserve roads,
/// entrances and other structures. Counts are targets; fitting never scales a
/// building or silently changes its semantic category.
pub fn pack(
    catalog: &AssetCatalog,
    requests: &[AssetRequest],
    seed: u32,
    area: PlacementArea,
    obstacles: &[Vec<[f64; 2]>],
) -> Result<PackedAssets, String> {
    pack_with_plan(
        catalog,
        requests,
        seed,
        area,
        obstacles,
        crate::tile_appearance::Plan::Clustered,
    )
}
pub fn pack_with_plan(
    catalog: &AssetCatalog,
    requests: &[AssetRequest],
    seed: u32,
    area: PlacementArea,
    obstacles: &[Vec<[f64; 2]>],
    plan: crate::tile_appearance::Plan,
) -> Result<PackedAssets, String> {
    pack_where(
        catalog,
        requests,
        seed,
        area,
        obstacles,
        PlacementPlan {
            grid_pitch: 18. / catalog.metres_per_unit,
            subdivide_blocks: false,
            joined_blocks: false,
            plan,
            align_socket: None,
            connector_limits: None,
            scales: None,
        },
        &|_, _, _| true,
    )
}
/// Joined production parcels compare a bounded set of deterministic arrangements.
/// This avoids a single early hall consuming the only usable adjoining parcels.
pub fn pack_where(
    catalog: &AssetCatalog,
    requests: &[AssetRequest],
    seed: u32,
    area: PlacementArea,
    obstacles: &[Vec<[f64; 2]>],
    placement: PlacementPlan<'_>,
    accepts: &impl Fn(&crate::asset_catalog::CatalogAsset, [f64; 2], f64) -> bool,
) -> Result<PackedAssets, String> {
    if !placement.joined_blocks {
        return pack_once(catalog, requests, seed, area, obstacles, placement, accepts);
    }
    let mut best = None;
    for attempt in 0..8u32 {
        let candidate = pack_once(
            catalog,
            requests,
            seed.wrapping_add(attempt.wrapping_mul(0x9e3779b9)),
            area,
            obstacles,
            placement,
            accepts,
        )?;
        let primary = candidate
            .instances
            .iter()
            .filter(|i| {
                requests[i.request]
                    .tags
                    .iter()
                    .any(|tag| tag == "hall" || tag == "factory")
            })
            .count();
        let buildings = candidate
            .instances
            .iter()
            .filter(|i| requests[i.request].category == AssetCategory::Building)
            .count();
        let footprint: f64 = candidate
            .instances
            .iter()
            .filter(|i| requests[i.request].category == AssetCategory::Building)
            .map(|i| {
                let polygon = &catalog.assets[&i.asset].footprint.polygon;
                polygon
                    .iter()
                    .zip(polygon.iter().cycle().skip(1))
                    .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
                    .sum::<f64>()
                    .abs()
                    * 0.5
            })
            .sum();
        let score = (primary, buildings, footprint);
        if best.as_ref().is_none_or(|(previous, _)| score > *previous) {
            best = Some((score, candidate));
        }
    }
    Ok(best.unwrap().1)
}
fn pack_once(
    catalog: &AssetCatalog,
    requests: &[AssetRequest],
    seed: u32,
    area: PlacementArea,
    obstacles: &[Vec<[f64; 2]>],
    placement: PlacementPlan<'_>,
    accepts: &impl Fn(&crate::asset_catalog::CatalogAsset, [f64; 2], f64) -> bool,
) -> Result<PackedAssets, String> {
    let plan = placement.plan;
    let grid_pitch = placement.grid_pitch;
    catalog.validate()?;
    if !grid_pitch.is_finite() || grid_pitch <= 0. {
        return Err("Invalid street pitch".into());
    }
    if requests.len() > MAX_REQUESTS
        || !area.inradius.is_finite()
        || area.inradius <= 0.
        || !area.spacing.is_finite()
        || area.spacing <= 0.
        || !area.clearance.is_finite()
        || area.clearance < 0.
    {
        return Err("Invalid placement area or request count".into());
    }
    let reach = (area.inradius * 2. / area.spacing).ceil();
    if reach > 64. {
        return Err("Placement lattice exceeds budget".into());
    }
    if obstacles.len() > MAX_INSTANCES
        || obstacles
            .iter()
            .any(|p| !super::asset_catalog::polygon_valid(p))
    {
        return Err("Invalid placement obstacles".into());
    }
    let mut total = 0u32;
    for r in requests {
        total = total.checked_add(r.count).ok_or("Request count overflow")?;
        if total > MAX_INSTANCES as u32
            || r.tags.len() > 64
            || r.tags.iter().any(|t| t.is_empty() || t.len() > 64)
            || r.tags.iter().collect::<BTreeSet<_>>().len() != r.tags.len()
            || r.max_height.is_some_and(|h| !h.is_finite() || h <= 0.)
        {
            return Err("Invalid asset request".into());
        }
    }
    let mut occupied: Vec<_> = obstacles
        .iter()
        .map(|p| (FootprintBounds::new(p), p.clone()))
        .collect();
    let mut result = PackedAssets {
        instances: vec![],
        unfulfilled: vec![],
    };
    let mut tests = 0;
    let mut placed_sockets: Vec<PlacedSocket> = vec![];
    let mut placed_bounds: Vec<(Vec<[f64; 2]>, [f64; 2])> = vec![];
    for (index, request) in requests.iter().enumerate() {
        // A landmark anchors the central block; the smaller city forms occupy
        // its surrounding quarter-block slots.
        let hero_tags = ["headquarters", "hall", "factory"];
        let hero_request = request
            .tags
            .iter()
            .any(|tag| hero_tags.contains(&tag.as_str()));
        let subdivide_blocks = placement.subdivide_blocks
            && request.category != AssetCategory::Landmark
            && !hero_request;
        let generic_building = request.category == AssetCategory::Building && !hero_request;
        let candidates: Vec<_> = catalog
            .assets
            .iter()
            .filter(|(_, asset)| {
                asset.category == request.category
                    && request.tags.iter().all(|tag| asset.tags.contains(tag))
                    && (!generic_building
                        || !asset
                            .tags
                            .iter()
                            .any(|tag| hero_tags.contains(&tag.as_str())))
                    && request.max_height.is_none_or(|h| asset.height <= h)
            })
            .collect();
        let mut missing = 0;
        for ordinal in 0..request.count {
            if candidates.is_empty() || tests >= MAX_CANDIDATE_TESTS {
                missing += request.count - ordinal;
                break;
            }
            let ordinal_limit = (tests + 8192).min(MAX_CANDIDATE_TESTS);
            let stream = hash(u64::from(seed) ^ ((index as u64) << 32) ^ u64::from(ordinal));
            let mixed_buildings = request.category == AssetCategory::Building
                && !request
                    .tags
                    .iter()
                    .any(|t| t == "whole" || t == "assembled")
                && candidates
                    .iter()
                    .any(|(_, a)| a.tags.iter().any(|t| t == "assembled"))
                && candidates
                    .iter()
                    .any(|(_, a)| a.tags.iter().any(|t| t == "whole"));
            let mut choices: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|(_, a)| {
                    !mixed_buildings
                        || a.tags.iter().any(|t| t == "assembled") == (ordinal % 2 == 1)
                })
                .collect();
            choices.sort_by_key(|(id, _)| hash(stream ^ id_hash(id)));
            // Facade/roof variants often share an identical packing envelope.
            // Try each envelope once, retaining the seeded visual variant. An
            // exhausted hole must not consume the budget on hundreds of copies
            // and starve all subsequent workshops and service equipment.
            let mut envelopes = BTreeSet::new();
            choices.retain(|(_, asset)| {
                let mut key = vec![
                    asset.category as u64,
                    asset.height.to_bits(),
                    asset.depth.to_bits(),
                ];
                for polygon in [
                    Some(&asset.footprint.polygon),
                    asset.footprint.swept.as_ref(),
                ] {
                    key.push(polygon.map_or(0, Vec::len) as u64);
                    key.extend(polygon.into_iter().flatten().flatten().map(|v| v.to_bits()));
                }
                for socket in asset
                    .sockets
                    .iter()
                    .filter(|s| Some(s.kind) == placement.align_socket)
                {
                    key.push(socket.kind as u64);
                    key.extend(
                        socket
                            .position
                            .into_iter()
                            .chain(socket.forward)
                            .map(f64::to_bits),
                    );
                }
                envelopes.insert(key)
            });
            let mut cells = vec![];
            let reach = reach as i32;
            for x in -reach..=reach {
                for z in -reach..=reach {
                    let grid = plan == crate::tile_appearance::Plan::Grid;
                    let pitch = if grid && subdivide_blocks {
                        grid_pitch * 0.5
                    } else if grid {
                        grid_pitch
                    } else {
                        area.spacing
                    };
                    let offset = if grid && subdivide_blocks {
                        pitch * 0.5
                    } else {
                        0.
                    };
                    let mut p = [f64::from(x) * pitch + offset, f64::from(z) * pitch + offset];
                    if plan == crate::tile_appearance::Plan::Clustered
                        && matches!(
                            request.category,
                            AssetCategory::Building | AssetCategory::Prop
                        )
                        && (x != 0 || z != 0)
                    {
                        // Organic compounds need sub-cell freedom to dock short
                        // modules. Streets and natural scatter keep their lattice.
                        p[0] += ((stream & 65535) as f64 / 65535. - 0.5) * pitch;
                        p[1] += (((stream >> 16) & 65535) as f64 / 65535. - 0.5) * pitch;
                    }
                    // Stable seeded ordering; the centre is attempted first.
                    let rank = if x == 0 && z == 0 {
                        0
                    } else {
                        hash(stream ^ ((x as u32 as u64) << 32) ^ u64::from(z as u32)).max(1)
                    };
                    if placement.joined_blocks && request.tags.iter().any(|tag| tag == "hall") {
                        // Six joined production parcels surround the central
                        // factory. Keep the two short sides clear for utilities.
                        let row = (p[1].abs() - grid_pitch * 2.).abs() < 1e-8;
                        let column =
                            p[0].abs() < 1e-8 || (p[0].abs() - grid_pitch * 3.).abs() < 1e-8;
                        if !row || !column {
                            continue;
                        }
                    }
                    let radius = p[0].hypot(p[1]);
                    let priority = match plan {
                        crate::tile_appearance::Plan::Clustered => {
                            if matches!(
                                request.category,
                                AssetCategory::Building | AssetCategory::Prop
                            ) {
                                (radius / area.spacing).floor() as u64
                            } else {
                                0
                            }
                        }
                        crate::tile_appearance::Plan::Grid => {
                            (radius / area.spacing).floor() as u64
                        }
                        crate::tile_appearance::Plan::Radial => {
                            ((radius - area.inradius * 0.55).abs() / area.spacing).floor() as u64
                        }
                        crate::tile_appearance::Plan::Courtyard => {
                            if radius < area.inradius * 0.3 {
                                continue;
                            }
                            ((radius - area.inradius * 0.6).abs() / area.spacing).floor() as u64
                        }
                    };
                    if p[0]
                        .abs()
                        .max((0.5 * p[0] + 0.8660254037844386 * p[1]).abs())
                        .max((-0.5 * p[0] + 0.8660254037844386 * p[1]).abs())
                        <= area.inradius
                    {
                        cells.push(((priority, rank), p));
                    }
                }
            }
            cells.sort_by_key(|(rank, _)| *rank);
            let mut placed = None;
            'search: for (id, asset) in choices {
                let alignment = placement
                    .align_socket
                    .and_then(|kind| asset.sockets.iter().find(|socket| socket.kind == kind));
                let socket_heading =
                    alignment.map(|socket| socket.forward[2].atan2(socket.forward[0]));
                let scale = placement
                    .scales
                    .and_then(|scales| scales.get(id))
                    .copied()
                    .unwrap_or(1.);
                let compatible = |socket: &crate::asset_catalog::Socket, target: &PlacedSocket| {
                    (socket.position[1] - target.position[1]).abs() < 0.05 / catalog.metres_per_unit
                        && (scale - target.scale).abs() < 1e-8
                };
                let mut positions = vec![];
                // Broad anchor halls sit behind the yard, leaving contiguous
                // space for workshops rather than splitting the tile in two.
                if plan == crate::tile_appearance::Plan::Clustered
                    && asset.category == AssetCategory::Building
                    && asset.footprint.radius > area.inradius * 0.4
                    && placed_bounds.is_empty()
                {
                    positions.extend([[0., area.inradius * 0.35], [0., -area.inradius * 0.35]]);
                }
                if plan != crate::tile_appearance::Plan::Grid
                    && let (Some(socket), Some(limits)) = (alignment, placement.connector_limits)
                {
                    // Dock sockets directly before trying the general lattice.
                    // A centre-based lattice cannot represent every short gap,
                    // especially when the door is offset to one side of a lab.
                    let fraction = (hash(u64::from(seed)) & 65535) as f64 / 65535.;
                    let preferred =
                        limits.min_span * (limits.max_span / limits.min_span).powf(fraction);
                    let gaps = [1., 1.15, 0.9, 1.25, 0.8].map(|k| preferred * k);
                    for gap in gaps.into_iter().chain((0..=34).map(|i| {
                        limits.min_span * 0.8
                            + f64::from(i) * (limits.max_span * 1.25 - limits.min_span * 0.8) / 34.
                    })) {
                        if gap < limits.min_span * 0.8 || gap > limits.max_span * 1.25 {
                            continue;
                        }
                        for target in placed_sockets
                            .iter()
                            .filter(|target| compatible(socket, target))
                        {
                            let yaw = (-target.forward[1]).atan2(-target.forward[0])
                                - socket_heading.unwrap();
                            let (sin, cos) = yaw.sin_cos();
                            positions.push([
                                target.position[0] + target.forward[0] * gap * scale
                                    - cos * socket.position[0]
                                    + sin * socket.position[2],
                                target.position[2] + target.forward[1] * gap * scale
                                    - sin * socket.position[0]
                                    - cos * socket.position[2],
                            ]);
                        }
                    }
                }
                positions.extend(cells.iter().map(|(_, p)| *p));
                for position in &positions {
                    let neighbour = alignment.and_then(|socket| {
                        placed_sockets
                            .iter()
                            .filter(|target| {
                                let dx = position[0] - target.position[0];
                                let dz = position[1] - target.position[2];
                                compatible(socket, target)
                                    && dx * target.forward[0] + dz * target.forward[1]
                                        > dx.hypot(dz) * 0.5
                            })
                            .min_by(|a, b| {
                                (position[0] - a.position[0])
                                    .hypot(position[1] - a.position[2])
                                    .total_cmp(
                                        &(position[0] - b.position[0])
                                            .hypot(position[1] - b.position[2]),
                                    )
                            })
                            .copied()
                    });
                    let cardinal_corridors =
                        placement.connector_limits.is_some() && alignment.is_some();
                    for turn in
                        0..if plan == crate::tile_appearance::Plan::Grid || cardinal_corridors {
                            4
                        } else if matches!(
                            plan,
                            crate::tile_appearance::Plan::Radial
                                | crate::tile_appearance::Plan::Courtyard
                        ) {
                            2
                        } else {
                            6
                        }
                    {
                        tests += 1;
                        if tests > ordinal_limit {
                            break 'search;
                        }
                        let base = if let Some(heading) = socket_heading {
                            if plan == crate::tile_appearance::Plan::Grid {
                                let facing_pitch = if subdivide_blocks {
                                    grid_pitch * 0.5
                                } else {
                                    grid_pitch
                                };
                                let offset = if subdivide_blocks {
                                    facing_pitch * 0.5
                                } else {
                                    0.
                                };
                                let column = ((position[0] - offset) / facing_pitch).round() as i32;
                                let row = ((position[1] - offset) / facing_pitch).round() as i32;
                                let facing = if placement.align_socket
                                    == Some(crate::asset_catalog::SocketKind::Entry)
                                {
                                    std::f64::consts::FRAC_PI_2
                                } else {
                                    0.
                                };
                                facing
                                    + ((column + row).rem_euclid(2) * 2 + (seed % 4) as i32) as f64
                                        * std::f64::consts::FRAC_PI_2
                                    - heading
                            } else if let Some(target) = neighbour {
                                let Some(angle) =
                                    socket_yaw(alignment.unwrap(), *position, target.position)
                                else {
                                    continue;
                                };
                                angle
                            } else if position[0].hypot(position[1]) > 1e-8 {
                                (-position[1]).atan2(-position[0]) - heading
                            } else {
                                0.
                            }
                        } else if matches!(
                            plan,
                            crate::tile_appearance::Plan::Radial
                                | crate::tile_appearance::Plan::Courtyard
                        ) {
                            position[1].atan2(position[0])
                        } else {
                            0.
                        };
                        // Clustered and courtyard cities use the same straight
                        // corridor headings as grids. A radial first building
                        // must not rotate its entire bridge chain diagonally.
                        let base = if cardinal_corridors {
                            let heading = socket_heading.unwrap();
                            ((base + heading) / std::f64::consts::FRAC_PI_2).round()
                                * std::f64::consts::FRAC_PI_2
                                - heading
                        } else {
                            base
                        };
                        let step = if cardinal_corridors {
                            std::f64::consts::FRAC_PI_2
                        } else if matches!(
                            plan,
                            crate::tile_appearance::Plan::Radial
                                | crate::tile_appearance::Plan::Courtyard
                        ) {
                            std::f64::consts::PI
                        } else if plan == crate::tile_appearance::Plan::Grid {
                            std::f64::consts::FRAC_PI_2
                        } else {
                            std::f64::consts::PI / 3.
                        };
                        let rotation = base + f64::from(turn) * step;
                        let link = if plan != crate::tile_appearance::Plan::Grid {
                            (|| {
                                let (Some(socket), Some(target), Some(limits)) =
                                    (alignment, neighbour, placement.connector_limits)
                                else {
                                    return None;
                                };
                                let (sin, cos) = rotation.sin_cos();
                                let port = [
                                    position[0] + cos * socket.position[0]
                                        - sin * socket.position[2],
                                    position[1]
                                        + sin * socket.position[0]
                                        + cos * socket.position[2],
                                ];
                                let delta =
                                    [target.position[0] - port[0], target.position[2] - port[1]];
                                let distance = delta[0].hypot(delta[1]);
                                let forward = [
                                    cos * socket.forward[0] - sin * socket.forward[2],
                                    sin * socket.forward[0] + cos * socket.forward[2],
                                ];
                                if (delta[0].abs() > 0.05 / catalog.metres_per_unit
                                    && delta[1].abs() > 0.05 / catalog.metres_per_unit)
                                    || distance < limits.min_span * scale * 0.8
                                    || distance > limits.max_span * scale * 1.25
                                    || (delta[0] * forward[0] + delta[1] * forward[1])
                                        < distance * 0.9999
                                    || (-delta[0] * target.forward[0]
                                        - delta[1] * target.forward[1])
                                        < distance * 0.9999
                                {
                                    return None;
                                }
                                let corridor = corridor_polygon(
                                    port,
                                    [target.position[0], target.position[2]],
                                    limits.half_width * scale,
                                );
                                let floor = socket.position[1] - limits.depth * scale;
                                let ceiling = socket.position[1] + limits.height * scale;
                                if placed_bounds.iter().enumerate().any(
                                    |(owner, (hull, height))| {
                                        owner != target.owner
                                            && height[1] > floor
                                            && height[0] < ceiling
                                            && overlaps(&corridor, hull, 0.)
                                    },
                                ) {
                                    return None;
                                }
                                Some(corridor)
                            })()
                        } else {
                            None
                        };
                        if !asset.fits_hex(*position, rotation, area.inradius)
                            || !accepts(asset, *position, rotation)
                        {
                            continue;
                        }
                        let polygon = transformed(
                            asset
                                .footprint
                                .swept
                                .as_deref()
                                .unwrap_or(&asset.footprint.polygon),
                            *position,
                            rotation,
                        );
                        if plan == crate::tile_appearance::Plan::Grid
                            && !placement.joined_blocks
                            && polygon.iter().any(|p| {
                                (p[0]
                                    - if subdivide_blocks {
                                        (position[0] / grid_pitch).round() * grid_pitch
                                    } else {
                                        position[0]
                                    })
                                .abs()
                                    > (grid_pitch - 2. / catalog.metres_per_unit) * 0.5 + 1e-9
                                    || (p[1]
                                        - if subdivide_blocks {
                                            (position[1] / grid_pitch).round() * grid_pitch
                                        } else {
                                            position[1]
                                        })
                                    .abs()
                                        > (grid_pitch - 2. / catalog.metres_per_unit) * 0.5 + 1e-9
                            })
                        {
                            continue;
                        }
                        let bounds = FootprintBounds::new(&polygon);
                        if occupied.iter().any(|(other, p)| {
                            !bounds.separates(other, area.clearance)
                                && overlaps(&polygon, p, area.clearance)
                        }) {
                            continue;
                        }
                        placed_bounds.push((polygon.clone(), [-asset.depth, asset.height]));
                        occupied.push((bounds, polygon));
                        if placement.align_socket == Some(crate::asset_catalog::SocketKind::Entry)
                            && let Some(corridor) = link
                        {
                            occupied.push((FootprintBounds::new(&corridor), corridor));
                        }
                        placed = Some(AssetInstance {
                            asset: id.clone(),
                            position: [position[0], 0., position[1]],
                            rotation,
                            request: index,
                            ordinal,
                        });
                        break 'search;
                    }
                }
            }
            if let Some(instance) = placed {
                if let Some(socket) = placement.align_socket.and_then(|kind| {
                    catalog.assets[&instance.asset]
                        .sockets
                        .iter()
                        .find(|s| s.kind == kind)
                }) {
                    let (sin, cos) = instance.rotation.sin_cos();
                    placed_sockets.push(PlacedSocket {
                        position: [
                            instance.position[0] + cos * socket.position[0]
                                - sin * socket.position[2],
                            instance.position[1] + socket.position[1],
                            instance.position[2]
                                + sin * socket.position[0]
                                + cos * socket.position[2],
                        ],
                        forward: [
                            cos * socket.forward[0] - sin * socket.forward[2],
                            sin * socket.forward[0] + cos * socket.forward[2],
                        ],
                        scale: placement
                            .scales
                            .and_then(|scales| scales.get(&instance.asset))
                            .copied()
                            .unwrap_or(1.),
                        owner: result.instances.len(),
                    });
                }
                result.instances.push(instance);
            } else {
                missing += 1;
            }
        }
        if missing > 0 {
            result.unfulfilled.push(UnfulfilledRequest {
                request: index,
                missing,
            });
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footprint_bounds_preserve_clearance_for_diagonal_buildings() {
        let diamond = [[0., -1.], [1., 0.], [0., 1.], [-1., 0.]];
        let neighbour = transformed(&diamond, [2.45, 0.], 0.);
        // The X gap exceeds the clearance, but neither hull has an edge
        // normal on X. Their diagonal separating axes still overlap.
        assert!(overlaps(&diamond, &neighbour, 0.4));
        assert!(!FootprintBounds::new(&diamond).separates(&FootprintBounds::new(&neighbour), 0.4));

        let square = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];
        assert!(!overlaps(&square, &neighbour, 0.4));
        assert!(FootprintBounds::new(&square).separates(&FootprintBounds::new(&neighbour), 0.4));
    }
}
