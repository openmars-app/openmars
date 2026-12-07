use openmars_scene::{
    asset_catalog::*, asset_placement::PlacementArea, tile_appearance::TileAppearanceRequest,
    tile_layout::TileLayout,
};
use std::collections::BTreeMap;
fn asset(name: &str, category: AssetCategory, tags: &[&str]) -> CatalogAsset {
    CatalogAsset {
        weather: Default::default(),
        contact: vec![],
        terrain_match: vec![],
        effects: vec![],
        file: format!("{name}.glb"),
        category,
        tags: tags.iter().map(|s| s.to_string()).collect(),
        footprint: Footprint {
            polygon: vec![[-0.01, -0.01], [0.01, -0.01], [0.01, 0.01], [-0.01, 0.01]],
            radius: 0.015,
            swept: None,
        },
        height: 0.02,
        depth: 0.,
        interior: vec![],
        grid: None,
        sockets: vec![],
        cutout: None,
        materials: BTreeMap::from([("steel".into(), MaterialRole::Structure)]),
        clips: vec![],
        lods: vec![Lod {
            file: format!("{name}.glb"),
            triangles: 100,
        }],
        triangles: 100,
        material_count: 1,
    }
}
fn request(value: serde_json::Value) -> TileAppearanceRequest {
    serde_json::from_value(value).unwrap()
}
#[test]
fn compact_city_keeps_its_landmark_centred_and_separates_small_blocks_with_streets() {
    let mut capital = asset("capital", AssetCategory::Landmark, &["capital"]);
    let mut building = asset("block", AssetCategory::Building, &["residential", "whole"]);
    for a in [&mut capital, &mut building] {
        let half = 6. / 318.18;
        a.footprint.polygon = vec![[-half, -half], [half, -half], [half, half], [-half, half]];
        a.footprint.radius = half * 2f64.sqrt();
    }
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([("capital".into(), capital), ("block".into(), building)]),
    };
    let layout = TileLayout::generate(
        &catalog,
        &request(serde_json::json!({
            "kind":"settlement", "use":"residential", "plan":"grid", "connections":"paths",
            "parts":[{"kind":"capital","count":1},{"kind":"building","use":"residential","count":40}]
        })),
        7,
        PlacementArea { inradius: 49.91 / 318.18, spacing: 6. / 318.18, clearance: 0.25 / 318.18 },
    ).unwrap();
    let capital = layout
        .instances
        .iter()
        .find(|a| a.asset == "capital")
        .unwrap();
    assert_eq!(capital.position, [0.; 3]);
    assert!(
        layout
            .instances
            .iter()
            .filter(|a| a.asset == "block")
            .count()
            > 20
    );
    assert!(
        layout
            .paths
            .iter()
            .any(|p| p.from[0] == 0. && p.to[0] == 0.)
    );
    assert!(
        layout
            .paths
            .iter()
            .all(|p| p.from[0] == p.to[0] || p.from[2] == p.to[2])
    );
}
#[test]
fn selects_sites_by_semantics_and_retains_real_openings() {
    let mut site = asset("mine", AssetCategory::Site, &["mine"]);
    site.depth = 0.05;
    site.cutout = Some(Cutout {
        opening: None,
        polygon: site.footprint.polygon.clone(),
        depth: 0.05,
    });
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([("mine".into(), site)]),
    };
    let area = PlacementArea {
        inradius: 0.15,
        spacing: 0.02,
        clearance: 0.001,
    };
    let layout = TileLayout::generate(
        &catalog,
        &request(serde_json::json!({"kind":"site","site":"mine"})),
        1,
        area,
    )
    .unwrap();
    assert_eq!(layout.instances[0].asset, "mine");
    assert_eq!(layout.openings[0].depth, 0.05);
    assert_eq!(layout.instances[0].scale, [1.; 3]);
    assert!(
        TileLayout::generate(
            &catalog,
            &request(serde_json::json!({"kind":"site","site":"mohole"})),
            1,
            area
        )
        .is_err()
    );
}
#[test]
fn settlement_variants_are_deterministic_and_unavailable_parts_are_reported() {
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([(
            "office".into(),
            asset("office", AssetCategory::Building, &["office"]),
        )]),
    };
    let area = PlacementArea {
        inradius: 0.15,
        spacing: 0.03,
        clearance: 0.002,
    };
    let r = request(
        serde_json::json!({"kind":"settlement","use":"office","parts":[{"kind":"building","use":"office","count":3},{"kind":"radar","count":1}]}),
    );
    let layout = TileLayout::generate(&catalog, &r, 42, area).unwrap();
    assert_eq!(
        layout,
        TileLayout::generate(&catalog, &r, 42, area).unwrap()
    );
    assert_eq!(layout.instances.len(), 3);
    assert_eq!(layout.unmet.len(), 1);
}

