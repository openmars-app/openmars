//! Connect authored entry sockets with a deterministic minimum spanning tree.
use crate::{
    asset_catalog::{AssetCatalog, AssetCategory, CatalogAsset, SocketKind},
    tile_layout::TileAsset,
};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PathSegment {
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub width: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct ConnectorLimits {
    pub min_span: f64,
    pub max_span: f64,
    pub half_width: f64,
    pub height: f64,
    pub depth: f64,
}
impl ConnectorLimits {
    pub fn from_assets<'a>(assets: impl IntoIterator<Item = &'a CatalogAsset>) -> Option<Self> {
        let mut result = Self {
            min_span: f64::INFINITY,
            max_span: 0.,
            half_width: 0.,
            height: 0.,
            depth: 0.,
        };
        for asset in assets {
            let mut snaps: Vec<_> = asset
                .sockets
                .iter()
                .filter(|s| s.kind == SocketKind::Snap)
                .collect();
            snaps.sort_by(|a, b| a.position[0].total_cmp(&b.position[0]));
            let left = snaps.first()?;
            let right = snaps.last()?;
            let span = right.position[0] - left.position[0];
            if span <= 0. {
                return None;
            }
            result.min_span = result.min_span.min(span);
            result.max_span = result.max_span.max(span);
            result.height = result.height.max(asset.height - left.position[1]);
            result.depth = result.depth.max(asset.depth + left.position[1]);
            for p in asset
                .footprint
                .polygon
                .iter()
                .chain(asset.footprint.swept.iter().flatten())
            {
                result.half_width = result.half_width.max(p[1].abs());
            }
        }
        (result.min_span.is_finite() && result.half_width > 0.).then_some(result)
    }
}
pub fn paths(catalog: &AssetCatalog, instances: &[TileAsset]) -> Vec<PathSegment> {
    connections(catalog, instances, SocketKind::Entry, None)
}
pub fn connections(
    catalog: &AssetCatalog,
    instances: &[TileAsset],
    kind: SocketKind,
    connector: Option<ConnectorLimits>,
) -> Vec<PathSegment> {
    let mut entries = vec![];
    let mut directions = vec![];
    let mut owners = vec![];
    let mut footprints = vec![];
    let mut heights = vec![];
    for (owner, instance) in instances.iter().enumerate() {
        let asset = &catalog.assets[&instance.asset];
        heights.push([
            instance.position[1] - asset.depth * instance.scale[1],
            instance.position[1] + asset.height * instance.scale[1],
        ]);
        if asset.category == AssetCategory::Dome {
            footprints.push(vec![]);
            continue;
        }
        let (sin, cos) = instance.rotation.sin_cos();
        footprints.push(crate::asset_placement::transformed(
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
        ));
        for socket in asset.sockets.iter().filter(|s| s.kind == kind) {
            owners.push(owner);
            directions.push([
                cos * socket.forward[0] - sin * socket.forward[2],
                sin * socket.forward[0] + cos * socket.forward[2],
            ]);
            entries.push([
                instance.position[0] + cos * socket.position[0] * instance.scale[0]
                    - sin * socket.position[2] * instance.scale[2],
                instance.position[1] + instance.scale[1] * socket.position[1],
                instance.position[2]
                    + sin * socket.position[0] * instance.scale[0]
                    + cos * socket.position[2] * instance.scale[2],
            ]);
        }
    }
    if entries.is_empty() {
        return vec![];
    }
    let mut linked = vec![false; entries.len()];
    linked[0] = true;
    let mut result = vec![];
    for _ in 1..entries.len() {
        let mut best = None;
        for (a, from) in entries.iter().enumerate().filter(|(i, _)| linked[*i]) {
            for (b, to) in entries.iter().enumerate().filter(|(i, _)| !linked[*i]) {
                let scale = instances[owners[a]].scale[1];
                let distance = (from[0] - to[0]).hypot(from[2] - to[2]);
                if distance < 1e-10 {
                    continue;
                }
                if connector.is_some() {
                    // Corridors follow the city axes; never cut diagonally through blocks.
                    if (to[0] - from[0]).abs() > 0.05 / catalog.metres_per_unit
                        && (to[2] - from[2]).abs() > 0.05 / catalog.metres_per_unit
                    {
                        continue;
                    }
                    let direction = [(to[0] - from[0]) / distance, (to[2] - from[2]) / distance];
                    if direction[0] * directions[a][0] + direction[1] * directions[a][1] < 0.9999
                        || -direction[0] * directions[b][0] - direction[1] * directions[b][1]
                            < 0.9999
                    {
                        continue;
                    }
                }
                if connector.is_some_and(|c| {
                    (from[1] - to[1]).abs() > 0.05 / catalog.metres_per_unit
                        || (scale - instances[owners[b]].scale[1]).abs() > 1e-8
                        || distance < c.min_span * scale * 0.8
                        || distance > c.max_span * scale * 1.25
                }) {
                    continue;
                }
                let half_width =
                    connector.map_or(1.2 / catalog.metres_per_unit, |c| c.half_width * scale);
                let floor = from[1].min(to[1]) - connector.map_or(0., |c| c.depth * scale);
                let ceiling = from[1].max(to[1])
                    + connector.map_or(2. / catalog.metres_per_unit, |c| c.height * scale);
                let obstructed = footprints.iter().enumerate().any(|(i, polygon)| {
                    // All levels of an assembled building share its column.
                    // Its own podium/roof must not block a corridor at its door.
                    let endpoint_column = [owners[a], owners[b]].iter().any(|owner| {
                        (instances[i].position[0] - instances[*owner].position[0]).abs() < 1e-8
                            && (instances[i].position[2] - instances[*owner].position[2]).abs()
                                < 1e-8
                    });
                    if polygon.is_empty()
                        || endpoint_column
                        || heights[i][1] <= floor
                        || heights[i][0] >= ceiling
                    {
                        return false;
                    }
                    let area: f64 = polygon
                        .iter()
                        .enumerate()
                        .map(|(j, p)| {
                            let q = polygon[(j + 1) % polygon.len()];
                            p[0] * q[1] - p[1] * q[0]
                        })
                        .sum();
                    let direction = area.signum();
                    let (mut low, mut high) = (0f64, 1f64);
                    for (j, p) in polygon.iter().enumerate() {
                        let q = polygon[(j + 1) % polygon.len()];
                        let cross = |x: f64, z: f64| {
                            direction * ((q[0] - p[0]) * (z - p[1]) - (q[1] - p[1]) * (x - p[0]))
                        };
                        // Offset each half-plane by half the path width so the
                        // entire strip clears obstacles, including those without entries.
                        let clearance = half_width * (q[0] - p[0]).hypot(q[1] - p[1]);
                        let initial = cross(from[0], from[2]) + clearance;
                        let delta = cross(to[0], to[2]) - cross(from[0], from[2]);
                        if delta.abs() < 1e-12 {
                            if initial < 0. {
                                return false;
                            }
                        } else if delta > 0. {
                            low = low.max(-initial / delta);
                        } else {
                            high = high.min(-initial / delta);
                        }
                        if low > high {
                            return false;
                        }
                    }
                    high > 0. && low < 1.
                });
                if obstructed {
                    continue;
                }
                if best.is_none_or(|(_, _, d)| distance < d) {
                    best = Some((a, b, distance));
                }
            }
        }
        if let Some((a, b, _)) = best {
            linked[b] = true;
            result.push(PathSegment {
                from: entries[a],
                to: entries[b],
                width: connector.map_or(2.4 / catalog.metres_per_unit, |c| {
                    c.half_width * instances[owners[a]].scale[1] * 2.
                }),
            });
        } else if let Some(next) = linked.iter().position(|linked| !linked) {
            // Incompatible floor levels form separate connected components.
            linked[next] = true;
        }
    }
    result
}
