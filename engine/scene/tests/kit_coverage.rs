//! The real author catalog is checked when installed; this test exercises the
//! complete semantic request vocabulary against an imported kit when provided.
use openmars_scene::{
    asset_catalog::AssetCatalog, asset_placement::PlacementArea,
    tile_appearance::TileAppearanceRequest, tile_layout::TileLayout,
};
#[test]
fn imported_card_recipes_resolve_without_missing_primary_assets() {
    let path = std::env::var_os("OPENMARS_KIT_CATALOG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/original/catalog/kit.json")
        });
    if !path.exists() {
        return;
    } // Authoring runs independently; import is the publication boundary.
    let catalog: AssetCatalog = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    catalog.validate().unwrap();
    let cards: serde_json::Value =
        serde_json::from_str(include_str!("../../../backend/assets/cards.json")).unwrap();
    let area = PlacementArea {
        inradius: 49.91 / catalog.metres_per_unit,
        spacing: 3. / catalog.metres_per_unit,
        clearance: 1. / catalog.metres_per_unit,
    };
    for card in cards.as_array().unwrap() {
        if let Some(tiles) = card["style"]["tiles"].as_object() {
            for request in tiles.values() {
                let request: TileAppearanceRequest =
                    serde_json::from_value(request.clone()).unwrap();
                for seed in [0, 1, 2, 3, 42] {
                    let layout = TileLayout::generate(&catalog, &request, seed, area)
                        .unwrap_or_else(|error| panic!("{} seed {seed}: {error}", card["name"]));
                    assert!(!layout.instances.is_empty(), "{}", card["name"]);
                }
            }
        }
    }
}

#[test]
fn restricted_area_masks_only_the_ground_below_its_hexagonal_slab() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/original/catalog/kit.json");
    let catalog: AssetCatalog = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let request =
        serde_json::from_value(serde_json::json!({"kind":"site","site":"restricted-area"}))
            .unwrap();
    let metres = catalog.metres_per_unit;
    let area = PlacementArea {
        inradius: 49.91 / metres,
        spacing: 3. / metres,
        clearance: 1. / metres,
    };
    let layout = TileLayout::generate(&catalog, &request, 38, area).unwrap();
    let [opening] = layout.openings.as_slice() else {
        panic!("expected one slab opening")
    };
    assert!(opening.opening.is_none());
    assert_eq!(opening.polygon.len(), 6);
    for (a, b) in opening
        .polygon
        .iter()
        .zip(opening.polygon.iter().cycle().skip(1))
    {
        let edge_radius = (a[0] + b[0]).hypot(a[1] + b[1]) * 0.5 * metres;
        assert!((46.3..46.5).contains(&edge_radius));
    }
}

#[test]
fn ordinary_city_contains_low_rise_buildings_and_streets() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/original/catalog/kit.json");
    if !path.exists() {
        return;
    }
    let catalog: AssetCatalog = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let request: TileAppearanceRequest = serde_json::from_value(serde_json::json!({"kind":"settlement","use":"residential","plan":"grid","density":"dense","heights":"low","cover":"none","connections":"paths"})).unwrap();
    for seed in [0, 1, 38, 42] {
        let layout = TileLayout::generate(
            &catalog,
            &request,
            seed,
            PlacementArea {
                inradius: 49.91 / 318.18,
                spacing: 3. / 318.18,
                clearance: 1. / 318.18,
            },
        )
        .unwrap();
        assert!(
            layout
                .instances
                .iter()
                .filter(|i| catalog.assets[&i.asset].category
                    == openmars_scene::asset_catalog::AssetCategory::Building
                    || catalog.assets[&i.asset].tags.iter().any(|t| t == "podium"))
                .count()
                >= 20,
            "seed {seed}: {:?}",
            layout.unmet
        );
        assert!(!layout.paths.is_empty());
        assert!(layout.instances.iter().all(|i| i.position[1]
            + catalog.assets[&i.asset].height * i.scale[1]
            <= 21. / 318.18 + 1e-8
            || matches!(
                catalog.assets[&i.asset].category,
                openmars_scene::asset_catalog::AssetCategory::Wall
                    | openmars_scene::asset_catalog::AssetCategory::Fence
            )));
    }
}

