use openmars_scene::{
    SceneSnapshot, SceneTile,
    landscape::{LandscapeKind, visual_seed},
};

fn tile(q: i32, occupant: &str) -> SceneTile {
    SceneTile {
        id: format!("{q},0,{}", -q),
        q,
        r: 0,
        s: -q,
        location: "mars".into(),
        terrain: "land".into(),
        display_name: None,
        tags: vec![],
        bonuses: vec![],
        occupant: Some(occupant.into()),
        occupant_display_name: None,
        occupant_tags: vec![],
        visual: None,
        owner_id: None,
        reserved_by: None,
    }
}
fn scene(tiles: Vec<SceneTile>) -> SceneSnapshot {
    SceneSnapshot {
        game_id: "game".into(),
        map_id: "tharsis".into(),
        generation: 1,
        temperature: -30,
        oxygen: 0,
        oceans: 0,
        max_oceans: 9,
        venus: 0,
        tiles,
        players: vec![],
        selected_tile: None,
        selectable_tiles: vec![],
        offworld: Default::default(),
    }
}

#[test]
fn actual_dto_occupants_select_only_their_visual_field_families() {
    let types = [
        "ocean-tile",
        "greenery-tile",
        "city-tile",
        "volcano-tile",
        "world-tree-tile",
        "mining-tile",
        "ecological-zone-tile",
        "natural-preserve-tile",
    ];
    let value = scene(
        types
            .into_iter()
            .enumerate()
            .map(|(q, kind)| tile(q as i32, kind))
            .collect(),
    );
    let input = value.landscape_input(None, 1, &catalog()).unwrap();
    assert_eq!(
        input.sources().iter().map(|s| s.kind).collect::<Vec<_>>(),
        [
            LandscapeKind::Ocean,
            LandscapeKind::Greenery,
            LandscapeKind::Excluded,
            LandscapeKind::Excluded,
            LandscapeKind::WorldTree,
            LandscapeKind::Excluded,
            LandscapeKind::SpecialGreenery,
            LandscapeKind::SpecialGreenery
        ]
    );
    assert_ne!(input.sources()[4].seed, 0);
    assert_eq!(input.sources()[5].seed, 0);
    let mut offworld = tile(0, "city-tile");
    offworld.location = "ganymede".into();
    assert!(
        scene(vec![offworld])
            .landscape_input(None, 1, &catalog())
            .unwrap()
            .sources()
            .is_empty()
    );
}

#[test]
fn visual_hash_and_unrelated_snapshot_updates_keep_landscape_identity() {
    assert_eq!(visual_seed("hello"), 0x4f9f2cab);
    let mut value = scene(vec![tile(0, "ocean-tile"), tile(1, "greenery-tile")]);
    let before = value.clone();
    let a = value.landscape_input(None, 1, &catalog()).unwrap();
    assert_eq!(value, before);
    value.generation += 1;
    value.temperature = 8;
    value.max_oceans = 14;
    value.selected_tile = Some("0,0,0".into());
    value.tiles.reverse();
    let b = value.landscape_input(None, 2, &catalog()).unwrap();
    assert_eq!(a.sources(), b.sources());
    assert_eq!(a.seed, b.seed);
}

fn catalog() -> openmars_scene::asset_catalog::AssetCatalog {
    serde_json::from_slice(
        &std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/original/catalog/kit.json"),
        )
        .unwrap(),
    )
    .unwrap()
}

#[test]
fn authored_site_footprints_remain_valid_across_the_curved_board() {
    let catalog = catalog();
    for site in [
        "mine",
        "mohole",
        "volcano",
        "lava-tube-settlement",
        "underground-city",
    ] {
        for q in -4_i32..=4 {
            for r in -4_i32..=4 {
                if (q + r).abs() > 4 {
                    continue;
                }
                let mut placed = tile(q, "city-tile");
                placed.r = r;
                placed.s = -q - r;
                placed.id = format!("{q},{r},{}", placed.s);
                placed.visual = Some(
                    serde_json::from_value(serde_json::json!({
                        "seed": 38, "request": {"kind": "site", "site": site}
                    }))
                    .unwrap(),
                );
                scene(vec![placed])
                    .landscape_input(None, 1, &catalog)
                    .unwrap_or_else(|error| panic!("{site} at {q},{r}: {error}"));
            }
        }
    }
}

