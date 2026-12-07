use openmars_scene::{
    asset_catalog::*, asset_placement::PlacementArea, tile_appearance::TileAppearanceRequest,
    tile_layout::TileLayout,
};
use std::collections::BTreeMap;
fn model(
    id: &str,
    category: AssetCategory,
    tags: &[&str],
    radius: f64,
    height: f64,
) -> CatalogAsset {
    CatalogAsset {
        weather: Default::default(),
        contact: vec![],
        terrain_match: vec![],
        effects: vec![],
        file: format!("{id}.glb"),
        category,
        tags: tags.iter().map(|s| s.to_string()).collect(),
        footprint: Footprint {
            polygon: vec![
                [-radius / 2., -radius / 2.],
                [radius / 2., -radius / 2.],
                [radius / 2., radius / 2.],
                [-radius / 2., radius / 2.],
            ],
            radius,
            swept: None,
        },
        height,
        depth: 0.,
        interior: vec![],
        grid: None,
        sockets: vec![],
        cutout: None,
        materials: BTreeMap::from([("skin".into(), MaterialRole::Structure)]),
        clips: vec![],
        lods: vec![Lod {
            file: format!("{id}.glb"),
            triangles: 1,
        }],
        triangles: 1,
        material_count: 1,
    }
}
#[test]
fn sealed_tile_uses_authored_clearance_without_rescaling_the_composition() {
    let building = model("building", AssetCategory::Building, &["office"], 0.02, 0.04);
    let mut dome = model("dome", AssetCategory::Dome, &[], 0.2, 0.2);
    dome.interior = vec![
        InteriorSection {
            height: 0.,
            radius: 0.19,
        },
        InteriorSection {
            height: 0.1,
            radius: 0.12,
        },
        InteriorSection {
            height: 0.2,
            radius: 0.,
        },
    ];
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([("building".into(), building), ("dome".into(), dome)]),
    };
    let request:TileAppearanceRequest=serde_json::from_value(serde_json::json!({"kind":"settlement","cover":"dome","parts":[{"kind":"building","use":"office","count":1}]})).unwrap();
    let area = PlacementArea {
        inradius: 0.15,
        spacing: 0.03,
        clearance: 0.002,
    };
    let layout = TileLayout::generate(&catalog, &request, 2, area).unwrap();
    assert_eq!(layout.instances[0].scale, [1.; 3]);
    assert_eq!(layout.instances.last().unwrap().asset, "dome");
    let mut outdoors = request.clone();
    outdoors.cover = None;
    let uncovered = TileLayout::generate(&catalog, &outdoors, 2, area).unwrap();
    assert_eq!(layout.instances[0].scale, uncovered.instances[0].scale);
    let mut invalid = catalog.clone();
    invalid.assets.get_mut("dome").unwrap().interior.clear();
    assert!(TileLayout::generate(&invalid, &request, 2, area).is_err());
}
#[test]
fn enclosure_uses_a_low_shell_until_the_building_needs_more_headroom() {
    let mut low = model("low", AssetCategory::Dome, &[], 0.2, 0.1);
    low.interior = vec![
        InteriorSection {
            height: 0.,
            radius: 0.19,
        },
        InteriorSection {
            height: 0.1,
            radius: 0.,
        },
    ];
    let mut high = model("high", AssetCategory::Dome, &[], 0.2, 0.3);
    high.interior = vec![
        InteriorSection {
            height: 0.,
            radius: 0.19,
        },
        InteriorSection {
            height: 0.3,
            radius: 0.,
        },
    ];
    let mut catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([
            (
                "building".into(),
                model("building", AssetCategory::Building, &["office"], 0.02, 0.01),
            ),
            ("low".into(), low),
            ("high".into(), high),
        ]),
    };
    let request = serde_json::from_value(serde_json::json!({"kind":"settlement","cover":"dome","parts":[{"kind":"building","use":"office","count":1}]})).unwrap();
    for (height, expected) in [(0.01, "low"), (0.14, "high")] {
        catalog.assets.get_mut("building").unwrap().height = height;
        let layout = TileLayout::generate(
            &catalog,
            &request,
            0,
            PlacementArea {
                inradius: 0.15,
                spacing: 0.03,
                clearance: 0.002,
            },
        )
        .unwrap();
        assert_eq!(layout.instances.last().unwrap().asset, expected);
        assert_eq!(layout.instances[0].scale, [1.; 3]);
    }
}

#[test]
fn boundary_zero_gates_remains_closed_and_keeps_whole_modules_inside_hex() {
    let mut straight = model(
        "wall",
        AssetCategory::Wall,
        &["pressure", "straight"],
        0.02,
        0.01,
    );
    straight.sockets = vec![
        Socket {
            name: "left".into(),
            kind: SocketKind::Snap,
            position: [-0.01, 0., 0.],
            forward: [-1., 0., 0.],
        },
        Socket {
            name: "right".into(),
            kind: SocketKind::Snap,
            position: [0.01, 0., 0.],
            forward: [1., 0., 0.],
        },
    ];
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([("wall".into(), straight)]),
    };
    let request = serde_json::from_value(
        serde_json::json!({"kind":"wall","style":"pressure","entranceMin":0,"entranceMax":0}),
    )
    .unwrap();
    let parts = openmars_scene::asset_perimeter::perimeter(&catalog, &request, 0.15).unwrap();
    assert!(!parts.is_empty());
    for part in &parts {
        let outer = [-part.rotation.sin(), part.rotation.cos()];
        assert!(
            outer[0] * part.position[0] + outer[1] * part.position[2] > 0.,
            "+Z face must point outward"
        );
    }
    assert!(parts.iter().all(|p| p.scale == [1.; 3]
        && catalog.assets[&p.asset].fits_hex([p.position[0], p.position[2]], p.rotation, 0.15)));
}