#[test]
fn greenery_restores_abundant_tree_slots() {
    let catalog: AssetCatalog = serde_json::from_slice(
        &std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/original/catalog/kit.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let request: TileAppearanceRequest =
        serde_json::from_value(serde_json::json!({"kind":"nature","site":"greenery"})).unwrap();
    let layout = TileLayout::generate(
        &catalog,
        &request,
        38,
        PlacementArea {
            inradius: 49.91 / 318.18,
            spacing: 3. / 318.18,
            clearance: 1. / 318.18,
        },
    )
    .unwrap();
    assert!(
        layout
            .instances
            .iter()
            .filter(|i| catalog.assets[&i.asset]
                .tags
                .iter()
                .any(|tag| tag == "tree"))
            .count()
            >= 60,
        "{:?}",
        layout.unmet
    );
}

#[test]
fn capital_is_a_dense_low_rise_city_around_one_shard() {
    let catalog: AssetCatalog = serde_json::from_slice(
        &std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/original/catalog/kit.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let cards: serde_json::Value =
        serde_json::from_str(include_str!("../../../backend/assets/cards.json")).unwrap();
    let card = cards
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "008")
        .unwrap();
    let request: TileAppearanceRequest =
        serde_json::from_value(card["style"]["tiles"]["city"].clone()).unwrap();
    for seed in [0, 1, 38, 42] {
        let layout = TileLayout::generate(
            &catalog,
            &request,
            seed,
            PlacementArea {
                inradius: 49.91 / catalog.metres_per_unit,
                spacing: 3. / catalog.metres_per_unit,
                clearance: 1. / catalog.metres_per_unit,
            },
        )
        .unwrap();
        let shards: Vec<_> = layout
            .instances
            .iter()
            .filter(|i| i.asset == "capital")
            .collect();
        assert_eq!(shards.len(), 1, "seed {seed}: {:?}", layout.unmet);
        assert_eq!(shards[0].position, [0.; 3]);
        assert_eq!(shards[0].scale, [1.; 3]);
        assert!(!layout.paths.is_empty());
        let blocks: Vec<_> = layout
            .instances
            .iter()
            .filter(|i| {
                catalog.assets[&i.asset].category
                    == openmars_scene::asset_catalog::AssetCategory::Building
                    || catalog.assets[&i.asset].tags.iter().any(|t| t == "podium")
            })
            .collect();
        assert!(
            blocks.len() >= 20,
            "seed {seed}: {} blocks, {:?}",
            blocks.len(),
            layout.unmet
        );
        assert!(
            layout
                .instances
                .iter()
                .filter(|i| i.asset != "capital")
                .all(
                    |i| i.position[1] + catalog.assets[&i.asset].height * i.scale[1]
                        <= 21. / catalog.metres_per_unit + 1e-8
                )
        );
    }
}

#[test]
fn industrial_center_joins_dense_cardinal_halls_and_grouped_service_buildings() {
    let catalog: AssetCatalog = serde_json::from_slice(
        &std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/original/catalog/kit.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let cards: serde_json::Value =
        serde_json::from_str(include_str!("../../../backend/assets/cards.json")).unwrap();
    let card = cards
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "123")
        .unwrap();
    let request: TileAppearanceRequest =
        serde_json::from_value(card["style"]["tiles"]["industrial-center"].clone()).unwrap();
    for seed in (0..16).chain([38, 42]) {
        let layout = TileLayout::generate(
            &catalog,
            &request,
            seed,
            PlacementArea {
                inradius: 49.91 / catalog.metres_per_unit,
                spacing: 3. / catalog.metres_per_unit,
                clearance: 1. / catalog.metres_per_unit,
            },
        )
        .unwrap();
        let factories: Vec<_> = layout
            .instances
            .iter()
            .filter(|i| catalog.assets[&i.asset].tags.iter().any(|t| t == "factory"))
            .collect();
        assert!(!factories.is_empty(), "seed {seed}: {:?}", layout.unmet);
        assert!(factories.iter().all(|i| i.scale[0] >= 0.8));
        let halls = layout
            .instances
            .iter()
            .filter(|i| {
                catalog.assets[&i.asset]
                    .tags
                    .iter()
                    .any(|t| t == "hall" || t == "factory")
            })
            .count();
        let services = layout
            .instances
            .iter()
            .filter(|i| {
                let a = &catalog.assets[&i.asset];
                (a.category == openmars_scene::asset_catalog::AssetCategory::Building
                    && !a.tags.iter().any(|tag| tag == "hall" || tag == "factory"))
                    || a.tags.iter().any(|tag| tag == "podium")
            })
            .count();
        assert!(
            (6..=8).contains(&halls),
            "seed {seed}: {halls} halls, {:?}",
            layout.unmet
        );
        assert!(
            services >= 3,
            "seed {seed}: {services} service buildings, {:?}",
            layout.unmet
        );
        let area: f64 = layout
            .instances
            .iter()
            .filter(|i| {
                catalog.assets[&i.asset].category
                    == openmars_scene::asset_catalog::AssetCategory::Building
                    || catalog.assets[&i.asset]
                        .tags
                        .iter()
                        .any(|tag| tag == "podium")
            })
            .map(|i| {
                let p = &catalog.assets[&i.asset].footprint.polygon;
                let area = p
                    .iter()
                    .zip(p.iter().cycle().skip(1))
                    .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
                    .sum::<f64>()
                    .abs()
                    * 0.5;
                area * i.scale[0] * i.scale[2]
            })
            .sum();
        let coverage = area / (2. * 3f64.sqrt() * (49.91 / catalog.metres_per_unit).powi(2));
        eprintln!(
            "seed {seed}: {halls} halls, {services} services, occupied {coverage:.2}, {:?}",
            layout.unmet
        );
        assert!(
            coverage >= 0.4,
            "seed {seed}: low occupied coverage {coverage}"
        );
        assert!(
            layout
                .instances
                .iter()
                .filter(|i| catalog.assets[&i.asset].category
                    == openmars_scene::asset_catalog::AssetCategory::Building)
                .all(|i| (i.rotation * 2.).sin().abs() < 1e-8)
        );
        assert!(
            layout
                .paths
                .iter()
                .all(|p| (p.from[0] - p.to[0]).abs() < 1e-8 || (p.from[2] - p.to[2]).abs() < 1e-8)
        );
    }
}

#[test]
fn business_districts_fill_their_blocks_with_buildings() {
    let catalog: AssetCatalog = serde_json::from_slice(
        &std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/original/catalog/kit.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let cards: serde_json::Value =
        serde_json::from_str(include_str!("../../../backend/assets/cards.json")).unwrap();
    for (id, tile, minimum) in [
        ("085", "commercial-district", 24),
        ("182", "city", 20),
        ("120", "city", 18),
    ] {
        let card = cards
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap();
        let request: TileAppearanceRequest =
            serde_json::from_value(card["style"]["tiles"][tile].clone()).unwrap();
        for seed in [0, 1, 38, 42] {
            let layout = TileLayout::generate(
                &catalog,
                &request,
                seed,
                PlacementArea {
                    inradius: 49.91 / catalog.metres_per_unit,
                    spacing: 3. / catalog.metres_per_unit,
                    clearance: 1. / catalog.metres_per_unit,
                },
            )
            .unwrap();
            let buildings = layout
                .instances
                .iter()
                .filter(|i| {
                    let a = &catalog.assets[&i.asset];
                    a.category == openmars_scene::asset_catalog::AssetCategory::Building
                        || a.tags.iter().any(|t| t == "podium")
                })
                .count();
            eprintln!(
                "{} seed {seed}: {buildings} buildings, {:?}",
                card["name"], layout.unmet
            );
            assert!(
                buildings >= minimum,
                "card {id}, seed {seed}: only {buildings} buildings"
            );
        }
    }
}

#[test]
fn tile_asset_library_is_reachable_from_real_card_recipes() {
    use openmars_scene::asset_catalog::AssetCategory;
    use std::collections::BTreeSet;
    let catalog: AssetCatalog = serde_json::from_slice(
        &std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/original/catalog/kit.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let cards: serde_json::Value =
        serde_json::from_str(include_str!("../../../backend/assets/cards.json")).unwrap();
    let requests: Vec<TileAppearanceRequest> = cards
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["style"]["tiles"].as_object())
        .flat_map(|tiles| tiles.values())
        .map(|r| serde_json::from_value(r.clone()).unwrap())
        .collect();
    let required: BTreeSet<_> = catalog
        .assets
        .iter()
        .filter(|(_, a)| {
            !matches!(
                a.category,
                AssetCategory::Ship
                    | AssetCategory::Port
                    | AssetCategory::Bird
                    | AssetCategory::Asteroid
            )
        })
        .map(|(id, _)| id.clone())
        .collect();
    let mut seen = BTreeSet::new();
    let seeds = (0..8)
        .map(|n| n * 3)
        .chain((0..128).filter(|n| *n >= 24 || n % 3 != 0));
    for seed in seeds {
        for request in &requests {
            let missing: Vec<_> = required
                .difference(&seen)
                .map(|id| &catalog.assets[id])
                .collect();
            let only_connections = !missing.is_empty()
                && missing.iter().all(|a| {
                    a.category == AssetCategory::Part
                        && a.tags.iter().any(|t| t == "skybridges" || t == "enclosed")
                });
            if only_connections {
                let tag = match request.connections {
                    Some(openmars_scene::tile_appearance::Connections::Skybridges) => "skybridges",
                    Some(openmars_scene::tile_appearance::Connections::Enclosed) => "enclosed",
                    _ => continue,
                };
                if !missing.iter().any(|a| a.tags.iter().any(|t| t == tag)) {
                    continue;
                }
            }
            let layout = TileLayout::generate(
                &catalog,
                request,
                seed,
                PlacementArea {
                    inradius: 49.91 / catalog.metres_per_unit,
                    spacing: 3. / catalog.metres_per_unit,
                    clearance: 1. / catalog.metres_per_unit,
                },
            )
            .unwrap();
            seen.extend(layout.instances.into_iter().map(|i| i.asset));
        }
        if required.is_subset(&seen) {
            break;
        }
    }
    let missing: Vec<_> = required.difference(&seen).collect();
    assert!(
        missing.is_empty(),
        "Tile assets not reached by the sampled card recipes: {missing:?}"
    );
}

#[test]
fn fleet_and_colony_layouts_use_the_entire_port_kit() {
    use openmars_scene::{
        asset_catalog::AssetCategory,
        spaceport::{COLONY_PORT_SCALE, MARS_PORT_SCALE, SpaceportLayout},
    };
    use std::collections::BTreeSet;
    let catalog: AssetCatalog =
        serde_json::from_str(include_str!("../../../assets/original/catalog/kit.json")).unwrap();
    let keys: Vec<_> = (0..10).map(|i| (i, format!("fleet-{i}"))).collect();
    let fleet = SpaceportLayout::new(&catalog, &keys, MARS_PORT_SCALE).unwrap();
    let colony =
        SpaceportLayout::new(&catalog, &[(0, "visitor".into())], COLONY_PORT_SCALE).unwrap();
    let seen: BTreeSet<_> = fleet
        .instances
        .iter()
        .chain(&colony.instances)
        .map(|i| i.asset.as_str())
        .collect();
    let required: BTreeSet<_> = catalog
        .assets
        .iter()
        .filter(|(_, a)| a.category == AssetCategory::Port)
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(seen, required);
    assert_eq!(fleet.berths.len(), keys.len());
    assert!(fleet.berths.iter().all(|b| b.stand.forward == [0., 0., 1.]));
}