#[test]
fn generic_buildings_exclude_heroes_but_explicit_headquarters_still_place() {
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([
            (
                "office".into(),
                asset("office", AssetCategory::Building, &["office"]),
            ),
            (
                "hq".into(),
                asset("hq", AssetCategory::Building, &["office", "headquarters"]),
            ),
            (
                "hall".into(),
                asset("hall", AssetCategory::Building, &["office", "hall"]),
            ),
        ]),
    };
    let area = PlacementArea {
        inradius: 0.15,
        spacing: 0.03,
        clearance: 0.002,
    };
    for seed in 0..8 {
        let layout = TileLayout::generate(&catalog, &request(serde_json::json!({"kind":"settlement","use":"office","parts":[{"kind":"building","count":3}]})), seed, area).unwrap();
        assert_eq!(layout.instances.len(), 3);
        assert!(layout.instances.iter().all(|i| i.asset == "office"));
    }
    let layout = TileLayout::generate(&catalog, &request(serde_json::json!({"kind":"settlement","use":"office","parts":[{"kind":"headquarters","count":1},{"kind":"building","count":3}]})), 3, area).unwrap();
    assert_eq!(
        layout.instances.iter().filter(|i| i.asset == "hq").count(),
        1
    );
    assert_eq!(
        layout
            .instances
            .iter()
            .filter(|i| i.asset == "office")
            .count(),
        3
    );
}

#[test]
fn explicit_assembled_buildings_scale_parts_and_stack_offsets_together() {
    use openmars_scene::asset_catalog::{AssetGrid, Socket, SocketKind};
    let mut pieces = BTreeMap::new();
    for (id, role) in [("podium", "podium"), ("floor", "floor"), ("roof", "roof")] {
        let mut a = asset(id, AssetCategory::Part, &["office", role]);
        a.grid = Some(AssetGrid {
            bay: 0.01,
            floor: 0.02,
            bays_x: 2,
            bays_z: 2,
            floors: 1,
        });
        a.sockets = vec![
            Socket {
                name: "bottom".into(),
                kind: SocketKind::StackBottom,
                position: [0.; 3],
                forward: [0., 0., -1.],
            },
            Socket {
                name: "top".into(),
                kind: SocketKind::StackTop,
                position: [0., 0.02, 0.],
                forward: [0., 0., -1.],
            },
        ];
        pieces.insert(id.into(), a);
    }
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: pieces,
    };
    let request = request(
        serde_json::json!({"kind":"settlement","parts":[{"kind":"building","use":"office","construction":"assembled","count":1}]}),
    );
    let result = TileLayout::generate(
        &catalog,
        &request,
        42,
        PlacementArea {
            inradius: 0.15,
            spacing: 0.03,
            clearance: 0.001,
        },
    )
    .unwrap();
    assert!(result.unmet.is_empty());
    assert!(result.instances.len() >= 3);
    assert_eq!(result.instances.first().unwrap().asset, "podium");
    assert_eq!(result.instances.last().unwrap().asset, "roof");
    assert!(result.instances.iter().all(|p| p.scale == [1.; 3]));
    for pair in result.instances.windows(2) {
        assert!((pair[1].position[1] - pair[0].position[1] - 0.02).abs() < 1e-10);
    }
}