#[test]
fn authored_sites_protect_their_footprint_and_keep_neighbour_ground_continuous() {
    use openmars_scene::{
        geometry::{AxialPoint, BoardPoint, BodyProjection},
        landscape::LandscapeSampler,
    };
    let mut mine = tile(0, "mining-tile");
    mine.visual = Some(
        serde_json::from_value(
            serde_json::json!({"seed":7,"request":{"kind":"site","site":"mine"}}),
        )
        .unwrap(),
    );
    let value = scene(vec![mine, tile(1, "greenery-tile")]);
    let input = value.landscape_input(None, 1, &catalog()).unwrap();
    assert_eq!(input.sources()[0].kind, LandscapeKind::Mine);
    let footprint = input.sources()[0].protected.as_ref().unwrap();
    assert!(footprint.polygon.len() >= 3);
    let sampler = LandscapeSampler::new(input);
    let center = BodyProjection::MARS.hex_center(AxialPoint { q: 0, r: 0 });
    assert!(sampler.sample(center, true).unwrap().blocked);
    let neighbour = BodyProjection::MARS.hex_center(AxialPoint { q: 1, r: 0 });
    // Check the receiving edge beyond the real platform, rather than blocking
    // greenery across an entire special hex as the previous Excluded role did.
    let mut green_edge = false;
    for step in 1..100 {
        let t = f64::from(step) / 100.;
        let point = BoardPoint {
            x: center.x + (neighbour.x - center.x) * t,
            y: center.y + (neighbour.y - center.y) * t,
        };
        let sample = sampler.sample(point, true).unwrap();
        if t < 0.65 && !sample.blocked && sample.coverage > 0.15 {
            green_edge = true;
        }
    }
    assert!(
        green_edge,
        "no continuous green receiving edge outside the mine footprint"
    );
}

#[test]
fn mohole_contact_band_keeps_neighbour_materials_without_growing_terrain_or_plants() {
    use openmars_scene::{
        geometry::{AxialPoint, BoardPoint, BodyProjection},
        landscape::{LandscapeInput, LandscapeSampler},
    };
    for neighbour_kind in ["greenery-tile", "city-tile"] {
        let mut mohole = tile(0, "mohole-tile");
        mohole.visual = Some(
            serde_json::from_value(serde_json::json!({
                "seed":38,"request":{"kind":"site","site":"mohole"}
            }))
            .unwrap(),
        );
        let mut neighbour = tile(1, neighbour_kind);
        if neighbour_kind == "city-tile" {
            neighbour.visual = Some(
                serde_json::from_value(serde_json::json!({
                    "seed":38,"request":{"kind":"settlement","use":"residential","plan":"grid"}
                }))
                .unwrap(),
            );
        }
        let input = scene(vec![mohole, neighbour])
            .landscape_input(None, 1, &catalog())
            .unwrap();
        let footprint = input.sources()[0].protected.as_ref().unwrap().clone();
        let mut unprotected = input.sources().to_vec();
        for source in &mut unprotected {
            source.protected = None;
        }
        let reference = LandscapeSampler::new(
            LandscapeInput::new(
                input.body,
                input.projection,
                input.revision,
                input.seed,
                None,
                unprotected,
            )
            .unwrap(),
        );
        let sampler = LandscapeSampler::new(input);
        let center = BodyProjection::MARS.hex_center(AxialPoint { q: 0, r: 0 });
        let next = BodyProjection::MARS.hex_center(AxialPoint { q: 1, r: 0 });
        let mut checked = 0;
        for step in 30..56 {
            let t = f64::from(step) / 100.;
            let point = BoardPoint {
                x: center.x + (next.x - center.x) * t,
                y: center.y + (next.y - center.y) * t,
            };
            let local = [point.x - center.x, point.y - center.y];
            let metres = local[0].hypot(local[1]) * 318.18;
            if !(43. ..48.).contains(&metres) || footprint.influence(local) < 1. - 1e-12 {
                continue;
            }
            let expected = reference.sample(point, true).unwrap();
            let actual = sampler.sample(point, true).unwrap();
            if expected.coverage.max(expected.foundation) < 0.15 {
                continue;
            }
            assert!(actual.blocked);
            assert_eq!(actual.forest, 0.);
            assert!((actual.height - 0.0003).abs() < 1e-9);
            assert!(
                (actual.coverage - expected.coverage).abs() < 1e-9,
                "{neighbour_kind} loses its ground at the contact band: {} vs {}",
                actual.coverage,
                expected.coverage
            );
            assert!(
                (actual.foundation - expected.foundation).abs() < 1e-9,
                "{neighbour_kind} loses its paving at the contact band"
            );
            checked += 1;
        }
        assert!(
            checked > 0,
            "no receiving edge checked for {neighbour_kind}"
        );
    }
}

