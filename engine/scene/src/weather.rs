//! Local visual humidity and heat. These fields never affect gameplay rules.
use crate::asset_catalog::AssetCatalog;
use crate::geometry::{AxialPoint, BodyProjection};
use crate::{
    SceneSnapshot,
    asset_catalog::HeatRegion,
    tile_appearance::{SiteKind, TileKind},
};

#[derive(Clone, PartialEq)]
struct Source {
    center: [f64; 2],
    humidity: f64,
    reach: f64,
    protected: Option<HeatRegion>,
    heat: Vec<HeatRegion>,
}
#[derive(Default, Clone, PartialEq)]
pub struct WeatherField {
    sources: Vec<Source>,
}
/// Project a glTF X/Z boundary with the same tangent frame as the tile root.
/// The result is relative to the tile's board-plane center, ready for field sampling.
pub fn board_polygon(center: crate::geometry::BoardPoint, polygon: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let projection = BodyProjection::MARS;
    let origin = projection
        .project_content(center, 0.)
        .expect("validated board center");
    let n = projection.normal(center).expect("validated board center");
    let denominator = 1. + n[2];
    let x = [
        1. - n[0] * n[0] / denominator,
        -n[0] * n[1] / denominator,
        -n[0],
    ];
    let z = [
        n[0] * n[1] / denominator,
        -1. + n[1] * n[1] / denominator,
        n[1],
    ];
    let mut points: Vec<_> = polygon
        .iter()
        .map(|p| {
            let world = std::array::from_fn(|i| origin[i] + x[i] * p[0] + z[i] * p[1]);
            let point = projection
                .unproject(world)
                .expect("finite local site boundary");
            [point.x - center.x, point.y - center.y]
        })
        .collect();
    // The spherical-to-board projection can bend collinear hull edges slightly
    // inward away from the board centre. Field masks require convex regions;
    // enclose the projected vertices instead of rejecting a legal placement.
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])));
    points.dedup();
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut hull = Vec::with_capacity(points.len() * 2);
    for point in &points {
        while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], *point) <= 0. {
            hull.pop();
        }
        hull.push(*point);
    }
    let lower = hull.len();
    for point in points.iter().rev().skip(1) {
        while hull.len() > lower && cross(hull[hull.len() - 2], hull[hull.len() - 1], *point) <= 0.
        {
            hull.pop();
        }
        hull.push(*point);
    }
    hull.pop();
    hull
}
impl WeatherField {
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }
    pub fn new(scene: &SceneSnapshot, catalog: &AssetCatalog) -> Self {
        let mut sources: Vec<_> = scene
            .tiles
            .iter()
            .filter(|t| t.location == "mars" && t.occupant.is_some())
            .map(|tile| {
                let point = BodyProjection::MARS.hex_center(AxialPoint {
                    q: tile.q,
                    r: tile.r,
                });
                let request = tile.visual.as_ref().map(|v| &v.request);
                let humidity = match request.and_then(|r| r.site) {
                    Some(SiteKind::Mine) => 0.25,
                    Some(SiteKind::Volcano) => 0.15,
                    Some(SiteKind::Mohole | SiteKind::LavaTubeSettlement) => 0.35,
                    _ if request.is_some_and(|r| r.kind == TileKind::Settlement) => 1.,
                    _ => 0.75,
                };
                let primary = request
                    .filter(|r| r.kind == TileKind::Site)
                    .and_then(|r| r.site)
                    .and_then(|site| {
                        crate::tile_layout::primary_site(
                            catalog,
                            site,
                            tile.visual.as_ref().unwrap().seed,
                        )
                    })
                    .map(|(_, asset)| asset);
                let heat: Vec<_> = primary.map_or_else(Vec::new, |a| {
                    a.weather
                        .heat_regions
                        .iter()
                        .map(|r| HeatRegion {
                            polygon: board_polygon(point, &r.polygon),
                            falloff: r.falloff,
                        })
                        .collect()
                });
                let reach = heat
                    .iter()
                    .map(|r| {
                        r.polygon
                            .iter()
                            .flatten()
                            .map(|v| v.abs())
                            .fold(0., f64::max)
                            + r.falloff
                    })
                    .fold(0.3, f64::max);
                Source {
                    reach,
                    center: [point.x, point.y],
                    humidity,
                    protected: primary.map(|a| HeatRegion {
                        polygon: board_polygon(point, &a.footprint.polygon),
                        falloff: 0.008,
                    }),
                    heat,
                }
            })
            .collect();
        sources.sort_by(|a, b| {
            a.center[0]
                .total_cmp(&b.center[0])
                .then_with(|| a.center[1].total_cmp(&b.center[1]))
        });
        Self { sources }
    }
    /// Humidity blends at tile edges; authored thermal footprints remain local.
    pub fn sample(&self, point: [f64; 2]) -> [f64; 2] {
        let mut wet: f64 = 0.;
        let mut heat: f64 = 0.;
        for source in &self.sources {
            let delta = [point[0] - source.center[0], point[1] - source.center[1]];
            if delta[0].abs().max(delta[1].abs()) > source.reach {
                continue;
            }
            let local = delta;
            let edge = local[0]
                .abs()
                .max((delta[0] * 0.5 + delta[1] * 0.866025404).abs())
                .max((-delta[0] * 0.5 + delta[1] * 0.866025404).abs())
                - 49.91 / 318.18;
            let t = ((edge + 0.01) / 0.05).clamp(0., 1.);
            wet = wet.max(source.humidity * (1. - t * t * (3. - 2. * t)));
            for region in &source.heat {
                heat = heat.max(region.influence(local));
            }
        }
        [wet, heat]
    }
    /// Protect the authored footprint, rather than suppressing the entire hex.
    pub fn protected(&self, point: [f64; 2]) -> f64 {
        self.sources
            .iter()
            .filter_map(|s| {
                s.protected.as_ref().map(|region| {
                    region.influence([point[0] - s.center[0], point[1] - s.center[1]])
                })
            })
            .fold(0., f64::max)
    }
}
