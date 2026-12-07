use openmars_scene::tile_appearance::TileAppearanceRequest;
#[test]
fn go_and_rust_accept_the_same_semantic_requests() {
    let fixtures: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/tile_appearance.json")).unwrap();
    for fixture in fixtures["valid"].as_array().unwrap() {
        let request: TileAppearanceRequest = serde_json::from_value(fixture.clone()).unwrap();
        request.validate().unwrap();
        let json = serde_json::to_value(&request).unwrap();
        serde_json::from_value::<TileAppearanceRequest>(json)
            .unwrap()
            .validate()
            .unwrap();
    }
    for fixture in fixtures["invalid"].as_array().unwrap() {
        assert!(
            serde_json::from_value::<TileAppearanceRequest>(fixture.clone())
                .map(|r| r.validate().is_err())
                .unwrap_or(true),
            "accepted: {fixture}"
        );
    }
}

#[test]
fn prepared_material_retains_pbr_and_rejects_external_texture_names() {
    use openmars_scene::asset_material::MaterialDocument;
    let json = serde_json::json!({"version":1,"material":{"pbrMetallicRoughness":{"baseColorFactor":[0.2,0.3,0.4,0.5],"metallicFactor":0.7,"roughnessFactor":0.6,"baseColorTexture":{"texture":{"image":"textures/kit/abc","sampler":{"wrapS":10497}},"texCoord":1}},"normalTexture":{"texture":{"image":"textures/kit/normal","sampler":{}},"scale":0.25},"alphaMode":"BLEND","doubleSided":true}});
    let material: MaterialDocument = serde_json::from_value(json.clone()).unwrap();
    material.validate().unwrap();
    assert_eq!(material.material.normal_texture.unwrap().scale, 0.25);
    let mut bad = json;
    bad["material"]["pbrMetallicRoughness"]["baseColorTexture"]["texture"]["image"] =
        serde_json::json!("http://remote/image.png");
    assert!(
        serde_json::from_value::<MaterialDocument>(bad)
            .unwrap()
            .validate()
            .is_err()
    );
}