#[test]
fn covered_packing_rejects_too_tall_choices_before_consuming_space() {
    let small = model("small", AssetCategory::Building, &["office"], 0.025, 0.02);
    let tall = model("tall", AssetCategory::Building, &["office"], 0.025, 0.3);
    let mut shell = model("dome", AssetCategory::Dome, &[], 0.2, 0.12);
    shell.interior = vec![
        InteriorSection {
            height: 0.,
            radius: 0.18,
        },
        InteriorSection {
            height: 0.1,
            radius: 0.12,
        },
    ];
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([
            ("small".into(), small),
            ("tall".into(), tall),
            ("dome".into(), shell),
        ]),
    };
    let request:TileAppearanceRequest=serde_json::from_value(serde_json::json!({"kind":"settlement","cover":"dome","parts":[{"kind":"building","use":"office","count":3}]})).unwrap();
    for seed in 0..8 {
        let layout = TileLayout::generate(
            &catalog,
            &request,
            seed,
            PlacementArea {
                inradius: 0.15,
                spacing: 0.03,
                clearance: 0.001,
            },
        )
        .unwrap();
        assert_eq!(
            layout
                .instances
                .iter()
                .filter(|i| i.asset == "small")
                .count(),
            3
        );
        assert!(!layout.instances.iter().any(|i| i.asset == "tall"));
    }
}

#[test]
fn gate_end_caps_share_vertices_without_replacing_adjacent_segments() {
    let mut straight = model(
        "straight",
        AssetCategory::Wall,
        &["pressure", "straight"],
        0.02,
        0.01,
    );
    straight.sockets = [-0.01, 0.01]
        .into_iter()
        .enumerate()
        .map(|(i, x)| Socket {
            name: format!("snap_{i}"),
            kind: SocketKind::Snap,
            position: [x, 0., 0.],
            forward: [if i == 0 { -1. } else { 1. }, 0., 0.],
        })
        .collect();
    let mut gate = straight.clone();
    gate.tags = vec!["pressure".into(), "gate".into()];
    let mut end = straight.clone();
    end.tags = vec!["pressure".into(), "end".into()];
    for socket in &mut end.sockets {
        socket.position = [0.; 3];
    }
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([
            ("straight".into(), straight),
            ("gate".into(), gate),
            ("end".into(), end),
        ]),
    };
    let request = serde_json::from_value(
        serde_json::json!({"kind":"wall","style":"pressure","entranceMin":1,"entranceMax":1}),
    )
    .unwrap();
    let parts = openmars_scene::asset_perimeter::perimeter(&catalog, &request, 0.15).unwrap();
    let gate = parts.iter().find(|p| p.asset == "gate").unwrap();
    let direction = [gate.rotation.cos(), gate.rotation.sin()];
    for sign in [-1., 1.] {
        let vertex = [
            gate.position[0] + sign * 0.01 * direction[0],
            gate.position[2] + sign * 0.01 * direction[1],
        ];
        let distance = |p: &openmars_scene::tile_layout::TileAsset, offset: f64| {
            (p.position[0] + offset * p.rotation.cos() - vertex[0])
                .hypot(p.position[2] + offset * p.rotation.sin() - vertex[1])
        };
        assert!(
            parts
                .iter()
                .any(|p| p.asset == "end" && distance(p, 0.) < 1e-10)
        );
        assert!(
            parts
                .iter()
                .any(|p| p.asset == "straight" && distance(p, -sign * 0.01) < 1e-10)
        );
    }
}

#[test]
fn open_fence_entrances_need_no_gate_leaf_and_finish_near_tile_edges() {
    let mut panel = model(
        "panel",
        AssetCategory::Fence,
        &["panel-wall", "panel"],
        0.011,
        0.01,
    );
    panel.footprint.polygon = vec![
        [-0.01, -0.0005],
        [0.01, -0.0005],
        [0.01, 0.0005],
        [-0.01, 0.0005],
    ];
    panel.sockets = [-0.01, 0.01]
        .into_iter()
        .enumerate()
        .map(|(index, x)| Socket {
            name: format!("snap_{index}"),
            kind: SocketKind::Snap,
            position: [x, 0., 0.],
            forward: [if x < 0. { -1. } else { 1. }, 0., 0.],
        })
        .collect();
    let catalog = AssetCatalog {
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        atlases: Default::default(),
        assets: BTreeMap::from([("panel".into(), panel)]),
    };
    let request: openmars_scene::tile_appearance::PerimeterRequest = serde_json::from_value(serde_json::json!({"kind":"fence","style":"panel-wall","entranceMode":"open","entranceMin":3,"entranceMax":3})).unwrap();
    let result = openmars_scene::asset_perimeter::perimeter(&catalog, &request, 0.15).unwrap();
    assert!(!result.is_empty());
    assert!(
        result
            .iter()
            .all(|i| i.asset == "panel" && i.scale[1] == 1. && i.scale[2] == 1.)
    );
    assert!(
        result
            .iter()
            .all(|i| catalog.assets[&i.asset].fits_hex_scaled(
                [i.position[0], i.position[2]],
                i.rotation,
                [i.scale[0], i.scale[2]],
                0.15
            ))
    );
    assert!(result.iter().any(|i| i.position[0].abs() > 0.14));
    let mut gated = request;
    gated.entrance_mode = None;
    assert!(openmars_scene::asset_perimeter::perimeter(&catalog, &gated, 0.15).is_err());
}