#[test]
fn port_growth_preserves_existing_berths() {
    use openmars_scene::spaceport::{MARS_PORT_SCALE, SpaceportLayout};
    let catalog: AssetCatalog =
        serde_json::from_str(include_str!("../../../assets/original/catalog/kit.json")).unwrap();
    let original = [(0, "a:0".into()), (2, "a:1".into())];
    let short = SpaceportLayout::new(&catalog, &original, MARS_PORT_SCALE).unwrap();
    // A home pad must read as board architecture at playing zoom.
    let pad = &short.instances[short.berths[0].module];
    let radius = catalog.assets[&pad.asset].footprint.radius * pad.scale[0];
    let hex_radius = openmars_scene::geometry::HEX_SIZE * openmars_scene::geometry::BOARD_SCALE;
    assert!((0.4 * hex_radius..hex_radius).contains(&radius));
    assert!(short.inward_extent(&catalog) > -pad.position[2]);

    let mut keys = original.to_vec();
    keys.push((1, "b:0".into()));
    let grown = SpaceportLayout::new(&catalog, &keys, MARS_PORT_SCALE).unwrap();
    for berth in &short.berths {
        let other = grown.berths.iter().find(|b| b.key == berth.key).unwrap();
        assert_eq!(short.instances[berth.module], grown.instances[other.module]);
    }
    let pads: Vec<_> = grown
        .berths
        .iter()
        .map(|b| &grown.instances[b.module])
        .collect();
    assert_eq!(pads.len(), 3);
    assert!(pads[0].position[2] * pads[2].position[2] < 0.);
    assert_eq!(pads[0].rotation, pads[1].rotation);
    assert!(
        SpaceportLayout::new(
            &catalog,
            &[(0, "a".into()), (0, "b".into())],
            MARS_PORT_SCALE
        )
        .is_err()
    );
    assert!(
        SpaceportLayout::new(
            &catalog,
            &[(0, "a".into()), (1, "a".into())],
            MARS_PORT_SCALE
        )
        .is_err()
    );
}

#[test]
fn plans_change_placement_without_changing_seeded_assets() {
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([(
            "office".into(),
            asset("office", AssetCategory::Building, &["office"]),
        )]),
    };
    let mut request = request(
        serde_json::json!({"kind":"settlement","use":"office","plan":"grid","parts":[{"kind":"building","count":3}]}),
    );
    let area = PlacementArea {
        inradius: 0.15,
        spacing: 0.03,
        clearance: 0.001,
    };
    let grid = TileLayout::generate(&catalog, &request, 42, area).unwrap();
    request.plan = Some(openmars_scene::tile_appearance::Plan::Courtyard);
    let courtyard = TileLayout::generate(&catalog, &request, 42, area).unwrap();
    assert_ne!(grid.instances, courtyard.instances);
    assert!(
        courtyard
            .instances
            .iter()
            .all(|i| i.position[0].hypot(i.position[2]) >= 0.045)
    );
}

#[test]
fn paths_avoid_props_without_entries_and_ignore_enclosure_shells() {
    use openmars_scene::asset_connections::paths;
    use openmars_scene::tile_layout::TileAsset;
    let mut building = asset("house", AssetCategory::Building, &["office"]);
    building.sockets.push(Socket {
        name: "entry".into(),
        kind: SocketKind::Entry,
        position: [0., 0., 0.],
        forward: [0., 0., -1.],
    });
    let prop = asset("tank", AssetCategory::Prop, &["tank"]);
    let dome = asset("shell", AssetCategory::Dome, &[]);
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([
            ("house".into(), building),
            ("tank".into(), prop),
            ("shell".into(), dome),
        ]),
    };
    let instance = |id: &str, x| TileAsset {
        asset: id.into(),
        position: [x, 0., 0.],
        rotation: 0.,
        scale: [1.; 3],
    };
    let houses = vec![instance("house", -0.04), instance("house", 0.04)];
    assert_eq!(paths(&catalog, &houses).len(), 1);
    let mut covered = houses.clone();
    covered.push(instance("shell", 0.));
    assert_eq!(paths(&catalog, &covered).len(), 1);
    let mut blocked = houses;
    blocked.push(instance("tank", 0.));
    assert!(paths(&catalog, &blocked).is_empty());
}

