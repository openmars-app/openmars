use openmars_scene::asset_catalog::*;
use std::collections::BTreeMap;
fn asset() -> CatalogAsset {
    CatalogAsset {
        weather: Default::default(),
        contact: vec![],
        terrain_match: vec![],
        effects: vec![],
        file: "building.glb".into(),
        category: AssetCategory::Building,
        tags: vec!["office".into()],
        footprint: Footprint {
            polygon: vec![[-0.02, -0.01], [0.02, -0.01], [0.02, 0.01], [-0.02, 0.01]],
            radius: 0.03,
            swept: None,
        },
        height: 0.05,
        depth: 0.,
        interior: vec![],
        grid: None,
        sockets: vec![Socket {
            name: "entry_0".into(),
            kind: SocketKind::Entry,
            position: [0., 0., -0.01],
            forward: [0., 0., -1.],
        }],
        cutout: None,
        materials: BTreeMap::from([("facade".into(), MaterialRole::Facade)]),
        clips: vec![],
        lods: vec![Lod {
            file: "building.glb".into(),
            triangles: 100,
        }],
        triangles: 100,
        material_count: 1,
    }
}
#[test]
fn catalog_round_trip_preserves_authored_metadata() {
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([("building".into(), asset())]),
    };
    catalog.validate().unwrap();
    let json = serde_json::to_value(&catalog).unwrap();
    assert_eq!(json["assets"]["building"]["sockets"][0]["kind"], "entry");
    assert_eq!(
        serde_json::from_value::<AssetCatalog>(json).unwrap(),
        catalog
    );
}
#[test]
fn rejects_invalid_or_inconsistent_metadata() {
    let mut variants = vec![];
    let mut a = asset();
    a.file = "../building.glb".into();
    variants.push(a);
    let mut a = asset();
    a.footprint.polygon[1] = a.footprint.polygon[0];
    variants.push(a);
    let mut a = asset();
    a.footprint.polygon.swap(1, 2);
    variants.push(a);
    let mut a = asset();
    a.footprint.radius = 0.001;
    variants.push(a);
    let mut a = asset();
    a.sockets[0].forward = [0.; 3];
    variants.push(a);
    let mut a = asset();
    a.sockets.push(a.sockets[0].clone());
    variants.push(a);
    let mut a = asset();
    a.lods.push(Lod {
        file: "higher.glb".into(),
        triangles: 200,
    });
    variants.push(a);
    let mut a = asset();
    a.material_count = 2;
    variants.push(a);
    let mut a = asset();
    a.tags.push("office".into());
    variants.push(a);
    let mut a = asset();
    a.cutout = Some(Cutout {
        opening: None,
        polygon: a.footprint.polygon.clone(),
        depth: 1.,
    });
    variants.push(a);
    for variant in variants {
        assert!(variant.validate().is_err(), "{variant:?}");
    }
}
#[test]
fn terrain_masks_preserve_distinct_roles_and_reject_duplicate_nodes() {
    let mut a = asset();
    a.contact = vec!["outer_band".into()];
    a.terrain_match = vec!["upper_rim".into(), "outer_band".into()];
    a.validate().unwrap();
    let value = serde_json::to_value(&a).unwrap();
    assert_eq!(value["terrainMatch"][0], "upper_rim");
    assert_eq!(serde_json::from_value::<CatalogAsset>(value).unwrap(), a);
    a.terrain_match.push("upper_rim".into());
    assert!(a.validate().is_err());
}

#[test]
fn placement_uses_transformed_polygon_and_animation_sweep() {
    let mut a = asset();
    assert!(a.fits_hex([0.; 2], 0., 0.04));
    assert!(!a.fits_hex([0.03, 0.], 0., 0.04));
    assert!(a.fits_hex([0.03, 0.], std::f64::consts::FRAC_PI_2, 0.04));
    a.footprint.swept = Some(vec![
        [-0.05, -0.01],
        [0.05, -0.01],
        [0.05, 0.01],
        [-0.05, 0.01],
    ]);
    assert!(!a.fits_hex([0.; 2], 0., 0.04));
    assert!(!a.fits_hex([f64::NAN, 0.], 0., 0.04));
}

