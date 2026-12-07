//! Assemble whole authored boundary modules along inset hexagonal runs.
use crate::{
    asset_catalog::{AssetCatalog, AssetCategory, CatalogAsset, SocketKind},
    tile_appearance::{EntranceMode, PerimeterKind, PerimeterRequest},
    tile_layout::TileAsset,
};
use std::f64::consts::PI;

fn span(asset: &CatalogAsset) -> Result<f64, String> {
    let snaps: Vec<_> = asset
        .sockets
        .iter()
        .filter(|s| s.kind == SocketKind::Snap)
        .collect();
    let (low, high) = snaps
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| {
            (a.min(s.position[0]), b.max(s.position[0]))
        });
    if snaps.len() < 2 || high - low <= 0. {
        return Err("Boundary module needs two X snap sockets".into());
    }
    Ok(high - low)
}
pub fn perimeter(
    catalog: &AssetCatalog,
    request: &PerimeterRequest,
    inradius: f64,
) -> Result<Vec<TileAsset>, String> {
    if request.kind == PerimeterKind::None {
        return Ok(vec![]);
    }
    let style = serde_json::to_value(request.style.ok_or("Missing perimeter style")?)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    let category = if request.kind == PerimeterKind::Wall {
        AssetCategory::Wall
    } else {
        AssetCategory::Fence
    };
    let pick = |role: &str| {
        catalog.assets.iter().find(|(_, a)| {
            a.category == category && a.tags.contains(&style) && a.tags.iter().any(|t| t == role)
        })
    };
    let (straight_id, straight) = pick("straight")
        .or_else(|| pick("panel"))
        .ok_or("Missing boundary segment")?;
    let pitch = span(straight)?;
    let gates = request.entrance_min as usize;
    let open = request.entrance_mode == Some(EntranceMode::Open);
    let gate = pick("gate").or_else(|| {
        (category == AssetCategory::Fence)
            .then(|| {
                catalog.assets.iter().find(|(_, a)| {
                    a.category == AssetCategory::Fence && a.tags.iter().any(|t| t == "gate")
                })
            })
            .flatten()
    });
    if gates > 0 && !open && gate.is_none() {
        return Err("Missing perimeter gate".into());
    }
    let gate_slots = if gates > 0 && open {
        (8. / catalog.metres_per_unit / pitch).ceil().max(1.) as usize
    } else if gates > 0 {
        (span(gate.unwrap().1)? / pitch).round().max(1.) as usize
    } else {
        0
    };
    if gates > 0 && !open && (span(gate.unwrap().1)? - gate_slots as f64 * pitch).abs() > 1e-6 {
        return Err("Gate pitch does not match boundary modules".into());
    }
    let margin = [
        Some(straight),
        gate.map(|(_, a)| a),
        pick("corner").map(|(_, a)| a),
        pick("tower").map(|(_, a)| a),
        pick("end").map(|(_, a)| a),
    ]
    .into_iter()
    .flatten()
    .map(|a| {
        if category == AssetCategory::Fence {
            a.footprint
                .polygon
                .iter()
                .map(|p| p[1].abs())
                .fold(0., f64::max)
                + 0.75 / catalog.metres_per_unit
        } else {
            a.footprint.radius
        }
    })
    .fold(0., f64::max);
    let count = ((inradius - margin) / (PI / 6.).cos() / pitch).floor() as usize;
    if !(3..=256).contains(&count) || gate_slots + 2 > count {
        return Err("Boundary exceeds tile budget".into());
    }
    // Fence runs finish at the tile edge. Stretch only their longitudinal axis;
    // panel height and thickness remain authored, including the gate opening.
    let radius = if category == AssetCategory::Fence {
        (inradius - margin) / (PI / 6.).cos()
    } else {
        count as f64 * pitch
    };
    let stretch = radius / (count as f64 * pitch);
    let mut result = vec![];
    for side in 0..6 {
        // Clockwise runs put the authored +Z outer face outside the ring.
        let angle = -(side as f64) * PI / 3. + PI / 6.;
        let a = [radius * angle.cos(), radius * angle.sin()];
        let b = [
            radius * (angle - PI / 3.).cos(),
            radius * (angle - PI / 3.).sin(),
        ];
        let rotation = (b[1] - a[1]).atan2(b[0] - a[0]);
        let mut push = |id: &str, t: f64| {
            result.push(TileAsset {
                asset: id.into(),
                position: [a[0] + (b[0] - a[0]) * t, 0., a[1] + (b[1] - a[1]) * t],
                rotation,
                scale: [
                    if id == straight_id || gate.is_some_and(|(gate_id, _)| id == gate_id) {
                        stretch
                    } else {
                        1.
                    },
                    1.,
                    1.,
                ],
            })
        };
        let corner = if side % 2 == 0 {
            pick("tower").or_else(|| pick("corner"))
        } else {
            pick("corner")
        };
        if let Some((id, _)) = corner {
            push(id, 0.);
        }
        let gate_start = (count - gate_slots) / 2;
        if side < gates {
            if !open {
                push(
                    gate.unwrap().0,
                    (gate_start as f64 + gate_slots as f64 / 2.) / count as f64,
                );
            }
            if let Some((id, _)) = pick("end") {
                // End caps have coincident snaps at the boundary vertex;
                // they supplement the adjacent run rather than consume a slot.
                push(id, gate_start as f64 / count as f64);
                push(id, (gate_start + gate_slots) as f64 / count as f64);
            }
        }
        for i in 0..count {
            if side < gates && (gate_start..gate_start + gate_slots).contains(&i) {
                continue;
            }
            push(straight_id, (i as f64 + 0.5) / count as f64);
        }
    }
    if result.iter().any(|p| {
        !catalog.assets[&p.asset].fits_hex_scaled(
            [p.position[0], p.position[2]],
            p.rotation,
            [p.scale[0], p.scale[2]],
            inradius,
        )
    }) {
        return Err("Boundary exceeds tile envelope".into());
    }
    Ok(result)
}