#[test]
fn outpost_including_parked_ship_fits_five_percent_of_the_smallest_host() {
    use openmars_scene::spaceport::{COLONY_PORT_SCALE, SpaceportLayout};
    let catalog: AssetCatalog =
        serde_json::from_str(include_str!("../../../assets/original/catalog/kit.json")).unwrap();
    let port = SpaceportLayout::new(&catalog, &[(0, "visitor".into())], COLONY_PORT_SCALE).unwrap();
    assert_eq!(port.berths.len(), 1);
    assert_eq!(port.instances.len(), 3);
    let mut points = Vec::new();
    for module in &port.instances {
        let (s, c) = module.rotation.sin_cos();
        for [x, z] in &catalog.assets[&module.asset].footprint.polygon {
            points.push([
                module.position[0] + (c * x + s * z) * COLONY_PORT_SCALE,
                module.position[2] + (-s * x + c * z) * COLONY_PORT_SCALE,
            ]);
        }
    }
    let berth = &port.berths[0];
    let pad = &port.instances[berth.module];
    let hull = &catalog.assets["trade_ship"].footprint;
    assert_eq!(berth.stand.forward, [0., 0., 1.]);
    for [x, z] in hull.polygon.iter().chain(hull.swept.iter().flatten()) {
        points.push([
            pad.position[0] + (berth.stand.position[0] - x) * COLONY_PORT_SCALE,
            pad.position[2] + (berth.stand.position[2] - z) * COLONY_PORT_SCALE,
        ]);
    }
    for a in &points {
        for b in &points {
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) <= 0.30 * 0.05);
        }
    }
}

#[test]
fn connectors_fit_scaled_door_gaps_without_changing_the_cross_section() {
    use openmars_scene::tile_layout::TileAsset;
    let m = 318.18;
    let mut house = asset("house", AssetCategory::Building, &["office"]);
    house.footprint.polygon = vec![
        [-5. / m, -3. / m],
        [5. / m, -3. / m],
        [5. / m, 3. / m],
        [-5. / m, 3. / m],
    ];
    house.footprint.radius = 0.04;
    house.sockets = vec![Socket {
        name: "bridge".into(),
        kind: SocketKind::Bridge,
        position: [5. / m, 0.015, 0.],
        forward: [1., 0., 0.],
    }];
    let mut bridge = asset("bridge", AssetCategory::Part, &["skybridges"]);
    bridge.footprint.polygon = vec![
        [-4.5 / m, -1.6 / m],
        [4.5 / m, -1.6 / m],
        [4.5 / m, 1.6 / m],
        [-4.5 / m, 1.6 / m],
    ];
    bridge.footprint.radius = 5. / m;
    bridge.height = 3.3 / m;
    bridge.sockets = vec![
        Socket {
            name: "left".into(),
            kind: SocketKind::Snap,
            position: [-4.5 / m, 0., 0.],
            forward: [-1., 0., 0.],
        },
        Socket {
            name: "right".into(),
            kind: SocketKind::Snap,
            position: [4.5 / m, 0., 0.],
            forward: [1., 0., 0.],
        },
    ];
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: m,
        assets: BTreeMap::from([("house".into(), house), ("bridge".into(), bridge)]),
    };
    let request = request(
        serde_json::json!({"kind":"settlement","use":"office","plan":"grid","connections":"skybridges","parts":[{"kind":"building","use":"office","count":16}]}),
    );
    let layout = TileLayout::generate(
        &catalog,
        &request,
        0,
        PlacementArea {
            inradius: 49.91 / m,
            spacing: 3. / m,
            clearance: 1. / m,
        },
    )
    .unwrap();
    let transform = |i: &TileAsset, p: [f64; 3]| {
        let (sin, cos) = i.rotation.sin_cos();
        [
            i.position[0] + cos * p[0] * i.scale[0] - sin * p[2] * i.scale[2],
            i.position[1] + p[1] * i.scale[1],
            i.position[2] + sin * p[0] * i.scale[0] + cos * p[2] * i.scale[2],
        ]
    };
    let module = layout
        .instances
        .iter()
        .find(|i| i.asset == "bridge")
        .unwrap_or_else(|| panic!("{:?}", layout.unmet));
    let building_scale = layout
        .instances
        .iter()
        .find(|i| i.asset == "house")
        .unwrap()
        .scale[1];
    assert_eq!(&module.scale[1..], &[building_scale, building_scale]);
    assert!((module.scale[0] - module.scale[1]).abs() > 1e-6);
    assert!((0.8..=1.25).contains(&(module.scale[0] / module.scale[1])));
    let doors: Vec<_> = layout
        .instances
        .iter()
        .filter(|i| i.asset == "house")
        .map(|i| transform(i, catalog.assets["house"].sockets[0].position))
        .collect();
    for socket in &catalog.assets["bridge"].sockets {
        let snap = transform(module, socket.position);
        assert!(
            doors
                .iter()
                .any(|p| p.iter().zip(snap).all(|(a, b)| (a - b).abs() < 1e-10)),
            "{snap:?} does not meet a door"
        );
    }
    assert!(catalog.assets["bridge"].fits_hex_scaled(
        [module.position[0], module.position[2]],
        module.rotation,
        [module.scale[0], module.scale[2]],
        49.91 / m
    ));
}

