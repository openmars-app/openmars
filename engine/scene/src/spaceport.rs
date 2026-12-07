//! A berth is a rigid pad attached to a narrow service lane. Module offsets are
//! measured in the tangent plane and projected onto the host by the renderer.
use crate::asset_catalog::{AssetCatalog, AssetCategory, CatalogAsset, Socket, SocketKind};
use crate::tile_layout::TileAsset;
use std::collections::BTreeSet;

/// Mars uses the board's architectural scale. Each colony compresses its port
/// and parked hull together to fit even Miranda's 0.30-unit diameter.
pub const MARS_PORT_SCALE: f64 = 1.0;
pub const COLONY_PORT_SCALE: f64 = 0.06;

pub struct Berth {
    pub key: String,
    pub module: usize,
    pub stand: Socket,
}
#[derive(Default)]
pub struct SpaceportLayout {
    pub instances: Vec<TileAsset>,
    pub berths: Vec<Berth>,
}
fn module<'a>(catalog: &'a AssetCatalog, tag: &str) -> Result<(&'a str, &'a CatalogAsset), String> {
    catalog
        .assets
        .iter()
        .find(|(_, asset)| {
            asset.category == AssetCategory::Port && asset.tags.iter().any(|t| t == tag)
        })
        .map(|(id, asset)| (id.as_str(), asset))
        .ok_or_else(|| format!("Missing port module {tag}"))
}
fn socket(asset: &CatalogAsset, kind: SocketKind) -> Result<&Socket, String> {
    asset
        .sockets
        .iter()
        .find(|s| s.kind == kind)
        .ok_or_else(|| format!("{} is missing {kind:?}", asset.file))
}
impl SpaceportLayout {
    /// Distance from the lane origin to the deepest module corner on the
    /// board-facing (-Z) side. Includes the ops hut and the pad's access stub.
    pub fn inward_extent(&self, catalog: &AssetCatalog) -> f64 {
        self.instances
            .iter()
            .flat_map(|module| {
                let (sin, cos) = module.rotation.sin_cos();
                catalog.assets[&module.asset]
                    .footprint
                    .polygon
                    .iter()
                    .map(move |[x, z]| {
                        -module.position[2] + sin * x * module.scale[0] - cos * z * module.scale[2]
                    })
            })
            .fold(0., f64::max)
    }
    pub fn new(
        catalog: &AssetCatalog,
        slots: &[(usize, String)],
        scale: f64,
    ) -> Result<Self, String> {
        let mut layout = Self::default();
        let Some(last) = slots.iter().map(|(slot, _)| *slot).max() else {
            return Ok(layout);
        };
        let mut positions = BTreeSet::new();
        let mut keys = BTreeSet::new();
        if last >= 1024
            || slots
                .iter()
                .any(|(i, k)| k.is_empty() || !keys.insert(k) || !positions.insert(i))
        {
            return Err("Invalid or duplicate spaceport berth".into());
        }
        let (lane_id, lane) = module(catalog, "service-lane")?;
        let (ops_id, ops) = module(catalog, "port-ops")?;
        let (pad_id, pad) = module(catalog, "landing-pad")?;
        let mut snaps = lane.sockets.iter().filter(|s| s.kind == SocketKind::Snap);
        let left = snaps.next().ok_or("Missing service lane snap")?;
        let right = snaps.next().ok_or("Missing service lane snap")?;
        let pitch = (right.position[0] - left.position[0]).abs();
        if pitch <= 0. {
            return Err("Service lane has zero pitch".into());
        }
        let edge = lane
            .footprint
            .polygon
            .iter()
            .map(|v| v[1].abs())
            .fold(0., f64::max);
        let instance = |asset: &str, x: f64, z: f64, rotation: f64| TileAsset {
            asset: asset.into(),
            position: [x * scale, 0., z * scale],
            rotation,
            scale: [scale; 3],
        };
        let lane_index = |slot: usize| (3 * slot).div_ceil(2);
        for i in 0..=lane_index(last) {
            layout
                .instances
                .push(instance(lane_id, i as f64 * pitch, 0., 0.));
        }
        layout.instances.push(instance(
            ops_id,
            0.,
            edge + socket(ops, SocketKind::Entry)?.position[2],
            std::f64::consts::PI,
        ));
        let stand = socket(pad, SocketKind::ShipStand)?;
        let offset = edge + socket(pad, SocketKind::Entry)?.position[2];
        for (slot, key) in slots {
            let south = slot % 2 == 0;
            layout.berths.push(Berth {
                key: key.clone(),
                module: layout.instances.len(),
                stand: stand.clone(),
            });
            layout.instances.push(instance(
                pad_id,
                lane_index(*slot) as f64 * pitch,
                if south { -offset } else { offset },
                if south { 0. } else { std::f64::consts::PI },
            ));
        }
        Ok(layout)
    }
}
