//! Semantic card requests. These contain no physical asset names or positions.
use serde::{Deserialize, Serialize};

macro_rules! vocabulary {
    ($name:ident {$($variant:ident),* $(,)?}) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        #[cfg_attr(feature = "export-types", derive(ts_rs::TS))]
        pub enum $name { $($variant),* }
    };
}
vocabulary!(TileKind {
    Settlement,
    Site,
    Nature,
    Terrain
});
vocabulary!(SiteKind {
    Capital,
    UndergroundCity,
    LavaTubeSettlement,
    Mine,
    Mohole,
    Volcano,
    RestrictedArea,
    LandClaim,
    Greenery,
    Preserve,
    EcologicalZone,
    WorldTree,
    Ocean,
    NuclearZone
});
vocabulary!(BuildingUse {
    Residential,
    Office,
    Industrial,
    Commercial,
    Research,
    Habitat
});
vocabulary!(Plan {
    Grid,
    Radial,
    Clustered,
    Courtyard
});
vocabulary!(Density {
    Sparse,
    Balanced,
    Dense
});
vocabulary!(Heights { Low, Mixed, Tall });
vocabulary!(Cover { None, Dome });
vocabulary!(Connections {
    Paths,
    Skybridges,
    Enclosed
});
vocabulary!(Landscaping {
    None,
    Sparse,
    Parks,
    Lush
});
vocabulary!(Lighting { Normal, Bright });
vocabulary!(PerimeterRoad { None, Ring });
vocabulary!(EntranceMode { Open, Gated });
vocabulary!(PerimeterKind { None, Wall, Fence });
vocabulary!(PerimeterStyle {
    Rampart,
    Armour,
    Berm,
    Pressure,
    Chainlink,
    PanelWall,
    Railing,
    CableBarrier
});
vocabulary!(Construction {
    Whole,
    Assembled,
    Mixed
});
vocabulary!(PartKind {
    Building,
    Capital,
    Headquarters,
    Hall,
    Observatory,
    Factory,
    Globe,
    Radar,
    Radome,
    Dish,
    DishArray,
    PhasedArray,
    Mast,
    LabModule,
    Uplink,
    Vent,
    Shaft,
    Pipe,
    Smokestack,
    Tank,
    GroundExhaust,
    AccentLight,
    Gatehouse,
    Solar,
    Container,
    Floodlight,
    Hvac,
    Tree,
    Bush,
    Grass,
    Flower,
    Rock
});

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "export-types", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TileAppearanceRequest {
    pub kind: TileKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub site: Option<SiteKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub r#use: Option<BuildingUse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub plan: Option<Plan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub density: Option<Density>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub heights: Option<Heights>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub cover: Option<Cover>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub perimeter: Option<PerimeterRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub connections: Option<Connections>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub landscaping: Option<Landscaping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub lighting: Option<Lighting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub perimeter_road: Option<PerimeterRoad>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartRequest>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "export-types", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerimeterRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub entrance_mode: Option<EntranceMode>,
    pub kind: PerimeterKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub style: Option<PerimeterStyle>,
    #[serde(default)]
    pub entrance_min: u8,
    #[serde(default)]
    pub entrance_max: u8,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "export-types", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PartRequest {
    pub kind: PartKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub r#use: Option<BuildingUse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "export-types", ts(optional))]
    pub construction: Option<Construction>,
    pub count: u32,
}
impl TileAppearanceRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        let valid_site = match self.kind {
            TileKind::Settlement => self.site.is_none(),
            TileKind::Site => matches!(
                self.site,
                Some(
                    SiteKind::Capital
                        | SiteKind::UndergroundCity
                        | SiteKind::LavaTubeSettlement
                        | SiteKind::Mine
                        | SiteKind::Mohole
                        | SiteKind::Volcano
                        | SiteKind::RestrictedArea
                        | SiteKind::LandClaim
                )
            ),
            TileKind::Nature => matches!(
                self.site,
                Some(
                    SiteKind::Greenery
                        | SiteKind::Preserve
                        | SiteKind::EcologicalZone
                        | SiteKind::WorldTree
                )
            ),
            TileKind::Terrain => matches!(self.site, Some(SiteKind::Ocean | SiteKind::NuclearZone)),
        };
        if !valid_site {
            return Err("Invalid site for tile kind");
        }
        if self.kind == TileKind::Terrain
            && (self.r#use.is_some()
                || self.plan.is_some()
                || self.density.is_some()
                || self.heights.is_some()
                || self.cover.is_some()
                || self.perimeter.is_some()
                || self.connections.is_some()
                || self.landscaping.is_some()
                || self.lighting.is_some()
                || self.perimeter_road.is_some()
                || !self.parts.is_empty())
        {
            return Err("Terrain cannot contain structures");
        }
        if let Some(p) = &self.perimeter {
            let valid = match p.kind {
                PerimeterKind::None => {
                    p.style.is_none() && p.entrance_min == 0 && p.entrance_max == 0
                }
                PerimeterKind::Wall => matches!(
                    p.style,
                    Some(
                        PerimeterStyle::Rampart
                            | PerimeterStyle::Armour
                            | PerimeterStyle::Berm
                            | PerimeterStyle::Pressure
                    )
                ),
                PerimeterKind::Fence => matches!(
                    p.style,
                    Some(
                        PerimeterStyle::Chainlink
                            | PerimeterStyle::PanelWall
                            | PerimeterStyle::Railing
                            | PerimeterStyle::CableBarrier
                    )
                ),
            };
            if !valid || p.entrance_min > p.entrance_max || p.entrance_max > 6 {
                return Err("Invalid perimeter");
            }
        }
        if self.parts.len() > 256 {
            return Err("Too many part requests");
        }
        let mut total = 0u32;
        for p in &self.parts {
            total = total.checked_add(p.count).ok_or("Part count overflow")?;
            if p.count == 0 || total > 1024 {
                return Err("Invalid part count");
            }
            if p.kind != PartKind::Building && (p.r#use.is_some() || p.construction.is_some()) {
                return Err("Only buildings have use and construction");
            }
        }
        Ok(())
    }
}
