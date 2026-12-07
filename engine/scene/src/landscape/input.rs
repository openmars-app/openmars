//! Adapt the Go DTO presentation vocabulary to continuous visual fields.
use super::*;
use crate::{SceneSnapshot, geometry::BodyProjection};
use std::{fmt, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandscapeInputError {
    Snapshot(&'static str),
    Field(crate::geometry::terrain::TerrainError),
}
impl fmt::Display for LandscapeInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for LandscapeInputError {}

/// FNV-1a over UTF-8, matching the former Three.js landscapeGeometry.hashSeed.
pub fn visual_seed(value: &str) -> u32 {
    value.as_bytes().iter().fold(2166136261_u32, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(16777619)
    })
}

impl SceneSnapshot {
    pub fn landscape_input(
        &self,
        relief: Option<Arc<crate::geometry::terrain::ReliefMap>>,
        revision: u64,
        catalog: &crate::asset_catalog::AssetCatalog,
    ) -> Result<LandscapeInput, LandscapeInputError> {
        self.validate().map_err(LandscapeInputError::Snapshot)?;
        let mut sources = Vec::new();
        for tile in self
            .tiles
            .iter()
            .filter(|tile| tile.location == "mars" && tile.terrain != "empty")
        {
            let Some(occupant) = tile.occupant.as_deref() else {
                continue;
            };
            let seed = tile.visual.as_ref().map_or_else(
                || visual_seed(&format!("{}:{}", self.game_id, tile.id)),
                |v| v.seed,
            );
            let kind = match occupant {
                "ocean-tile" => LandscapeKind::Ocean,
                "greenery-tile" => LandscapeKind::Greenery,
                "world-tree-tile" => LandscapeKind::WorldTree,
                "ecological-zone-tile" | "natural-preserve-tile" => LandscapeKind::SpecialGreenery,
                _ if tile.visual.as_ref().is_some_and(|v| {
                    v.request.kind == crate::tile_appearance::TileKind::Settlement
                }) =>
                {
                    LandscapeKind::Settlement
                }
                _ if tile
                    .visual
                    .as_ref()
                    .is_some_and(|v| v.request.kind == crate::tile_appearance::TileKind::Site) =>
                {
                    if tile.visual.as_ref().and_then(|v| v.request.site)
                        == Some(crate::tile_appearance::SiteKind::Mine)
                    {
                        LandscapeKind::Mine
                    } else {
                        LandscapeKind::Site
                    }
                }
                _ => LandscapeKind::Excluded,
            };
            let protected = tile
                .visual
                .as_ref()
                .filter(|_| matches!(kind, LandscapeKind::Mine | LandscapeKind::Site))
                .and_then(|v| {
                    v.request
                        .site
                        .and_then(|site| crate::tile_layout::primary_site(catalog, site, v.seed))
                })
                .map(|(_, asset)| crate::asset_catalog::HeatRegion {
                    polygon: crate::weather::board_polygon(
                        BodyProjection::MARS.hex_center(crate::geometry::AxialPoint {
                            q: tile.q,
                            r: tile.r,
                        }),
                        &asset.footprint.polygon,
                    ),
                    falloff: 0.006,
                });
            sources.push(LandscapeSource {
                protected,
                coordinate: [tile.q, tile.r, tile.s],
                kind,
                seed: match kind {
                    LandscapeKind::Excluded => 0,
                    LandscapeKind::Ocean => seed,
                    _ => seed,
                },
            });
        }
        LandscapeInput::new(
            BodyId::Mars,
            BodyProjection::MARS,
            revision,
            visual_seed(&self.game_id),
            relief,
            sources,
        )
        .map_err(LandscapeInputError::Field)
    }
}
