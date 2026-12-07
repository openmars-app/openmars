//! Socket-based building assembly from authored podiums, floors and roofs.
use crate::asset_catalog::{AssetCatalog, CatalogAsset, Socket, SocketKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssemblyPiece {
    pub asset: String,
    pub position: [f64; 3],
    pub rotation: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildingAssembly {
    pub pieces: Vec<AssemblyPiece>,
    pub height: f64,
    pub footprint: Vec<[f64; 2]>,
}
fn rotate(p: [f64; 3], angle: f64) -> [f64; 3] {
    let (s, c) = angle.sin_cos();
    [c * p[0] - s * p[2], p[1], s * p[0] + c * p[2]]
}
fn socket(asset: &CatalogAsset, kind: SocketKind) -> Result<&Socket, String> {
    let mut matches = asset.sockets.iter().filter(|s| s.kind == kind);
    let value = matches
        .next()
        .ok_or_else(|| format!("Missing {kind:?} socket"))?;
    if matches.next().is_some() {
        return Err(format!("Ambiguous {kind:?} socket"));
    }
    Ok(value)
}
fn hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut result = Vec::new();
    for p in &points {
        while result.len() >= 2
            && cross(result[result.len() - 2], result[result.len() - 1], *p) <= 0.
        {
            result.pop();
        }
        result.push(*p);
    }
    let lower = result.len();
    for p in points.iter().rev().skip(1) {
        while result.len() > lower
            && cross(result[result.len() - 2], result[result.len() - 1], *p) <= 0.
        {
            result.pop();
        }
        result.push(*p);
    }
    result.pop();
    result
}
/// Stack an explicitly selected podium, floor sections and roof. Selection is
/// semantic layout policy; this function enforces physical compatibility and
/// never stretches parts to make incompatible sockets meet.
pub fn assemble(
    catalog: &AssetCatalog,
    ids: &[String],
    max_height: f64,
) -> Result<BuildingAssembly, String> {
    if !(2..=64).contains(&ids.len()) || !max_height.is_finite() || max_height <= 0. {
        return Err("Invalid assembly bounds".into());
    }
    let mut pieces: Vec<AssemblyPiece> = vec![];
    let mut points = vec![];
    let mut height = 0f64;
    for (index, id) in ids.iter().enumerate() {
        let asset = catalog
            .assets
            .get(id)
            .ok_or_else(|| format!("Unknown assembly asset {id}"))?;
        asset.validate().map_err(str::to_owned)?;
        if !matches!(asset.category, crate::asset_catalog::AssetCategory::Part) {
            return Err("Assembly requires authored parts".into());
        }
        let mut position = [0.; 3];
        let mut rotation = 0.;
        if index > 0 {
            let previous = &pieces[index - 1];
            let source = &catalog.assets[&previous.asset];
            let top = socket(source, SocketKind::StackTop)?;
            let bottom = socket(asset, SocketKind::StackBottom)?;
            let (Some(a), Some(b)) = (&source.grid, &asset.grid) else {
                return Err("Stack parts require grid metadata".into());
            };
            if a.bays_x != b.bays_x
                || a.bays_z != b.bays_z
                || (a.bay - b.bay).abs() > 1e-8
                || (a.floor - b.floor).abs() > 1e-8
            {
                return Err("Incompatible assembly grids".into());
            }
            if top.forward[1].abs() > 1e-6 || bottom.forward[1].abs() > 1e-6 {
                return Err("Stack socket forward must identify a horizontal facing".into());
            }
            let facing = rotate(top.forward, previous.rotation);
            rotation = facing[2].atan2(facing[0]) - bottom.forward[2].atan2(bottom.forward[0]);
            let target = rotate(top.position, previous.rotation);
            let origin = rotate(bottom.position, rotation);
            for axis in 0..3 {
                position[axis] = previous.position[axis] + target[axis] - origin[axis];
            }
            if position[1] < previous.position[1] {
                return Err("Stack sockets reverse vertical order".into());
            }
        }
        height = height.max(position[1] + asset.height);
        if height > max_height {
            return Err("Assembly exceeds height limit".into());
        }
        for p in asset
            .footprint
            .polygon
            .iter()
            .chain(asset.footprint.swept.iter().flatten())
        {
            let p = rotate([p[0], 0., p[1]], rotation);
            points.push([p[0] + position[0], p[2] + position[2]]);
        }
        pieces.push(AssemblyPiece {
            asset: id.clone(),
            position,
            rotation,
        });
    }
    let footprint = hull(points);
    if !crate::asset_catalog::polygon_valid(&footprint) {
        return Err("Invalid assembly footprint".into());
    }
    Ok(BuildingAssembly {
        pieces,
        height,
        footprint,
    })
}