#[test]
fn packer_honours_semantics_obstacles_and_best_effort_counts() {
    use openmars_scene::asset_placement::*;
    let mut industrial = asset();
    industrial.file = "factory.glb".into();
    industrial.lods[0].file = industrial.file.clone();
    industrial.tags = vec!["industrial".into()];
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([("office".into(), asset()), ("factory".into(), industrial)]),
    };
    let requests = vec![AssetRequest {
        category: AssetCategory::Building,
        tags: vec!["office".into()],
        count: 20,
        max_height: Some(0.06),
    }];
    let area = PlacementArea {
        inradius: 0.08,
        spacing: 0.02,
        clearance: 0.001,
    };
    let obstacle = vec![vec![
        [-0.025, -0.025],
        [0.025, -0.025],
        [0.025, 0.025],
        [-0.025, 0.025],
    ]];
    let packed = pack(&catalog, &requests, 42, area, &obstacle).unwrap();
    assert_eq!(
        packed,
        pack(&catalog, &requests, 42, area, &obstacle).unwrap()
    );
    assert!(!packed.instances.is_empty());
    assert!(packed.instances.iter().all(|p| p.asset == "office"));
    assert_eq!(
        packed.instances.len() as u32 + packed.unfulfilled[0].missing,
        20
    );
    assert!(
        packed
            .instances
            .iter()
            .all(|p| catalog.assets[&p.asset].fits_hex(
                [p.position[0], p.position[2]],
                p.rotation,
                area.inradius
            ))
    );
    let too_short = vec![AssetRequest {
        max_height: Some(0.01),
        ..requests[0].clone()
    }];
    let packed = pack(&catalog, &too_short, 42, area, &[]).unwrap();
    assert!(packed.instances.is_empty());
    assert_eq!(packed.unfulfilled[0].missing, 20);
    assert!(
        pack(
            &catalog,
            &requests,
            42,
            PlacementArea {
                spacing: 0.000001,
                ..area
            },
            &[]
        )
        .is_err()
    );
}

#[test]
fn assembly_joins_authored_sockets_without_scaling() {
    use openmars_scene::asset_assembly::assemble;
    let mut part = asset();
    part.category = AssetCategory::Part;
    part.grid = Some(AssetGrid {
        bay: 0.01,
        floor: 0.01,
        bays_x: 4,
        bays_z: 2,
        floors: 5,
    });
    part.sockets = vec![
        Socket {
            name: "bottom".into(),
            kind: SocketKind::StackBottom,
            position: [0., 0., 0.],
            forward: [0., 0., -1.],
        },
        Socket {
            name: "top".into(),
            kind: SocketKind::StackTop,
            position: [0., 0.05, 0.],
            forward: [0., 0., -1.],
        },
    ];
    let catalog = AssetCatalog {
        atlases: Default::default(),
        version: 1,
        units: AssetUnits::Engine,
        metres_per_unit: 318.18,
        assets: BTreeMap::from([("part".into(), part)]),
    };
    let assembly = assemble(
        &catalog,
        &["part".into(), "part".into(), "part".into()],
        0.16,
    )
    .unwrap();
    assert_eq!(assembly.pieces[1].position, [0., 0.05, 0.]);
    assert_eq!(assembly.pieces[2].position, [0., 0.1, 0.]);
    assert!((assembly.height - 0.15).abs() < 1e-8);
    assert_eq!(assembly.footprint.len(), 4);
    assert!(assemble(&catalog, &["part".into(), "part".into()], 0.09).is_err());
    let mut invalid = catalog.clone();
    invalid.assets.get_mut("part").unwrap().sockets.pop();
    assert!(assemble(&invalid, &["part".into(), "part".into()], 1.).is_err());
}

#[test]
fn weather_regions_round_trip_and_reject_duplicate_or_empty_names() {
    let mut source = asset();
    source.weather.sheltered = vec!["interior".into()];
    source.weather.heated = vec!["lava_floor".into()];
    let copy: CatalogAsset =
        serde_json::from_value(serde_json::to_value(&source).unwrap()).unwrap();
    assert_eq!(copy.weather, source.weather);
    source.weather.heated.push("lava_floor".into());
    assert!(source.validate().is_err());
    source.weather.heated = vec![String::new()];
    assert!(source.validate().is_err());
}

#[test]
fn weather_heat_regions_validate_and_fade_outside_the_hot_footprint() {
    let mut a = asset();
    let region = HeatRegion {
        polygon: vec![[-0.01, -0.01], [0.01, -0.01], [0.01, 0.01], [-0.01, 0.01]],
        falloff: 0.01,
    };
    a.weather.heat_regions.push(region.clone());
    a.validate().unwrap();
    assert_eq!(region.influence([0., 0.]), 1.);
    assert_eq!(region.influence([0.01, 0.]), 1.);
    assert!((region.influence([0.015, 0.]) - 0.5).abs() < 1e-10);
    assert_eq!(region.influence([0.02, 0.]), 0.);
    let encoded = serde_json::to_value(&a).unwrap();
    assert_eq!(encoded["weather"]["heatRegions"][0]["falloff"], 0.01);
    for falloff in [0., -0.1, f64::NAN, 1.] {
        a.weather.heat_regions[0].falloff = falloff;
        assert!(a.validate().is_err());
    }
    a.weather.heat_regions[0] = region;
    a.weather.heat_regions[0].polygon[0][0] = -1.;
    assert!(a.validate().is_err());
}