#[test]
fn visual_weather_responds_to_activity_and_heat_without_following_climate_or_camera() {
    use openmars_scene::{
        asset_catalog::HeatRegion,
        geometry::{AxialPoint, BodyProjection},
        weather::WeatherField,
    };
    let mut source = catalog();
    for asset in source
        .assets
        .values_mut()
        .filter(|a| a.tags.iter().any(|tag| tag == "mine"))
    {
        asset.weather.heat_regions = vec![HeatRegion {
            polygon: vec![[0.02, 0.02], [0.06, 0.02], [0.06, 0.06], [0.02, 0.06]],
            falloff: 0.02,
        }];
    }
    let mut mine = tile(0, "mining-tile");
    mine.visual = Some(
        serde_json::from_value(
            serde_json::json!({"seed":7,"request":{"kind":"site","site":"mine"}}),
        )
        .unwrap(),
    );
    let mut value = scene(vec![mine]);
    let field = WeatherField::new(&value, &source);
    let center = BodyProjection::MARS.hex_center(AxialPoint { q: 0, r: 0 });
    assert_eq!(field.sample([center.x, center.y])[0], 0.25);
    // Asset +Z faces board -Y. This asymmetric region catches a mirrored heat map.
    assert_eq!(field.sample([center.x + 0.04, center.y - 0.04])[1], 1.);
    assert_eq!(field.sample([center.x + 0.04, center.y + 0.04])[1], 0.);
    value.temperature = 8;
    value.oxygen = 14;
    assert!(field == WeatherField::new(&value, &source));
    value.tiles[0].visual.as_mut().unwrap().request =
        serde_json::from_value(serde_json::json!({"kind":"settlement","use":"residential"}))
            .unwrap();
    let settlement = WeatherField::new(&value, &source);
    assert_eq!(settlement.sample([center.x, center.y]), [1., 0.]);
}

#[test]
fn an_ocean_neighbour_cannot_flood_a_protected_authored_excavation() {
    use openmars_scene::{
        geometry::{AxialPoint, BodyProjection},
        landscape::LandscapeSampler,
    };
    let mut mine = tile(0, "mining-tile");
    mine.visual = Some(
        serde_json::from_value(
            serde_json::json!({"seed":7,"request":{"kind":"site","site":"mine"}}),
        )
        .unwrap(),
    );
    let input = scene(vec![mine, tile(1, "ocean-tile")])
        .landscape_input(None, 1, &catalog())
        .unwrap();
    let sampler = LandscapeSampler::new(input);
    let sample = sampler
        .sample(
            BodyProjection::MARS.hex_center(AxialPoint { q: 0, r: 0 }),
            true,
        )
        .unwrap();
    assert!(sample.blocked);
    assert!(
        sample.shore > 0.05,
        "water entered the excavation: {}",
        sample.shore
    );

    let reference = LandscapeSampler::new(
        scene(vec![tile(1, "ocean-tile")])
            .landscape_input(None, 1, &catalog())
            .unwrap(),
    );
    let center = BodyProjection::MARS.hex_center(AxialPoint { q: 1, r: 0 });
    for factor in [0.8, 0.9, 1.0] {
        let point = openmars_scene::geometry::BoardPoint {
            x: center.x * factor,
            y: center.y * factor,
        };
        let expected = reference.sample(point, true).unwrap().shore;
        assert!(expected < -0.02);
        assert_eq!(
            sampler.sample(point, true).unwrap().shore,
            expected,
            "excavation dries the neighbouring ocean"
        );
    }
}

#[test]
fn city_foundations_stop_at_the_mine_yard() {
    use openmars_scene::{
        geometry::{AxialPoint, BodyProjection},
        landscape::LandscapeSampler,
    };
    let mut mine = tile(0, "mining-tile");
    mine.visual = Some(
        serde_json::from_value(
            serde_json::json!({"seed":7,"request":{"kind":"site","site":"mine"}}),
        )
        .unwrap(),
    );
    let mut city = tile(1, "city-tile");
    city.visual = Some(serde_json::from_value(serde_json::json!({"seed":38,"request":{"kind":"settlement","use":"residential","plan":"grid"}})).unwrap());
    let input = scene(vec![mine, city])
        .landscape_input(None, 1, &catalog())
        .unwrap();
    let sampler = LandscapeSampler::new(input);
    for (q, expected) in [(0, 0.), (1, 1.)] {
        let point = BodyProjection::MARS.hex_center(AxialPoint { q, r: 0 });
        assert_eq!(sampler.sample(point, true).unwrap().foundation, expected);
    }
}