#[test]
fn connector_networks_keep_floor_levels_separate_and_clear_low_obstacles() {
    use openmars_scene::{
        asset_connections::{ConnectorLimits, connections},
        tile_layout::TileAsset,
    };
    let mut house = asset("house", AssetCategory::Building, &["office"]);
    house.sockets = vec![Socket {
        name: "bridge".into(),
        kind: SocketKind::Bridge,
        position: [0.01, 0., 0.],
        forward: [1., 0., 0.],
    }];
    let obstacle = asset("obstacle", AssetCategory::Prop, &["tank"]);
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([("house".into(), house), ("obstacle".into(), obstacle)]),
    };
    let mut instances = vec![];
    for (height, z) in [(0., 0.), (0.05, 0.08)] {
        for (x, rotation) in [(-0.04, 0.), (0.04, std::f64::consts::PI)] {
            instances.push(TileAsset {
                asset: "house".into(),
                position: [x, height, z],
                rotation,
                scale: [1.; 3],
            });
        }
    }
    instances.push(TileAsset {
        asset: "obstacle".into(),
        position: [0., 0., 0.08],
        rotation: 0.,
        scale: [1.; 3],
    });
    let limits = Some(ConnectorLimits {
        min_span: 0.05,
        max_span: 0.075,
        half_width: 0.006,
        height: 0.01,
        depth: 0.,
    });
    let links = connections(&catalog, &instances, SocketKind::Bridge, limits);
    assert_eq!(links.len(), 2);
    assert!(
        links
            .iter()
            .all(|link| (link.from[1] - link.to[1]).abs() < 1e-10)
    );
    instances.last_mut().unwrap().position[1] = 0.045;
    let blocked = connections(&catalog, &instances, SocketKind::Bridge, limits);
    assert_eq!(blocked.len(), 1);
    assert_eq!(blocked[0].from[1], 0.);
}

#[test]
fn industrial_parcels_pack_large_rectangular_halls_on_cardinal_streets() {
    fn building(name: &str, tags: &[&str], width: f64, length: f64) -> CatalogAsset {
        let mut a = asset(name, AssetCategory::Building, tags);
        let x = width / 2. / 318.18;
        let z = length / 2. / 318.18;
        a.footprint.polygon = vec![[-x, -z], [x, -z], [x, z], [-x, z]];
        a.footprint.radius = x.hypot(z);
        a.height = 10. / 318.18;
        a
    }
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([
            (
                "factory".into(),
                building("factory", &["industrial", "factory"], 45.7, 26.8),
            ),
            (
                "hall_a".into(),
                building("hall_a", &["industrial", "hall"], 30., 16.),
            ),
            (
                "hall_b".into(),
                building("hall_b", &["industrial", "hall"], 24., 12.),
            ),
            (
                "service".into(),
                building("service", &["industrial", "service"], 7., 7.),
            ),
        ]),
    };
    let request = request(
        serde_json::json!({"kind":"settlement","use":"industrial","plan":"grid","connections":"paths","density":"dense","heights":"low","parts":[{"kind":"factory","count":1},{"kind":"hall","count":6},{"kind":"building","use":"industrial","count":4,"construction":"whole"}]}),
    );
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
        assert!(
            (6..=8).contains(&halls),
            "seed {seed}: {halls} halls {:?}",
            layout.unmet
        );
        for i in &layout.instances {
            assert!(
                (i.rotation / std::f64::consts::FRAC_PI_2
                    - (i.rotation / std::f64::consts::FRAC_PI_2).round())
                .abs()
                    < 1e-8
            );
            assert!(i.scale[0] >= 0.8, "large hall shrunk into a city block");
        }
        assert!(!layout.paths.is_empty());
        let mut implicit_grid = request.clone();
        implicit_grid.plan = None;
        assert_eq!(
            layout,
            TileLayout::generate(
                &catalog,
                &implicit_grid,
                seed,
                PlacementArea {
                    inradius: 49.91 / 318.18,
                    spacing: 3. / 318.18,
                    clearance: 1. / 318.18,
                },
            )
            .unwrap(),
            "unspecified industrial layout must retain the complete hall campus"
        );
    }
}
